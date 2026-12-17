// SPDX-License-Identifier: MPL-2.0
//! The `key-tables` section: each table's mode properties, and its keys under
//! `bind`.
//!
//! `key-tables` is the format. Inside, the compiler reads a table's properties
//! and its keys apart, as [`Config::table_properties`] and as `bind` in the `keys`
//! section: [`normalised`] and [`normalised_document`] split `key-tables` into
//! them before anything else reads a configuration or a preset. That split
//! is an implementation detail. No file writes it, and the paths below name
//! every place as `key-tables` writes it.
//!
//! A table named after a built-in control table, such as `menu` or
//! `completion`, holds that control table's entries; the split puts its
//! `bind` under `keys` as `control-tables` (`ui::CONTROL_TABLES`), which no
//! file writes either.
//!
//! A file's own `modes` and `namespaces`, and `bind`, `leader`, `window`,
//! `rebind`, `pointer` and `ui` under its `keys`, were removed in 0.6.
//! The split leaves them out, and [`removed_members`] reports each once. Their
//! content is never read.
use crate::config::Config;
use serde_yaml::{Mapping, Value};
use std::borrow::Cow;

/// At most this many tables in one document, as there can be modes.
const MAX_TABLES: usize = super::mode_graph::MAX_MODES;

/// The keys of every table together, as a message about all of them names
/// them: `bindings in key-tables rejected: …`.
pub(crate) const ALL_KEYS: &str = "bindings in key-tables";

/// The members a preset file can have.
pub(crate) const PRESET_MEMBERS: &str = "keys, key-tables and buffer-types";

/// The report of a top-level `modes`.
pub(crate) const REMOVED_MODES: &str = "modes was removed in 0.6 and is not read; \
     write each mode's properties in its table under key-tables \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `bind` under `keys`.
pub(crate) const REMOVED_BIND: &str = "keys.bind was removed in 0.6 and is not read; \
     write each table's keys under bind in the table under key-tables \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `leader` under `keys`.
pub(crate) const REMOVED_LEADER: &str = "keys.leader was removed in 0.6 and is not read; \
     write variables: { Leader: KEY } under keys \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `window` under `keys`.
pub(crate) const REMOVED_WINDOW: &str = "keys.window was removed in 0.6 and is not read; \
     write variables: { Window: KEY } under keys \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `rebind` under `keys`.
pub(crate) const REMOVED_REBIND: &str = "keys.rebind was removed in 0.6 and is not read; \
     move a menu with its variable under keys.variables, and one key with null \
     and a binding of its action in its table under key-tables \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `pointer` under `keys`.
pub(crate) const REMOVED_POINTER: &str = "keys.pointer was removed in 0.6 and is not read; \
     write each gesture in its region's table under the top-level pointer \
     (see \"Migrating to 0.6\" in the user guide)";

/// The report of `ui` under `keys`.
pub(crate) const REMOVED_UI: &str = "keys.ui was removed in 0.6 and is not read; \
     write each control's keys under bind in its control table under key-tables, \
     such as key-tables.completion.bind \
     (see \"Migrating to 0.6\" in the user guide)";

/// The members of `keys` removed in 0.6, with their reports, in the order
/// they are reported.
pub(crate) const REMOVED_KEYS: [(&str, &str); 6] = [
    ("bind", REMOVED_BIND),
    ("leader", REMOVED_LEADER),
    ("window", REMOVED_WINDOW),
    ("rebind", REMOVED_REBIND),
    ("pointer", REMOVED_POINTER),
    ("ui", REMOVED_UI),
];

/// The note for a top-level `tables`, which is not a member: the member is
/// `key-tables`, and the name was used before 0.6 was released.
pub(crate) const UNREAD_TABLES: &str = "tables is not read; write key-tables";

/// The report of a top-level `namespaces`.
pub(crate) const REMOVED_NAMESPACES: &str = "namespaces was removed in 0.6 and is not read; \
     give a prefix its title with { menu: TITLE } in its table under key-tables \
     (see \"Migrating to 0.6\" in the user guide)";

/// The path of the keys of table `name`.
pub(crate) fn keys_path(name: &str) -> String {
    format!("key-tables.{name}.bind")
}

/// The path of key `key` in table `name`.
pub(crate) fn key_path(name: &str, key: &str) -> String {
    format!("key-tables.{name}.bind.{key}")
}

/// The path of table `name`, as its properties are named together.
pub(crate) fn table_path(name: &str) -> String {
    format!("key-tables.{name}")
}

/// The path of one property of table `name`.
pub(crate) fn property_path(name: &str, property: &str) -> String {
    format!("key-tables.{name}.{property}")
}

/// Whether `error` reports one key or table of keys, rather than a property
/// or the keys as a whole.
pub(crate) fn is_key_error(error: &str) -> bool {
    // Table names have no dots, spaces or colons.
    error
        .strip_prefix("key-tables.")
        .and_then(|rest| rest.find(['.', ' ', ':']).map(|end| &rest[end..]))
        .and_then(|after| after.strip_prefix(".bind"))
        .is_some_and(|after| after.starts_with(['.', ' ', ':']))
}

