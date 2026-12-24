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
//! | 2 | `context_ui.surface` | `context-review`, scrolling keys included (its own table) | blocks |
//! | 3 | `macro_replay` | `macro-replay`: its cancel key; every other key reports progress | blocks |
//! | 4 | `plugins.provider_reload` (latched before synchronisation) | `provider-reload`, only with approval | blocks |
//! | 5 | `plugins.provider_overwrite` (latched) | `provider-overwrite`, only with approval | blocks |
//! | 6 | a provider surface replaced by the host during the key | nothing: the key is dropped | blocks |
//! | 7 | `plugins.input` | `plugin-confirmation`, `plugin-picker`, `plugin-form`, `plugin-choice`, `plugin-path-completion` | blocks |
//! | 8 | `list_close` and a repeated key | nothing: repeats are dropped | blocks |
//! | 9 | a repeated key that would accept a decision | nothing (`key_accepts_decision`) | blocks |
//! | 10 | `describe_key` | `:describe-key` capture | blocks |
//! | 10a | a character operand of a binding whose view changed meanwhile (`handle_key_stroke`, first check) | nothing: the binding is cancelled | blocks |
//! | 10b | a control character while `has_single_line_text_input` holds (`handle_key_stroke`, second check) | `handle_text`, with its own order (below) | — |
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
//! | 23 | `Mode::Command` (`Surface::Prompt`) | the four prompts | blocks; text is typed |
//! | 24 | Insert with `completion` | `completion` | passes into Insert |
//! | 25 | the editor | editing tables, `grammar-prefix`, `key-hints` | — |
//!
//! The native window and the native preview resolve their keys in the
//! frontend, ahead of this stack.
//!
//! The router resolves keys for row 1 (`Surface::PaneGeometry`), rows 4 and
//! 5 (`Surface::Provider`, physical fresh keys only:
//! `handle_provider_input`), row 7 (`Surface::Plugin`, likewise:
//! `handle_plugin_frontend_input`), rows 11 to 17 (`Surface::ALL`) and row 23
//! (`Surface::Prompt`, asked by `handle_key_stroke` after the rows between);
//! the other rows of the first layer drop a pending prefix before they read
//! a key, and rows 18 to 22, 24 and 25 are not controls of the router. Of
//! the routed rows, these run their actions through `run_control_step`
//! (`runs_steps`), so that sequences, steps and conditions apply to them:
//! pane geometry (row 1), the provider decisions (rows 4 and 5), the
//! session pickers (row 12), every confirmation of row 14 (the typed ones,
//! `text-confirmation`: branch switch, branch deletion, worktree removal,
//! included) except that the close question's single keys of one step go
//! to its executor (both paths apply its opening-key checks,
//! `list_close_refuses`), the action menus (row 15), the pickers (row 16),
//! the buffer, terminal and session menus over the list (row 17) and the
//! prompts (row 23). The
//! confirmations' option keys (by default `y Y n N` at the tree's delete
//! question, `P` at the filesystem confirmation) are entries: whichever
//! keys the table binds alone to an option action (`Bindings::option_key`)
//! never continue a sequence (validation), and one read after a prefix it
//! does not continue is read and classified alone (`control_structural`),
//! and held, by nobody. A menu's choice keys (the context actions'
//! letters, the path menu's `r` and `s`) are read raw and never start or
//! continue a sequence (`menu_choice_key`). Plugin input (row 7) takes
//! sequences at the owners that run compound bindings
//! (`Owner::runs_compound`); their single keys of one step, and every key
//! path completion claims (it is layered over the form and reads single
//! keys), go to its executor (`handle_plugin_input`), and the steps of a
//! longer binding run through `plugin_step`. The context review (row 2)
//! resolves its own sequences, in its executor (`handle_context_input`):
//! they are its scrolling keys, since its approving actions take one key
//! and every entry runs one action (`Owner::approves_alone`); its choice
//! keys `x r n 1 2` are read raw, and a key that does not continue a
//! prefix only spends it. No sequence reaches a choice key or an approving
//! action there: one that resolves to one only spends the prefix. The
//! message line shows its prefix as it shows the router's
//! (`pending_control_display`).
//!
//! # Text
//!
//! In a control that takes text (the prompts, the pickers, the session
//! pickers, a typed confirmation), a key types its character when it is a
//! character key without Ctrl, Alt, Super, Hyper or Meta
//! (`keymap::ui::typed_character`;
//! Shift belongs to the character). Such a key is text: validation keeps it
//! out of every literal entry, at any position, so no sequence starts with
//! or continues with one; one typed while a prefix is pending drops the
//! prefix and is typed, and so is pasted text. A step brings no key, so it
//! types nothing. A typed confirmation's name is typed, never a step, and
//! its `accept` (which approves, so it is only ever a first step) still
//! refuses a name that does not match. The leader's entry in these controls
//! carries `input-empty` (in a typed confirmation: no name to type), so it
//! cancels only when nothing could be typed into, and types otherwise; the
//! session pickers and the plugin picker have none (D25).
//!
//! A picker's rows arrive while it reads keys. A binding of several keys or
//! steps notes the rows shown at its first key (`picker_rows`: each row's
//! file, line and column, or finder resource, in order; not the query, the
//! selection or the scores), and a step that opens the selected row
//! (`accept`, `split-horizontal`, `split-vertical`) first publishes any
//! answer pacing holds back and is then refused if the rows differ, so it
//! never opens a row the person did not see. A preview, a finished or
//! failed scan, or rows that come back the same refuse nothing. A single
//! key reads the rows as the pacing left them, as before.
//!
//! The single-key controls (`Owner::single_key`) read one key and one
//! action per entry, from their own tables, through the same lookups
//! (`control_lookup`, or `Bindings::lookup_unconditional` where no condition
//! can be evaluated): macro replay (row 3), hover (19), character input
//! (20), the context launcher (22), completion (24), the grammar prefix and
//! key hints (25), and the merge review's two adjuncts (13). The native
//! window and the native preview resolve their keys in the frontend from
//! projections of their tables carried in the frame; what the window must
//! leave to a control, its guard and the option keys of the path menu, the
//! host computes from this stack (`App::native_window_bindings`).
//!
//! `handle_text` takes the confirmations and action menus that swallow
//! pasted text from the same order (`text_swallowed_by_a_control`, #332),
//! after the typed confirmations, which take it; it still asks the session
//! directory after the picker, where key dispatch asks it first.
//!
//! Functions that still state their own order, because merging them into
//! the stack would change what a key does in some stacked state:
//! `has_single_line_text_input` (it turns a control character into text for
//! a picker or list covered by a file reload, discard, stash or pull-rebase
//! confirmation or the path menus, where `handle_text` then refuses it),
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
//! before, through the same conditions-aware lookup. For such a control:
//!
//! - A key that extends a prefix is held as `PendingControl` and does
//!   nothing else. The message line shows the pending keys.
//! - A key that completes a binding of one key and one step goes to the
//!   executor as before, unless the control runs its actions through
//!   `run_control_step`, which then runs it, so that a condition that does
//!   not hold leaves the key unbound. A longer binding, or one with several
//!   steps, runs its steps through `run_control_step`. A step runs only
//!   while the same control instance reads keys; the rest are dropped once
//!   it closes, is covered or is replaced, by the step before or otherwise.
//!   An approving step (`Owner::approves`, or an armed terminal or session
//!   menu's accept, `Owner::approves_when_armed`) is refused anywhere but
//!   first (validation refuses the first kind as well; the second depends
//!   on the menu's state) and ends the binding, and steps after the first
//!   carry no physical-input authority.
//! - A key that matches nothing while a prefix is pending drops the prefix
//!   only; `Esc` is such a key unless the table continues the prefix with
//!   it. A text or option key of the control drops the prefix and is then
//!   read as usual. Validation keeps text keys out of every literal entry of
//!   a control that takes text, so a prefix never swallows typed text.
//! - The prefix belongs to the control instance that read it
//!   (`ControlInstance`): its surface and table, `control_epoch` and the
//!   stack's signature. The epoch is bumped by every opening of a routed
//!   control (`note_control_opened`), so the next confirmation of a queue or
//!   a menu reopened is a new instance; the signature hashes which controls
//!   are open, the focused pane and mode, the session chooser's generation
//!   and the list's identity and length, so
//!   closing, covering, uncovering, a pane change or content replaced under
//!   an open control makes another instance. It also hashes what each
//!   routed control acts on, but not what its steps change: a pane
//!   preview's pane and the layout it was opened over, not its draft; a
//!   menu's items and the item, terminal or session it was opened for, not
//!   its selection or arming; a provider or plugin decision's request (job,
//!   document, revision and captured context), not its selection or the
//!   context's renewal by each key. Navigation steps and a growing preview
//!   stay one instance; a menu refilled or retargeted in place, or a
//!   decision the host replaced for another request, is another. A prefix
//!   is read only through
//!   `live_pending`, by the router, the approval gates and the message line
//!   alike, and only while the instance it was typed at reads keys.
//! - It is also dropped outright: by a key no control reads
//!   (`handle_key_stroke`), in every first-layer branch of
//!   `handle_frontend_input_owned` and `handle_replayed_input` below pane
//!   geometry, but for the provider and plugin surfaces' physical keys
//!   (context review, macro replay, a repeated provider acceptance, the
//!   provider surfaces' stale latch, a key at a plugin owner that reads
//!   single keys or that path completion claims, the list-close repeat
//!   drop, and every replayed key at a provider or plugin surface), on input
//!   that is not a key (text, paste, a pointer press, which the pane
//!   previews otherwise ignore), when the window
//!   loses focus or no frontend is attached (`cancel_frontend_input`, which
//!   the frontends and the host call then), and when a frontend attaches.
//! - The message line shows the prefix through `live_pending_display`; at
//!   the tree's questions it follows the question (`tree_interaction`).
//!
//! # Approval
//!
//! The gates classify a key by the first step of the binding it completes,
//! with the prefix pending at the instance that reads keys
//! (`App::control_action`), through the one conditions-aware lookup
//! (`App::control_lookup`) every executor uses too. A binding acts only if
//! its whole sequence was typed at the one control instance that reads keys,
//! and its later steps run only on that instance. A key that only extends
//! a prefix approves nothing and needs no presented frame. The key that
//! completes a binding is classified as a single key is, so it meets the
//! same gates: a repeated completing key is dropped with its prefix, an
//! unpainted frame refuses it, and a replayed one is refused where a
//! replayed single key is. No key before it carries any authority.
//!
//! The provider decisions and the plugin controls, which only the physical
//! frontend may approve, ask more of a sequence: every key of it must come
//! from the frontend (`handle_frontend_input_owned`; a replay never reaches
//! them and a macro cannot run while one is open), fresh (a repeat drops
//! the prefix and starts none) and presented (`control_key_in_sequence`
//! and `plugin_key_in_sequence` hold a prefix's keys to the presented-frame
//! gate as well). Plugins, the context
//! protocol and MCP have no path to editor keys at all.
//!
//! Macro recording stores every key event, a prefix's included, so a
//! replay resolves the same sequence; a replayed completing key meets the
//! replay gates. A key the system repeats never starts a prefix; it extends
//! or completes one like any key and meets the repeat gate when it completes
//! an approval. The editor's count
//! and grammar prefix are not touched: controls read keys before the editor
//! does, and a control's prefix never reaches the editor's grammar.

