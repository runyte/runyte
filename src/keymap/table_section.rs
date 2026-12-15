// SPDX-License-Identifier: MPL-2.0
//! The `tables` section, and the two members it replaces.
//!
//! `tables.NAME` holds what `modes.NAME` and `keys.bind.NAME` held: the mode
//! properties, unchanged in name and meaning, and the table's keys under
//! `bind`. The compiler still works on the old shape, so the `tables` of a
//! document is split into `modes` and `keys.bind` before anything reads it
//! ([`normalised`], [`normalised_document`]), and messages and source
//! locations are spelled in the format the document was written in
//! ([`Format`]).
//!
//! Reading `modes` and `keys.bind` beside `tables` is temporary scaffolding
//! of stage 2 of the key tables plan (#329) and never leaves `dev`. Sub-step
//! 2g removes [`Format::Sections`], the per-thread format and the
//! mixed-format rule, and reports `modes` and `keys.bind` as removed members;
//! the split itself stays as the reader of `tables`.
use crate::config::Config;
use serde_yaml::{Mapping, Value};
use std::borrow::Cow;
use std::cell::Cell;

/// At most this many tables in one document, as there can be modes.
pub(crate) const MAX_TABLES: usize = super::mode_graph::MAX_MODES;

/// How a document writes its tables, and so how its messages name them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Format {
    /// `modes.NAME` and `keys.bind.NAME`, as 0.5 wrote them.
    #[default]
    Sections,
    /// `tables.NAME`, with the keys under `tables.NAME.bind`.
    Tables,
}

thread_local! {
    /// The format of the document being compiled on this thread.
    static CURRENT: Cell<Format> = const { Cell::new(Format::Sections) };
}

/// Puts the previous format back however the scope is left.
struct Restore(Format);

impl Drop for Restore {
    fn drop(&mut self) {
        CURRENT.with(|current| current.set(self.0));
    }
}

impl Format {
    /// The format of a person's configuration.
    pub(crate) fn of(config: &Config) -> Self {
        if config.tables.is_some() {
            Self::Tables
        } else {
            Self::Sections
        }
    }

    /// The format of a document read as a [`Value`], such as a preset.
    pub(crate) fn of_document(document: &Value) -> Self {
        if document.get("tables").is_some() {
            Self::Tables
        } else {
            Self::Sections
        }
    }

    /// The format of the document being compiled on this thread.
    pub(crate) fn current() -> Self {
        CURRENT.with(Cell::get)
    }

    /// Runs `body` with this as the format of the document being compiled.
    pub(crate) fn scope<R>(self, body: impl FnOnce() -> R) -> R {
        let _restore = Restore(CURRENT.with(|current| current.replace(self)));
        body()
    }

    /// The path of the keys of table `name`.
    pub(crate) fn table(self, name: &str) -> String {
        match self {
            Self::Sections => format!("bind.{name}"),
            Self::Tables => format!("tables.{name}.bind"),
        }
    }

    /// The path of key `key` in table `name`.
    pub(crate) fn binding(self, name: &str, key: &str) -> String {
        match self {
            Self::Sections => format!("bind.{name}.{key}"),
            Self::Tables => format!("tables.{name}.bind.{key}"),
        }
    }

    /// The path of the mode properties of table `name`.
    pub(crate) fn mode(self, name: &str) -> String {
        match self {
            Self::Sections => format!("modes.{name}"),
            Self::Tables => format!("tables.{name}"),
        }
    }

    /// The path of one mode property of table `name`.
    pub(crate) fn property(self, name: &str, property: &str) -> String {
        match self {
            Self::Sections => format!("modes.{name}.{property}"),
            Self::Tables => format!("tables.{name}.{property}"),
        }
    }

    /// The keys of every table together, as a message that rejects them all
    /// begins: `bind rejected: …`.
    pub(crate) fn bindings(self) -> &'static str {
        match self {
            Self::Sections => "bind",
            Self::Tables => "bindings in tables",
        }
    }

    /// The keys of every table together, as a fallback that leaves them out
    /// names them: `keys.bind rejected; Runyte preset restored: …`.
    pub(crate) fn bindings_left_out(self) -> &'static str {
        match self {
            Self::Sections => "keys.bind",
            Self::Tables => "bindings in tables",
        }
    }

    /// What `keys.preset: null` lacks when no table reaches `missing`.
    pub(crate) fn none_has(self, missing: &str) -> String {
        match self {
            Self::Sections => format!("bind has no {missing}"),
            Self::Tables => format!("no table has {missing}"),
        }
    }

    /// The members a preset file can have.
    pub(crate) fn preset_members(self) -> &'static str {
        match self {
            Self::Sections => "keys, modes and buffer-types",
            Self::Tables => "keys, tables and buffer-types",
        }
    }

    /// Whether `error` reports one key or table of keys, rather than a mode
    /// property or the keys as a whole.
    pub(crate) fn is_binding_error(self, error: &str) -> bool {
        match self {
            Self::Sections => error.starts_with("bind."),
            // Table names have no dots, spaces or colons.
            Self::Tables => error
                .strip_prefix("tables.")
                .and_then(|rest| rest.find(['.', ' ', ':']).map(|end| &rest[end..]))
                .and_then(|after| after.strip_prefix(".bind"))
                .is_some_and(|after| after.starts_with(['.', ' ', ':'])),
        }
    }

    /// An internal source path, such as `["bind", "normal", "F9"]`, as the
    /// document spells it after the `keys` it was read from.
    pub(crate) fn source_path(self, path: &[String]) -> String {
        match (self, path) {
            (Self::Tables, [section, name, key]) if section == "bind" => self.binding(name, key),
            (Self::Tables, [section, name]) if section == "bind" => self.table(name),
            (Self::Tables, [section, name, property]) if section == "modes" => {
                self.property(name, property)
            }
            _ => format!("keys.{}", path.join(".")),
        }
    }
}

