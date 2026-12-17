// SPDX-License-Identifier: MPL-2.0

//! A plugin command a key table names, `plugin.<id>.<command>`.
//!
//! A key table names a plugin command by its full name, which the configured
//! ID scopes, and the name is looked up when the key is pressed: the command
//! exists only while its plugin runs, and a configuration naming it loads
//! whether or not it does. The binding stores the name rather than the
//! runtime identity, which changes with every restart.
//!
//! Names are interned for the life of the process, so the identity a binding
//! holds stays a small copyable value. At most [`MAX_NAMES`] distinct names
//! are kept, each at most 104 bytes, which bounds the memory interning can
//! ever hold however often the configuration is reloaded.

use std::{
    collections::HashMap,
    fmt,
    sync::{Mutex, PoisonError},
};

/// Distinct names one process interns.
pub const MAX_NAMES: usize = 4096;

/// The prefix every plugin command's full name starts with.
pub const PREFIX: &str = "plugin.";

/// One interned `plugin.<id>.<command>` name.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PluginCommandName(u32);

#[derive(Default)]
struct Names {
    names: Vec<&'static str>,
    index: HashMap<&'static str, u32>,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);

impl PluginCommandName {
    /// Reads a binding's action name as a plugin command, if it is written as
    /// one: a name starting with `plugin.`, or a palette spelling of a plugin
    /// command (`::alias`, `:plugin.…`), which is refused with the spelling
    /// to use. A name with one colon that is no plugin's goes to the
    /// built-in actions, which answer for it. Any other name is `None`.
    pub fn parse_action(name: &str) -> Option<Result<Self, String>> {
        Some(Self::spelled(name)?.and_then(Self::parse))
    }

    /// [`PluginCommandName::parse_action`] without interning: the full name
    /// a binding's action name spells, or why it cannot be bound, or `None`
    /// for a name that is no plugin command's.
    fn spelled(name: &str) -> Option<Result<&str, String>> {
        if let Some(rest) = name.strip_prefix("::") {
            return Some(Err(
                if rest.starts_with(PREFIX) && Self::well_formed(rest).is_ok() {
                    format!("write {rest} without the colons")
                } else if crate::plugin::valid_name(rest) {
                    format!(
                        "a plugin alias cannot be bound; use the full name, plugin.<id>.{rest}, as :plugins lists it"
                    )
                } else {
                    "a plugin alias cannot be bound; use the full name, plugin.<id>.<command>"
                        .into()
                },
            ));
        }
        if let Some(rest) = name.strip_prefix(':')
            && rest.starts_with(PREFIX)
        {
            return Some(match Self::well_formed(rest) {
                Ok(()) => Err(format!("write {rest} without the colon")),
                Err(error) => Err(error),
            });
        }
        name.starts_with(PREFIX)
            .then(|| Self::well_formed(name).map(|()| name))
    }

    /// The refusal for an action name that spells a plugin command, written
    /// in `place`, a table that is not one of the editor's Normal or Select
    /// tables; `None` for any other name. This is the one rule for where a
    /// plugin command may not be bound: mode-flow analysis applies it to
    /// typing, list and merge review tables, and a control table's parser
    /// applies it before looking the name up among the control's actions.
    /// A name it refuses is not interned.
    pub fn refused_in(name: &str, place: &str) -> Option<String> {
        Some(match Self::spelled(name)? {
            Ok(_) => format!(
                "{name} is unavailable in {place}; a plugin command runs from a Normal or Select table"
            ),
            Err(error) => error,
        })
    }

    /// Whether `name` is a well-formed full name.
    fn well_formed(name: &str) -> Result<(), String> {
        let malformed = || {
            "a plugin command is named plugin.<id>.<command>, each part 1 to 48 lowercase ASCII letters, digits or hyphens".to_owned()
        };
        let rest = name.strip_prefix(PREFIX).ok_or_else(malformed)?;
        let (id, local) = rest.split_once('.').ok_or_else(malformed)?;
        if !crate::plugin::valid_name(id) || !crate::plugin::valid_name(local) {
            return Err(malformed());
        }
        Ok(())
    }

