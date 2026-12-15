// SPDX-License-Identifier: MPL-2.0
//! The input router for controls: which control reads the next key, the
//! pending prefix of a control's key sequence, and the steps a binding runs.
//!
//! # The owner stack
//!
//! A key is read by the first open control in this order. The first layer
//! is decided in `App::handle_frontend_input_owned` and
//! `App::handle_input_inner`, around which the frontend-facing guards (the
//! repeat and approval latches, provider synchronisation) are interleaved;
//! the second layer is `App::key_surface`, which `handle_key_stroke`,
//! `confirmation_ui_owner`, `list_layer_reads_keys` and
//! `native_window_structural_key` all read. *Blocks* means that a key the
//! control does not bind goes nowhere else; *passes* means that it goes on
//! down the stack.
//!
//! | # | Open state | Reads keys | Unbound keys |
//! | --- | --- | --- | --- |
//! | 1 | `pane_resize`, `placement_preview` | pane geometry (`pane-resize`, `pane-move`, `pane-merge`) | blocks |
//! | 2 | `context_ui.surface` | `context-review`; scroll motions are borrowed from the Normal table | blocks |
//! | 3 | `macro_replay` | `macro-replay`: its cancel key; every other key reports progress | blocks |
//! | 4 | `plugins.provider_reload` (latched before synchronisation) | `provider-reload`, only with approval | blocks |
//! | 5 | `plugins.provider_overwrite` (latched) | `provider-overwrite`, only with approval | blocks |
//! | 6 | a provider surface replaced by the host during the key | nothing: the key is dropped | blocks |
//! | 7 | `plugins.input` | `plugin-confirmation`, `plugin-picker`, `plugin-form`, `plugin-choice`, `plugin-path-completion` | blocks |
//! | 8 | `list_close` and a repeated key | nothing: repeats are dropped | blocks |
//! | 9 | a repeated key that would accept a decision | nothing (`key_accepts_decision`) | blocks |
//! | 10 | `describe_key` | `:describe-key` capture | blocks |
//! | 11 | `Surface::Provider` | nothing | blocks |
//! | 12 | `Surface::SessionInventory`, `Surface::SessionDirectory` | `session-inventory`, `session-directory` | blocks; text is typed |
//! | 13 | `Surface::MergeReview` | the merge review's editing tables, `merge-acknowledgment`, `merge-prefix` | blocks |
//! | 14 | `Surface::TreeDelete` … `Surface::BufferDiscard` (13 confirmations, in `Surface` order) | `tree-delete`, `tree-destination`, `filesystem-confirmation`, `confirmation`, `stash-confirmation`, `text-confirmation`, `list-close` | blocks; typed confirmations type text |
//! | 15 | `Surface::ContextActions`, `ProgramActions`, `PathActions`, `Path` | the action menus | blocks; choice letters are read raw |
//! | 16 | `Surface::Picker` | `file-picker`, `finder` | blocks; text is typed |
//! | 17 | `Surface::List` | the list layer, and `buffer-actions`, `terminal-actions`, `session-actions`, `plugin-manager-actions` over it | blocks |
//! | 18 | `jump` | jump labels | blocks |
//! | 19 | `hover` | `hover`: its accept key | passes, closing the popup |
//! | 20 | a character operand | `character-input` | — |
//! | 21 | a terminal's typing mode | the program, for keys the table does not take | passes |
//! | 22 | modal editing | `context-launcher` | passes |
//! | 23 | `Mode::Command` | the four prompts | blocks; text is typed |
//! | 24 | Insert with `completion` | `completion` | passes into Insert |
//! | 25 | the editor | editing tables, `grammar-prefix`, `key-hints` | — |
//!
//! The native window and the native preview resolve their keys in the
//! frontend, ahead of this stack.
//!
//! Functions that still state their own order, because merging them into
//! the stack would change what a key does in some stacked state:
//! `has_single_line_text_input` and `handle_text` (text goes to a covered
//! picker under a file reload, discard, stash or pull-rebase confirmation or
//! the path menus, and to a filtered list under the session action menu),
//! `space_dismisses_input_overlay` (it puts the merge review before the
//! confirmations and evaluates the leader's condition), `editor_reads_keys`
//! and `fresh_physical_approval_key`, which ask about the editor and the
//! prompts rather than a control.
//!
//! # Sequences and steps
//!
//! A control whose table has a binding of several keys or several steps
//! (`Bindings::has_compound`) has its keys resolved here before its
//! executor sees them; every other control's executor reads keys exactly as
//! before. For such a control:
//!
//! - A key that extends a prefix is held as `PendingControl` and does
//!   nothing else. The message line shows the pending keys.
//! - A key that completes a binding of one key and one step goes to the
//!   executor as before, unless the control runs its actions through
//!   `run_control_step`, which then runs it, so that a condition that does
//!   not hold leaves the key unbound. A longer binding, or one with several
//!   steps, runs its steps through `run_control_step`. A step runs only while the same
//!   control still reads keys; the rest are dropped once it closes or is
//!   covered. An approving step (`Owner::approves`) is refused anywhere but
//!   first (validation refuses it as well) and ends the binding, and steps
//!   after the first carry no physical-input authority.
//! - A key that matches nothing while a prefix is pending drops the prefix
//!   only; `Esc` is such a key unless the table continues the prefix with
//!   it. A text or option key of the control drops the prefix and is then
//!   read as usual, so typed text stays text.
//! - The prefix belongs to the control that read it. It is dropped when
//!   another control reads the next key (the control closed or is covered),
//!   on input that is not a key (text, paste, a pointer press), and when a
//!   frontend attaches.
//!
//! # Approval
//!
//! The gates classify a key by the first step of the binding it completes,
//! with the pending prefix (`App::control_action`). A key that only extends
//! a prefix approves nothing and needs no presented frame. The key that
//! completes a binding is classified as a single key is, so it meets the
//! same gates: a repeated completing key is dropped with its prefix, an
//! unpainted frame refuses it, and a replayed one is refused where a
//! replayed single key is. No key before it carries any authority.
//!
//! Macro recording stores every key event, a prefix's included, so a
//! replay resolves the same sequence; a replayed completing key meets the
//! replay gates. Key repeat extends or completes a prefix like any key and
//! meets the repeat gate when it completes an approval. The editor's count
//! and grammar prefix are not touched: controls read keys before the editor
//! does, and a control's prefix never reaches the editor's grammar.