/// An internal source path, such as `["bind", "text-normal", "F9"]`, as `key-tables`
/// and `keys` spell it.
pub(crate) fn source_path(path: &[String]) -> String {
    match path {
        [section, name, key] if section == "bind" => key_path(name, key),
        [section, name] if section == "bind" => keys_path(name),
        [section, name, property] if section == "modes" => property_path(name, property),
        _ => format!("keys.{}", path.join(".")),
    }
}

/// What a document has of the members removed in 0.6: its own `modes` and
/// `namespaces`, and `bind`, `leader`, `window` and `rebind` under its
/// `keys`. Only their presence is looked at.
fn removed(modes: bool, namespaces: bool, keys: Option<&Value>) -> Vec<String> {
    let mut removed = Vec::new();
    if modes {
        removed.push(REMOVED_MODES.to_owned());
    }
    removed.extend(removed_keys(keys));
    if namespaces {
        removed.push(REMOVED_NAMESPACES.to_owned());
    }
    removed
}

/// `keys` as the editor reads it: nothing when it has a YAML tag, which is
/// rejected whole and reported once, so that no reader sees through the tag.
pub(crate) fn readable(keys: Option<&Value>) -> Option<&Value> {
    keys.filter(|keys| !matches!(keys, Value::Tagged(_)))
}

/// The reports of the members of `keys` removed in 0.6 that it has.
pub(crate) fn removed_keys(keys: Option<&Value>) -> impl Iterator<Item = String> {
    let keys = readable(keys);
    REMOVED_KEYS
        .into_iter()
        .filter(move |(member, _)| keys.and_then(|keys| keys.get(*member)).is_some())
        .map(|(_, message)| message.to_owned())
}

/// The reports of the members removed in 0.6 that `config` still has.
pub(crate) fn removed_members(config: &Config) -> Vec<String> {
    removed(
        config.removed_modes.is_some(),
        config.removed_namespaces.is_some(),
        config.keys.as_ref(),
    )
}

/// What `key-tables` stands for: the mode properties, the keys of the
/// editing tables, and the entries of the control tables.
struct Split {
    modes: Option<Value>,
    bind: Option<Value>,
    controls: Option<Value>,
}

/// Splits `key-tables` into the mode properties and the keys it stands for. A
/// table with keys gives a `bind` table; one with other members, or with
/// nothing, gives a mode with those properties. A control table gives its
/// `bind` to the control tables, and takes no other member.
fn split(tables: &Value, errors: &mut Vec<String>) -> Split {
    let none = Split {
        modes: None,
        bind: None,
        controls: None,
    };
    let tables = match tables {
        Value::Null => return none,
        Value::Mapping(tables) => tables,
        _ => {
            errors.push("key-tables rejected: expected a mapping of table names".into());
            return none;
        }
    };
    let editing = tables
        .keys()
        .filter(|name| {
            name.as_str()
                .is_none_or(|name| super::ui::TableId::from_name(name).is_none())
        })
        .count();
    if editing > MAX_TABLES || tables.len() > MAX_TABLES + super::ui::TableId::ALL.len() {
        errors.push(format!("key-tables rejected: at most {MAX_TABLES} tables"));
        return none;
    }
    let mut modes = Mapping::new();
    let mut bind = Mapping::new();
    let mut controls = Mapping::new();
    for (name, table) in tables {
        let Some(text) = name.as_str() else {
            let name = match name {
                Value::Null => "null".to_owned(),
                Value::Bool(name) => name.to_string(),
                Value::Number(name) => name.to_string(),
                _ => {
                    errors.push("key-tables: table names must be strings".into());
                    continue;
                }
            };
            errors.push(format!("key-tables.{name}: table names must be strings"));
            continue;
        };
        if let Err(reason) = super::mode_graph::valid_name(text) {
            errors.push(format!("key-tables.{text}: {reason}"));
            continue;
        }
        if super::ui::TableId::from_name(text).is_some() {
            match table {
                Value::Null => {}
                Value::Mapping(members) => {
                    for (member, keys) in members {
                        match member.as_str() {
                            Some("bind") => {
                                controls.insert(name.clone(), keys.clone());
                            }
                            member => errors.push(format!(
                                "key-tables.{text}.{}: a control table has only bind",
                                member.unwrap_or("?")
                            )),
                        }
                    }
                }
                _ => errors.push(format!("key-tables.{text}: expected a mapping with bind")),
            }
            continue;
        }
        match table {
            Value::Null => {
                modes.insert(name.clone(), Mapping::new().into());
            }
            Value::Mapping(members) => {
                let mut properties = members.clone();
                let keys = properties.remove("bind");
                // A table with keys and nothing else adds its mode through
                // the keys alone.
                if keys.is_none() || !properties.is_empty() {
                    modes.insert(name.clone(), properties.into());
                }
                if let Some(keys) = keys {
                    bind.insert(name.clone(), keys);
                }
            }
            _ => errors.push(format!(
                "key-tables.{text}: expected a mapping of table properties and bind"
            )),
        }
    }
    let some = |mapping: Mapping| (!mapping.is_empty()).then(|| mapping.into());
    Split {
        modes: some(modes),
        bind: some(bind),
        controls: some(controls),
    }
}

