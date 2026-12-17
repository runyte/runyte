// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use super::super::{Action, Bindings, Owner};
    use crate::input::{KeyCode, KeyStroke, Modifiers};
    use crate::keymap::ui::legacy::context_review_action as legacy_action;
    use crate::keymap::ui::table::fold_tab;

    #[test]
    fn defaults_preserve_exact_choice_modifier_policies() {
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).unwrap();
            for code in [
                KeyCode::BackTab,
                KeyCode::Tab,
                KeyCode::Enter,
                KeyCode::Escape,
                KeyCode::Up,
                KeyCode::Down,
                KeyCode::Home,
                KeyCode::End,
            ] {
                let key = KeyStroke::new(code, modifiers);
                assert_eq!(
                    Bindings::default().lookup(Owner::ContextReview, key),
                    legacy_action(fold_tab(key))
                );
            }
            assert_eq!(
                legacy_action(KeyStroke::new(KeyCode::BackTab, modifiers)),
                Some(Action::ToggleSelection)
            );
            assert_eq!(
                legacy_action(KeyStroke::new(KeyCode::Tab, modifiers)),
                (modifiers.is_empty() || modifiers == Modifiers::SHIFT)
                    .then_some(Action::ToggleSelection)
            );
            for (code, action) in [
                (KeyCode::Enter, Action::Accept),
                (KeyCode::Escape, Action::Cancel),
                (KeyCode::Up, Action::Previous),
                (KeyCode::Down, Action::Next),
                (KeyCode::Home, Action::First),
                (KeyCode::End, Action::Last),
            ] {
                assert_eq!(
                    legacy_action(KeyStroke::new(code, modifiers)),
                    modifiers.is_empty().then_some(action)
                );
            }
        }
        assert_eq!(legacy_action(KeyStroke::ctrl('c')), None);
        assert_eq!(legacy_action(KeyStroke::char(' ')), None);
    }
}
