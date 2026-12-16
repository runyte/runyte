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
//! - **Variables.** An entry may be spelled with a key variable. `Leader` is
//!   the only one; its key is supplied when an owner's candidates are built
//!   (`keymap.leader()`). The tables that had the 0.5 leader role declare
//!   `Leader: cancel`, unconditional in the menus, the list menus, the two
//!   questions and `provider-overwrite`, and with `input-empty` in the
//!   pickers, the confirmations and the plugin manager's return; the
//!   executors supply `input-empty` from the picker's query and from
//!   `App::space_dismisses_input_overlay`, as 0.5 did. A table drops an
//!   inherited variable entry with `Leader: null` (`session-picker`,
//!   `plugin-picker`, `plugin-confirmation`, decision D25); unlike a literal
//!   `null` this removes the inherited entry and leaves the key to the
//!   literal entries.
//! - **Precedence.** The search runs three tiers in order, each own before
//!   inherited and exact before `Any-`: a person's entries; then entries
//!   spelled with a variable; then built-in literal entries. So an entry
//!   spelled with a variable, or a person's entry, wins over every built-in
//!   literal entry for its key, whatever table that entry is in; this is the
//!   0.5 leader precedence, now a rule of the search rather than a pass over
//!   its result. A variable entry may be declared *yielding*: it then applies
//!   only where the rest of the search finds no entry written for its key.
//!   `provider-overwrite`'s `Leader` yields, so an `Enter` leader still
//!   accepts there (plain `Enter` is the written key of `confirmation`'s
//!   `Any-Enter: accept`) while a `Shift-Enter` leader cancels. The plan's
//!   design for stage 5i refuses a variable that lands on another action's
//!   key as a conflict instead; until then this rule keeps 0.5's results.
//! - **Origin.** Every entry is built in or a person's. Built-in entries are
//!   declared in `defaults.rs`, belong to the editor and exist under
//!   `keys.preset: null`; entries spelled with a variable are built in. A
//!   person's entries come from `keys.ui` and are compiled into the owner's
//!   candidates with origin `Person`: a listed action replaces that action's
//!   built-in entries for that owner (`[]` removes them). A replaced
//!   literal entry stops the search where it would have decided a key, so
//!   the keys it resolved stay unbound rather than uncovering what they
//!   shadowed; a replaced variable entry is left out, which gives back what
//!   the leader covered. A person's key is exact. It takes precedence over a
//!   built-in `Any-` entry that reaches the key only through modifiers it
//!   ignores (`Ctrl-Enter` against `Any-Enter`, D26), and overlaps,
//!   rejecting that owner's lists, where it equals a built-in exact entry,
//!   the written form of an `Any-` entry (`Enter`), a non-yielding variable
//!   entry's key or another of the person's keys. A person's key never
//!   changes what any other key does, so a list cannot widen an approval
//!   beyond the keys it names. `explicitly_configured` says whether a person
//!   replaced an action; the resolved entry carries its origin.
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
//!     (`Owner::takes_text`) no literal entry uses a key that types a
//!     character there (`Owner::structural`), at any position; the only
//!     character-key entry allowed is a single-key entry spelled with a
//!     variable, the leader under `input-empty`. Elsewhere no key of a
//!     sequence is a choice key;
//!   - no sequence starts with the key of a variable entry, which would hide
//!     it;
//!   - an approving action (`Owner::approves`) may only be a first step.
//! - **Labels.** Hints list, per action, the spellings of the single-key,
//!   single-step entries without `Any-`, in the order of the first table in
//!   the owner's chain that declares a hint order for that action, and
//!   otherwise in search order (the owner's table, then its parents, each
//!   table's entries in declaration order). A spelling is listed when the key
//!   it names resolves to that action. So hint order no longer depends on
//!   which table an entry is declared in, and no entry exists only to place
//!   or hide a hint. A variable entry adds the variable's key to its action's
//!   list and removes the spellings it hides; labels are computed with
//!   variables applying and with them switched off.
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