    /// Validates and interns a full name.
    pub fn parse(name: &str) -> Result<Self, String> {
        Self::well_formed(name)?;
        let mut guard = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        let names = guard.get_or_insert_with(Names::default);
        if let Some(&index) = names.index.get(name) {
            return Ok(Self(index));
        }
        if names.names.len() >= MAX_NAMES {
            return Err(format!(
                "at most {MAX_NAMES} distinct plugin command names can be bound while Runyte runs; restart it to bind others"
            ));
        }
        let interned: &'static str = Box::leak(name.to_owned().into_boxed_str());
        let index = u32::try_from(names.names.len()).expect("bounded by MAX_NAMES");
        names.names.push(interned);
        names.index.insert(interned, index);
        Ok(Self(index))
    }

    /// The full name, as a binding writes it.
    pub fn as_str(self) -> &'static str {
        let guard = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        guard
            .as_ref()
            .and_then(|names| names.names.get(self.0 as usize).copied())
            .expect("a plugin command name is only made by interning it")
    }

    /// The configured ID of the plugin the name belongs to.
    pub fn plugin(self) -> &'static str {
        self.parts().0
    }

    /// The plugin's own name for the command.
    pub fn local(self) -> &'static str {
        self.parts().1
    }

    fn parts(self) -> (&'static str, &'static str) {
        self.as_str()[PREFIX.len()..]
            .split_once('.')
            .expect("validated when interned")
    }
}

impl fmt::Debug for PluginCommandName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "PluginCommandName({:?})", self.as_str())
    }
}

impl fmt::Display for PluginCommandName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal leaves the name uninterned: a configuration cannot use up
    /// the bounded name table with names it may not bind.
    #[test]
    fn a_refused_name_is_not_interned() {
        let name = "plugin.never-bound.refused";
        let refusal = PluginCommandName::refused_in(name, "control table prompt").unwrap();
        assert!(refusal.contains("a plugin command runs from a Normal or Select table"));
        let guard = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(
            guard
                .as_ref()
                .is_none_or(|names| !names.index.contains_key(name))
        );
    }

    #[test]
    fn full_names_intern_once_and_keep_their_parts() {
        let first = PluginCommandName::parse("plugin.case.uppercase").unwrap();
        let again = PluginCommandName::parse("plugin.case.uppercase").unwrap();
        assert_eq!(first, again);
        assert_eq!(first.as_str(), "plugin.case.uppercase");
        assert_eq!(first.plugin(), "case");
        assert_eq!(first.local(), "uppercase");
        assert_eq!(
            PluginCommandName::parse("plugin.case.stop")
                .unwrap()
                .local(),
            "stop"
        );
    }

    #[test]
    fn malformed_names_and_aliases_are_refused_with_the_spelling_to_use() {
        for name in [
            "plugin.case",
            "plugin.case.",
            "plugin..upper",
            "plugin.Case.upper",
            "plugin.case.up per",
            "plugin.case.upper.more",
            "plugin.case_x.upper",
            &format!("plugin.{}.upper", "a".repeat(49)),
        ] {
            let error = PluginCommandName::parse_action(name).unwrap().unwrap_err();
            assert!(error.contains("plugin.<id>.<command>"), "{name}: {error}");
        }
        let alias = PluginCommandName::parse_action("::uppercase")
            .unwrap()
            .unwrap_err();
        assert!(alias.contains("plugin.<id>.uppercase"), "{alias}");
        let colon = PluginCommandName::parse_action(":plugin.case.uppercase")
            .unwrap()
            .unwrap_err();
        assert_eq!(colon, "write plugin.case.uppercase without the colon");
        assert!(
            PluginCommandName::parse_action("::Not An Alias")
                .unwrap()
                .unwrap_err()
                .contains("plugin.<id>.<command>")
        );
        // Built-in names are not plugin names, with or without one colon.
        for name in [
            "plugin-stop",
            "plugins",
            "move-right",
            "write",
            ":write",
            ":nope",
        ] {
            assert!(PluginCommandName::parse_action(name).is_none(), "{name}");
        }
    }
}