use super::App;
use crate::input::{InputEvent, KeyStroke};
use crate::keymap::ui::{Action, Condition, Conditions, Owner, Resolution};
use anyhow::Result;

/// The controls of the second layer of the owner stack, in the order they
/// are asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Surface {
    Provider,
    SessionInventory,
    SessionDirectory,
    MergeReview,
    TreeDelete,
    TreeDestination,
    Filesystem,
    DirectoryReload,
    FileReload,
    GitDiscard,
    GitStash,
    BranchSwitch,
    BranchDeletion,
    PullRebase,
    WorktreeRemoval,
    ListClose,
    BufferDiscard,
    ContextActions,
    ProgramActions,
    PathActions,
    Path,
    Picker,
    List,
}

impl Surface {
    /// Whether this is one of the confirmations of row 14.
    pub(super) fn is_confirmation(self) -> bool {
        matches!(
            self,
            Self::TreeDelete
                | Self::TreeDestination
                | Self::Filesystem
                | Self::DirectoryReload
                | Self::FileReload
                | Self::GitDiscard
                | Self::GitStash
                | Self::BranchSwitch
                | Self::BranchDeletion
                | Self::PullRebase
                | Self::WorktreeRemoval
                | Self::ListClose
                | Self::BufferDiscard
        )
    }
}

/// The keys of a control binding typed so far.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PendingControl {
    surface: Surface,
    owner: Owner,
    keys: Vec<KeyStroke>,
}

/// What one step did.
enum Step {
    Ran,
    /// The control does not run steps through the router yet.
    Unsupported,
}

impl App {
    /// The control of the second layer that reads the next key, if any.
    pub(super) fn key_surface(&self) -> Option<Surface> {
        use Surface::*;
        Some(
            if self.plugins.provider_reload.is_some() || self.plugins.provider_overwrite.is_some() {
                Provider
            } else if self.session_inventory_open() {
                SessionInventory
            } else if self.session_directory_chooser_open() {
                SessionDirectory
            } else if self.merge_review_reads_keys() {
                MergeReview
            } else if self.directory_tree_delete.is_some() {
                TreeDelete
            } else if self.directory_tree_destination.is_some() {
                TreeDestination
            } else if self.fs_confirmation.is_some() {
                Filesystem
            } else if self.directory_reload_confirmation.is_some() {
                DirectoryReload
            } else if self.file_reload_confirmation.is_some() {
                FileReload
            } else if self.git_discard_confirmation.is_some() {
                GitDiscard
            } else if self.git_stash_confirmation.is_some() {
                GitStash
            } else if self.git_branch_switch.is_some() {
                BranchSwitch
            } else if self.git_branch_deletion.is_some() {
                BranchDeletion
            } else if self.git_pull_rebase.is_some() {
                PullRebase
            } else if self.git_worktree_removal.is_some() {
                WorktreeRemoval
            } else if self.list_close.is_some() {
                ListClose
            } else if self.buffer_discard_confirmation.is_some() {
                BufferDiscard
            } else if self.context_action_menu.is_some() {
                ContextActions
            } else if self.program_action_menu.is_some() {
                ProgramActions
            } else if self.path_action_menu.is_some() {
                PathActions
            } else if self.path_popup.is_some() {
                Path
            } else if self.picker.is_some() {
                Picker
            } else if self.list.is_some() {
                List
            } else {
                return None;
            },
        )
    }