use crate::input::{KeyCode, KeyStroke, Modifiers};
#[cfg(test)]
pub(crate) use defaults::{Decl, TableId};
use serde_yaml::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};
use table::{Candidates, PersonKey, Tables, When, control_key};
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
        matches!(
            self,
            Self::GrammarPrefix
                | Self::CharacterInput
                | Self::KeyHints
                | Self::ContextLauncher
                | Self::MacroReplay
                | Self::Completion
                | Self::Hover
                | Self::MergeAcknowledgment
                | Self::MergePrefix
                | Self::NativeWindow
                | Self::NativePreview
        )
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
    /// confirmation. A key whose entry of one key runs one is an option
    /// key (`Bindings::option_key`): validation keeps it out of every
    /// sequence, and one read after a prefix it does not continue is read
    /// alone.
    pub(crate) fn option_actions(self) -> &'static [Action] {
        match self {
            Self::TreeDelete => &[Action::Yes, Action::No],
            Self::FilesystemConfirmation => &[Action::AcceptPermanent],
            _ => &[],
        }
    }
    /// Whether this action approves a decision in this control: it commits
    /// a confirmation, a provider or plugin decision, a context grant, or a
    /// prompt's physical handoff. Such an action may only be a binding's
    /// first step, and ends the binding. An armed menu's accept approves
    /// only while the menu is armed (`approves_when_armed`).
    pub(crate) fn approves(self, action: Action) -> bool {
        matches!(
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
            Self::ContextActions | Self::PathActions | Self::ProgramActions => {
                &[Next, Previous, Accept, Cancel]
            }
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
            Self::ContextReview => {
                key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char('x' | 'r' | 'n' | '1' | '2'))
            }
            Self::ContextActions => {
                key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char(c) if c.is_ascii_alphabetic() && !matches!(c, 'j' | 'k'))
            }
            // This menu historically matches its choice character regardless
            // of modifiers. Preserve that broader structural input policy.
            Self::PathActions => matches!(key.code, KeyCode::Char('r' | 's')),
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
}

impl Action {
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
            Self::HalfPageUp => "half-page-up",
            Self::HalfPageDown => "half-page-down",
        }
    }
}

/// What a control key resolves to for one owner, for tests that compare the
/// model with the 0.5 defaults.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Resolved {
    action: Action,
    origin: Origin,
    /// The entry ignores modifiers beyond the ones it requires.
    any: bool,
    /// The key is the one the entry is written for: an exact entry's key,
    /// or an `Any-` entry with only its required modifiers.
    written: bool,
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
    /// Actions whose built-in entries a person's list replaced.
    configured: HashSet<Action>,
}

#[derive(Clone, Debug)]
pub struct Bindings {
    owners: HashMap<Owner, OwnerBindings>,
    window: OnceLock<super::native_window::Bindings>,
}

impl Default for Bindings {
    fn default() -> Self {
        static DEFAULTS: LazyLock<Bindings> =
            LazyLock::new(|| Bindings::with_leader(KeyStroke::char(' ')));
        DEFAULTS.clone()
    }
}

/// A person's `keys.ui` lists for one owner, as canonical keys.
type Assignments = HashMap<Action, Vec<KeyStroke>>;