/// The report of a `keys` section with a YAML tag.
pub(crate) const TAGGED_KEYS: &str =
    "keys section rejected: a YAML tag on keys is not read; remove the tag";

/// Leaves out a `keys` section with a YAML tag, its `preset` included, with
/// its report: a reader looking through the tag would see a different
/// section from one that does not.
fn untagged(keys: &mut Option<Value>) -> Vec<String> {
    if matches!(keys, Some(Value::Tagged(_))) {
        *keys = None;
        return vec![TAGGED_KEYS.to_owned()];
    }
    Vec::new()
}

/// Puts what `key-tables` stands for into the mode properties and `keys`, in
/// place of the `bind` that `keys` had, which is removed. Returns the mode
/// properties and what was wrong with `key-tables`.
fn absorb(tables: Option<&Value>, keys: &mut Option<Value>) -> (Option<Value>, Vec<String>) {
    let mut errors = Vec::new();
    // Through a YAML tag too, as `Value::get` reads it: what is left must
    // hold no removed member that any reader could find.
    if let Some(members) = keys.as_mut().and_then(Value::as_mapping_mut) {
        for (member, _) in REMOVED_KEYS {
            members.remove(member);
        }
        // Only the split writes it.
        if members.remove(super::ui::CONTROL_TABLES).is_some() {
            errors.push(UNKNOWN_CONTROL_TABLES.into());
        }
    }
    let Some(tables) = tables else {
        return (None, errors);
    };
    let Split {
        modes,
        bind,
        controls,
    } = split(tables, &mut errors);
    for (member, value) in [("bind", bind), (super::ui::CONTROL_TABLES, controls)] {
        let Some(value) = value else {
            continue;
        };
        // The keys of the tables stay when `keys` cannot be used. An empty
        // `keys:` has nothing to lose; any other value that is no mapping is
        // reported, as the compiler would report it, and replaced.
        match keys {
            Some(Value::Mapping(_)) => {}
            Some(Value::Null) | None => *keys = Some(Mapping::new().into()),
            Some(_) => {
                errors.push("keys section rejected: expected a mapping".into());
                *keys = Some(Mapping::new().into());
            }
        }
        if let Some(Value::Mapping(keys)) = keys {
            keys.insert(member.into(), value);
        }
    }
    (modes, errors)
}

/// The report of a `control-tables` written under `keys`, which is not a
/// member.
const UNKNOWN_CONTROL_TABLES: &str =
    "keys.control-tables is not read; write each control table under key-tables";

/// `config` with its `key-tables` split into [`Config::table_properties`] and `keys.bind`,
/// and what was wrong with `key-tables`. Borrowed when it has neither `key-tables`
/// nor a removed member of `keys` to take out.
pub(crate) fn normalised(config: &Config) -> (Cow<'_, Config>, Vec<String>) {
    let removed = removed_keys(config.keys.as_ref()).next().is_some();
    let tagged = matches!(config.keys, Some(Value::Tagged(_)));
    let internal = readable(config.keys.as_ref())
        .and_then(|keys| keys.get(super::ui::CONTROL_TABLES))
        .is_some();
    if config.tables.is_none() && !removed && !tagged && !internal {
        return (Cow::Borrowed(config), Vec::new());
    }
    let mut normalised = config.clone();
    let mut errors = untagged(&mut normalised.keys);
    let (modes, mut more) = absorb(config.tables.as_ref(), &mut normalised.keys);
    errors.append(&mut more);
    normalised.tables = None;
    normalised.table_properties = modes;
    (Cow::Owned(normalised), errors)
}

/// `document`, a preset, with its `key-tables` split into `modes` and
/// `keys.bind`, what was wrong with `key-tables`, and the reports of the members
/// removed in 0.6 that it has, which it no longer has after this.
pub(crate) fn normalised_document(mut document: Value) -> (Value, Vec<String>, Vec<String>) {
    let Some(members) = document.as_mapping_mut() else {
        return (document, Vec::new(), Vec::new());
    };
    let modes = members.remove("modes").is_some();
    let namespaces = members.remove("namespaces").is_some();
    let removed = removed(modes, namespaces, members.get("keys"));
    let tables = members.remove("key-tables");
    let mut keys = members.remove("keys");
    let mut errors = untagged(&mut keys);
    let (modes, mut more) = absorb(tables.as_ref(), &mut keys);
    errors.append(&mut more);
    if let Some(keys) = keys {
        members.insert("keys".into(), keys);
    }
    if let Some(modes) = modes {
        members.insert("modes".into(), modes);
    }
    (document, errors, removed)
}

#[cfg(test)]
mod tests;
