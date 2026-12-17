// SPDX-License-Identifier: MPL-2.0
//! Shared semantic UI actions and the control tables that bind keys to them.
//! Owners execute actions without rewriting input; literal input and
//! structural option identifiers retain their own meaning.
//!
//! # The model
//!
//! Every control (an `Owner`: a prompt, a menu, a confirmation, a preview)
//! reads its keys from a **table** of **entries**, each `KEY -> ACTION`.
//!
//! - **Spelling.** An entry's key is exact (`Ctrl-c`: those modifiers and no
//!   others) or `Any-` (`Any-Esc`: the written modifiers are required, any
//!   others are ignored). As everywhere in bindings, Shift is ignored on
//!   character keys. `Shift-Tab` and `BackTab` are one key: frontends report
//!   Shift-Tab as `BackTab` with Shift, and both spellings and every input are
//!   folded to that.
//! - **Sequences and steps.** An entry is a sequence of keys bound to a list
//!   of steps, each an action of that control: `KEYS -> STEP, STEP, ...`.
//!   One key with one step is the common case. A sequence has at most
//!   `table::MAX_SEQUENCE` (4) keys and an entry at most `table::MAX_STEPS`
//!   (8) steps. The input router in `src/app/control_input.rs` holds the keys
//!   of a pending prefix and runs the steps. No built-in table has a
//!   sequence or several steps yet; tests give them to controls through
//!   `Tables::with_entries`.
//! - **Resolution.** Each owner keeps, per key code, a short candidate list
//!   of every entry it can reach, in search order, and a key is resolved
//!   against it when it is pressed. Depth comes before rank: every entry of a
//!   table that matches the key is tried before any entry of its parents.
//!   Within one table an exact entry wins over an `Any-` entry for the same
//!   key, and among `Any-` entries the one with more required modifiers wins.
//!   So a child's `Any-` entry, or its `null` on an `Any-` spelling, stops a
//!   parent's exact entry for the same key: `finder`'s `Any-Tab: null` would
//!   stop `picker`'s exact `Tab: toggle-mode`, which is why `finder` restates
//!   `Tab: toggle-mode` beside it. The order keeps a table's meaning in the
//!   table: whatever a leaf says about a key is final, and a parent cannot
//!   reach past it with a more specific spelling. It is also the order
//!   editing tables use.
//! - **Sequences in the search.** The first key of a sequence is decided as
//!   a single key is. The entries of the same table and rank that start with
//!   that key (its *group*) are the only ones the later keys are matched
//!   against, each later key again preferring exact over `Any-`. So a child's
//!   `g` shadows a parent's `g g` entirely, and a child's `g h` shadows a
//!   parent's `g g` as well: inheritance never merges two tables' sequences.
//!   Within a group, two entries that would tie for different steps, or one
//!   that is complete where another goes on (`g` and `g g`), make the table
//!   invalid; across groups the earlier one decides, as for single keys.
//! - **Inheritance.** A table lists parent tables, searched after its own
//!   entries, depth first and in order. A table that reaches another by two
//!   paths, or itself, is refused: no built-in table has a diamond, and depth
//!   first order would make such a table's position surprising. The task
//!   that adds a person's control tables must keep that check or define an
//!   order. The shared parents are `navigation`, `menu`, `prompt`, `picker`,
//!   `confirmation` and `pane-preview`. Several owners may share one table.
//!   An entry with a step the owner does not have is skipped and the search
//!   continues; a `null` entry matches and stops it, so the key does nothing
//!   there.
//! - **Conditions.** An entry may carry one condition from a fixed set
//!   (`Condition`): `input-empty` and `persistent-session`. The executor that
//!   reads the control's keys says which conditions hold (`Conditions`); the
//!   model knows nothing of the state behind them. An entry whose condition
//!   is false is skipped and the search falls back to the entries after it,
//!   inherited ones included, so the key keeps the meaning the rest of the
//!   tables give it (decided for 5a; the leader design's "no fall back" is
//!   not adopted). The editor looks keys up with the conditions that hold
//!   (`App::control_lookup`); `lookup_unconditional` serves the owners that
//!   take no conditions.
//! - **Variables.** An entry may be spelled with key variables
//!   (`keys.variables`). An entry spelled with one variable alone, such as
//!   the built-in `Leader: cancel`, takes the variable's keys when an
//!   owner's candidates are built; per variable, the first table in the
//!   owner's chain that declares it decides, a person's declaration before
//!   the built-in one of the same table, and `null` there drops it and
//!   leaves the key to the literal entries. Any other spelling expands its
//!   variables into their keys when the entry is read. The tables that had
//!   the 0.5 leader role declare `Leader: cancel`, unconditional in the
//!   menus, the list menus, the questions and the confirmations, the plugin
//!   confirmation included (decision D27), and with `input-empty` in the
//!   pickers, the session and plugin pickers included, the typed
//!   confirmation and the plugin manager's return (D25, decided once the
//!   leader was a variable); the executors supply `input-empty` from the
//!   picker's query and from `App::space_dismisses_input_overlay`, as 0.5
//!   did. The document preview's `Leader` entry keeps it open. Nothing else in the
//!   editor knows which key the leader is. Where a moved variable breaks a
//!   rule of a control (the text rule, one key per entry, sequences), the
//!   built-in entry is left out of that table and the person is advised;
//!   where it lands on keys another built-in entry is written for, in its
//!   own table or in a nearer table the control reads, the override is
//!   dropped, as for any conflict a variable makes: a leader on `P` would
//!   otherwise silently stop cancelling the filesystem review, whose own
//!   `P` deletes permanently. Over a farther table's entry the variable's
//!   entry wins, as the menus' leader over the navigation keys.
//! - **Precedence.** Depth comes first, as in editing tables: a table's own
//!   entries before its parents'. Within a table a person's entries come
//!   before the built-in ones, and exact keys before `Any-` keys. So a
//!   person's entry wins over a built-in entry of its table for the keys it
//!   names, including one that reaches them only through modifiers it
//!   ignores (D26), and a child's entry shadows whatever a parent says
//!   about its keys, a person's included.
//! - **Origin.** Every entry is built in or a person's. Built-in entries are
//!   declared in `defaults.rs`, belong to the editor and exist under
//!   `keys.preset: null`; entries spelled with a variable are built in. A
//!   person's entries are those of `key-tables.TABLE.bind` for a control
//!   table, from the configuration and a preset in `presets.d`. They are
//!   additive, and `null` removes: it matches and stops the search, so the
//!   key does nothing there, or is typed where the control takes text. An
//!   entry the person writes as a built-in one of the same table is written
//!   counts as built in. `explicitly_configured` says whether a person's
//!   entry runs an action, or removes a key that ran it; the resolved entry
//!   carries its origin.
//! - **Validation.** Within one table, two entries that tie for different
//!   steps, one complete where another goes on, or a sequence whose first
//!   key another entry can also match at a different rank (`Ctrl-x a` beside
//!   `Any-Ctrl-x b`, `Esc Esc` beside `Any-Esc`) are refused rather than
//!   shadowed; a child's entry shadowing a parent's stays ordinary. An
//!   owner's candidates are checked when they are built:
//!   - the single-key controls (`Owner::single_key`) take neither sequences
//!     nor several steps, and no other control does until the input router
//!     runs its bindings (`Owner::runs_compound`, which lists the sub-step
//!     that lifts each);
//!   - the owners looked up outside the input path take no conditions
//!     (`Owner::takes_conditions`);
//!   - typed text stays text: in a control that takes text
//!     (`Owner::takes_text`) no entry that runs something uses a key that
//!     types a character there (`Owner::structural`), at any position; the
//!     only character-key entry allowed is one key alone under
//!     `input-empty`, as the leader's is in a picker. Elsewhere no key of a
//!     sequence is a choice key;
//!   - no sequence starts with the key of a variable entry, which would hide
//!     it;
//!   - an approving action (`Owner::approves`) may only be a first step.
//!
//!   A person's entry that breaks one of these is reported with its path
//!   and the control, and left out.
//! - **Labels.** Hints list, per action, the spellings of the single-key,
//!   single-step entries without `Any-`, in the order of the first table in
//!   the owner's chain that declares a hint order for that action, and
//!   otherwise in search order (the owner's table, then its parents, each
//!   table's entries in declaration order). A spelling is listed when the key
//!   it names resolves to that action. So hint order no longer depends on
//!   which table an entry is declared in, and no entry exists only to place
//!   or hide a hint. A person's entries come first in their action's list.
//!   A variable entry adds the variable's keys to its action's list and
//!   removes the spellings it hides; labels are computed with variables
//!   applying and with them switched off.
//!
//! # Cost
//!
//! Building an owner sorts its entries into candidate lists; nothing is
//! expanded over modifier combinations. A lookup canonicalises the key,
//! probes the owner's map by key code and reads a list of a few candidates
//! in order. Only `keys`, which enumerates every key an owner binds for
//! diagnostics, export and the native window's projection, walks the
//! modifier combinations.

mod confirmation;
mod context_review;
mod defaults;
mod grammar;
mod merge;
mod picker;
mod table;
pub(crate) use merge::Input as MergeInput;
#[cfg(test)]
pub(crate) mod legacy;
mod prompt;
mod session_navigation;