use super::App;
use crate::input::{InputEvent, KeyStroke};
use crate::input_grammar::InputGrammar as _;
use crate::keymap::ui::{Action, Condition, Conditions, Owner, Resolution};
use anyhow::Result;

/// Opening or retargeting a routed control goes through its setter, the
/// one place that bumps the control epoch, so a new instance is never taken
/// for the one a prefix was typed at. A test scans the source for any other
/// assignment (`ROUTED_CONTROL_FIELDS`).
macro_rules! control_setters {
    ($($setter:ident => $field:ident: $ty:ty),* $(,)?) => {
        impl App {
            $(
                /// Opens or retargets this control.
                pub(super) fn $setter(&mut self, value: $ty) {
                    self.note_control_opened();
                    self.$field = Some(value);
                }
            )*
        }

        /// Every routed control field, for the source scan; the session
        /// choosers have their setters in `workspace_workflows`, and the
        /// plugin surface its setter `open_plugin_input`, which the host
        /// calls.
        #[cfg(test)]
        pub(super) const ROUTED_CONTROL_FIELDS: &[&str] = &[
            $(stringify!($field),)*
            "session_navigation.inventory",
            "session_navigation.directory",
            "plugins.input",
        ];
    };
}

control_setters! {
    set_directory_tree_delete => directory_tree_delete: crate::fs_plan::FsPlan,
    set_directory_tree_destination => directory_tree_destination: super::directory_tree::TreeDestination,
    set_fs_confirmation => fs_confirmation: super::FsConfirmation,
    set_directory_reload_confirmation => directory_reload_confirmation: super::DirectoryReloadConfirmation,
    set_file_reload_confirmation => file_reload_confirmation: super::FileReloadConfirmation,
    set_git_discard_confirmation => git_discard_confirmation: super::GitDiscardConfirmation,
    set_git_stash_confirmation => git_stash_confirmation: super::GitStashConfirmation,
    set_git_branch_switch => git_branch_switch: super::BranchSwitchConfirmation,
    set_git_branch_deletion => git_branch_deletion: super::BranchDeletionConfirmation,
    set_git_pull_rebase => git_pull_rebase: super::PullRebaseConfirmation,
    set_git_worktree_removal => git_worktree_removal: super::WorktreeRemovalConfirmation,
    set_list_close => list_close: super::list_close::CloseTarget,
    set_buffer_discard_confirmation => buffer_discard_confirmation: usize,
    set_context_action_menu => context_action_menu: super::ContextActionMenu,
    set_program_action_menu => program_action_menu: super::ProgramActionMenu,
    set_path_action_menu => path_action_menu: super::PathActionMenu,
    set_path_popup => path_popup: super::PathPopup,
    set_picker => picker: super::FilePicker,
    set_buffer_action_menu => buffer_action_menu: super::BufferActionMenu,
    set_terminal_action_menu => terminal_action_menu: super::TerminalActionMenu,
    set_session_action_menu => session_action_menu: super::SessionActionMenu,
    set_pane_resize => pane_resize: super::pane_resize::ResizePreview,
    set_placement_preview => placement_preview: super::pane_move::PlacementPreview,
}

