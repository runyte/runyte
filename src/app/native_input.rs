// SPDX-License-Identifier: MPL-2.0
use super::App;
use crate::input_grammar::InputGrammar;
use crate::{
    command::Mode,
    input::{KeyCode, KeyStroke, Modifiers},
    keymap::{native_window, ui::Owner},
};

impl App {
    /// Preserve factory window precedence while keeping newly authored global
    /// chords from consuming an active owner's structural character input.
    pub(crate) fn native_window_bindings(&self) -> native_window::Bindings {
        use native_window::Bindings as Window;
        let base = self.keymap.ui().native_window();
        // Authored window characters require Control, Alt or Super. Among
        // these admitted chords, structural owners accept all characters,
        // Super text, or the path menu's exact r/s choices.
        let choices = self.window_guard_choices();
        let guard = if self.native_window_structural_key(KeyStroke::ctrl('x')) {
            Window::GUARD_CHARACTER
        } else if self
            .native_window_structural_key(KeyStroke::new(KeyCode::Char('x'), Modifiers::SUPER))
        {
            Window::GUARD_TEXT
        } else if !choices.is_empty() {
            Window::GUARD_PATH_CHOICE
        } else {
            Window::GUARD_NONE
        };
        base.clone()
            .with_policy(base.authored(), guard)
            .expect("window input policy")
            .with_valid_choices(choices)
    }

    /// The option keys the control reading keys reads with any modifiers:
    /// the characters of the open path menu's copy targets, as its table
    /// gives them, while that menu reads keys.
    fn window_guard_choices(&self) -> Vec<char> {
        let Some(menu) = self.path_action_menu.as_ref() else {
            return Vec::new();
        };
        let ui = self.keymap.ui();
        let mut choices = menu
            .actions
            .iter()
            .flat_map(|action| {
                ui.keys(Owner::PathActions)
                    .filter(move |(_, found)| *found == action.action())
                    .filter(|(key, _)| ui.ignores_extra_modifiers(Owner::PathActions, *key))
                    .filter_map(|(key, _)| match key.code {
                        KeyCode::Char(choice) => Some(choice),
                        _ => None,
                    })
            })
            .filter(|choice| {
                self.native_window_structural_key(KeyStroke::new(
                    KeyCode::Char(*choice),
                    Modifiers::CONTROL,
                ))
            })
            .collect::<Vec<_>>();
        choices.sort_unstable();
        choices.dedup();
        choices
    }

    fn native_window_structural_key(&self, key: KeyStroke) -> bool {
        if !matches!(key.code, KeyCode::Char(_)) {
            return false;
        }
        if self.context_overlay_active() {
            return Owner::ContextReview.structural(key);
        }
        if self.macro_replay.is_some() || self.provider_ui_owner().is_some() {
            return false;
        }
        if let Some(owner) = self.plugin_input_ui_owner() {
            return owner.structural(key);
        }
        // The surfaces of the owner stack (`control_input`), in its order.
        if let Some(surface) = self.key_surface() {
            use super::control_input::Surface;
            return match surface {
                Surface::Provider => false,
                Surface::MergeReview => self.merge_ui.review.as_ref().is_some_and(|review| {
                    review.input_focused() && Owner::MergeAcknowledgment.structural(key)
                }),
                Surface::BranchSwitch => Owner::TextConfirmation.structural(key),
                Surface::BranchDeletion | Surface::WorktreeRemoval => {
                    let typed = match surface {
                        Surface::BranchDeletion => self
                            .git_branch_deletion
                            .as_ref()
                            .is_some_and(|value| value.typed()),
                        _ => self
                            .git_worktree_removal
                            .as_ref()
                            .is_some_and(|value| value.typed()),
                    };
                    typed && Owner::TextConfirmation.structural(key)
                }
                Surface::List => {
                    if let Some(owner) = self.list_menu_ui_owner() {
                        return owner.structural(key);
                    }
                    self.list
                        .as_ref()
                        .is_some_and(|list| list.accepts_filter_input())
                        && self.list_key_binding(key).is_none()
                        && crate::keymap::ui::typed_character(key).is_some()
                }
                surface => self
                    .surface_owner(surface)
                    .is_some_and(|owner| self.control_structural(owner, key)),
            };
        }
        if self.jump.is_some() {
            return !key
                .modifiers
                .intersects(Modifiers::CONTROL | Modifiers::ALT);
        }
        if self.mode == Mode::Command {
            return self.prompt_ui_owner().structural(key);
        }
        (!matches!(self.mode, Mode::Command | Mode::List) && !self.accepts_text_input())
            && self.grammar.awaiting_character().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_guards_cover_admitted_structural_characters() {
        let mut app = App::new(crate::config::Config::default(), None).unwrap();
        for state in 0..4 {
            match state {
                0 => (),
                1 => {
                    app.handle_key(KeyStroke::char('f')).unwrap();
                }
                2 => {
                    app.handle_key(KeyStroke::char('x')).unwrap();
                    app.handle_key(KeyStroke::char(':')).unwrap();
                }
                3 => {
                    app.handle_key(KeyStroke::plain(KeyCode::Escape)).unwrap();
                    app.path_popup = Some(super::super::PathPopup {
                        path: "example.txt".into(),
                    });
                    app.handle_key(KeyStroke::plain(KeyCode::Tab)).unwrap();
                }
                _ => unreachable!(),
            }
            let policy = app.native_window_bindings();
            for bits in 0..64 {
                let modifiers = Modifiers::from_bits(bits).unwrap();
                if !modifiers.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
                    continue;
                }
                for c in ['x', 'r', 's', 'X', 'R', 'S', '1', '9', 'é'] {
                    let key = KeyStroke::new(KeyCode::Char(c), modifiers).canonical_for_binding();
                    let map = native_window::Bindings::from_entries(vec![(
                        key,
                        native_window::Action::FontSize(1),
                    )])
                    .unwrap()
                    .with_policy(1, policy.guard())
                    .unwrap()
                    .with_current_guard(&policy);
                    assert_eq!(
                        map.lookup(key).is_none(),
                        app.native_window_structural_key(key),
                        "state {state}, {key:?}"
                    );
                }
            }
        }
    }
}