use super::KeySequence;
use crate::input::{KeyCode, KeyStroke, Modifiers};
#[cfg(test)]
pub(crate) use defaults::Decl;
pub(crate) use defaults::TableId;
use serde_yaml::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};
use table::{Candidates, Tables, When, control_key};
pub use table::{Condition, Conditions};
pub(crate) use table::{MAX_SEQUENCE, Origin, Resolution};

#[cfg(test)]
#[path = "../tests/ui_tables.rs"]
mod table_tests;
#[cfg(test)]
#[path = "../tests/ui_bindings.rs"]
mod tests;

static TABLES: LazyLock<Tables> =
    LazyLock::new(|| Tables::built_in().expect("valid built-in control tables"));

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Owner {
    PaneResize,
    PaneMove,
    PaneMerge,
    Completion,
    ContextActions,
    Path,
    PathActions,
    ProgramActions,
    PluginManagerActions,
    BufferActions,
    TerminalActions,
    SessionActions,
    CommandPrompt,
    TextPrompt,
    PathPrompt,
    ProgramPrompt,
    FilePicker,
    Finder,
    SessionDirectory,
    SessionInventory,
    Confirmation,
    StashConfirmation,
    TextConfirmation,
    FilesystemConfirmation,
    TreeDestination,
    TreeDelete,
    ContextReview,
    ListClose,
    ProviderReload,
    ProviderOverwrite,
    PluginConfirmation,
    PluginPicker,
    PluginForm,
    PluginChoice,
    PluginPathCompletion,
    MergeAcknowledgment,
    MergePrefix,
    MacroReplay,
    Hover,
    CharacterInput,
    ContextLauncher,
    NativeWindow,
    NativePreview,
    GrammarPrefix,
    KeyHints,
}