/// The controls the router resolves keys for: pane geometry, at the top of
/// the first layer of the owner stack, and the controls of the second layer
/// in the order they are asked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Surface {
    /// `pane_resize` or `placement_preview`. It reads keys ahead of every
    /// other control and is not in `ALL`, which lists the second layer.
    PaneGeometry,
    /// The four prompts of `Mode::Command`, row 23 of the stack: below the
    /// second layer, and not in `ALL`.
    Prompt,
    /// `plugins.input`, row 7 of the first layer, read in
    /// `handle_plugin_frontend_input`; not in `ALL`. Its owner follows the
    /// surface and the selected field (`plugin_input_ui_owner`); path
    /// completion, layered over the form, reads single keys before it.
    Plugin,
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
    /// Every surface of the second layer, in the order the router asks
    /// them.
    pub(super) const ALL: [Self; 23] = [
        Self::Provider,
        Self::SessionInventory,
        Self::SessionDirectory,
        Self::MergeReview,
        Self::TreeDelete,
        Self::TreeDestination,
        Self::Filesystem,
        Self::DirectoryReload,
        Self::FileReload,
        Self::GitDiscard,
        Self::GitStash,
        Self::BranchSwitch,
        Self::BranchDeletion,
        Self::PullRebase,
        Self::WorktreeRemoval,
        Self::ListClose,
        Self::BufferDiscard,
        Self::ContextActions,
        Self::ProgramActions,
        Self::PathActions,
        Self::Path,
        Self::Picker,
        Self::List,
    ];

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

/// One instance of a control: which surface, which table, and the epoch
/// and signature that tell it from an earlier or later instance of the same
/// kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ControlInstance {
    surface: Surface,
    /// The control table; `None` for an overlay list with no menu over it,
    /// which reads its keys from the editing keymap's list table.
    owner: Option<Owner>,
    epoch: u64,
    signature: u64,
}

/// The keys of a control binding typed so far, and the control instance
/// they were typed at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PendingControl {
    instance: ControlInstance,
    keys: Vec<KeyStroke>,
    /// The rows when the first key was typed: `App::picker_rows` at a
    /// picker, `App::list_rows` at an overlay list.
    picker_items: u64,
}

/// What one step did.
enum Step {
    Ran,
    /// The control does not run steps through the router yet.
    Unsupported,
}

impl App {
    /// The control that reads the next key, if the router resolves keys
    /// for it: pane geometry, or the control of the second layer. The
    /// first-layer controls between them drop any prefix before reading a
    /// key.
    pub(super) fn reading_surface(&self) -> Option<Surface> {
        if self.surface_open(Surface::PaneGeometry) {
            Some(Surface::PaneGeometry)
        } else if self.surface_open(Surface::Plugin)
            && !self.surface_open(Surface::Provider)
            && !self.context_overlay_active()
            && self.macro_replay.is_none()
        {
            // Row 7, below the context review, macro replay and the
            // provider decisions.
            Some(Surface::Plugin)
        } else {
            self.key_surface().or_else(|| {
                // Jump labels and a character operand read keys before a
                // prompt (rows 18 and 20).
                (self.surface_open(Surface::Prompt)
                    && self.jump.is_none()
                    && self.grammar.awaiting_character().is_none())
                .then_some(Surface::Prompt)
            })
        }
    }

    /// The control of the second layer that reads the next key, if any.
    pub(super) fn key_surface(&self) -> Option<Surface> {
        Surface::ALL
            .into_iter()
            .find(|surface| self.surface_open(*surface))
    }

    /// Whether `surface` is open, whether or not it reads keys now.
    pub(super) fn surface_open(&self, surface: Surface) -> bool {
        use Surface::*;
        match surface {
            PaneGeometry => self.pane_resize.is_some() || self.placement_preview.is_some(),
            Prompt => self.mode == crate::app::Mode::Command,
            Plugin => self.plugins.input.is_some(),
            Provider => {
                self.plugins.provider_reload.is_some() || self.plugins.provider_overwrite.is_some()
            }
            SessionInventory => self.session_inventory_open(),
            SessionDirectory => self.session_directory_chooser_open(),
            MergeReview => self.merge_review_reads_keys(),
            TreeDelete => self.directory_tree_delete.is_some(),
            TreeDestination => self.directory_tree_destination.is_some(),
            Filesystem => self.fs_confirmation.is_some(),
            DirectoryReload => self.directory_reload_confirmation.is_some(),
            FileReload => self.file_reload_confirmation.is_some(),
            GitDiscard => self.git_discard_confirmation.is_some(),
            GitStash => self.git_stash_confirmation.is_some(),
            BranchSwitch => self.git_branch_switch.is_some(),
            BranchDeletion => self.git_branch_deletion.is_some(),
            PullRebase => self.git_pull_rebase.is_some(),
            WorktreeRemoval => self.git_worktree_removal.is_some(),
            ListClose => self.list_close.is_some(),
            BufferDiscard => self.buffer_discard_confirmation.is_some(),
            ContextActions => self.context_action_menu.is_some(),
            ProgramActions => self.program_action_menu.is_some(),
            PathActions => self.path_action_menu.is_some(),
            Path => self.path_popup.is_some(),
            Picker => self.picker.is_some(),
            List => self.list.is_some(),
        }
    }

    /// Whether an open control that takes no text swallows pasted text, so
    /// that it never reaches what is beneath: every confirmation and action
    /// menu of the owner stack. The typed confirmations, which take the text,
    /// are asked first by `handle_text`.
    pub(super) fn text_swallowed_by_a_control(&self) -> bool {
        Surface::ALL.into_iter().any(|surface| {
            (surface.is_confirmation()
                || matches!(
                    surface,
                    Surface::ContextActions
                        | Surface::ProgramActions
                        | Surface::PathActions
                        | Surface::Path
                ))
                && self.surface_open(surface)
        })
    }

