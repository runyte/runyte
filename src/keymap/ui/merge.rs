// SPDX-License-Identifier: MPL-2.0
use super::{Action, Bindings, Owner};
use crate::{
    input::{KeyCode, KeyStroke, Modifiers},
    keymap::{BindingScope, KeySequence, Lookup},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Input {
    Literal(char),
    Edit(Action),
    Scoped { key: KeyStroke, reset: bool },
}

impl Bindings {
    pub(crate) fn merge_input(&self, scope: BindingScope, key: KeyStroke) -> Input {
        if scope == BindingScope::GitMergeInput {
            if let KeyCode::Char(c) = key.code
                && (key.modifiers.is_empty() || key.modifiers == Modifiers::SHIFT)
            {
                return Input::Literal(c);
            }
            if let Some(action) = self.lookup_unconditional(Owner::MergeAcknowledgment, key) {
                return Input::Edit(action);
            }
        }
        Input::Scoped {
            key,
            reset: self.lookup_unconditional(Owner::MergePrefix, key)
                == Some(Action::ResetAndContinue),
        }
    }
    pub(crate) fn merge_reset_label(&self, scope: BindingScope) -> String {
        self.reachable_label(Owner::MergePrefix, Action::ResetAndContinue, None, |key| {
            matches!(
                self.merge_input(scope, key),
                Input::Scoped { reset: true, .. }
            )
        })
    }
}

impl crate::keymap::Keymap {
    /// What these keys mean in a part of a merge review, which inherits nothing.
    pub(crate) fn merge_lookup(&self, scope: BindingScope, keys: &KeySequence) -> Lookup<'_> {
        match self.lookup_in(crate::command::Mode::Normal, scope, keys) {
            Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. }
                if binding.scope != scope =>
            {
                Lookup::NoMatch
            }
            found => found,
        }
    }

    pub(crate) fn merge_binding_reachable(
        &self,
        scope: BindingScope,
        binding: &crate::keymap::Binding,
    ) -> bool {
        if !scope.is_merge_review() {
            return true;
        }
        let mut pending = KeySequence::default();
        for (index, key) in binding.sequence.as_slice().iter().enumerate() {
            let Input::Scoped { key, reset } = self.ui().merge_input(scope, *key) else {
                return false;
            };
            if reset && index > 0 {
                return false;
            }
            pending.push(key);
            match self.merge_lookup(scope, &pending) {
                Lookup::Exact(found) | Lookup::ExactAndPrefix { exact: found, .. } => {
                    return index + 1 == binding.sequence.len() && found.program == binding.program;
                }
                Lookup::Prefix(_) => {}
                Lookup::NoMatch => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::ui::legacy::merge_action as legacy_action;
    #[test]
    fn merge_ui_defaults_preserve_all_named_key_modifier_aliases() {
        let bindings = Bindings::default();
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).unwrap();
            for code in [
                KeyCode::Escape,
                KeyCode::Backspace,
                KeyCode::Delete,
                KeyCode::Left,
                KeyCode::Right,
            ] {
                let key = KeyStroke::new(code, modifiers);
                for owner in [Owner::MergeAcknowledgment, Owner::MergePrefix] {
                    assert_eq!(bindings.lookup(owner, key), legacy_action(owner, key));
                }
            }
        }
    }

    /// The leader is an entry of the review's tables, not `Esc`: alone it
    /// cancels the review or goes back, and after a key of a sequence it is
    /// one more key, which drops the keys pressed so far.
    #[test]
    fn the_leader_is_an_entry_of_the_review_and_no_reset() {
        let map = crate::keymap::default_keymap();
        let space = KeyStroke::plain(KeyCode::Char(' '));
        assert_eq!(
            map.ui().merge_input(BindingScope::GitMergeReview, space),
            Input::Scoped {
                key: space,
                reset: false
            }
        );
        for (scope, action) in [
            (BindingScope::GitMergeReview, "git-review-cancel"),
            (BindingScope::GitMergeDetail, "git-review-back"),
        ] {
            let Lookup::Exact(binding) = map.merge_lookup(scope, &KeySequence::from(space)) else {
                panic!("{scope:?}");
            };
            assert_eq!(binding.target.name(), action);
            assert!(matches!(
                map.merge_lookup(scope, &KeySequence::parse("c Space").unwrap()),
                Lookup::NoMatch
            ));
        }
        // While the acknowledgment is focused, Space is text.
        assert_eq!(
            map.ui().merge_input(BindingScope::GitMergeInput, space),
            Input::Literal(' ')
        );
    }

    #[test]
    fn scope_validation_uses_effective_ui_ownership_and_owner_rollback() {
        let base = crate::keymap::default_keymap();
        let invalid = crate::keymap::configured::compile_configuration(&serde_yaml::from_str("key-tables:\n  merge-acknowledgment:\n    bind:\n      a: move-left\n  git-merge-input-normal:\n    bind:\n      Left: git-review-next\n").unwrap(), base);
        assert_eq!(invalid.errors.len(), 2, "{:?}", invalid.errors);
        assert_eq!(
            invalid
                .keymap
                .ui()
                .lookup_unconditional(Owner::MergeAcknowledgment, KeyStroke::plain(KeyCode::Left)),
            Some(Action::MoveLeft)
        );
        let valid = crate::keymap::configured::compile_configuration(&serde_yaml::from_str("key-tables:\n  merge-acknowledgment:\n    bind:\n      Any-Left: null\n  merge-prefix:\n    bind:\n      Any-Esc: null\n  git-merge-input-normal:\n    bind:\n      Left: git-review-next\n      F6 Esc: git-review-cancel\n").unwrap(), base);
        assert!(valid.errors.is_empty(), "{:?}", valid.errors);
        assert_eq!(
            valid
                .keymap
                .ui()
                .lookup_unconditional(Owner::MergeAcknowledgment, KeyStroke::plain(KeyCode::Left)),
            None
        );
        let invalid_suffix = crate::keymap::configured::compile_configuration(&serde_yaml::from_str("key-tables:\n  merge-prefix:\n    bind:\n      F8: reset-and-continue\n  git-merge-review-normal:\n    bind:\n      F6 F8: git-review-cancel\n").unwrap(), base);
        assert_eq!(invalid_suffix.errors.len(), 1);
    }
    #[test]
    fn merge_reset_discovery_follows_editing_and_literal_layers() {
        let base = crate::keymap::default_keymap();
        let compile = |source: &str| {
            let result =
                crate::keymap::configured::compile(&serde_yaml::from_str(source).unwrap(), base);
            assert!(result.errors.is_empty(), "{:?}", result.errors);
            result.keymap
        };
        let map = compile("control-tables: {merge-acknowledgment: {Esc: move-left}}");
        assert_ne!(
            map.ui().merge_reset_label(BindingScope::GitMergeInput),
            "Esc"
        );
        let map = compile("control-tables: {merge-prefix: {a: reset-and-continue, Any-Esc: null}}");
        assert_eq!(
            map.ui().merge_reset_label(BindingScope::GitMergeInput),
            "unbound"
        );
        assert_eq!(
            map.ui().merge_reset_label(BindingScope::GitMergeReview),
            "a"
        );
        let map = compile(
            "variables: {Leader: F8}\ncontrol-tables: {merge-prefix: {F8: reset-and-continue, Any-Esc: null}}",
        );
        assert_eq!(
            map.ui().merge_reset_label(BindingScope::GitMergeReview),
            "F8"
        );
        assert_eq!(
            map.ui().merge_input(
                BindingScope::GitMergeReview,
                KeyStroke::plain(KeyCode::Function(8)),
            ),
            Input::Scoped {
                key: KeyStroke::plain(KeyCode::Function(8)),
                reset: true
            }
        );
        let result = crate::keymap::configured::compile_section(&serde_yaml::from_str("variables: {Leader: Left}\ncontrol-tables:\n  merge-acknowledgment:\n    Any-Left: null\nbind:\n  git-merge-input-normal:\n    Left: git-review-next\n").unwrap(), &crate::keymap::Keymap::named_fixture(vec![]));
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(matches!(
            result
                .keymap
                .ui()
                .merge_input(BindingScope::GitMergeInput, KeyStroke::plain(KeyCode::Left),),
            Input::Scoped { .. }
        ));
    }
}