impl Owner {
    /// The name of the control table a person writes this control's keys
    /// in, which other controls may share.
    pub(crate) fn table_name(self) -> &'static str {
        defaults::table_of(self).name()
    }

    pub(super) const ALL: [Self; 45] = [
        Self::PaneResize,
        Self::PaneMove,
        Self::PaneMerge,
        Self::Completion,
        Self::ContextActions,
        Self::Path,
        Self::PathActions,
        Self::ProgramActions,
        Self::PluginManagerActions,
        Self::BufferActions,
        Self::TerminalActions,
        Self::SessionActions,
        Self::CommandPrompt,
        Self::TextPrompt,
        Self::PathPrompt,
        Self::ProgramPrompt,
        Self::FilePicker,
        Self::Finder,
        Self::SessionDirectory,
        Self::SessionInventory,
        Self::Confirmation,
        Self::StashConfirmation,
        Self::TextConfirmation,
        Self::FilesystemConfirmation,
        Self::TreeDestination,
        Self::TreeDelete,
        Self::ContextReview,
        Self::ListClose,
        Self::ProviderReload,
        Self::ProviderOverwrite,
        Self::PluginConfirmation,
        Self::PluginPicker,
        Self::PluginForm,
        Self::PluginChoice,
        Self::PluginPathCompletion,
        Self::MergeAcknowledgment,
        Self::MergePrefix,
        Self::MacroReplay,
        Self::Hover,
        Self::CharacterInput,
        Self::ContextLauncher,
        Self::NativeWindow,
        Self::NativePreview,
        Self::GrammarPrefix,
        Self::KeyHints,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::PaneResize => "pane-resize",
            Self::PaneMove => "pane-move",
            Self::PaneMerge => "pane-merge",
            Self::Completion => "completion",
            Self::ContextActions => "context-actions",
            Self::Path => "path",
            Self::PathActions => "path-actions",
            Self::ProgramActions => "program-actions",
            Self::PluginManagerActions => "plugin-manager-actions",
            Self::BufferActions => "buffer-actions",
            Self::TerminalActions => "terminal-actions",
            Self::SessionActions => "session-actions",
            Self::CommandPrompt => "command-prompt",
            Self::TextPrompt => "text-prompt",
            Self::PathPrompt => "path-prompt",
            Self::ProgramPrompt => "program-prompt",
            Self::FilePicker => "file-picker",
            Self::Finder => "finder",
            Self::SessionDirectory => "session-directory",
            Self::SessionInventory => "session-inventory",
            Self::Confirmation => "confirmation",
            Self::StashConfirmation => "stash-confirmation",
            Self::TextConfirmation => "text-confirmation",
            Self::FilesystemConfirmation => "filesystem-confirmation",
            Self::TreeDestination => "tree-destination",
            Self::TreeDelete => "tree-delete",
            Self::ContextReview => "context-review",
            Self::ListClose => "list-close",
            Self::ProviderReload => "provider-reload",
            Self::ProviderOverwrite => "provider-overwrite",
            Self::PluginConfirmation => "plugin-confirmation",
            Self::PluginPicker => "plugin-picker",
            Self::PluginForm => "plugin-form",
            Self::PluginChoice => "plugin-choice",
            Self::PluginPathCompletion => "plugin-path-completion",
            Self::MergeAcknowledgment => "merge-acknowledgment",
            Self::MergePrefix => "merge-prefix",
            Self::MacroReplay => "macro-replay",
            Self::Hover => "hover",
            Self::CharacterInput => "character-input",
            Self::ContextLauncher => "context-launcher",
            Self::NativeWindow => "native-window",
            Self::NativePreview => "native-preview",
            Self::GrammarPrefix => "grammar-prefix",
            Self::KeyHints => "key-hints",
        }
    }
    pub fn is_confirmation(self) -> bool {
        matches!(
            self,
            Self::Confirmation
                | Self::StashConfirmation
                | Self::TextConfirmation
                | Self::FilesystemConfirmation
                | Self::TreeDestination
                | Self::TreeDelete
        )
    }
    pub fn is_session_navigation(self) -> bool {
        matches!(self, Self::SessionDirectory | Self::SessionInventory)
    }
    pub fn is_list_menu(self) -> bool {
        matches!(
            self,
            Self::BufferActions | Self::TerminalActions | Self::SessionActions
        )
    }
    /// The owners of a plugin's input surface (`plugins.input`).
    pub fn is_plugin_input(self) -> bool {
        matches!(
            self,
            Self::PluginConfirmation
                | Self::PluginPicker
                | Self::PluginForm
                | Self::PluginChoice
                | Self::PluginPathCompletion
        )
    }
    pub fn is_picker(self) -> bool {
        matches!(self, Self::FilePicker | Self::Finder)
    }
    pub fn is_prompt(self) -> bool {
        matches!(
            self,
            Self::CommandPrompt | Self::TextPrompt | Self::PathPrompt | Self::ProgramPrompt
        )
    }
    /// The controls that read one key at a time and run one action per
    /// entry: they act on the editor's own pending sequence (grammar prefix,
    /// character input, key hints), are not surfaces (context launcher, macro
    /// replay), pass unbound keys on (completion, hover), are adjuncts of the
    /// merge review, or resolve keys in the frontend (native window and
    /// preview).
    pub(crate) fn single_key(self) -> bool {
        self.single_key_reason().is_some()
    }

    /// Why this control reads one key and runs one action per entry (D20),
    /// or `None` for a control that takes sequences and steps.
    pub(crate) fn single_key_reason(self) -> Option<&'static str> {
        Some(match self {
            Self::GrammarPrefix | Self::CharacterInput | Self::KeyHints => {
                "it acts on the editor's own pending key sequence"
            }
            Self::ContextLauncher | Self::Completion | Self::Hover => {
                "it passes the keys it does not bind on to the editor"
            }
            Self::MacroReplay => "a running macro reads only the keys that stop it",
            Self::MergeAcknowledgment | Self::MergePrefix => {
                "it works beside the merge review's own keys"
            }
            Self::NativeWindow | Self::NativePreview => "the desktop window reads its keys itself",
            _ => return None,
        })
    }

    /// Whether this control's bindings may be sequences or run several
    /// steps: the input router resolves its keys and runs every action of
    /// every surface it reads keys at (`src/app/control_input.rs`,
    /// `run_control_step`). The one list of where compound bindings are
    /// allowed; each later sub-step adds its owners as it splits their
    /// executors. Joined: `program-actions`, `confirmation` and
    /// `stash-confirmation` (5a); `pane-resize`, `pane-move` and
    /// `pane-merge` (5b); `context-actions`, `path`, `path-actions`,
    /// `buffer-actions`, `terminal-actions` and `session-actions` (5c);
    /// `provider-reload` and `provider-overwrite` (5f), whose every key of a
    /// sequence must be physical, fresh and presented
    /// (`App::handle_provider_input`); `filesystem-confirmation`,
    /// `tree-destination`, `tree-delete` and `list-close` (5d), whose option
    /// keys are entries and never part of a sequence (`structural`); the
    /// four prompts, `file-picker`, `finder`, `session-directory`,
    /// `session-inventory` and `text-confirmation` (5e), whose typed text
    /// is never part of a sequence (`typed_character`), whose steps type
    /// nothing, and where a picker's `accept` in a binding of several keys
    /// or steps is refused once its rows changed; and `context-review` (5f),
    /// whose sequences are its scrolling keys: its approving actions take one
    /// key and its entries one action (`approves_alone`); and
    /// `plugin-confirmation`, `plugin-picker`, `plugin-form` and
    /// `plugin-choice` (5f), whose every key of a sequence must be physical,
    /// fresh and presented, as at the provider decisions
    /// (`App::handle_plugin_frontend_input`), and whose steps type nothing;
    /// the picker's rows are the plugin's fixed choices, which only its
    /// typed filter changes, and typing drops a prefix. The form's owner
    /// follows the selected field, so a step that moves onto a field of the
    /// other kind ends the binding; path completion claims its single keys
    /// before the form's sequences. To come:
    ///
    /// - 5h: `plugin-manager-actions`, which is not a menu but the return
    ///   key of a filtered list and goes with the list layer;
    /// - never: `plugin-path-completion`, layered over the form, which
    ///   reads single keys before the form's sequences, and the single-key
    ///   controls (`single_key`).
    ///
    /// A table's entries reach every owner that inherits it, so validation
    /// refuses a compound entry in a table one of whose owners cannot run
    /// it. Every owner of `menu`, `question` and `confirmation` runs them
    /// since 5d; `plugin-confirmation` no longer inherits `confirmation` but
    /// writes out its three keys, so none of its entries can reach it. A
    /// compound entry in `prompt` reaches `plugin-form` and `plugin-choice`,
    /// and one in `picker` reaches `plugin-picker`, which run them since
    /// 5f. `plugin-path-completion` inherits nothing.
    pub(crate) fn runs_compound(self) -> bool {
        matches!(
            self,
            Self::ProgramActions
                | Self::Confirmation
                | Self::StashConfirmation
                | Self::PaneResize
                | Self::PaneMove
                | Self::PaneMerge
                | Self::ContextActions
                | Self::Path
                | Self::PathActions
                | Self::BufferActions
                | Self::TerminalActions
                | Self::SessionActions
                | Self::ProviderReload
                | Self::ProviderOverwrite
                | Self::FilesystemConfirmation
                | Self::TreeDestination
                | Self::TreeDelete
                | Self::ListClose
                | Self::CommandPrompt
                | Self::TextPrompt
                | Self::PathPrompt
                | Self::ProgramPrompt
                | Self::FilePicker
                | Self::Finder
                | Self::SessionDirectory
                | Self::SessionInventory
                | Self::TextConfirmation
                | Self::ContextReview
                | Self::PluginConfirmation
                | Self::PluginPicker
                | Self::PluginForm
                | Self::PluginChoice
        )
    }
    /// The controls whose approving actions take a single key and whose
    /// entries run one action each: the context review, whose sequences are
    /// its scrolling keys. Its approval needs physical, fresh, presented
    /// input, which its executor checks per key, and it decides on one
    /// action per key.
    pub(crate) fn approves_alone(self) -> bool {
        self == Self::ContextReview
    }
    /// Whether keys typed into this control can be text: a key that types a
    /// character there types it, so no literal entry may use one.
    pub(crate) fn takes_text(self) -> bool {
        matches!(
            self,
            Self::CommandPrompt
                | Self::TextPrompt
                | Self::PathPrompt
                | Self::ProgramPrompt
                | Self::SessionDirectory
                | Self::SessionInventory
                | Self::TextConfirmation
                | Self::FilePicker
                | Self::Finder
                | Self::PluginManagerActions
                | Self::PluginPicker
                | Self::PluginForm
                | Self::PluginPathCompletion
                | Self::MergeAcknowledgment
        )
    }
    /// Whether this control's entries may carry a condition. The owners
    /// that do not are looked up outside the editor's input path, where no
    /// condition can be evaluated (`Bindings::lookup_unconditional`).
    pub(crate) fn takes_conditions(self) -> bool {
        !self.single_key() && self != Self::ContextReview
    }
    /// The actions of this control's option keys, which answer by a key of
    /// their own rather than through the selection: `yes` and `no` at the
    /// tree's delete question, `accept-permanent` at the filesystem
    /// confirmation, the path menu's copy targets, and the context review's
    /// revoke and choices. A key whose entry of one key runs one is an option
    /// key (`Bindings::option_key`): validation keeps it out of every
    /// sequence, and one read after a prefix it does not continue is read
    /// alone.
    pub(crate) fn option_actions(self) -> &'static [Action] {
        match self {
            Self::TreeDelete => &[Action::Yes, Action::No],
            Self::FilesystemConfirmation => &[Action::AcceptPermanent],
            Self::PathActions => &[Action::CopyToClipboard, Action::CopyToRegister],
            Self::ContextReview => &[
                Action::Revoke,
                Action::ToggleRemember,
                Action::NextIdentity,
                Action::ToggleRead,
                Action::ToggleWrite,
            ],
            _ => &[],
        }
    }
    /// Whether this action approves a decision in this control: it commits
    /// a confirmation, a provider or plugin decision, a context grant, or a
    /// prompt's physical handoff. Such an action may only be a binding's
    /// first step, and ends the binding. An armed menu's accept approves
    /// only while the menu is armed (`approves_when_armed`).
    pub(crate) fn approves(self, action: Action) -> bool {
        (action == Action::Revoke && self == Self::ContextReview)
            || matches!(
                action,
                Action::Accept | Action::AcceptOrContinue | Action::AcceptPermanent | Action::Yes
            ) && matches!(
                self,
                Self::ProviderReload
                    | Self::ProviderOverwrite
                    | Self::PluginConfirmation
                    | Self::PluginPicker
                    | Self::PluginForm
                    | Self::PluginChoice
                    | Self::PluginPathCompletion
                    | Self::ContextReview
                    | Self::Confirmation
                    | Self::StashConfirmation
                    | Self::TextConfirmation
                    | Self::FilesystemConfirmation
                    | Self::TreeDelete
                    | Self::ListClose
                    | Self::CommandPrompt
                    | Self::TextPrompt
                    | Self::PathPrompt
                    | Self::ProgramPrompt
            )
    }
    /// Whether this action approves a decision once the menu has armed
    /// it: the terminal and session menus' accept, at a force kill or force
    /// close asked a second time. Unarmed, it arms or runs a harmless
    /// action, so validation lets it follow navigation (`next`, `next`,
    /// `accept`); the router refuses it as a later step while the menu is
    /// armed, and the binding ends once it has approved.
    pub(crate) fn approves_when_armed(self, action: Action) -> bool {
        action == Action::Accept && matches!(self, Self::TerminalActions | Self::SessionActions)
    }
    /// Whether an entry for this action applies to this owner. `pane-move`
    /// shares `pane-preview` with `pane-resize` and resolves every action of
    /// that table, as in 0.5; its executor ignores the ones it does not use.
    fn resolves(self, action: Action) -> bool {
        self.actions().contains(&action)
            || (self == Self::PaneMove && Self::PaneResize.actions().contains(&action))
    }
    fn actions(self) -> &'static [Action] {
        use Action::*;
        match self {
            Self::PaneMove => &[Accept, Cancel, Back, MoveLeft, MoveRight, MoveUp, MoveDown],
            Self::PaneMerge => &[
                Accept,
                Cancel,
                Back,
                ExtendLeft,
                ExtendRight,
                ExtendUp,
                ExtendDown,
            ],
            Self::PaneResize => &[
                Next,
                Previous,
                Accept,
                Cancel,
                Back,
                MoveLeft,
                MoveRight,
                MoveUp,
                MoveDown,
                ExtendLeft,
                ExtendRight,
                ExtendUp,
                ExtendDown,
            ],
            Self::Completion => &[
                Next,
                Previous,
                Accept,
                Cancel,
                CancelOrContinue,
                DismissAndContinue,
            ],
            Self::ContextActions | Self::ProgramActions => &[Next, Previous, Accept, Cancel],
            Self::PathActions => &[
                Next,
                Previous,
                Accept,
                Cancel,
                CopyToClipboard,
                CopyToRegister,
            ],
            Self::BufferActions | Self::TerminalActions | Self::SessionActions => {
                &[Next, Previous, Accept, Back, Cancel]
            }
            Self::Path => &[OpenActions, Cancel],
            Self::MergeAcknowledgment => &[Backspace, Delete, MoveLeft, MoveRight],
            Self::MergePrefix => &[ResetAndContinue],
            Self::MacroReplay | Self::CharacterInput => &[Cancel],
            Self::Hover => &[Accept],
            Self::ContextLauncher => &[OpenActions],
            Self::NativeWindow => &[FontIncrease, FontDecrease, PasteText],
            Self::NativePreview => &[Back, Copy, KeepOpenAndContinue, ForwardPane],
            Self::GrammarPrefix => &[Cancel, Back],
            Self::KeyHints => &[Next, Previous],
            Self::PluginConfirmation => &[Accept, Cancel],
            Self::PluginPicker => &[Accept, Cancel, Next, Previous, Backspace],
            Self::PluginForm => &[
                Accept, Cancel, Next, Previous, Backspace, Delete, MoveLeft, MoveRight, MoveStart,
                MoveEnd,
            ],
            Self::PluginChoice => &[
                Accept,
                Cancel,
                Next,
                Previous,
                MoveLeft,
                MoveRight,
                ToggleSelection,
            ],
            Self::PluginPathCompletion => &[Accept, AcceptOrContinue, Next, Previous],
            Self::ListClose | Self::ProviderReload => &[Next, Previous, Accept, Cancel],
            Self::ProviderOverwrite => &[Accept, Cancel],
            Self::ContextReview => &[
                Next,
                Previous,
                ToggleSelection,
                Accept,
                Cancel,
                First,
                Last,
                PageUp,
                PageDown,
                HalfPageUp,
                HalfPageDown,
                Revoke,
                ToggleRemember,
                NextIdentity,
                ToggleRead,
                ToggleWrite,
            ],
            Self::PluginManagerActions => &[Cancel],
            Self::Confirmation
            | Self::StashConfirmation
            | Self::TextConfirmation
            | Self::FilesystemConfirmation
            | Self::TreeDestination
            | Self::TreeDelete => confirmation::actions(self),
            Self::FilePicker | Self::Finder => picker::actions(self),
            Self::SessionDirectory | Self::SessionInventory => session_navigation::actions(self),
            Self::CommandPrompt | Self::TextPrompt | Self::PathPrompt | Self::ProgramPrompt => {
                prompt::actions(self)
            }
        }
    }
    pub(crate) fn structural(self, key: KeyStroke) -> bool {
        match self {
            Self::PaneResize
            | Self::PaneMove
            | Self::PaneMerge
            | Self::MergePrefix
            | Self::MacroReplay
            | Self::GrammarPrefix
            | Self::KeyHints => false,
            Self::CharacterInput => matches!(key.code, KeyCode::Char(_)),
            Self::NativeWindow => {
                matches!(key.code, KeyCode::Char(c) if c.is_control() || !key.modifiers.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER))
            }
            Self::Hover | Self::ContextLauncher | Self::NativePreview => {
                matches!(key.code, KeyCode::Char(c) if c.is_control() || (c.is_ascii_digit() && key.modifiers.is_empty()))
            }
            Self::MergeAcknowledgment => {
                matches!(key.code, KeyCode::Char(c) if c.is_control() || key.modifiers.is_empty())
            }
            Self::ListClose
            | Self::ProviderReload
            | Self::ProviderOverwrite
            | Self::PluginConfirmation => false,
            Self::PluginChoice => false,
            Self::PluginPicker | Self::PluginForm | Self::PluginPathCompletion => {
                key.modifiers.is_empty() && matches!(key.code, KeyCode::Char(_))
            }
            // Its option keys are entries too (`option_actions`).
            Self::ContextReview => false,
            Self::ContextActions => {
                key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char(c) if c.is_ascii_alphabetic() && !matches!(c, 'j' | 'k'))
            }
            // Its copy targets are entries (`option_actions`).
            Self::PathActions => false,
            Self::Completion
            | Self::Path
            | Self::ProgramActions
            | Self::BufferActions
            | Self::TerminalActions => false,
            Self::TreeDestination => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || matches!(key.code, KeyCode::Char('0'..='9')) && key.modifiers.is_empty()
            }
            // Their option keys are entries, not structural: which keys they
            // are comes from the table (`Bindings::option_key`).
            Self::TreeDelete
            | Self::FilesystemConfirmation
            | Self::Confirmation
            | Self::StashConfirmation => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
            }
            Self::SessionActions => matches!(key.code, KeyCode::Char(c) if c.is_control()),
            // The text rule (`typed_character`).
            Self::FilePicker
            | Self::Finder
            | Self::PluginManagerActions
            | Self::CommandPrompt
            | Self::TextPrompt
            | Self::PathPrompt
            | Self::ProgramPrompt
            | Self::SessionDirectory
            | Self::SessionInventory
            | Self::TextConfirmation => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || typed_character(key).is_some()
            }
        }
    }
}