    /// The control table a surface reads its keys from. The provider and the
    /// merge review read theirs elsewhere, and a list without a menu over it
    /// reads the list's editing table.
    pub(super) fn surface_owner(&self, surface: Surface) -> Option<Owner> {
        use Surface::*;
        Some(match surface {
            PaneGeometry => return self.pane_geometry_owner(),
            Prompt => self.prompt_ui_owner(),
            Plugin => return self.plugin_input_ui_owner(),
            Provider => return self.provider_ui_owner(),
            MergeReview => return None,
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
            // Pane geometry reads its keys in `handle_pane_geometry_input`,
            // ahead of this layer; `key_surface` never returns it.
            PaneGeometry => Ok(()),
            Prompt => self.handle_command(key),
            // The plugin and provider surfaces read their keys in the first
            // layer (`handle_plugin_frontend_input`, `handle_provider_input`).
            Plugin => Ok(()),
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
        } else if owner.is_plugin_input() {
            self.plugin_input_empty()
        } else {
            self.space_dismisses_input_overlay()
        };
        Conditions::NONE
            .with(Condition::InputEmpty, input_empty)
            .with(Condition::PersistentSession, self.persistent_session)
    }

    /// Whether the leader's entry of `owner` applies now, for its hints: an
    /// entry without a condition always (D27's ordinary confirmations), one
    /// under `input-empty` while the input is empty.
    pub(super) fn control_leader_applies(&self, owner: Owner) -> bool {
        self.keymap
            .ui()
            .variables_apply(owner, self.control_conditions(owner))
    }

    /// The identity of what reads keys now: which controls are open, the
    /// focused pane and mode, the revisions that change when a control's
    /// content is replaced (a list, a session chooser), and the target or
    /// request of each control that runs compound bindings or decides for a
    /// plugin. `confirmation_revision` is not part of it: a control that
    /// joins `Owner::runs_compound` must hash its own identity here.
    ///
    /// An overlay list's rows are part of it (`list_rows`), so rows replaced
    /// under a pending prefix drop it. A picker's rows are not: they arrive
    /// while it reads keys, and `picker_rows` guards the steps that open a
    /// row instead.
    /// Together with `control_epoch`, which the opening of every routed
    /// control bumps, it tells one control instance from another of the same
    /// kind.
    fn control_signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        [
            self.pane_resize.is_some(),
            self.placement_preview.is_some(),
            self.context_overlay_active(),
            self.macro_replay.is_some(),
            self.plugins.provider_reload.is_some(),
            self.plugins.provider_overwrite.is_some(),
            self.plugins.input.is_some(),
            self.describe_key.is_some(),
            self.session_inventory_open(),
            self.session_directory_chooser_open(),
            self.merge_ui.review.is_some(),
            self.directory_tree_delete.is_some(),
            self.directory_tree_destination.is_some(),
            self.fs_confirmation.is_some(),
            self.directory_reload_confirmation.is_some(),
            self.file_reload_confirmation.is_some(),
            self.git_discard_confirmation.is_some(),
            self.git_stash_confirmation.is_some(),
            self.git_branch_switch.is_some(),
            self.git_branch_deletion.is_some(),
            self.git_pull_rebase.is_some(),
            self.git_worktree_removal.is_some(),
            self.list_close.is_some(),
            self.buffer_discard_confirmation.is_some(),
            self.context_action_menu.is_some(),
            self.program_action_menu.is_some(),
            self.path_action_menu.is_some(),
            self.path_popup.is_some(),
            self.picker.is_some(),
            self.finder.is_some(),
            self.list.is_some(),
            self.buffer_action_menu.is_some(),
            self.terminal_action_menu.is_some(),
            self.session_action_menu.is_some(),
            self.jump.is_some(),
            self.hover.is_some(),
        ]
        .hash(&mut hasher);
        std::mem::discriminant(&self.mode).hash(&mut hasher);
        // The prompt that reads keys, by kind and continuation; not its text
        // or cursor, which its steps change.
        (self.mode == crate::app::Mode::Command)
            .then(|| {
                format!(
                    "{:?} {}",
                    self.prompt_kind,
                    self.prompt_continuation.is_some()
                )
            })
            .hash(&mut hasher);
        self.active_pane.hash(&mut hasher);
        // Not `confirmation_revision`: a provider reload's selection step
        // redraws through it, and every routed control's request is hashed
        // below, with the epoch its opening bumps.
        self.session_navigation.generation.hash(&mut hasher);
        // The list and its rows, so that rows replaced under a pending prefix
        // make another instance; not its filter or selection.
        self.list_rows().hash(&mut hasher);
        // The request a decision surface was opened for: a provider's job
        // and document, a plugin surface's owner, handle, fields and captured
        // context, a grant's identity and attachment; not what its steps or
        // a key's renewal of its context change.
        [
            self.plugins
                .provider_reload
                .as_ref()
                .map(|surface| surface.identity()),
            self.plugins
                .provider_overwrite
                .as_ref()
                .map(|surface| surface.identity()),
            self.plugins.input.as_ref().map(|surface| {
                format!(
                    "{} {} {} {} {:?}",
                    surface.owner,
                    surface.handle,
                    captured_identity(&surface.context),
                    surface.title,
                    surface
                        .fields
                        .iter()
                        .map(|field| &field.id)
                        .collect::<Vec<_>>()
                )
            }),
            self.context_ui.surface.as_ref().map(|surface| {
                format!(
                    "{} {} {}",
                    surface.grant.identity, surface.title, surface.attachment
                )
            }),
        ]
        .hash(&mut hasher);
        // The pane or tree a preview resizes, moves or merges, and the
        // layout it was opened over; not its draft, which every step changes.
        [
            self.pane_resize.as_ref().map(|preview| preview.identity()),
            self.placement_preview
                .as_ref()
                .map(|preview| preview.identity()),
        ]
        .hash(&mut hasher);
        // What the controls that run compound bindings act on, so that a
        // control retargeted or refilled in place is another instance: the
        // buffer, path, repository and mutation, or program choice, and a
        // menu's items with the item, terminal or session it was opened
        // for. Their `Debug` form holds exactly the captured target; a
        // menu's selection and arming, which its steps change, are left out.
        // A session menu that has sent its request waits for the answer.
        fn identity(value: Option<&impl std::fmt::Debug>) -> Option<String> {
            value.map(|value| format!("{value:?}"))
        }
        [
            self.program_action_menu
                .as_ref()
                .map(|menu| format!("{:?} {:?}", menu.choice, menu.actions)),
            identity(self.directory_reload_confirmation.as_ref()),
            identity(self.file_reload_confirmation.as_ref()),
            identity(self.git_discard_confirmation.as_ref()),
            identity(self.git_stash_confirmation.as_ref()),
            identity(self.git_pull_rebase.as_ref()),
            identity(self.buffer_discard_confirmation.as_ref()),
            identity(self.directory_tree_delete.as_ref()),
            self.directory_tree_destination.as_ref().map(|destination| {
                format!(
                    "{:?} {:?} {:?}",
                    destination.path, destination.panes, destination.split
                )
            }),
            self.fs_confirmation
                .as_ref()
                .map(|confirmation| format!("{:?} {:?}", confirmation.origin, confirmation.plan)),
            self.list_close.as_ref().map(|close| close.identity()),
            // A picker's kind and target: its scan, root and kind, and the
            // finder's mode; not its query or selection, which its steps
            // change, nor its rows (`picker_rows` guards opening one).
            self.picker.as_ref().map(|picker| {
                format!(
                    "{} {:?} {:?} {:?}",
                    picker.scan_id,
                    picker.root,
                    picker.kind,
                    self.finder.as_ref().map(|finder| finder.mode)
                )
            }),
            // A typed confirmation's request, not what has been typed.
            self.git_branch_switch.as_ref().map(|confirmation| {
                format!("{:?} {:?}", confirmation.repository, confirmation.action)
            }),
            self.git_branch_deletion
                .as_ref()
                .map(|confirmation| format!("{:?} {:?}", confirmation.plan, confirmation.cascade)),
            self.git_worktree_removal.as_ref().map(|confirmation| {
                // The live session reviewed on Windows is part of the request.
                #[cfg(windows)]
                let reviewed = format!("{:?}", confirmation.reviewed_live);
                #[cfg(not(windows))]
                let reviewed = "";
                format!(
                    "{:?} {:?} {reviewed}",
                    confirmation.plan, confirmation.session
                )
            }),
            self.context_action_menu
                .as_ref()
                .map(|menu| format!("{:?}", menu.actions)),
            identity(self.path_popup.as_ref()),
            self.path_action_menu
                .as_ref()
                .map(|menu| format!("{:?}", menu.actions)),
            self.buffer_action_menu
                .as_ref()
                .map(|menu| format!("{} {:?}", menu.buffer, menu.actions)),
            self.terminal_action_menu
                .as_ref()
                .map(|menu| format!("{:?} {:?}", menu.id, menu.actions)),
            self.session_action_menu
                .as_ref()
                .map(|menu| format!("{:?} {:?} {:?}", menu.selection, menu.actions, menu.request)),
        ]
        .hash(&mut hasher);
        hasher.finish()
    }