/// Splits `tables` into the `modes` and `keys.bind` it stands for. A table
/// with keys becomes a `bind` table; one with other members, or with nothing,
/// declares a mode with those properties.
fn split(tables: &Value, errors: &mut Vec<String>) -> (Option<Value>, Option<Value>) {
    let tables = match tables {
        Value::Null => return (None, None),
        Value::Mapping(tables) => tables,
        _ => {
            errors.push("tables rejected: expected a mapping of table names".into());
            return (None, None);
        }
    };
    if tables.len() > MAX_TABLES {
        errors.push(format!("tables rejected: at most {MAX_TABLES} tables"));
        return (None, None);
    }
    let mut modes = Mapping::new();
    let mut bind = Mapping::new();
    for (name, table) in tables {
        let Some(text) = name.as_str() else {
            errors.push("tables: table names must be strings".into());
            continue;
        };
        if let Err(reason) = super::mode_graph::valid_name(text) {
            errors.push(format!("tables.{text}: {reason}"));
            continue;
        }
        match table {
            Value::Null => {
                modes.insert(name.clone(), Mapping::new().into());
            }
            Value::Mapping(members) => {
                let mut properties = members.clone();
                let keys = properties.remove("bind");
                // A table with keys and nothing else declares its mode as a
                // `bind` table does, without a `modes` entry.
                if keys.is_none() || !properties.is_empty() {
                    modes.insert(name.clone(), properties.into());
                }
                if let Some(keys) = keys {
                    bind.insert(name.clone(), keys);
                }
            }
            _ => errors.push(format!(
                "tables.{text}: expected a mapping of mode properties and bind"
            )),
        }
    }
    let some = |mapping: Mapping| (!mapping.is_empty()).then(|| mapping.into());
    (some(modes), some(bind))
}

/// Takes the `modes` and `keys.bind` that a document with `tables` also has,
/// and says what was left out.
fn leave_out_mixed(modes: &mut Option<Value>, keys: &mut Option<Value>) -> Option<String> {
    let modes = modes.take().is_some();
    let bind = keys
        .as_mut()
        .and_then(Value::as_mapping_mut)
        .and_then(|keys| keys.remove("bind"))
        .is_some();
    let left_out = match (modes, bind) {
        (false, false) => return None,
        (true, false) => "modes",
        (false, true) => "keys.bind",
        (true, true) => "modes and keys.bind",
    };
    Some(format!(
        "{left_out} left out: tables replaces modes and keys.bind, and a file has one or the other; \
         move them into tables (see \"Migrating to 0.6\" in the user guide)"
    ))
}

/// Puts what `tables` stands for into `modes` and `keys.bind`.
fn absorb(tables: &Value, modes: &mut Option<Value>, keys: &mut Option<Value>) -> Vec<String> {
    let mut errors = Vec::new();
    errors.extend(leave_out_mixed(modes, keys));
    let (split_modes, bind) = split(tables, &mut errors);
    *modes = split_modes;
    if let Some(bind) = bind {
        // An empty `keys:` has nothing to lose. Any other value that is no
        // mapping is rejected whole, with the keys it would hold.
        if keys.as_ref().is_none_or(Value::is_null) {
            *keys = Some(Mapping::new().into());
        }
        if let Some(Value::Mapping(keys)) = keys {
            keys.insert("bind".into(), bind);
        }
    }
    errors
}

/// `config` with its `tables` split into `modes` and `keys.bind`, and what was
/// wrong with them. Borrowed when it has no `tables`.
pub(crate) fn normalised(config: &Config) -> (Cow<'_, Config>, Vec<String>) {
    let Some(tables) = &config.tables else {
        return (Cow::Borrowed(config), Vec::new());
    };
    let mut normalised = config.clone();
    normalised.tables = None;
    let errors = absorb(tables, &mut normalised.modes, &mut normalised.keys);
    (Cow::Owned(normalised), errors)
}

/// `document`, a preset, with its `tables` split into `modes` and
/// `keys.bind`, the format it was written in, and what was wrong with it.
pub(crate) fn normalised_document(mut document: Value) -> (Value, Format, Vec<String>) {
    let format = Format::of_document(&document);
    let Some(members) = document.as_mapping_mut() else {
        return (document, format, Vec::new());
    };
    let Some(tables) = members.remove("tables") else {
        return (document, format, Vec::new());
    };
    let mut modes = members.remove("modes");
    let mut keys = members.remove("keys");
    let errors = absorb(&tables, &mut modes, &mut keys);
    if let Some(keys) = keys {
        members.insert("keys".into(), keys);
    }
    if let Some(modes) = modes {
        members.insert("modes".into(), modes);
    }
    (document, format, errors)
}

#[cfg(test)]
pub(crate) mod rewrite;

#[cfg(test)]
mod tests;