    /// The control table a surface reads its keys from. The provider and the
    /// merge review read theirs elsewhere, and a list without a menu over it
    /// reads the list's editing table.
    pub(super) fn surface_owner(&self, surface: Surface) -> Option<Owner> {
        use Surface::*;
        Some(match surface {
            Provider | MergeReview => return None,
            SessionInventory => Owner::SessionInventory,
            SessionDirectory => Owner::SessionDirectory,
            TreeDelete => Owner::TreeDelete,
            TreeDestination => Owner::TreeDestination,
            Filesystem => Owner::FilesystemConfirmation,
            DirectoryReload | FileReload | GitDiscard | PullRebase | BufferDiscard => {
                Owner::Confirmation
            }
            GitStash => Owner::StashConfirmation,
            BranchSwitch | BranchDeletion | WorktreeRemoval => Owner::TextConfirmation,
            ListClose => Owner::ListClose,
            ContextActions => Owner::ContextActions,
            ProgramActions => Owner::ProgramActions,
            PathActions => Owner::PathActions,
            Path => Owner::Path,
            Picker => self.picker_ui_owner(),
            List => return self.list_menu_ui_owner(),
        })
    }

    /// Hands `key` to the executor of `surface`.
    pub(super) fn dispatch_surface_key(&mut self, surface: Surface, key: KeyStroke) -> Result<()> {
        use Surface::*;
        match surface {
            Provider => Ok(()),
            SessionInventory => self.handle_session_inventory_key(key),
            SessionDirectory => self.handle_session_directory_key(key),
            MergeReview => self.handle_merge_review_key(key),
            TreeDelete => {
                self.handle_tree_delete_key(key);
                Ok(())
            }
            TreeDestination => self.handle_tree_destination_key(key),
            Filesystem => self.handle_fs_confirmation(key),
            DirectoryReload => self.handle_directory_reload_confirmation(key),
            FileReload => self.handle_file_reload_confirmation(key),
            GitDiscard => self.handle_git_discard_confirmation(key),
            GitStash => self.handle_git_stash_confirmation(key),
            BranchSwitch => self.handle_branch_switch_confirmation(key),
            BranchDeletion => self.handle_branch_deletion_confirmation(key),
            PullRebase => self.handle_pull_rebase_confirmation(key),
            WorktreeRemoval => self.handle_worktree_removal_confirmation(key),
            ListClose => self.handle_list_close_key(key),
            BufferDiscard => self.handle_buffer_discard_confirmation(key),
            ContextActions => self.handle_context_action_key(key),
            ProgramActions => self.handle_program_action_key(key),
            PathActions => self.handle_path_action_key(key),
            Path => self.handle_path_popup_key(key),
            Picker => self.handle_picker(key),
            List => self.handle_list_key(key),
        }
    }

    /// The conditions the entries of `owner` are evaluated against now.
    pub(super) fn control_conditions(&self, owner: Owner) -> Conditions {
        let input_empty = if owner.is_picker() {
            self.picker
                .as_ref()
                .is_some_and(|picker| picker.query.is_empty())
        } else if owner.is_prompt() {
            self.command.is_empty()
        } else {
            self.space_dismisses_input_overlay()
        };
        Conditions::NONE
            .with(Condition::InputEmpty, input_empty)
            .with(Condition::PersistentSession, self.persistent_session)
    }

    /// The first step of the binding `key` completes for `owner`, with the
    /// prefix pending there: what every approval gate classifies a key by.
    /// Without a prefix this is `single`, the executor's own lookup of one
    /// key, which resolves nothing for a key that only starts a sequence.
    pub(super) fn control_action(
        &self,
        owner: Owner,
        key: KeyStroke,
        single: impl FnOnce() -> Option<Action>,
    ) -> Option<Action> {
        match self
            .pending_control
            .as_ref()
            .filter(|pending| pending.owner == owner)
        {
            Some(pending) => {
                let mut keys = pending.keys.clone();
                keys.push(key);
                match self
                    .keymap
                    .ui()
                    .resolve(owner, &keys, self.control_conditions(owner))
                {
                    Resolution::Bound(binding) => binding.action,
                    Resolution::Pending | Resolution::Unbound => None,
                }
            }
            None => single(),
        }
    }

