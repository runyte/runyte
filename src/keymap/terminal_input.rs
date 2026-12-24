// SPDX-License-Identifier: MPL-2.0
//! Who gets a key typed into a terminal: the editor or the program.
//!
//! One rule for every key: in a typing mode of a terminal, with nothing
//! pending, a key the current table binds, exactly or as the first key of a
//! sequence, and whose entry's condition holds, runs in the editor. Every
//! other key goes to the program. No key is named here: the presets decide
//! which keys a terminal takes by what they bind in `typing` and
//! `terminal-typing`.

use super::{BindingScope, Key, KeySequence, Keymap, Lookup, mode_graph, program};
use crate::command::Mode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Child,
    EditorGrammar,
}

impl Keymap {
    /// Where `key`, pressed with nothing pending in `mode` of a terminal,
    /// goes. `persistent` answers the `persistent-session` condition. A mode
    /// that does not pass unbound keys to the buffer reads every key.
    pub fn terminal_input_route_named(
        &self,
        mode: Option<mode_graph::ModeId>,
        key: Key,
        persistent: bool,
    ) -> Route {
        let sequence = KeySequence::from(key.canonical_for_binding());
        let lookup = match mode {
            Some(mode) => {
                if self
                    .mode_graph()
                    .and_then(|graph| graph.get(mode))
                    .is_some_and(|mode| {
                        mode.unbound_keys() != mode_graph::UnboundKeys::PassToBuffer
                    })
                {
                    return Route::EditorGrammar;
                }
                self.lookup_named(mode, &sequence)
            }
            // A keymap without a mode graph reads the terminal's Insert keys.
            None => self.lookup_in(Mode::Insert, BindingScope::Terminal, &sequence),
        };
        match lookup {
            Lookup::NoMatch => Route::Child,
            Lookup::Exact(binding)
                if binding.when.is_some_and(|when| match when {
                    program::EntryCondition::PersistentSession => !persistent,
                    program::EntryCondition::InputEmpty => false,
                }) =>
            {
                Route::Child
            }
            _ => Route::EditorGrammar,
        }
    }
}

#[cfg(test)]
impl Keymap {
    /// Where `key` goes in the terminal's Insert-role mode.
    pub(crate) fn terminal_input_route(&self, key: Key, persistent: bool) -> Route {
        let mode = self
            .mode_graph()
            .and_then(|graph| graph.role_mode("terminal", mode_graph::EditingRole::Insert));
        self.terminal_input_route_named(mode, key, persistent)
    }

    /// Whether the terminal's Insert-role mode takes `key` to copy.
    pub(crate) fn terminal_clipboard_key(&self, key: Key) -> bool {
        let mode = self
            .mode_graph()
            .and_then(|graph| graph.role_mode("terminal", mode_graph::EditingRole::Insert));
        let sequence = KeySequence::from(key.canonical_for_binding());
        let lookup = match mode {
            Some(mode) => self.lookup_named(mode, &sequence),
            None => self.lookup_in(Mode::Insert, BindingScope::Terminal, &sequence),
        };
        matches!(lookup, Lookup::Exact(binding)
            if binding.target == super::BindingTarget::Editor(crate::command::EditorCommand::ClipboardYank))
    }
}