    /// What rows the picker shows, in order, by the identity it shows and
    /// opens them through: a file row by its scan and entry (a scan only
    /// appends to its entries, and the finder resolves its file rows in the
    /// scan they were ranked against, `Finder::file_entry`, which a content
    /// re-scan can leave behind the picker's current one), a finder
    /// resource by its target and kind. Not the query, the selection or the
    /// scores, and not an answer pacing holds back. One pass over the rows,
    /// hashing integers; computed only for a binding of several keys or
    /// steps at a picker (`route_control_key`).
    pub(super) fn picker_rows(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let Some(picker) = self.picker.as_ref() else {
            return 0;
        };
        match self.finder.as_ref() {
            Some(finder) => {
                for found in &finder.matches {
                    match found.source {
                        crate::finder::FinderMatchSource::File(entry) => {
                            (0u8, finder.file_match_scan(), entry).hash(&mut hasher);
                        }
                        crate::finder::FinderMatchSource::Resource(index) => {
                            (
                                1u8,
                                finder.items.get(index).map(|item| (item.target, item.kind)),
                            )
                                .hash(&mut hasher);
                        }
                    }
                }
            }
            None => {
                for found in &picker.matches {
                    (picker.scan_id, found.entry).hash(&mut hasher);
                }
            }
        }
        hasher.finish()
    }

    /// The instance of `surface` reading keys now.
    pub(super) fn control_instance(
        &self,
        surface: Surface,
        owner: Option<Owner>,
    ) -> ControlInstance {
        ControlInstance {
            surface,
            owner,
            epoch: self.control_epoch,
            signature: self.control_signature(),
        }
    }

    /// Notes that a control that reads keys was opened, so that no prefix
    /// typed at an earlier one applies to it.
    pub(super) fn note_control_opened(&mut self) {
        self.control_epoch = self.control_epoch.wrapping_add(1);
    }

    /// The pending prefix, if it was typed at the control instance that
    /// reads keys now. Every reader of the prefix goes through this: the
    /// router, the approval gates and the message line.
    fn live_pending(&self) -> Option<&PendingControl> {
        let pending = self.pending_control.as_ref()?;
        let surface = self.reading_surface()?;
        // Only an overlay list reads keys with no control table.
        let owner = self.surface_owner(surface);
        if owner.is_none() && surface != Surface::List {
            return None;
        }
        (pending.instance == self.control_instance(surface, owner)).then_some(pending)
    }

    /// The keys pending at the overlay list that reads keys now, if any: a
    /// prefix of its list table.
    pub(super) fn live_list_pending(&self) -> Option<&[KeyStroke]> {
        self.live_pending()
            .filter(|pending| pending.instance.surface == Surface::List)
            .filter(|pending| pending.instance.owner.is_none())
            .map(|pending| pending.keys.as_slice())
    }

    /// Drops a prefix pending at an overlay list whose rows no longer stand
    /// for what they did when it was typed. A list rebuilt in place calls
    /// this, so that rows that change and then change back do not bring a
    /// prefix the person saw dropped back to life.
    pub(super) fn drop_stale_list_pending(&mut self) {
        if self.pending_control.as_ref().is_some_and(|pending| {
            pending.instance.surface == Surface::List && pending.instance.owner.is_none()
        }) && self.live_list_pending().is_none()
        {
            self.pending_control = None;
        }
    }

    /// `lookup_when` with the conditions that hold for `owner` now: the one
    /// lookup every executor and classifier of a control uses.
    pub(super) fn control_lookup(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        self.keymap
            .ui()
            .lookup_when(owner, key, self.control_conditions(owner))
    }