    /// Drops a pending prefix.
    pub(crate) fn drop_pending_control(&mut self) {
        self.pending_control = None;
    }

    /// Drops the prefix when `input` is not a key: text, a paste or a
    /// pointer press ends a sequence.
    pub(super) fn drop_pending_control_for(&mut self, input: &InputEvent) {
        if !matches!(input, InputEvent::Key(_)) {
            self.pending_control = None;
        }
    }

    /// The pending keys, for the message line, while their control still
    /// reads keys.
    pub(crate) fn pending_control_display(&self) -> Option<String> {
        let pending = self.pending_control.as_ref()?;
        (self.key_surface() == Some(pending.surface)).then(|| {
            format!(
                "{} … ({}; Esc drops the keys)",
                spell(&pending.keys),
                pending.owner.name()
            )
        })
    }

    /// Resolves `key` for the control of `surface` when that control has
    /// sequences or steps, or a prefix is pending. Returns whether the key
    /// was consumed; otherwise the executor reads it as before.
    pub(super) fn route_control_key(&mut self, surface: Surface, key: KeyStroke) -> Result<bool> {
        let owner = self.surface_owner(surface);
        let pending = self
            .pending_control
            .take()
            .filter(|pending| Some(pending.owner) == owner && pending.surface == surface);
        let Some(owner) = owner else {
            return Ok(false);
        };
        if pending.is_none() && !self.keymap.ui().has_compound(owner) {
            return Ok(false);
        }
        let mut keys = pending.map(|pending| pending.keys).unwrap_or_default();
        keys.push(key);
        let conditions = self.control_conditions(owner);
        let resolution = self.keymap.ui().resolve(owner, &keys, conditions);
        match resolution {
            Resolution::Pending => {
                self.pending_control = Some(PendingControl {
                    surface,
                    owner,
                    keys,
                });
                Ok(true)
            }
            Resolution::Bound(binding)
                if keys.len() == 1 && binding.then.is_empty() && !runs_steps(surface) =>
            {
                Ok(false)
            }
            Resolution::Bound(binding) => {
                let steps = binding.steps().collect::<Vec<_>>();
                self.run_control_steps(surface, owner, &steps)?;
                Ok(true)
            }
            Resolution::Unbound if keys.len() > 1 => {
                self.status(format!("{} is not bound here", spell(&keys)));
                self.report_input_feedback();
                // Typed text stays text, and a choice key still chooses.
                Ok(!owner.structural(key.canonical_for_binding()))
            }
            // An entry whose condition does not hold leaves the key unbound,
            // where the executor's own lookup would still find it.
            Resolution::Unbound => {
                Ok(runs_steps(surface) && self.keymap.ui().lookup(owner, key).is_some())
            }
        }
    }

    fn run_control_steps(
        &mut self,
        surface: Surface,
        owner: Owner,
        steps: &[Action],
    ) -> Result<()> {
        for (index, &action) in steps.iter().enumerate() {
            if index > 0 {
                // A step runs only while the same control reads keys.
                if self.key_surface() != Some(surface) || self.surface_owner(surface) != Some(owner)
                {
                    break;
                }
                if owner.approves(action) {
                    self.action_failed(format!(
                        "{} approves this choice and must be the binding's first step",
                        action.name()
                    ));
                    break;
                }
                // Only the first step carries the authority of its key.
                self.plugin_physical_input = false;
            }
            match self.run_control_step(surface, action)? {
                Step::Ran => {}
                Step::Unsupported => {
                    self.action_failed(format!(
                        "{} does not run bindings of several keys or steps yet",
                        owner.name()
                    ));
                    break;
                }
            }
            if owner.approves(action) {
                break;
            }
        }
        Ok(())
    }

    /// Runs one action of the control of `surface`. Each control family
    /// joins here as its executor is split into a lookup and its actions.
    fn run_control_step(&mut self, surface: Surface, action: Action) -> Result<Step> {
        match surface {
            Surface::ProgramActions => self.program_action_step(Some(action)),
            Surface::BufferDiscard => self.buffer_discard_step(Some(action))?,
            _ => return Ok(Step::Unsupported),
        }
        Ok(Step::Ran)
    }
}

/// Whether the router runs the actions of `surface` itself; see
/// `run_control_step`.
fn runs_steps(surface: Surface) -> bool {
    matches!(surface, Surface::ProgramActions | Surface::BufferDiscard)
}

/// Keys as hints spell them, separated by spaces.
fn spell(keys: &[KeyStroke]) -> String {
    keys.iter()
        .map(|key| key.canonical_for_binding().label())
        .collect::<Vec<_>>()
        .join(" ")
}
