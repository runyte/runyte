// SPDX-License-Identifier: MPL-2.0
use super::{Action, Bindings, Owner};
use crate::input::{KeyCode, KeyStroke};

impl Bindings {
    /// Factory arrows yield to registered continuations. Authored aliases,
    /// including authored arrows, own input whenever hint discovery is pending.
    pub(crate) fn unconditional_hint_action(&self, key: KeyStroke) -> Option<Action> {
        let (action, origin) = self.lookup_entry_unconditional(Owner::KeyHints, key)?;
        if origin == super::Origin::BuiltIn && matches!(key.code, KeyCode::Up | KeyCode::Down) {
            None
        } else {
            Some(action)
        }
    }

    pub(crate) fn input_policy_configured(&self) -> bool {
        [Owner::GrammarPrefix, Owner::KeyHints]
            .iter()
            .any(|owner| !self.owners[owner].configured.is_empty())
    }

    pub(crate) fn input_policy_conflict(&self) -> Option<String> {
        self.keys(Owner::GrammarPrefix)
            .filter_map(|(key, _)| {
                self.lookup_unconditional(Owner::KeyHints, key).map(|_| {
                    format!(
                        "{} is owned by both hint scrolling and prefix control",
                        key.label()
                    )
                })
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::ui::legacy::grammar_action as legacy_action;
    use crate::{
        command::{EditorCommand, Mode},
        input::{InputEvent, Modifiers},
        input_grammar::{GrammarContext, InputGrammar, RunyteGrammar},
        key_hints::{HintEventResult, KeyHintState},
        keymap::{Binding, BindingScope, KeySequence, Keymap, Lookup},
    };

    fn compile(source: &str) -> std::sync::Arc<Keymap> {
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str(source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        crate::keymap::validate::assert_valid(&compiled.keymap);
        compiled.keymap
    }

    /// [`compile`] for a whole configuration document.
    fn compile_document(source: &str) -> std::sync::Arc<Keymap> {
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        crate::keymap::validate::assert_valid(&compiled.keymap);
        compiled.keymap
    }

    #[test]
    fn prefix_and_hint_defaults_preserve_modifier_masks() {
        let bindings = Bindings::default();
        for bits in 0..64 {
            for code in [
                KeyCode::Escape,
                KeyCode::Backspace,
                KeyCode::Up,
                KeyCode::Down,
                KeyCode::Char('n'),
                KeyCode::Char('p'),
            ] {
                let key = KeyStroke::new(code, Modifiers::from_bits(bits).unwrap());
                for owner in [Owner::GrammarPrefix, Owner::KeyHints] {
                    // D25: Shift is ignored on a character key here too.
                    assert_eq!(
                        bindings.lookup(owner, key),
                        legacy_action(owner, key.canonical_for_binding()),
                        "{owner:?} {key:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn prefix_controls_and_hints_keep_counts_and_scroll_ownership() {
        let keymap = compile(
            "control-tables: {prefix: {F8: cancel, F7: back, F6: next, F5: previous, Any-Esc: null, Any-Backspace: null, Ctrl-n: null, Down: null, Ctrl-p: null, Up: null}}",
        );
        for mode in [Mode::Normal, Mode::Select] {
            let mut grammar = RunyteGrammar::default();
            let mut hints = KeyHintState::default();
            for key in KeySequence::parse("2 Space g").unwrap().as_slice() {
                assert_eq!(
                    hints.observe_in(*key, mode, BindingScope::Global, &keymap),
                    HintEventResult::Forward
                );
                grammar
                    .translate(
                        InputEvent::Key(*key),
                        GrammarContext::new(mode, BindingScope::Global, &keymap),
                    )
                    .unwrap();
            }
            for (key, offset) in [("F6", 1), ("F5", 0)] {
                assert_eq!(
                    hints.observe_in(
                        KeyStroke::parse(key).unwrap(),
                        mode,
                        BindingScope::Global,
                        &keymap
                    ),
                    HintEventResult::Consumed
                );
                assert_eq!(hints.scroll_offset(), offset);
            }
            assert_eq!(
                hints.scroll_key_label(mode, BindingScope::Global, &keymap),
                "F6 / F5"
            );
            for (key, length, count) in [("F7", 1, Some(2)), ("F8", 0, None)] {
                let key = KeyStroke::parse(key).unwrap();
                assert_eq!(
                    hints.observe_in(key, mode, BindingScope::Global, &keymap),
                    HintEventResult::Forward
                );
                grammar
                    .translate(
                        InputEvent::Key(key),
                        GrammarContext::new(mode, BindingScope::Global, &keymap),
                    )
                    .unwrap();
                assert_eq!(grammar.pending_sequence().len(), length);
                assert_eq!(hints.pending().len(), length);
                assert_eq!(grammar.pending_count(), count);
            }
        }
    }

    #[test]
    fn released_controls_can_be_continuations_and_plugin_bindings() {
        let keymap = compile_document(
            "key-tables: {prefix: {bind: {F8: cancel, Any-Esc: null, Any-Backspace: null, Ctrl-n: null, Down: null, Ctrl-p: null, Up: null}}, text-normal: {bind: {'F9 Esc': move-left, 'F9 Backspace': move-right, 'F9 Ctrl-n': move-up, 'F9 Ctrl-p': move-down, 'F9 Down': move-down}}}",
        );
        for suffix in ["Esc", "Backspace", "Ctrl-n", "Ctrl-p", "Down"] {
            let sequence = KeySequence::parse(&format!("F9 {suffix}")).unwrap();
            let mut grammar = RunyteGrammar::default();
            let mut hints = KeyHintState::default();
            for key in sequence.as_slice() {
                assert_eq!(
                    hints.observe_in(*key, Mode::Normal, BindingScope::Global, &keymap),
                    HintEventResult::Forward
                );
                grammar
                    .translate(
                        InputEvent::Key(*key),
                        GrammarContext::new(Mode::Normal, BindingScope::Global, &keymap),
                    )
                    .unwrap();
            }
            assert!(grammar.pending_sequence().is_empty());
        }
        let binding = Binding::implemented(
            &[Mode::Normal],
            KeySequence::parse("F10 Esc").unwrap(),
            EditorCommand::MoveLeft,
        );
        assert!(keymap.with_plugin_bindings(vec![binding.clone()]).is_ok());
        assert!(
            crate::keymap::default_keymap()
                .with_plugin_bindings(vec![binding])
                .is_err()
        );
        let binding = Binding::implemented(
            &[Mode::Normal],
            KeySequence::parse("F10 F8").unwrap(),
            EditorCommand::MoveLeft,
        );
        assert!(keymap.with_plugin_bindings(vec![binding]).is_err());
    }

    #[test]
    fn input_policy_rollback_revalidates_dependent_edits_and_keeps_other_owners() {
        let base = Keymap::new(vec![Binding::implemented(
            &[Mode::Normal],
            KeySequence::parse("F9 x").unwrap(),
            EditorCommand::MoveLeft,
        )])
        .unwrap();
        let source = "key-tables: {prefix: {bind: {x: cancel, Any-Esc: null}}, hover: {bind: {F8: accept, Enter: null}}, text-normal: {bind: {'F10 Esc': move-right}}}";
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            &base,
        );
        assert_eq!(compiled.errors.len(), 2, "{:?}", compiled.errors);
        assert_eq!(
            compiled
                .keymap
                .ui()
                .label(Owner::GrammarPrefix, Action::Cancel),
            "Esc"
        );
        assert_eq!(
            compiled.keymap.ui().label(Owner::Hover, Action::Accept),
            "F8"
        );
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F10 Esc").unwrap()),
            Lookup::NoMatch
        ));
        crate::keymap::validate::assert_valid(&compiled.keymap);

        let source = "key-tables: {prefix: {bind: {x: cancel, Any-Esc: null}}, text-normal: {bind: {'F9 x': null, 'F10 Esc': move-right}}}";
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            &base,
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        crate::keymap::validate::assert_valid(&compiled.keymap);
        assert_eq!(
            compiled
                .keymap
                .ui()
                .label(Owner::GrammarPrefix, Action::Cancel),
            "x"
        );
    }

    #[test]
    fn overlapping_hint_and_prefix_controls_roll_back_together() {
        let source = "control-tables: {prefix: {Ctrl-n: cancel, Any-Esc: null}}";
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str(source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors.len(), 1);
        assert_eq!(
            compiled
                .keymap
                .ui()
                .label(Owner::GrammarPrefix, Action::Cancel),
            "Esc"
        );
        // Both owners read `prefix`: the key hints skip an entry for cancel,
        // which is no action of theirs, so they still scroll with Ctrl-n and
        // the two controls would treat one key differently; the person's
        // entries in the table were left out together. Giving up the hints'
        // Ctrl-n in the same table lets the prefix control have it.
        assert_eq!(
            compiled
                .keymap
                .ui()
                .lookup_unconditional(Owner::KeyHints, KeyStroke::ctrl('n')),
            Some(Action::Next)
        );
        let map = compile("control-tables: {prefix: {Ctrl-n: cancel, Any-Ctrl-n: null}}");
        let ui = map.ui();
        assert_eq!(
            ui.lookup_unconditional(Owner::GrammarPrefix, KeyStroke::ctrl('n')),
            Some(Action::Cancel)
        );
        assert_eq!(
            ui.lookup_unconditional(Owner::KeyHints, KeyStroke::ctrl('n')),
            None
        );
        assert_eq!(ui.label(Owner::GrammarPrefix, Action::Cancel), "Ctrl-n/Esc");
    }
    #[test]
    fn root_prefix_control_aliases_start_discovery_before_they_cancel() {
        let base = Keymap::new(vec![Binding::implemented(
            &[Mode::Normal],
            KeySequence::parse("F9 x").unwrap(),
            EditorCommand::MoveLeft,
        )])
        .unwrap();
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str("control-tables: {prefix: {F9: cancel}}").unwrap(),
            &base,
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut hints = KeyHintState::default();
        let mut grammar = RunyteGrammar::default();
        for length in [1, 0] {
            let key = KeyStroke::plain(KeyCode::Function(9));
            assert_eq!(
                hints.observe_in(key, Mode::Normal, BindingScope::Global, &compiled.keymap),
                HintEventResult::Forward
            );
            grammar
                .translate(
                    InputEvent::Key(key),
                    GrammarContext::new(Mode::Normal, BindingScope::Global, &compiled.keymap),
                )
                .unwrap();
            assert_eq!(hints.pending().len(), length);
            assert_eq!(grammar.pending_sequence().len(), length);
        }
    }

    #[test]
    fn conditional_arrows_cannot_mask_prefix_control_and_merge_has_its_own_policy() {
        let base = Keymap::new(vec![]).unwrap();
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str("control-tables: {prefix: {Up: cancel}}").unwrap(),
            &base,
        );
        assert_eq!(compiled.errors.len(), 1);
        compile_document(
            "key-tables:\n  prefix:\n    bind:\n      F8: next\n  git-merge-review-normal:\n    bind:\n      F9 F8: git-review-next\n",
        );
    }
    #[test]
    fn scoped_removals_release_policy_collisions_before_final_validation() {
        let base = Keymap::named_fixture(vec![Binding::implemented_in(
            &[Mode::Normal],
            BindingScope::Media,
            KeySequence::parse("F9 x").unwrap(),
            EditorCommand::MoveLeft,
        )]);
        let source = "key-tables:\n  prefix:\n    bind:\n      x: cancel\n      Any-Esc: null\n  media-normal:\n    bind:\n      F9 x: null\n      F10 Esc: move-right\n";
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            &base,
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        crate::keymap::validate::assert_valid(&compiled.keymap);
        assert_eq!(
            compiled
                .keymap
                .ui()
                .label(Owner::GrammarPrefix, Action::Cancel),
            "x"
        );
        assert!(matches!(
            compiled.keymap.lookup_in(
                Mode::Normal,
                BindingScope::Media,
                &KeySequence::parse("F10 Esc").unwrap()
            ),
            Lookup::Exact(_)
        ));
        compile_document(
            "key-tables: {prefix: {bind: {Any-Esc: null}}, modal: {bind: {Leader e: null, F9 Esc: directory-open}}}",
        );
    }

    #[test]
    fn factory_hint_arrows_yield_but_authored_aliases_require_reachable_bindings() {
        let source = "key-tables: {text-normal: {bind: {'F9 Down': move-down}}}";
        let keymap = compile_document(source);
        let mut hints = KeyHintState::default();
        hints.observe_in(
            KeyStroke::plain(KeyCode::Function(9)),
            Mode::Normal,
            BindingScope::Global,
            &keymap,
        );
        assert_eq!(
            hints.observe_in(
                KeyStroke::plain(KeyCode::Down),
                Mode::Normal,
                BindingScope::Global,
                &keymap
            ),
            HintEventResult::Forward
        );
        let source = "key-tables: {prefix: {bind: {Any-Down: next}}, text-normal: {bind: {'F9 Down': move-down}}}";
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            !compiled
                .keymap
                .ui()
                .explicitly_configured(Owner::KeyHints, Action::Next)
        );
        crate::keymap::validate::assert_valid(&compiled.keymap);
    }
}