impl Bindings {
    /// The built-in tables resolved for every owner, without the leader.
    fn built_in() -> &'static Self {
        static DEFAULTS: LazyLock<Bindings> =
            LazyLock::new(|| Bindings::from_tables(&TABLES, None));
        &DEFAULTS
    }

    fn with_leader(leader: KeyStroke) -> Self {
        let built_in = Self::built_in();
        Self::build(
            &TABLES,
            Some(leader),
            |owner| built_in.owners[&owner].labels.clone(),
            None,
        )
    }

    /// `with_leader`, with every owner checked under `leader`, as a
    /// configured leader needs: the built-in tables are checked only with
    /// `Space` when they are built.
    fn with_leader_checked(leader: KeyStroke, errors: &mut Vec<String>) -> Self {
        let built_in = Self::built_in();
        Self::build(
            &TABLES,
            Some(leader),
            |owner| built_in.owners[&owner].labels.clone(),
            Some(errors),
        )
    }

    /// Every owner of `tables` with `leader` as the key of `Leader`.
    fn from_tables(tables: &Tables, leader: Option<KeyStroke>) -> Self {
        Self::build(
            tables,
            leader,
            |owner| Arc::new(built_in_labels(tables, owner)),
            None,
        )
    }

    /// Every owner of `tables`. With `errors`, an owner whose entries break a
    /// rule under `leader` (the leader on the first key of one of its
    /// sequences) is reported and keeps its entries without the leader's,
    /// so a mistake never stops startup.
    fn build(
        tables: &Tables,
        leader: Option<KeyStroke>,
        labels: impl Fn(Owner) -> Labels,
        mut errors: Option<&mut Vec<String>>,
    ) -> Self {
        let mut owners = HashMap::new();
        for owner in Owner::ALL {
            let mut owner_leader = leader;
            let mut candidates = Candidates::build(tables, owner, leader, &[], &HashSet::new());
            if let (Some(errors), Some(key)) = (errors.as_deref_mut(), leader)
                && let Err(error) = candidates.check(owner)
            {
                errors.push(format!(
                    "ui.{}: the leader {} cannot apply here: {error}; the leader does not cancel there",
                    owner.name(),
                    key.label()
                ));
                owner_leader = None;
                candidates = Candidates::build(tables, owner, None, &[], &HashSet::new());
            }
            owners.insert(
                owner,
                OwnerBindings::new(candidates, labels(owner), owner_leader, HashSet::new()),
            );
        }
        Bindings {
            owners,
            window: OnceLock::new(),
        }
    }

    /// The built-in tables with some tables' entries replaced, checked with
    /// `Space` as built-in tables are, then built under `leader` as a
    /// configured leader is, reporting into `errors`.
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

    /// `for_tables`, checked under `leader` as a configured leader is.
    #[cfg(test)]
    pub(crate) fn for_tables_checked(
        tables: &Tables,
        leader: KeyStroke,
        errors: &mut Vec<String>,
    ) -> Self {
        Self::build(
            tables,
            Some(leader),
            |owner| Arc::new(built_in_labels(tables, owner)),
            Some(errors),
        )
    }

    /// Bindings over test tables: the seam through which tests give a
    /// control sequences, steps and conditions.
    #[cfg(test)]
    pub(crate) fn for_tables(tables: &Tables, leader: KeyStroke) -> Self {
        Self::from_tables(tables, Some(leader))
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

    pub(super) fn export(&self) -> Value {
        let mut owners = std::collections::BTreeMap::new();
        for (&owner, bindings) in &self.owners {
            let mut actions = std::collections::BTreeMap::new();
            for action in &bindings.configured {
                let mut labels = bindings.labels.get(action).cloned().unwrap_or_default();
                labels.sort();
                actions.insert(action.name(), labels);
            }
            if !actions.is_empty() {
                owners.insert(owner.name(), actions);
            }
        }
        serde_yaml::to_value(owners).expect("string mappings")
    }

    /// Whether a person's `keys.ui` list replaced this action's built-in
    /// entries, including with an empty list.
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

    /// The 0.5 view of the leader: with its entries applying, or with them
    /// switched off as a whole. Tests only: the editor evaluates conditions
    /// (`App::control_lookup`).
    #[cfg(test)]
    pub fn lookup_with_leader(
        &self,
        owner: Owner,
        key: KeyStroke,
        leader_active: bool,
    ) -> Option<Action> {
        self.single(owner, key, Self::leader_view(leader_active))
            .and_then(|candidate| candidate.action)
    }

    #[cfg(test)]
    fn leader_view(leader_active: bool) -> When {
        if leader_active {
            When::ALL
        } else {
            When::WITHOUT_VARIABLES
        }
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

    #[cfg(test)]
    fn resolved(&self, owner: Owner, key: KeyStroke) -> Option<Resolved> {
        let key = control_key(key);
        self.single(owner, key, When::ALL)
            .map(|candidate| Resolved {
                action: candidate.action.expect("a deciding entry has an action"),
                origin: candidate.origin,
                any: candidate.first.any,
                written: candidate.first.written(key),
            })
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
        self.label_with_leader(owner, action, true)
    }
    /// Compact titles name a bounded subset of effective aliases; the full
    /// action legend can still use `label` to show every authored spelling.
    pub fn compact_label(&self, owner: Owner, action: Action, aliases: usize) -> String {
        self.compact_label_with_leader(owner, action, aliases, true)
    }
    pub fn compact_label_with_leader(
        &self,
        owner: Owner,
        action: Action,
        aliases: usize,
        leader_active: bool,
    ) -> String {
        self.labels(owner, leader_active)
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(
                || "unbound".into(),
                |keys| keys[..keys.len().min(aliases.max(1))].join("/"),
            )
    }
    pub fn label_with_leader(&self, owner: Owner, action: Action, leader_active: bool) -> String {
        self.labels(owner, leader_active)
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
    fn labels(&self, owner: Owner, leader_active: bool) -> &HashMap<Action, Vec<String>> {
        let bindings = &self.owners[&owner];
        match &bindings.labels_without_variables {
            Some(labels) if !leader_active => labels,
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
            if entry.yields {
                row.push_str(" | yields to an entry written for its key");
            }
            rows.push(row);
        }
    }
    rows
}

/// Every single control key `candidates` bind, with the first step, under
/// every condition and with variables applying.
fn enumerate(candidates: &Candidates) -> Vec<(KeyStroke, Action)> {
    enumerate_codes(candidates, candidates.codes())
}

/// `enumerate` over the keys of some key codes only.
fn enumerate_codes(
    candidates: &Candidates,
    codes: impl IntoIterator<Item = KeyCode>,
) -> Vec<(KeyStroke, Action)> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for code in codes {
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).expect("six-bit modifiers");
            let key = control_key(KeyStroke::new(code, modifiers));
            if seen.insert(key)
                && let Some(action) = candidates
                    .single(key, When::ALL)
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
    /// literal entries, with the labels the leader's entry changes.
    fn new(
        candidates: Candidates,
        labels: Labels,
        leader: Option<KeyStroke>,
        configured: HashSet<Action>,
    ) -> Self {
        let leader_key = leader.map(control_key);
        let applies = leader_key.and_then(|key| {
            candidates
                .single(key, When::ALL)
                .filter(|candidate| candidate.variable)
                .and_then(|candidate| Some((key, candidate.action?)))
        });
        let Some((leader_key, leader_action)) = applies else {
            return Self {
                candidates: Arc::new(candidates),
                labels,
                labels_without_variables: None,
                configured,
            };
        };
        let leader = leader.expect("a leader key");
        let without = labels.clone();
        let mut labels = (*labels).clone();
        let resolves_to = |source: &str, action| {
            KeyStroke::parse(source).is_ok_and(|key| {
                candidates
                    .single(control_key(key), When::ALL)
                    .is_some_and(|found| found.action == Some(action))
            })
        };
        for (&action, sources) in labels.iter_mut() {
            sources.retain(|source| resolves_to(source, action));
        }
        // A default spelling can stand for a legacy modifier family. If
        // the leader masks its usual spelling, advertise a surviving exact
        // key rather than claiming that the entire action is unbound.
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
            let keys = enumerate_codes(&candidates, codes);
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
        let sources = labels.entry(leader_action).or_default();
        if !sources
            .iter()
            .any(|source| KeyStroke::parse(source).is_ok_and(|key| control_key(key) == leader_key))
        {
            sources.push(leader.canonical_for_binding().label());
        }
        Self {
            candidates: Arc::new(candidates),
            labels: Arc::new(labels),
            labels_without_variables: Some(without),
            configured,
        }
    }

    /// The owner's bindings with a person's lists and the leader applied.
    fn compile(
        owner: Owner,
        assignments: &Assignments,
        leader: KeyStroke,
    ) -> Result<OwnerBindings, String> {
        let replaced = assignments.keys().copied().collect::<HashSet<_>>();
        // What the built-in literal entries decide once the replaced
        // actions' entries stop the search.
        let built_in = Candidates::build(&TABLES, owner, None, &[], &replaced);
        let leader_entry = TABLES
            .variable(owner, table::Variable::Leader)
            .and_then(|(_, entry)| Some((entry.action?, entry.yields)))
            .filter(|(action, _)| !replaced.contains(action));
        if let Some((_, yields)) = leader_entry
            && !yields
            && assignments.values().any(|keys| {
                keys.iter()
                    .any(|key| control_key(*key) == control_key(leader))
            })
        {
            return Err("overlapping action bindings".into());
        }
        let mut person = Vec::new();
        let mut taken = HashSet::new();
        for (&action, keys) in assignments {
            for &key in keys {
                let key = control_key(key);
                // A person's key is exact, and an exact entry wins over an
                // `Any-` entry that reaches the key only through modifiers
                // it ignores. It overlaps a built-in exact entry, the written
                // form of an `Any-` entry, and another of the person's keys.
                if !taken.insert(key)
                    || built_in
                        .single(key, When::ALL)
                        .is_some_and(|found| found.first.written(key))
                {
                    return Err("overlapping action bindings".into());
                }
                person.push(PersonKey { key, action });
            }
        }
        let mut labels = (*Bindings::built_in().owners[&owner].labels).clone();
        for (&action, keys) in assignments {
            labels.insert(action, keys.iter().map(|key| key.label()).collect());
        }
        let candidates = Candidates::build(&TABLES, owner, Some(leader), &person, &replaced);
        candidates.check(owner)?;
        Ok(OwnerBindings::new(
            candidates,
            Arc::new(labels),
            Some(leader),
            replaced,
        ))
    }
}

pub(super) fn compile(
    section: Option<&Value>,
    leader: KeyStroke,
    errors: &mut Vec<String>,
) -> Bindings {
    let mut result = if leader == KeyStroke::char(' ') {
        Bindings::default()
    } else {
        Bindings::with_leader_checked(leader, errors)
    };
    let Some(section) = section else {
        return result;
    };
    result.window = OnceLock::new();
    let Some(owners) = section.as_mapping() else {
        errors.push("ui rejected: expected owner mappings".into());
        return result;
    };
    if owners.len() > 64 {
        errors.push("ui rejected: too many owners".into());
        return result;
    }
    for (name, mapping) in owners {
        let Some(owner) = Owner::ALL
            .into_iter()
            .find(|owner| Some(owner.name()) == name.as_str())
        else {
            errors.push("ui rejected: unknown owner".into());
            continue;
        };
        let parsed = (|| -> Result<OwnerBindings, String> {
            let mapping = mapping.as_mapping().ok_or("expected action mappings")?;
            if mapping.len() > owner.actions().len() {
                return Err("too many actions".into());
            }
            let mut assignments = HashMap::new();
            for (name, value) in mapping {
                let action = owner
                    .actions()
                    .iter()
                    .copied()
                    .find(|a| Some(a.name()) == name.as_str())
                    .ok_or("unknown action")?;
                let keys = value
                    .as_sequence()
                    .ok_or("expected a list of keys; use [] to unbind")?;
                if keys.len() > 32 {
                    return Err("at most 32 keys per action".into());
                }
                let mut parsed = Vec::new();
                for key in keys {
                    let source = key.as_str().ok_or("keys must be strings")?;
                    if source.len() > 64 {
                        return Err("key spelling exceeds 64 bytes".into());
                    }
                    let key = KeyStroke::parse(source)?.canonical_for_binding();
                    if owner.structural(key) {
                        return Err("key belongs to structural text or a menu choice".into());
                    }
                    // `Shift-Tab` and `BackTab` are one key.
                    if parsed
                        .iter()
                        .any(|parsed| control_key(*parsed) == control_key(key))
                    {
                        return Err("duplicate normalized key".into());
                    }
                    parsed.push(key);
                }
                assignments.insert(action, parsed);
            }
            OwnerBindings::compile(owner, &assignments, leader)
        })();
        match parsed {
            Ok(candidate) => {
                result.owners.insert(owner, candidate);
            }
            Err(error) => errors.push(format!(
                "ui.{} rejected: {error}; defaults retained",
                owner.name()
            )),
        }
    }
    result
}