/// The character `key` types in a prompt, a picker, a session picker or a
/// typed confirmation: that of a character key without Ctrl, Alt, Super,
/// Hyper or Meta.
/// Shift belongs to the character. This is the text rule of those controls:
/// such a key is text there, so validation keeps it out of every literal
/// entry at any position (the leader's conditional entry excepted), and one
/// typed while a prefix is pending drops the prefix and is typed. A key
/// with Super is a command in every desktop convention (the native window
/// binds `Super-v` and `Super-c` on macOS), so it types nothing; 0.5 typed
/// it in prompts, the session pickers and typed confirmations but not in
/// pickers.
pub(crate) fn typed_character(key: KeyStroke) -> Option<char> {
    match key.code {
        KeyCode::Char(character)
            if !key.modifiers.intersects(
                Modifiers::CONTROL
                    | Modifiers::ALT
                    | Modifiers::SUPER
                    | Modifiers::HYPER
                    | Modifiers::META,
            ) =>
        {
            Some(character)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Action {
    MoveUp,
    MoveDown,
    ExtendLeft,
    ExtendRight,
    ExtendUp,
    ExtendDown,
    Copy,
    KeepOpenAndContinue,
    ForwardPane,
    FontIncrease,
    FontDecrease,
    PasteText,
    ResetAndContinue,
    Next,
    Previous,
    Accept,
    AcceptOrContinue,
    /// The filesystem confirmation's apply with permanent deletion.
    AcceptPermanent,
    /// The tree's delete question's yes and no, apart from `cancel`, so
    /// that a person's `cancel` keys leave the letters as they are.
    Yes,
    No,
    Cancel,
    CancelOrContinue,
    DismissAndContinue,
    OpenActions,
    Back,
    Save,
    MoveLeft,
    MoveRight,
    MoveStart,
    MoveEnd,
    WordLeft,
    WordRight,
    DeleteBackward,
    DeleteForward,
    DeleteWordBackward,
    DeleteToStart,
    DeleteToEnd,
    Backspace,
    Delete,
    First,
    Last,
    Complete,
    PageUp,
    PageDown,
    SplitVertical,
    SplitHorizontal,
    TogglePreview,
    ToggleMode,
    EnterDirectory,
    ToggleSelection,
    HalfPageUp,
    HalfPageDown,
    /// The context review's option keys: revoking the grant, which decides
    /// and so approves, and the choices it holds.
    Revoke,
    ToggleRemember,
    NextIdentity,
    ToggleRead,
    ToggleWrite,
    /// The path menu's copy targets.
    CopyToClipboard,
    CopyToRegister,
}

impl Action {
    /// Whether the action decides something at its control. Only
    /// `keep-open-and-continue` does not: it leaves the control as it is and
    /// lets the key go on to the editor. A built-in entry spelled with a
    /// variable that runs such an action and meets another entry's keys is
    /// left out of its table with advice, and the variable stays; one that
    /// decides makes the variable's override a conflict (`table::check`).
    pub(crate) fn decides(self) -> bool {
        self != Self::KeepOpenAndContinue
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::MoveUp => "move-up",
            Self::MoveDown => "move-down",
            Self::ExtendLeft => "extend-left",
            Self::ExtendRight => "extend-right",
            Self::ExtendUp => "extend-up",
            Self::ExtendDown => "extend-down",
            Self::Copy => "copy",
            Self::KeepOpenAndContinue => "keep-open-and-continue",
            Self::ForwardPane => "forward-pane",
            Self::FontIncrease => "font-increase",
            Self::FontDecrease => "font-decrease",
            Self::PasteText => "paste-text",
            Self::ResetAndContinue => "reset-and-continue",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Accept => "accept",
            Self::AcceptOrContinue => "accept-or-continue",
            Self::AcceptPermanent => "accept-permanent",
            Self::Yes => "yes",
            Self::No => "no",
            Self::Cancel => "cancel",
            Self::CancelOrContinue => "cancel-or-continue",
            Self::DismissAndContinue => "dismiss-and-continue",
            Self::OpenActions => "open-actions",
            Self::Back => "back",
            Self::Save => "save",
            Self::MoveLeft => "move-left",
            Self::MoveRight => "move-right",
            Self::MoveStart => "move-start",
            Self::MoveEnd => "move-end",
            Self::WordLeft => "word-left",
            Self::WordRight => "word-right",
            Self::DeleteBackward => "delete-backward",
            Self::DeleteForward => "delete-forward",
            Self::DeleteWordBackward => "delete-word-backward",
            Self::DeleteToStart => "delete-to-start",
            Self::DeleteToEnd => "delete-to-end",
            Self::Backspace => "backspace",
            Self::Delete => "delete",
            Self::First => "first",
            Self::Last => "last",
            Self::Complete => "complete",
            Self::PageUp => "page-up",
            Self::PageDown => "page-down",
            Self::SplitVertical => "split-vertical",
            Self::SplitHorizontal => "split-horizontal",
            Self::TogglePreview => "toggle-preview",
            Self::ToggleMode => "toggle-mode",
            Self::EnterDirectory => "enter-directory",
            Self::ToggleSelection => "toggle-selection",
            Self::Revoke => "revoke",
            Self::ToggleRemember => "toggle-remember",
            Self::NextIdentity => "next-identity",
            Self::ToggleRead => "toggle-read",
            Self::ToggleWrite => "toggle-write",
            Self::CopyToClipboard => "copy-to-clipboard",
            Self::CopyToRegister => "copy-to-register",
            Self::HalfPageUp => "half-page-up",
            Self::HalfPageDown => "half-page-down",
        }
    }
}

type Labels = Arc<HashMap<Action, Vec<String>>>;

#[derive(Clone, Debug, Default)]
struct OwnerBindings {
    /// The owner's entries, per key code in search order.
    candidates: Arc<Candidates>,
    /// Hint labels per action, with variable entries applied.
    labels: Labels,
    /// Hint labels with variable entries switched off, where they differ.
    labels_without_variables: Option<Labels>,
    /// Actions a person's entry runs, or whose key a person's `null`
    /// removed.
    configured: HashSet<Action>,
}

#[derive(Clone, Debug)]
pub struct Bindings {
    owners: HashMap<Owner, OwnerBindings>,
    window: OnceLock<super::native_window::Bindings>,
    /// The person's entries as written, which an export writes back.
    person: Arc<table::PersonTables>,
    /// The built-in entries spelled with a variable that the variables in
    /// effect leave out, by variable and table: an export writes `null` for
    /// them, so that it reads back without the advice.
    left_out: Arc<Vec<(Arc<str>, TableId)>>,
}

impl Default for Bindings {
    fn default() -> Self {
        static DEFAULTS: LazyLock<Bindings> = LazyLock::new(|| {
            Bindings::build(
                &TABLES,
                &table::PersonTables::default(),
                &table::leader_keys(KeyStroke::char(' ')),
                &HashSet::new(),
                |owner| Bindings::built_in().owners[&owner].labels.clone(),
            )
        });
        DEFAULTS.clone()
    }
}

/// The internal member of `keys` that holds the control tables a person
/// writes under `key-tables` (`table_section` puts them there).
pub(crate) const CONTROL_TABLES: &str = "control-tables";

/// At most this many entries in one control table of a person's.
pub(crate) const MAX_ENTRIES: usize = 256;

/// A variable whose keys land on keys another entry of a built-in table is
/// written for: the override is dropped, as for any conflict a variable
/// makes.
#[derive(Clone, Debug)]
pub(crate) struct VariableConflict {
    pub(crate) name: Arc<str>,
    pub(crate) reason: String,
}

/// The control tables compiled for a configuration, with what was wrong.
pub(crate) struct Compiled {
    pub(crate) bindings: Bindings,
    pub(crate) errors: Vec<String>,
    pub(crate) advice: Vec<String>,
}

impl Bindings {
    /// The built-in tables resolved for every owner, without variables.
    fn built_in() -> &'static Self {
        static DEFAULTS: LazyLock<Bindings> = LazyLock::new(|| {
            Bindings::build(
                &TABLES,
                &table::PersonTables::default(),
                &table::VariableKeys::new(),
                &HashSet::new(),
                |owner| Arc::new(built_in_labels(&TABLES, owner)),
            )
        });
        &DEFAULTS
    }

    /// Every owner of `tables` with `person`'s entries and the variables'
    /// keys, none of which breaks a rule any more.
    fn build(
        tables: &Tables,
        person: &table::PersonTables,
        keys: &table::VariableKeys,
        left_out: &HashSet<(Arc<str>, TableId)>,
        labels: impl Fn(Owner) -> Labels,
    ) -> Self {
        let mut owners = HashMap::new();
        for owner in Owner::ALL {
            let candidates = Candidates::build(tables, person, owner, keys, left_out);
            owners.insert(
                owner,
                OwnerBindings::new(tables, owner, candidates, labels(owner)),
            );
        }
        let mut left_out = left_out.iter().cloned().collect::<Vec<_>>();
        left_out.sort_by_key(|(name, table)| (*table as usize, name.clone()));
        Bindings {
            owners,
            window: OnceLock::new(),
            person: Arc::new(person.clone()),
            left_out: Arc::new(left_out),
        }
    }

    /// Bindings over test tables, the leader on `leader`.
    #[cfg(test)]
    fn for_test_tables(tables: &Tables, leader: KeyStroke) -> Self {
        Self::build(
            tables,
            &table::PersonTables::default(),
            &table::leader_keys(leader),
            &HashSet::new(),
            |owner| Arc::new(built_in_labels(tables, owner)),
        )
    }

    /// The built-in tables with some tables' entries replaced, checked with
    /// `Space` as built-in tables are, then built under `leader` as a
    /// configured leader is, reporting into `errors`: an owner whose
    /// entries break a rule under `leader` keeps its entries without the
    /// leader's.
    #[cfg(test)]
    pub(crate) fn with_test_entries_reported(
        entries: &[(TableId, &'static [Decl])],
        leader: KeyStroke,
        errors: &mut Vec<String>,
    ) -> Result<Self, String> {
        let mut tables = Tables::built_in()?;
        for &(id, entries) in entries {
            tables = tables.with_entries(id, entries)?;
        }
        Ok(Self::for_tables_checked(&tables, leader, errors))
    }

    /// The built-in tables with some tables' entries replaced and nothing
    /// checked: entries no validation would let through, for tests of the
    /// router's own refusals.
    #[cfg(test)]
    pub(crate) fn with_unchecked_entries(
        entries: &[(TableId, &'static [Decl])],
        leader: KeyStroke,
    ) -> Result<Self, String> {
        let mut tables = Tables::built_in()?;
        for &(id, entries) in entries {
            tables = tables.with_entries_unchecked(id, entries)?;
        }
        Ok(Self::for_tables(&tables, leader))
    }

    /// `for_tables`, with the entries spelled with `Leader` left out where
    /// `leader` breaks a rule, reported into `errors`, and a conflict the
    /// leader makes reported there too.
    #[cfg(test)]
    pub(crate) fn for_tables_checked(
        tables: &Tables,
        leader: KeyStroke,
        errors: &mut Vec<String>,
    ) -> Self {
        let keys = table::leader_keys(leader);
        let person = table::PersonTables::default();
        let mut left_out = HashSet::new();
        let mut advice = Vec::new();
        if let Some(conflict) = settle(tables, &person, &keys, &mut left_out, errors, &mut advice) {
            errors.push(conflict.reason);
        }
        errors.append(&mut advice);
        Self::build(tables, &person, &keys, &left_out, |owner| {
            Arc::new(built_in_labels(tables, owner))
        })
    }

    /// Bindings over test tables: the seam through which tests give a
    /// control sequences, steps and conditions.
    #[cfg(test)]
    pub(crate) fn for_tables(tables: &Tables, leader: KeyStroke) -> Self {
        Self::for_test_tables(tables, leader)
    }

    /// The built-in tables with some tables' parents and then entries
    /// replaced, checked as the built-in ones are, also with `leader`.
    #[cfg(test)]
    pub(crate) fn with_test_entries(
        parents: &[(TableId, &'static [TableId])],
        entries: &[(TableId, &'static [Decl])],
        leader: KeyStroke,
    ) -> Result<Self, String> {
        let mut tables = Tables::built_in()?;
        for &(id, parents) in parents {
            tables = tables.with_parents(id, parents);
        }
        for &(id, entries) in entries {
            tables = tables.with_entries_unchecked(id, entries)?;
        }
        tables.check()?;
        tables.check_with_leader(leader)?;
        Ok(Self::for_tables(&tables, leader))
    }

    /// The built-in tables with `leader` as the key of `Leader`, as
    /// `keys.variables` gives it, for tests.
    #[cfg(test)]
    pub(crate) fn with_leader(leader: KeyStroke) -> Self {
        let mut variables = super::variables::Variables::fallback();
        variables = variables
            .layer(&[("Leader".into(), leader.label())], true)
            .0;
        compile(None, &variables)
            .expect("the leader conflicts with no built-in entry")
            .bindings
    }

    /// The person's control tables as they are written, table by table in
    /// declaration order, each entry as its `bind` writes it: what an export
    /// writes under `key-tables`. Built-in entries belong to the editor and
    /// are not written.
    pub(super) fn export(&self) -> Vec<(&'static str, serde_yaml::Mapping)> {
        export::tables(&self.person, &self.left_out)
    }

    /// The person's control tables as written, without the `null` an export
    /// adds for a variable entry the variables in effect left out: what a
    /// layer under another passes on, since which entries a variable leaves
    /// out is decided with the variables of the final compile.
    pub(super) fn authored(&self) -> Vec<(&'static str, serde_yaml::Mapping)> {
        export::tables(&self.person, &[])
    }

    /// Whether a person's entry runs this action for this owner, or removes
    /// a key that ran it.
    pub fn explicitly_configured(&self, owner: Owner, action: Action) -> bool {
        self.owners[&owner].configured.contains(&action)
    }

    /// The first step of the single-key binding `key` runs, with every
    /// condition holding. A key that starts a longer binding runs nothing
    /// on its own. Tests only: the editor looks keys up with the conditions
    /// that hold (`App::control_lookup`), or, for the owners that take no
    /// conditions, with `lookup_unconditional`.
    #[cfg(test)]
    pub fn lookup(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        self.single(owner, key, When::ALL)
            .and_then(|candidate| candidate.action)
    }

    /// `lookup` for an owner whose entries carry no condition
    /// (`Owner::takes_conditions`), read where none could be evaluated.
    pub fn lookup_unconditional(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        debug_assert!(
            !owner.takes_conditions(),
            "{} takes conditions",
            owner.name()
        );
        self.single(owner, key, When::ALL)
            .and_then(|candidate| candidate.action)
    }

    /// `lookup` with the conditions the executor reports.
    pub fn lookup_when(
        &self,
        owner: Owner,
        key: KeyStroke,
        conditions: Conditions,
    ) -> Option<Action> {
        self.single(owner, key, When::conditions(conditions))
            .and_then(|candidate| candidate.action)
    }

    /// `lookup` with the entries spelled with a variable alone switched
    /// off, for the reference dump: what a key does that no variable entry
    /// decides.
    #[cfg(test)]
    pub fn lookup_without_variables(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        self.single(owner, key, When::WITHOUT_VARIABLES)
            .and_then(|candidate| candidate.action)
    }

    /// The title a person gave the keys pending at `owner`, if they gave
    /// one: `{ menu: TITLE }` on that prefix in a table of the owner's
    /// chain, the nearest first.
    pub(crate) fn title(&self, owner: Owner, keys: &[KeyStroke]) -> Option<&str> {
        let keys = keys.iter().map(|key| control_key(*key)).collect::<Vec<_>>();
        TABLES.chain(owner).into_iter().find_map(|id| {
            self.person
                .titles
                .iter()
                .find(|title| title.table == id && title.keys == keys)
                .map(|title| &*title.title)
        })
    }

    /// The action and the origin of the entry that decides `key`, with
    /// every condition holding. Tests only, as `lookup` is.
    #[cfg(test)]
    pub(crate) fn lookup_entry(&self, owner: Owner, key: KeyStroke) -> Option<(Action, Origin)> {
        self.single(owner, key, When::ALL)
            .and_then(|candidate| Some((candidate.action?, candidate.origin)))
    }

    /// The action and the origin of the entry that decides `key`, for an
    /// owner whose entries carry no condition.
    pub(crate) fn lookup_entry_unconditional(
        &self,
        owner: Owner,
        key: KeyStroke,
    ) -> Option<(Action, Origin)> {
        debug_assert!(
            !owner.takes_conditions(),
            "{} takes conditions",
            owner.name()
        );
        self.single(owner, key, When::ALL)
            .and_then(|candidate| Some((candidate.action?, candidate.origin)))
    }

    /// What `keys`, typed in order, resolve to for `owner`.
    pub(crate) fn resolve(
        &self,
        owner: Owner,
        keys: &[KeyStroke],
        conditions: Conditions,
    ) -> Resolution<'_> {
        let mut control = [KeyStroke::char(' '); table::MAX_SEQUENCE];
        if keys.len() > control.len() {
            return Resolution::Unbound;
        }
        for (slot, key) in control.iter_mut().zip(keys) {
            *slot = control_key(*key);
        }
        self.owners[&owner]
            .candidates
            .resolve(&control[..keys.len()], When::conditions(conditions))
    }

    /// Whether the variable entries of `owner`, the leader's, apply under
    /// `conditions`: one without a condition always. The hints read the
    /// table with the leader exactly then.
    pub(crate) fn variables_apply(&self, owner: Owner, conditions: Conditions) -> bool {
        self.owners[&owner]
            .candidates
            .all()
            .filter(|candidate| candidate.variable)
            .all(|candidate| {
                candidate
                    .condition
                    .is_none_or(|condition| conditions.holds(condition))
            })
    }

    /// The shortest spelling, sequences included, of an entry of `owner`
    /// that runs `action` alone and that the keys it is written for reach;
    /// ties go to the first in spelling order. For hints that name one key.
    pub(crate) fn shortest_spelling(&self, owner: Owner, action: Action) -> Option<String> {
        self.owners[&owner]
            .candidates
            .all()
            .filter(|candidate| candidate.action == Some(action) && candidate.then.is_empty())
            .filter(|candidate| {
                let keys = std::iter::once(candidate.first.key)
                    .chain(candidate.rest.iter().map(|key| key.key))
                    .collect::<Vec<_>>();
                matches!(
                    self.resolve(owner, &keys, Conditions::ALL),
                    Resolution::Bound(found) if found.action == Some(action)
                )
            })
            .map(|candidate| candidate.label())
            .min_by(|left, right| left.len().cmp(&right.len()).then_with(|| left.cmp(right)))
    }

    /// Whether `key` is an option key of `owner`: an entry of that one key
    /// runs one of `Owner::option_actions`.
    pub(crate) fn option_key(&self, owner: Owner, key: KeyStroke) -> bool {
        let options = owner.option_actions();
        !options.is_empty()
            && matches!(
                self.resolve(owner, &[key], Conditions::ALL),
                Resolution::Bound(binding)
                    if binding.action.is_some_and(|action| options.contains(&action))
            )
    }

    /// Whether some binding of `owner` is a sequence or runs several steps:
    /// only then does the input router resolve its keys itself.
    pub(crate) fn has_compound(&self, owner: Owner) -> bool {
        self.owners[&owner].candidates.compound()
    }

    fn single(&self, owner: Owner, key: KeyStroke, when: When) -> Option<&table::Candidate> {
        self.owners[&owner]
            .candidates
            .single(control_key(key), when)
    }

    /// Whether the entry that decides `key` also ignores modifiers it does
    /// not require, so that `key` with Shift added is the same entry.
    pub(crate) fn ignores_extra_modifiers(&self, owner: Owner, key: KeyStroke) -> bool {
        self.single(owner, key, When::ALL)
            .is_some_and(|candidate| candidate.first.any)
    }

    /// Every binding of `owner` of several keys or several steps that its
    /// keys reach, as its spelling (`Any-` left out) and its steps, for the
    /// reference dump. Entries spelled with a variable are left out, as the
    /// single keys record them.
    #[cfg(test)]
    pub(crate) fn compound_bindings(&self, owner: Owner) -> Vec<(String, Vec<Action>)> {
        self.owners[&owner]
            .candidates
            .all()
            .filter(|candidate| {
                !candidate.variable && (!candidate.rest.is_empty() || !candidate.then.is_empty())
            })
            .filter(|candidate| {
                let keys = std::iter::once(candidate.first.key)
                    .chain(candidate.rest.iter().map(|key| key.key))
                    .collect::<Vec<_>>();
                matches!(
                    self.resolve(owner, &keys, Conditions::ALL),
                    Resolution::Bound(found) if found.steps().eq(candidate.steps())
                )
            })
            .map(|candidate| (candidate.label(), candidate.steps().collect()))
            .collect()
    }

    /// Every single key the owner binds, with its first step, as control
    /// keys. Not for the input path: it enumerates every modifier
    /// combination of every key code the owner's entries name.
    pub(crate) fn keys(&self, owner: Owner) -> impl Iterator<Item = (KeyStroke, Action)> + '_ {
        enumerate(&self.owners[&owner].candidates).into_iter()
    }

    pub fn native_window(&self) -> &super::native_window::Bindings {
        self.window.get_or_init(|| {
            let mut entries = self
                .keys(Owner::NativeWindow)
                .map(|(key, action)| {
                    (
                        key,
                        match action {
                            Action::FontIncrease => super::native_window::Action::FontSize(1),
                            Action::FontDecrease => super::native_window::Action::FontSize(-1),
                            Action::PasteText => super::native_window::Action::PasteText,
                            _ => unreachable!("native window owner action"),
                        },
                    )
                })
                .collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| key.label());
            entries.dedup_by_key(|(key, _)| *key);
            // Factory aliases may include raw spellings with the same canonical
            // key. The window's historical matcher is canonical.
            let mut canonical = std::collections::HashMap::new();
            for (key, action) in entries {
                canonical.insert(key.canonical_for_binding(), action);
            }
            super::native_window::Bindings::from_entries(canonical.into_iter().collect())
                .expect("bounded compiled window bindings")
                .with_policy(
                    [
                        (Action::FontIncrease, 1),
                        (Action::FontDecrease, 2),
                        (Action::PasteText, 4),
                    ]
                    .into_iter()
                    .filter(|(action, _)| self.explicitly_configured(Owner::NativeWindow, *action))
                    .map(|(_, bit)| bit)
                    .sum(),
                    0,
                )
                .expect("window provenance")
        })
    }

    pub(crate) fn named_label(&self, source: &str) -> Result<String, String> {
        let (owner, action) = source.split_once('.').ok_or("expected UI owner.action")?;
        let owner = Owner::ALL
            .into_iter()
            .find(|candidate| candidate.name() == owner)
            .ok_or_else(|| format!("unknown UI owner {owner:?}"))?;
        let action = owner
            .actions()
            .iter()
            .copied()
            .find(|candidate| candidate.name() == action)
            .ok_or_else(|| format!("unknown UI action {action:?}"))?;
        Ok(self.label(owner, action))
    }

    pub fn label(&self, owner: Owner, action: Action) -> String {
        self.label_with_variables(owner, action, true)
    }
    /// Compact titles name a bounded subset of effective aliases; the full
    /// action legend can still use `label` to show every authored spelling.
    pub fn compact_label(&self, owner: Owner, action: Action, aliases: usize) -> String {
        self.compact_label_with_variables(owner, action, aliases, true)
    }
    pub fn compact_label_with_variables(
        &self,
        owner: Owner,
        action: Action,
        aliases: usize,
        variables_apply: bool,
    ) -> String {
        self.labels(owner, variables_apply)
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(
                || "unbound".into(),
                |keys| keys[..keys.len().min(aliases.max(1))].join("/"),
            )
    }
    pub fn label_with_variables(
        &self,
        owner: Owner,
        action: Action,
        variables_apply: bool,
    ) -> String {
        self.labels(owner, variables_apply)
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(|| "unbound".into(), |keys| keys.join("/"))
    }
    /// Select a label reachable through a layered owner's actual routing.
    pub(crate) fn reachable_label(
        &self,
        owner: Owner,
        action: Action,
        preferred: Option<KeyStroke>,
        reachable: impl Fn(KeyStroke) -> bool,
    ) -> String {
        let valid = |key| {
            self.single(owner, key, When::ALL)
                .is_some_and(|found| found.action == Some(action))
                && reachable(key)
        };
        if let Some(key) = preferred.filter(|key| valid(*key)) {
            return key.label();
        }
        if let Some(label) = self.labels(owner, true).get(&action).and_then(|labels| {
            labels
                .iter()
                .find(|label| KeyStroke::parse(label).is_ok_and(&valid))
        }) {
            return label.clone();
        }
        let mut aliases = self
            .keys(owner)
            .filter(|(_, found)| *found == action)
            .map(|(key, _)| key)
            .filter(|key| valid(*key))
            .map(|key| key.label())
            .collect::<Vec<_>>();
        aliases.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
        aliases
            .into_iter()
            .next()
            .unwrap_or_else(|| "unbound".into())
    }
    pub fn dismissal_label(&self, owner: Owner) -> String {
        let actions: &[Action] = if owner.is_list_menu() {
            &[Action::Back, Action::Cancel]
        } else {
            &[Action::Cancel]
        };
        let labels = actions
            .iter()
            .map(|&action| self.label(owner, action))
            .filter(|label| label != "unbound")
            .collect::<Vec<_>>();
        if labels.is_empty() {
            "unbound".to_owned()
        } else {
            labels.join("/")
        }
    }
    fn labels(&self, owner: Owner, variables_apply: bool) -> &HashMap<Action, Vec<String>> {
        let bindings = &self.owners[&owner];
        match &bindings.labels_without_variables {
            Some(labels) if !variables_apply => labels,
            _ => &bindings.labels,
        }
    }
}

/// The built-in control tables as they are written, one row per table for
/// its parents and one per entry, in declaration order, for the reference
/// dump: `TABLE | inherits | PARENTS`, and `TABLE | KEYS | STEPS`, with
/// `| when CONDITION` for an entry that has one.
#[cfg(test)]
pub(crate) fn table_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for declared in defaults::TABLES {
        let name = declared.id.name();
        let parents = declared
            .parents
            .iter()
            .map(|parent| parent.name())
            .collect::<Vec<_>>();
        rows.push(format!(
            "{name} | inherits | {}",
            if parents.is_empty() {
                "nothing".to_owned()
            } else {
                parents.join(", ")
            }
        ));
        for entry in declared.entries {
            let steps = match entry.action {
                None => "null".to_owned(),
                Some(first) => std::iter::once(first)
                    .chain(entry.then.iter().copied())
                    .map(Action::name)
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            let mut row = format!("{name} | {} | {steps}", entry.spelling);
            if let Some(condition) = entry.when {
                row.push_str(&format!(" | when {}", condition.name()));
            }
            rows.push(row);
        }
    }
    rows
}

/// Every single control key `candidates` bind, with the first step, under
/// every condition and with variables applying.
fn enumerate(candidates: &Candidates) -> Vec<(KeyStroke, Action)> {
    enumerate_codes_when(candidates, candidates.codes(), When::ALL)
}

/// `enumerate` over the keys of some key codes only, under `when`.
fn enumerate_codes_when(
    candidates: &Candidates,
    codes: impl IntoIterator<Item = KeyCode>,
    when: When,
) -> Vec<(KeyStroke, Action)> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for code in codes {
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).expect("six-bit modifiers");
            let key = control_key(KeyStroke::new(code, modifiers));
            if seen.insert(key)
                && let Some(action) = candidates
                    .single(key, when)
                    .and_then(|candidate| candidate.action)
            {
                found.push((key, action));
            }
        }
    }
    found
}

/// The hint labels of an owner's built-in tables: per action, the
/// spellings of its entries in label order (see "Labels").
fn built_in_labels(tables: &Tables, owner: Owner) -> HashMap<Action, Vec<String>> {
    let resolver = tables.resolver(owner);
    let mut labels: HashMap<Action, Vec<String>> = owner
        .actions()
        .iter()
        .map(|&action| (action, Vec::new()))
        .collect();
    let resolves = |key: KeyStroke, action| {
        resolver
            .resolve(control_key(key))
            .is_some_and(|decides| decides.action == Some(action))
    };
    for entry in resolver.entries_in_label_order() {
        let Some(action) = entry
            .action
            .filter(|_| entry.rest.is_empty() && entry.then.is_empty())
        else {
            continue;
        };
        // An entry is shown when the key it is written for does what it
        // says.
        let label = entry.label();
        if let Some(labels) = labels
            .get_mut(&action)
            .filter(|_| resolves(entry.key, action))
            && !labels.contains(&label)
        {
            labels.push(label);
        }
    }
    // A declared hint order replaces the search order, with the same test.
    for (&action, labels) in labels.iter_mut() {
        if let Some(spellings) = tables.hints(owner, action) {
            *labels = spellings
                .iter()
                .filter(|spelling| {
                    KeyStroke::parse(spelling).is_ok_and(|key| resolves(key, action))
                })
                .map(|spelling| (*spelling).to_owned())
                .collect();
        }
    }
    labels
}

impl OwnerBindings {
    /// An owner's bindings from its candidates and the labels of its
    /// built-in literal entries: a person's spellings first, every spelling
    /// listed only where its key does what it says, and the keys of the
    /// variable entries added.
    fn new(tables: &Tables, owner: Owner, candidates: Candidates, built_in: Labels) -> Self {
        let variables = candidates.all().any(|candidate| candidate.variable);
        let person = candidates
            .all()
            .any(|candidate| candidate.origin == Origin::Person);
        let configured = if person {
            configured(tables, owner, &candidates)
        } else {
            HashSet::new()
        };
        if !variables && !person {
            return Self {
                candidates: Arc::new(candidates),
                labels: built_in,
                labels_without_variables: None,
                configured,
            };
        }
        let labels = Arc::new(labels_in(&candidates, &built_in, When::ALL));
        // Without a person's entry, the labels without the variables are
        // the built-in tables' own.
        let labels_without_variables = variables.then(|| {
            if person {
                Arc::new(labels_in(&candidates, &built_in, When::WITHOUT_VARIABLES))
            } else {
                built_in.clone()
            }
        });
        Self {
            candidates: Arc::new(candidates),
            labels,
            labels_without_variables,
            configured,
        }
    }
}

/// What `explicitly_configured` reads for an owner: the actions a person's
/// entry runs, and those a person's `null` takes a key away from.
fn configured(tables: &Tables, owner: Owner, candidates: &Candidates) -> HashSet<Action> {
    let built_in = tables.resolver(owner);
    let mut configured = HashSet::new();
    for candidate in candidates
        .all()
        .filter(|candidate| candidate.origin == Origin::Person)
    {
        if candidate.action.is_some() {
            configured.extend(candidate.steps());
        } else if candidate.rest.is_empty()
            && let Some(action) = built_in
                .resolve(candidate.first.key)
                .and_then(|entry| entry.action)
        {
            configured.insert(action);
        }
    }
    configured
}

/// The hint labels of an owner under `when` (see "Labels").
fn labels_in(
    candidates: &Candidates,
    built_in: &HashMap<Action, Vec<String>>,
    when: When,
) -> HashMap<Action, Vec<String>> {
    let resolves_to = |source: &str, action| {
        KeyStroke::parse(source).is_ok_and(|key| {
            candidates
                .single(control_key(key), when)
                .is_some_and(|found| found.action == Some(action))
        })
    };
    let mut labels = built_in.clone();
    // A person's single keys come first, nearest table first.
    let mut person = candidates
        .all()
        .filter(|candidate| {
            candidate.origin == Origin::Person
                && !candidate.variable
                && candidate.rest.is_empty()
                && candidate.then.is_empty()
        })
        .filter_map(|candidate| Some((candidate.action?, candidate)))
        .collect::<Vec<_>>();
    // In the order written, nearest table first.
    person.sort_by_key(|(_, candidate)| match candidate.source {
        table::Source::Person(source) => source,
        _ => usize::MAX,
    });
    person.sort_by_key(|(_, candidate)| candidate.group().0);
    for (action, candidate) in person.into_iter().rev() {
        let label = candidate.label();
        let sources = labels.entry(action).or_default();
        if !sources.contains(&label) {
            sources.insert(0, label);
        }
    }
    for (&action, sources) in labels.iter_mut() {
        sources.retain(|source| resolves_to(source, action));
    }
    // A default spelling can stand for a legacy modifier family. If an
    // entry masks its usual spelling, advertise a surviving exact key
    // rather than claiming that the entire action is unbound.
    let unlisted = labels
        .iter()
        .filter(|(_, sources)| sources.is_empty())
        .map(|(action, _)| *action)
        .collect::<HashSet<_>>();
    if !unlisted.is_empty() {
        // Only the key codes of entries for those actions can hold one.
        let codes = candidates
            .all()
            .filter(|candidate| {
                candidate
                    .action
                    .is_some_and(|action| unlisted.contains(&action))
            })
            .map(|candidate| candidate.first.key.code)
            .collect::<HashSet<_>>();
        let keys = enumerate_codes_when(candidates, codes, when);
        for (&action, sources) in labels.iter_mut() {
            if sources.is_empty() {
                let mut alternatives = keys
                    .iter()
                    .filter(|(_, found)| *found == action)
                    .map(|(key, _)| key.label())
                    .filter(|label| resolves_to(label, action))
                    .collect::<Vec<_>>();
                alternatives.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
                if let Some(label) = alternatives.into_iter().next() {
                    sources.push(label);
                }
            }
        }
    }
    // The keys of the variable entries that decide them.
    if when.variables {
        let mut variables = candidates
            .all()
            .filter(|candidate| candidate.variable)
            .filter_map(|candidate| Some((candidate.action?, candidate)))
            .collect::<Vec<_>>();
        variables.sort_by_key(|(_, candidate)| candidate.group());
        for (action, candidate) in variables {
            let keys = candidate.keys().map(|key| key.key).collect::<Vec<_>>();
            let decides = matches!(
                candidates.resolve(&keys, when),
                Resolution::Bound(found) if found.variable && found.action == Some(action)
            );
            if !decides || !candidate.then.is_empty() {
                continue;
            }
            let label = candidate.label();
            let sources = labels.entry(action).or_default();
            if !sources.iter().any(|source| {
                KeySequence::parse(source).is_ok_and(|sequence| {
                    sequence
                        .as_slice()
                        .iter()
                        .map(|key| control_key(*key))
                        .eq(keys.iter().copied())
                })
            }) {
                sources.push(label);
            }
        }
    }
    labels
}

/// Every built-in variable entry an owner's chain declares that `keys`
/// leave out, until none breaks a rule; a person's entry that breaks one
/// is reported and taken out of `person`. Returns the variable whose keys
/// land on another entry's, which the caller drops.
#[cfg(test)]
fn settle(
    tables: &Tables,
    person: &table::PersonTables,
    keys: &table::VariableKeys,
    left_out: &mut HashSet<(Arc<str>, TableId)>,
    errors: &mut Vec<String>,
    advice: &mut Vec<String>,
) -> Option<VariableConflict> {
    let mut person = person.clone();
    settle_person(tables, &mut person, keys, left_out, errors, advice)
}

/// [`settle`], taking the person's entries that break a rule out of
/// `person` itself.
fn settle_person(
    tables: &Tables,
    person: &mut table::PersonTables,
    keys: &table::VariableKeys,
    left_out: &mut HashSet<(Arc<str>, TableId)>,
    errors: &mut Vec<String>,
    advice: &mut Vec<String>,
) -> Option<VariableConflict> {
    // Each pass checks every owner once and settles everything it found:
    // first the person's entries blamed, all of them, then the built-in
    // variable entries. Taking entries out only reveals built-in entries,
    // which stand on their own, so a few passes settle any configuration.
    for _ in 0..SETTLE_PASSES {
        let mut blamed: Vec<(usize, Owner, table::Failure)> = Vec::new();
        let mut variables: Vec<(Owner, table::Failure)> = Vec::new();
        for owner in Owner::ALL {
            let candidates = Candidates::build(tables, person, owner, keys, left_out);
            for failure in candidates.failures(owner) {
                // The person's latest entry among those blamed goes.
                let source = failure
                    .sources
                    .iter()
                    .filter_map(|source| match source {
                        table::Source::Person(source) => Some(*source),
                        _ => None,
                    })
                    .max();
                match source {
                    Some(source) => {
                        if !blamed.iter().any(|(blamed, ..)| *blamed == source) {
                            blamed.push((source, owner, failure));
                        }
                    }
                    None => variables.push((owner, failure)),
                }
            }
        }
        if !blamed.is_empty() {
            blamed.sort_by_key(|(source, ..)| *source);
            for (source, owner, failure) in blamed {
                let (table, spelling) = person.sources[source].clone();
                let control = if table.name() == owner.table_name() {
                    String::new()
                } else {
                    format!("in {}, ", owner.table_name())
                };
                errors.push(format!(
                    "{}: {control}{}",
                    super::table_section::key_path(table.name(), &spelling),
                    failure.reason
                ));
                person.remove(source);
            }
            continue;
        }
        if variables.is_empty() {
            return None;
        }
        let mut settled = false;
        for (owner, failure) in variables {
            let variable = failure.sources.iter().find_map(|source| match source {
                table::Source::Variable(name, table) => Some((name.clone(), *table)),
                _ => None,
            });
            let Some((name, table)) = variable else {
                // Built-in entries alone always stand; nothing to take out.
                errors.push(format!(
                    "control tables could not be checked: {}: {failure}",
                    owner.name()
                ));
                return None;
            };
            if left_out.contains(&(name.clone(), table)) {
                continue;
            }
            let spelled = keys
                .get(&name)
                .map(|keys| {
                    keys.iter()
                        .map(|key| key.label())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            if failure.conflict {
                return Some(VariableConflict {
                    reason: format!(
                        "{name} in control table {} would be {spelled}, where {}",
                        table.name(),
                        failure.reason
                    ),
                    name,
                });
            }
            left_out.insert((name.clone(), table));
            settled = true;
            // The person's own entry for the same keys in that table, one
            // that still stands, says what is wanted there.
            let written = keys
                .get(&name)
                .is_some_and(|keys| person.writes(table, &name, keys));
            if !written {
                let control = if table.name() == owner.table_name() {
                    String::new()
                } else {
                    format!("in {}, ", owner.table_name())
                };
                advice.push(format!(
                    "{name} in control table {} would be {spelled}: {control}{}; the entry was left out. \
                     Write {name}: null in {} to leave it out yourself, or bind another key there",
                    table.name(),
                    failure.reason,
                    super::table_section::keys_path(table.name())
                ));
            }
        }
        if !settled {
            return None;
        }
    }
    errors.push(format!(
        "control tables rejected: not settled after {SETTLE_PASSES} passes; your control table entries were left out and the built-in entries were kept"
    ));
    *person = table::PersonTables::default();
    None
}

/// At most this many passes settle a person's control tables; see
/// [`settle_person`].
const SETTLE_PASSES: usize = 8;

/// One line of advice per entry of the person's in a parent table that a
/// built-in entry of a table inheriting it decides instead, naming those
/// tables, as the editing tables report a person's key the preset hides.
fn hidden_by_children(
    tables: &Tables,
    person: &table::PersonTables,
    keys: &table::VariableKeys,
    left_out: &HashSet<(Arc<str>, TableId)>,
) -> Vec<String> {
    let mut hidden = std::collections::BTreeMap::<usize, std::collections::BTreeSet<&str>>::new();
    for owner in Owner::ALL {
        let chain = tables.chain(owner);
        for (source, depth) in
            Candidates::build(tables, person, owner, keys, left_out).hidden_person_entries()
        {
            hidden
                .entry(source)
                .or_default()
                .insert(chain[usize::from(depth)].name());
        }
    }
    hidden
        .into_iter()
        .map(|(source, children)| {
            let (table, spelling) = &person.sources[source];
            let children = children.into_iter().collect::<Vec<_>>();
            let shown = match children.as_slice() {
                [one] => (*one).to_owned(),
                [rest @ .., last] if children.len() <= 3 => {
                    format!("{} and {last}", rest.join(", "))
                }
                _ => format!(
                    "{} and {} more tables",
                    children[..2].join(", "),
                    children.len() - 2
                ),
            };
            format!(
                "{}: the built-in entry for these keys in {shown} comes first there; \
                 to change the key there, write it in that table",
                super::table_section::key_path(table.name(), spelling)
            )
        })
        .collect()
}

/// The keys of the variables the entries in effect are spelled with alone.
fn variable_keys(
    variables: &super::variables::Variables,
    person: &table::PersonTables,
) -> table::VariableKeys {
    let mut names = TABLES
        .variable_names()
        .map(Arc::from)
        .collect::<HashSet<Arc<str>>>();
    names.extend(
        person
            .variable_entries()
            .map(|(_, entry)| entry.variable.clone()),
    );
    names
        .into_iter()
        .filter_map(|name| {
            let keys = variables.get(&name)?.keys.as_slice().into();
            Some((name, keys))
        })
        .collect()
}

/// The control tables a configuration writes, `key-tables.TABLE.bind` for a
/// control table (`CONTROL_TABLES` under `keys` holds them), over the
/// built-in ones, with the variables in effect. A mistake leaves out the
/// entry, or the table, it is in; `Err` is a variable that lands on keys
/// another entry of a built-in table is written for.
pub(crate) fn compile(
    section: Option<&Value>,
    variables: &super::variables::Variables,
) -> Result<Compiled, VariableConflict> {
    let mut errors = Vec::new();
    let mut advice = Vec::new();
    let mut person = parse::tables(section, variables, &mut errors, &mut advice);
    let keys = variable_keys(variables, &person);
    if person.is_empty()
        && person.titles.is_empty()
        && keys == table::leader_keys(KeyStroke::char(' '))
    {
        return Ok(Compiled {
            bindings: Bindings::default(),
            errors,
            advice,
        });
    }
    let mut left_out = HashSet::new();
    if let Some(conflict) = settle_person(
        &TABLES,
        &mut person,
        &keys,
        &mut left_out,
        &mut errors,
        &mut advice,
    ) {
        return Err(conflict);
    }
    advice.extend(hidden_by_children(&TABLES, &person, &keys, &left_out));
    let bindings = Bindings::build(&TABLES, &person, &keys, &left_out, |owner| {
        Bindings::built_in().owners[&owner].labels.clone()
    });
    Ok(Compiled {
        bindings,
        errors,
        advice,
    })
}

mod export;
mod parse;