    /// The first step of the binding `key` completes for `owner`, with the
    /// prefix pending at the control instance reading keys: what every
    /// approval gate classifies a key by. Without a live prefix this is the
    /// single-key lookup, which resolves nothing for a key that only starts a
    /// sequence.
    pub(super) fn control_action(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        match self
            .live_pending()
            .filter(|pending| pending.instance.owner == Some(owner))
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
                    // An option key the prefix does not continue is read
                    // alone (`route_control_key`), so it is classified alone.
                    Resolution::Unbound if self.control_structural(owner, key) => {
                        self.control_lookup(owner, key)
                    }
                    Resolution::Pending | Resolution::Unbound => None,
                }
            }
            None => self.control_lookup(owner, key),
        }
    }

    /// Whether `key` is text or a choice key of `owner` (`Owner::structural`)
    /// or one of its option keys (`Bindings::option_key`): such a key never
    /// starts or continues a sequence, and one read after a prefix it does
    /// not continue is read alone.
    pub(super) fn control_structural(&self, owner: Owner, key: KeyStroke) -> bool {
        let key = key.canonical_for_binding();
        owner.structural(key) || self.keymap.ui().option_key(owner, key)
    }

    /// Whether `key` would start, extend or complete a sequence of `owner`
    /// now. A decision that only physical input may approve holds every
    /// such key to the presented-frame gate, a prefix's included.
    pub(super) fn control_key_in_sequence(&self, owner: Owner, key: KeyStroke) -> bool {
        self.live_pending()
            .is_some_and(|pending| pending.instance.owner == Some(owner))
            || matches!(
                self.keymap
                    .ui()
                    .resolve(owner, &[key], self.control_conditions(owner)),
                Resolution::Pending
            )
    }

    /// The provider surfaces read only the physical frontend's keys
    /// (`handle_frontend_input_owned`; a replay never reaches them, and a
    /// macro cannot run while one is open), and take a sequence only from
    /// fresh ones. A key the system repeats starts no sequence; one that
    /// arrives while a prefix is pending is read by nobody and drops the
    /// prefix, since read alone it could approve what the person was not
    /// typing (`provider_repeat_suppressed` refuses such an approval as
    /// well); otherwise it is read alone, as before. The host admits each
    /// key of a sequence only on a presented frame
    /// (`control_key_in_sequence`), and an approving action is only ever a
    /// first step.
    pub(super) fn handle_provider_input(&mut self, input: InputEvent, fresh: bool) -> Result<()> {
        if let InputEvent::Key(key) = input {
            if !fresh {
                if self.live_pending().is_some() {
                    self.drop_pending_control();
                    // The surface read the key, so its context continues.
                    self.continue_provider_context();
                    return Ok(());
                }
                self.drop_pending_control();
            } else {
                self.continue_provider_context();
                if self.route_control_key(Surface::Provider, key)? {
                    return Ok(());
                }
            }
        }
        if self.plugins.provider_reload.is_some() {
            self.handle_provider_reload_input(input);
        } else {
            self.handle_provider_overwrite_input(input);
        }
        Ok(())
    }

    /// The plugin controls take keys as the provider decisions do: only the
    /// physical frontend's (`handle_frontend_input_owned`; a replay never
    /// reaches them, and a macro cannot run while one is open), and a
    /// sequence only from fresh ones. A key the system repeats starts no
    /// sequence; one that arrives while a prefix is pending is read by
    /// nobody and drops the prefix, since read alone it could submit what
    /// the person was not typing; otherwise it is read alone, as before. The
    /// host admits each key of a sequence only on a presented frame
    /// (`plugin_key_in_sequence`). Whether a key submits with physical
    /// authority (`plugin_physical_input`) is decided from that key, with
    /// the prefix it completes, before any step runs; only the first step
    /// carries it, and an approving action is only ever a first step.
    ///
    /// Path completion is layered over the form and reads single keys
    /// (`Owner::runs_compound`): a key it claims drops a pending prefix and
    /// goes to it. The plugin sees none of this: it receives only what
    /// `finish_plugin_input` sends when a surface closes.
    pub(super) fn handle_plugin_frontend_input(
        &mut self,
        input: InputEvent,
        fresh: bool,
    ) -> Result<()> {
        // Every input cancels a queued validation intent, a prefix key's
        // included, as every key did before.
        self.cancel_plugin_validation_intent();
        if matches!(input, InputEvent::Key(_)) && !fresh && self.live_pending().is_some() {
            self.drop_pending_control();
            // The surface read the key, as for a refused held
            // submission.
            if let Some(surface) = self.plugins.input.as_mut() {
                surface.context.foreground = self.plugins.foreground_generation;
            }
            return Ok(());
        }
        // The path completions are read once for the key: they read the
        // filesystem, and nothing below changes them before the executor.
        let (hints, partial) = self.plugin_hint_state();
        if let InputEvent::Key(key) = input {
            match self.plugin_routed_owner(key, !hints.is_empty(), partial) {
                Some(owner) if fresh => {
                    self.plugin_physical_input =
                        self.control_action(owner, key) == Some(Action::Accept);
                    if self.route_control_key(Surface::Plugin, key)? {
                        return Ok(());
                    }
                }
                _ => self.drop_pending_control(),
            }
        }
        self.handle_plugin_input(input, fresh, hints, partial);
        Ok(())
    }

    /// The plugin owner whose sequences `key` is read against: the surface's
    /// owner when it takes compound bindings and path completion does not
    /// claim the key.
    fn plugin_routed_owner(&self, key: KeyStroke, hints: bool, partial: bool) -> Option<Owner> {
        let owner = self
            .plugin_input_ui_owner()
            .filter(|owner| owner.runs_compound())?;
        let layered = owner == Owner::PluginForm
            && self
                .plugin_input_route(key, hints, partial)
                .is_some_and(|(owner, _)| owner == Owner::PluginPathCompletion);
        (!layered).then_some(owner)
    }

    /// Whether `key` would start, extend or complete a sequence at the
    /// plugin control reading keys: every such key waits for a presented
    /// frame there, a prefix's included, as at the provider decisions.
    pub(super) fn plugin_key_in_sequence(&self, key: KeyStroke) -> bool {
        self.live_pending()
            .is_some_and(|pending| pending.instance.surface == Surface::Plugin)
            || {
                let (hints, partial) = self.plugin_hint_state();
                self.plugin_routed_owner(key, !hints.is_empty(), partial)
                    .is_some_and(|owner| self.control_key_in_sequence(owner, key))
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

    /// The pending keys, for the message line, while the control instance
    /// they were typed at reads keys.
    pub(crate) fn pending_control_display(&self) -> Option<String> {
        // The context review keeps its own prefix, on its surface, which
        // a replaced review does not inherit; it is shown while the review
        // reads keys, below pane geometry (row 1) and above everything else.
        if let Some(surface) = self.context_ui.surface.as_ref()
            && !self.surface_open(Surface::PaneGeometry)
        {
            return (!surface.pending_keys.is_empty()).then(|| {
                let title = self
                    .keymap
                    .ui()
                    .title(Owner::ContextReview, surface.pending_keys.as_slice())
                    .map(|title| format!(" {title}"))
                    .unwrap_or_default();
                format!(
                    "{} …{title} ({}; Esc drops the keys)",
                    spell(surface.pending_keys.as_slice()),
                    Owner::ContextReview.table_name()
                )
            });
        }
        let pending = self.live_pending()?;
        // A prefix is shown under the name of the table it is written in.
        let table = match pending.instance.owner {
            Some(owner) => owner.table_name(),
            None if self.list_binding_scope() == crate::keymap::BindingScope::SessionManager => {
                "session-manager"
            }
            None => "list",
        };
        // A prefix with the title the person gave it, a list's from its
        // list table.
        let title = match pending.instance.owner {
            Some(owner) => self.keymap.ui().title(owner, &pending.keys),
            None => self.list_prefix_title(&pending.keys),
        }
        .map(|title| format!(" {title}"))
        .unwrap_or_default();
        Some(format!(
            "{} …{title} ({table}; Esc drops the keys)",
            spell(&pending.keys),
        ))
    }

    /// The title of a prefix of the open list's table, `{ menu: TITLE }`.
    pub(crate) fn list_prefix_title(&self, keys: &[KeyStroke]) -> Option<&str> {
        let scope = self.list_binding_scope();
        self.keymap.menu_title(
            crate::command::Mode::List,
            scope,
            self.keymap
                .named_mode_for(crate::command::Mode::List, scope),
            &crate::keymap::KeySequence::new(keys.iter().copied()),
        )
    }

    /// Resolves `key` for the control of `surface` when that control has
    /// sequences or steps, or a prefix is pending. Returns whether the key
    /// was consumed; otherwise the executor reads it as before.
    pub(super) fn route_control_key(&mut self, surface: Surface, key: KeyStroke) -> Result<bool> {
        let live = self.live_pending().is_some();
        let pending = self.pending_control.take().filter(|_| live);
        // The plugin manager's return key is read raw, ahead of the list
        // and of a menu over it: it neither starts nor continues a sequence.
        // After a prefix it drops only the prefix, as `Esc` does in every
        // other list, and the message line says so; with none it goes back
        // at once.
        if surface == Surface::List
            && self.list_input_action(key)
                == Some(super::language_workflows::ListInputAction::ReturnToManager)
        {
            return Ok(pending.is_some());
        }
        let Some(owner) = self.surface_owner(surface) else {
            // An overlay list with no menu over it reads its list table.
            if surface == Surface::List {
                return self.route_list_key(key, pending);
            }
            return Ok(false);
        };
        // A menu's choice key is read raw: it neither starts nor continues
        // a sequence. Held after a prefix, it is read by nobody.
        if self.menu_choice_key(owner, key) {
            return Ok(pending.is_some() && self.repeated_key);
        }
        if pending.is_none() && !self.keymap.ui().has_compound(owner) {
            return Ok(false);
        }
        let instance = self.control_instance(surface, Some(owner));
        // The picker's rows at the first key, read only for a binding of
        // several keys or steps: when this key leaves a prefix, or completes
        // a compound binding alone.
        let pending_items = pending.as_ref().map(|pending| pending.picker_items);
        let first_items = |app: &Self| {
            pending_items.unwrap_or_else(|| {
                if surface == Surface::Picker {
                    app.picker_rows()
                } else {
                    0
                }
            })
        };
        let mut keys = pending.map(|pending| pending.keys).unwrap_or_default();
        keys.push(key);
        let conditions = self.control_conditions(owner);
        let resolution = self.keymap.ui().resolve(owner, &keys, conditions);
        // The close question's opening-key checks hold for every binding,
        // whichever path runs it.
        if surface == Surface::ListClose {
            let first = match &resolution {
                Resolution::Bound(binding) => Some(binding.action),
                Resolution::Pending => Some(None),
                Resolution::Unbound => None,
            };
            if let Some(first) = first
                && self.list_close_refuses(&keys, first)
            {
                return Ok(true);
            }
        }
        match resolution {
            // A held key does not start a sequence: it would alternate
            // between starting a prefix and dropping it.
            Resolution::Pending if keys.len() == 1 && self.repeated_key => Ok(true),
            Resolution::Pending => {
                let picker_items = first_items(self);
                self.pending_control = Some(PendingControl {
                    instance,
                    keys,
                    picker_items,
                });
                Ok(true)
            }
            Resolution::Bound(binding)
                if keys.len() == 1 && binding.then.is_empty() && !runs_steps(surface) =>
            {
                Ok(false)
            }
            // A held key completes no approving sequence: read alone it would
            // approve what the person was not typing. A prompt has no other
            // gate for it; a single held key there is read as in 0.5.
            Resolution::Bound(binding)
                if keys.len() > 1
                    && self.repeated_key
                    && binding
                        .action
                        .is_some_and(|action| self.step_approves(owner, action)) =>
            {
                Ok(true)
            }
            Resolution::Bound(binding) => {
                let steps = binding.steps().collect::<Vec<_>>();
                let compound = keys.len() > 1 || steps.len() > 1;
                let picker_items = compound.then(|| first_items(self));
                self.run_control_steps(instance, &steps, picker_items)?;
                Ok(true)
            }
            // A held key after a prefix is read by nobody: read alone, an
            // option key would answer what the person was not typing.
            Resolution::Unbound if keys.len() > 1 && self.repeated_key => Ok(true),
            // Typed text stays text, and a choice or option key is read
            // alone: the prefix only goes.
            Resolution::Unbound if keys.len() > 1 && self.control_structural(owner, key) => {
                Ok(false)
            }
            Resolution::Unbound if keys.len() > 1 => {
                self.status(format!("{} is not bound here", spell(&keys)));
                self.report_input_feedback();
                Ok(true)
            }
            // An entry whose condition does not hold leaves the key unbound,
            // where an executor's lookup without conditions would find it.
            Resolution::Unbound => Ok(runs_steps(surface)
                && self
                    .keymap
                    .ui()
                    .lookup_when(owner, key, Conditions::ALL)
                    .is_some()),
        }
    }

    /// Resolves `key` at an overlay list with no menu over it, through its
    /// list table (`Keymap::list_lookup`), by the rules of the other
    /// controls. Returns whether the key was consumed; otherwise the list
    /// reads it alone, as it did before lists took sequences.
    ///
    /// A held key starts no prefix. A binding of one key goes to the list as
    /// before; a longer one runs through `run_list_sequence`, unless a held
    /// key completes one that approves or decides. After a prefix, a key
    /// that does not continue it drops only the prefix: one that alone
    /// closes the list (`Esc`, the leader) does nothing else, text and a
    /// session number are read as usual, and any other is reported. A held
    /// key after a prefix is read by nobody.
    fn route_list_key(&mut self, key: KeyStroke, pending: Option<PendingControl>) -> Result<bool> {
        use crate::command::EditorCommand;
        use crate::keymap::{BindingTarget, KeySequence};
        let started = pending.is_some();
        let first_rows = pending.as_ref().map(|pending| pending.picker_items);
        let mut keys = pending.map(|pending| pending.keys).unwrap_or_default();
        keys.push(key);
        let sequence = KeySequence::new(keys.iter().copied());
        if let Some(binding) = self.list_sequence_binding(&sequence).cloned() {
            if !started {
                return Ok(false);
            }
            // A held key completes no binding that approves or decides: read
            // alone it would choose what the person was not typing.
            if self.repeated_key && self.list_binding_approves(&binding) {
                return Ok(true);
            }
            let instance = self.control_instance(Surface::List, None);
            let rows = first_rows.unwrap_or_else(|| self.list_rows());
            self.run_list_sequence(&binding, key, instance, rows)?;
            return Ok(true);
        }
        if self.list_sequence_pending(&sequence) {
            if !started && self.repeated_key {
                return Ok(true);
            }
            let picker_items = first_rows.unwrap_or_else(|| self.list_rows());
            self.pending_control = Some(PendingControl {
                instance: self.control_instance(Surface::List, None),
                keys,
                picker_items,
            });
            return Ok(true);
        }
        if !started {
            return Ok(false);
        }
        if self.repeated_key {
            return Ok(true);
        }
        let closes = self.list_binding_for(key).is_some_and(|binding| {
            self.list_binding_first_action(binding)
                == Some(BindingTarget::Editor(EditorCommand::ListClose))
        });
        if closes {
            return Ok(true);
        }
        if crate::keymap::ui::typed_character(key).is_some() {
            return Ok(false);
        }
        self.status(format!("{} is not bound here", spell(&keys)));
        self.report_input_feedback();
        Ok(true)
    }

    /// Runs the steps of a binding typed at `instance`, each only while that
    /// same instance reads keys.
    /// `picker_items` is `picker_rows` when the binding's first key was
    /// typed, for a binding of several keys or steps: a step that opens the
    /// selected row is refused at the picker if the rows changed since, so
    /// that it never opens a row the person did not see.
    fn run_control_steps(
        &mut self,
        instance: ControlInstance,
        steps: &[Action],
        picker_items: Option<u64>,
    ) -> Result<()> {
        let ControlInstance { surface, owner, .. } = instance;
        let Some(owner) = owner else {
            return Ok(());
        };
        for (index, &action) in steps.iter().enumerate() {
            let approving = self.step_approves(owner, action);
            if index > 0 {
                // Validation refuses this, or for an armed menu cannot.
                if approving {
                    self.action_failed(format!(
                        "{} approves this choice and must be the binding's first step",
                        action.name()
                    ));
                    break;
                }
                // The step before may have closed, covered or replaced it.
                if self.reading_surface() != Some(surface)
                    || self.surface_owner(surface) != Some(owner)
                    || self.control_instance(surface, Some(owner)) != instance
                {
                    break;
                }
                // Only the first step carries the authority of its key.
                self.plugin_physical_input = false;
            }
            // After the same-instance check: a picker an earlier step closed
            // or replaced publishes nothing and is not compared.
            if surface == Surface::Picker
                && opens_picker_row(action)
                && let Some(items) = picker_items
            {
                // The step would publish what pacing holds back before it
                // reads the selection; that is a change the person has not
                // seen either.
                self.publish_paced_picker_rows();
                if items != self.picker_rows() {
                    self.action_failed("the list changed while the keys were typed; choose again");
                    break;
                }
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
            #[cfg(test)]
            if let Some(hook) = self.after_control_step {
                hook(self);
            }
            if approving {
                break;
            }
        }
        Ok(())
    }

    /// Whether running `action` at the control of `owner` now approves a
    /// decision: an approving action, or an armed menu's accept.
    fn step_approves(&self, owner: Owner, action: Action) -> bool {
        owner.approves(action) || owner.approves_when_armed(action) && self.menu_armed(owner)
    }

    /// Runs one action of the control of `surface`. Each control family
    /// joins here as its executor is split into a lookup and its actions;
    /// `Owner::runs_compound` names the owners all of whose surfaces do.
    fn run_control_step(&mut self, surface: Surface, action: Action) -> Result<Step> {
        let action = Some(action);
        match surface {
            Surface::PaneGeometry => self.pane_geometry_step(action),
            Surface::Provider => self.provider_step(action),
            Surface::ContextActions => self.context_action_step(action)?,
            Surface::ProgramActions => self.program_action_step(action),
            Surface::PathActions => self.path_action_step(action),
            Surface::Path => self.path_popup_step(action),
            Surface::List if self.list_menu_ui_owner().is_some() => self.list_menu_step(action)?,
            Surface::TreeDelete => self.tree_delete_step(action),
            Surface::TreeDestination => self.tree_destination_step(action)?,
            Surface::Filesystem => self.fs_confirmation_step(action)?,
            Surface::ListClose => self.list_close_step(action)?,
            Surface::DirectoryReload => self.directory_reload_step(action)?,
            Surface::FileReload => self.file_reload_step(action)?,
            Surface::GitDiscard => self.git_discard_step(action)?,
            Surface::GitStash => self.git_stash_step(action)?,
            Surface::PullRebase => self.pull_rebase_step(action)?,
            Surface::BufferDiscard => self.buffer_discard_step(action)?,
            Surface::BranchSwitch => self.branch_switch_step(action)?,
            Surface::BranchDeletion => self.branch_deletion_step(action)?,
            Surface::WorktreeRemoval => self.worktree_removal_step(action)?,
            Surface::SessionInventory => self.session_inventory_step(action)?,
            Surface::SessionDirectory => self.session_directory_step(action)?,
            Surface::Picker => self.picker_step(action)?,
            Surface::Prompt => self.prompt_step(action)?,
            Surface::Plugin => match action {
                Some(action) => self.plugin_step(action),
                None => return Ok(Step::Unsupported),
            },
            _ => return Ok(Step::Unsupported),
        }
        Ok(Step::Ran)
    }
}

/// Whether `action` opens the picker's selected row.
fn opens_picker_row(action: Action) -> bool {
    matches!(
        action,
        Action::Accept | Action::SplitHorizontal | Action::SplitVertical
    )
}

/// Whether the router runs the actions of `surface` itself; see
/// `run_control_step`.
fn runs_steps(surface: Surface) -> bool {
    matches!(
        surface,
        Surface::PaneGeometry
            | Surface::Provider
            | Surface::ContextActions
            | Surface::ProgramActions
            | Surface::PathActions
            | Surface::Path
            | Surface::List
            | Surface::TreeDelete
            | Surface::TreeDestination
            | Surface::Filesystem
            | Surface::DirectoryReload
            | Surface::FileReload
            | Surface::GitDiscard
            | Surface::GitStash
            | Surface::PullRebase
            | Surface::BufferDiscard
            | Surface::BranchSwitch
            | Surface::BranchDeletion
            | Surface::WorktreeRemoval
            | Surface::SessionInventory
            | Surface::SessionDirectory
            | Surface::Picker
            | Surface::Prompt
    )
}

/// What identifies a captured plugin context: its pane, buffer, terminal
/// and attachment and what it allows, without the foreground generation and
/// action that every key renews.
pub(super) fn captured_identity(context: &crate::plugin::application::CapturedContext) -> String {
    format!(
        "{} {} {:?} {} {} {}",
        context.pane,
        context.buffer,
        context.terminal,
        context.attachment,
        context.foreground_allowed,
        context.native_handoff_allowed
    )
}

/// Keys as hints spell them, separated by spaces.
fn spell(keys: &[KeyStroke]) -> String {
    keys.iter()
        .map(|key| key.canonical_for_binding().label())
        .collect::<Vec<_>>()
        .join(" ")
}
