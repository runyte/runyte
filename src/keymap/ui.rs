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
//! - **Resolution.** Depth comes before rank: every entry of a table that
//!   matches the key is tried before any entry of its parents. Within one
//!   table an exact entry wins over an `Any-` entry for the same key, and
//!   among `Any-` entries the one with more required modifiers wins. So a
//!   child's `Any-` entry, or its `null` on an `Any-` spelling, stops a
//!   parent's exact entry for the same key: `finder`'s `Any-Tab: null`
//!   would stop `picker`'s exact `Tab: toggle-mode`, which is why `finder`
//!   restates `Tab: toggle-mode` beside it. The order keeps a table's
//!   meaning in the table: whatever a leaf says about a key is final, and a
//!   parent cannot reach past it with a more specific spelling. It is also
//!   the order editing tables use. Two entries of one
//!   table that would still tie for different actions make the table
//!   invalid; the built-in tables are checked when they are built and by a
//!   test.
//! - **Inheritance.** A table lists parent tables, searched after its own
//!   entries, depth first and in order. A table that reaches another by two
//!   paths, or itself, is refused: no built-in table has a diamond, and depth
//!   first order would make such a table's position surprising. The task
//!   that adds a person's control tables must keep that check or define an
//!   order. The shared parents are `navigation`, `menu`, `prompt`, `picker`,
//!   `confirmation` and `pane-preview`. Several owners may share one table.
//!   An entry whose action the owner does not have is skipped and the search
//!   continues; a `null` entry matches and stops it, so the key does nothing
//!   there.
//! - **Origin.** Every entry is built in or a person's. Built-in entries are
//!   declared in `defaults.rs`, belong to the editor and exist under
//!   `keys.preset: null`. A person's entries come from `keys.ui`: a listed
//!   action replaces that action's built-in entries for that owner (`[]`
//!   removes them), and the keys those entries resolved stay unbound rather
//!   than uncovering what they shadowed. A person's key is exact. It takes
//!   precedence over a built-in `Any-` entry that reaches the key only
//!   through modifiers it ignores (`Ctrl-Enter` against `Any-Enter`), and
//!   overlaps, rejecting that owner's lists, where it equals a built-in exact
//!   entry, the written form of an `Any-` entry (`Enter`), the leader or
//!   another of the person's keys. A person's key never changes what any
//!   other key does, so a list cannot widen an approval beyond the keys it
//!   names. `explicitly_configured` says whether a person replaced an
//!   action; the resolved entry carries its origin. In the
//!   owners for which `Owner::raw_defaults` holds, a built-in exact entry on a
//!   character key does not ignore Shift, as in 0.5.
//! - **The leader.** A table may declare a leader placeholder entry with a
//!   condition (`table::LeaderCondition`); a child inherits it or stops it
//!   with `null`. Until the leader becomes an ordinary key variable it keeps
//!   its 0.5 precedence: at the leader key it overrides every other entry,
//!   except where it yields to an action already bound there
//!   (`provider-overwrite` keeps `accept`). A person's list for the leader
//!   entry's action removes it. The caller evaluates the condition and passes
//!   it to `lookup_with_leader`.
//! - **Labels.** Hints list, per action, the spellings of the entries in
//!   search order (the owner's table, then its parents), each table's entries
//!   in declaration order, without `Any-`. An entry is listed when it is
//!   advertised and the key it is written for resolves to an advertised entry
//!   with the same action. Hint order is therefore coupled to declaration
//!   order: some tables restate a parent's entry only to place it, and
//!   `quiet` entries hide a spelling. `defaults.rs` lists every such entry in
//!   one comment so that a later stage can replace the coupling.
//!
//! # Cost
//!
//! The tables are resolved once per owner over every modifier combination of
//! every key code they name, into one map from control key to resolved entry,
//! as the 0.5 defaults were. A lookup canonicalises the key and probes that
//! map once.

mod confirmation;
mod context_review;
mod defaults;
mod grammar;
mod table;
pub(crate) use context_review::Route as ContextReviewRoute;
mod merge;
mod picker;
pub(crate) use merge::Input as MergeInput;
#[cfg(test)]
pub(crate) mod legacy;
mod prompt;
mod session_navigation;

use crate::input::{KeyCode, KeyStroke, Modifiers};
use serde_yaml::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};
pub(crate) use table::Origin;
use table::{LeaderEntry, Tables, control_key};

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
    pub fn is_picker(self) -> bool {
        matches!(self, Self::FilePicker | Self::Finder)
    }
    pub fn is_prompt(self) -> bool {
        matches!(
            self,
            Self::CommandPrompt | Self::TextPrompt | Self::PathPrompt | Self::ProgramPrompt
        )
    }
    /// Used by the 0.5 oracle in tests.
    #[cfg(test)]
    pub(crate) fn is_provider(self) -> bool {
        matches!(self, Self::ProviderReload | Self::ProviderOverwrite)
    }
    /// Used by the 0.5 oracle in tests.
    #[cfg(test)]
    pub(crate) fn is_plugin_input(self) -> bool {
        matches!(
            self,
            Self::PluginConfirmation
                | Self::PluginPicker
                | Self::PluginForm
                | Self::PluginChoice
                | Self::PluginPathCompletion
        )
    }
    /// Whether an entry for this action applies to this owner. `pane-move`
    /// shares `pane-preview` with `pane-resize` and resolves every action of
    /// that table, as in 0.5; its executor ignores the ones it does not use.
    fn resolves(self, action: Action) -> bool {
        self.actions().contains(&action)
            || (self == Self::PaneMove && Self::PaneResize.actions().contains(&action))
    }
    /// Owners whose built-in exact entries on character keys do not ignore
    /// Shift, as in 0.5: `Shift-Ctrl-c` does not stop a macro, `Shift-Ctrl-n`
    /// does not scroll key hints and `Shift-Space` does not toggle a plugin
    /// choice. A person's entries and the leader ignore Shift there as
    /// everywhere else. The provider and the other plugin owners had the rule
    /// too; since their keys are inherited `Any-` entries it would change no
    /// result there, and `provider-reload` shares `menu`'s `j` and `k` with
    /// `list-close`, which never had it.
    fn raw_defaults(self) -> bool {
        matches!(
            self,
            Self::PluginChoice | Self::MacroReplay | Self::KeyHints
        )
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
            Self::FilesystemConfirmation => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || key.code == KeyCode::Char('P') && key.modifiers.is_empty()
            }
            Self::TreeDestination => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || matches!(key.code, KeyCode::Char('0'..='9')) && key.modifiers.is_empty()
            }
            Self::TreeDelete => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || matches!(key.code, KeyCode::Char('y' | 'Y' | 'n' | 'N'))
                        && key.canonical_for_binding().modifiers.is_empty()
            }
            Self::Confirmation | Self::StashConfirmation => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
            }
            Self::SessionActions => matches!(key.code, KeyCode::Char(c) if c.is_control()),
            Self::FilePicker | Self::Finder | Self::PluginManagerActions => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || matches!(key.code, KeyCode::Char(_))
                        && !key
                            .modifiers
                            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
            }
            Self::CommandPrompt
            | Self::TextPrompt
            | Self::PathPrompt
            | Self::ProgramPrompt
            | Self::SessionDirectory
            | Self::SessionInventory
            | Self::TextConfirmation => {
                matches!(key.code, KeyCode::Char(c) if c.is_control())
                    || matches!(key.code, KeyCode::Char(_))
                        && !key
                            .modifiers
                            .intersects(Modifiers::CONTROL | Modifiers::ALT)
            }
        }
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

/// What a control key resolves to for one owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Resolved {
    action: Action,
    origin: Origin,
    /// The entry ignores modifiers beyond the ones it requires.
    any: bool,
    /// The key is the one the entry is written for: an exact entry's key,
    /// or an `Any-` entry with only its required modifiers. A person's key
    /// takes precedence over a built-in entry everywhere else.
    written: bool,
    /// The entry is the leader placeholder.
    leader: bool,
}

impl Resolved {
    /// Whether this entry decides the stroke as it was pressed, not only its
    /// control key.
    fn accepts(self, owner: Owner, key: KeyStroke) -> bool {
        !(owner.raw_defaults()
            && self.origin == Origin::BuiltIn
            && !self.leader
            && !self.any
            && key != key.canonical_for_binding())
    }
}

#[derive(Clone, Debug, Default)]
struct OwnerBindings {
    /// Every control key the owner binds, resolved once.
    keys: Arc<HashMap<KeyStroke, Resolved>>,
    labels: Arc<HashMap<Action, Vec<String>>>,
    /// Actions whose built-in entries a person's list replaced.
    configured: HashSet<Action>,
    without_leader: Option<Box<OwnerBindings>>,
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
        static DEFAULTS: LazyLock<Bindings> = LazyLock::new(|| Bindings {
            owners: Owner::ALL
                .into_iter()
                .map(|owner| (owner, OwnerBindings::built_in(&TABLES, owner)))
                .collect(),
            window: OnceLock::new(),
        });
        &DEFAULTS
    }

    fn with_leader(leader: KeyStroke) -> Self {
        let mut defaults = Self::built_in().clone();
        for (&owner, bindings) in &mut defaults.owners {
            if let Some(entry) = TABLES.leader(owner) {
                bindings.add_leader(entry, leader);
            }
        }
        defaults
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
    pub fn lookup(&self, owner: Owner, key: KeyStroke) -> Option<Action> {
        self.lookup_with_leader(owner, key, true)
    }
    pub fn lookup_with_leader(
        &self,
        owner: Owner,
        key: KeyStroke,
        leader_active: bool,
    ) -> Option<Action> {
        self.resolve(owner, key, leader_active)
            .map(|resolved| resolved.action)
    }
    /// The action and the origin of the entry that decides `key`.
    pub(crate) fn lookup_entry(&self, owner: Owner, key: KeyStroke) -> Option<(Action, Origin)> {
        self.resolve(owner, key, true)
            .map(|resolved| (resolved.action, resolved.origin))
    }
    fn resolve(&self, owner: Owner, key: KeyStroke, leader_active: bool) -> Option<Resolved> {
        let resolved = *self
            .owner_bindings(owner, leader_active)
            .keys
            .get(&control_key(key))?;
        resolved.accepts(owner, key).then_some(resolved)
    }
    /// Whether the entry that decides `key` also ignores modifiers it does
    /// not require, so that `key` with Shift added is the same entry.
    pub(crate) fn ignores_extra_modifiers(&self, owner: Owner, key: KeyStroke) -> bool {
        self.owners[&owner]
            .keys
            .get(&control_key(key))
            .is_some_and(|resolved| resolved.any)
    }
    pub(crate) fn keys(&self, owner: Owner) -> impl Iterator<Item = (KeyStroke, Action)> + '_ {
        self.owners[&owner]
            .keys
            .iter()
            .filter_map(move |(&key, resolved)| {
                (self.lookup(owner, key) == Some(resolved.action)).then_some((key, resolved.action))
            })
    }
    pub fn native_window(&self) -> &super::native_window::Bindings {
        self.window.get_or_init(|| {
            let mut entries = self.owners[&Owner::NativeWindow]
                .keys
                .iter()
                .map(|(key, resolved)| {
                    (
                        *key,
                        match resolved.action {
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
        self.owner_bindings(owner, leader_active)
            .labels
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(
                || "unbound".into(),
                |keys| keys[..keys.len().min(aliases.max(1))].join("/"),
            )
    }
    pub fn label_with_leader(&self, owner: Owner, action: Action, leader_active: bool) -> String {
        self.owner_bindings(owner, leader_active)
            .labels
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
        let bindings = self.owner_bindings(owner, true);
        let valid = |key| self.lookup(owner, key) == Some(action) && reachable(key);
        if let Some(key) = preferred.filter(|key| valid(*key)) {
            return key.label();
        }
        if let Some(label) = bindings.labels.get(&action).and_then(|labels| {
            labels
                .iter()
                .find(|label| KeyStroke::parse(label).is_ok_and(&valid))
        }) {
            return label.clone();
        }
        let mut aliases = bindings
            .keys
            .iter()
            .filter(|(_, found)| found.action == action)
            .map(|(key, _)| *key)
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
    fn owner_bindings(&self, owner: Owner, leader_active: bool) -> &OwnerBindings {
        let bindings = &self.owners[&owner];
        if !leader_active {
            bindings.without_leader.as_deref().unwrap_or(bindings)
        } else {
            bindings
        }
    }
}

impl OwnerBindings {
    /// Resolve the owner's built-in table over every modifier combination of
    /// every key code its entries name, and derive its labels.
    fn built_in(tables: &Tables, owner: Owner) -> Self {
        let resolver = tables.resolver(owner);
        let keys = resolver
            .expand()
            .map(|(key, entry)| {
                let resolved = Resolved {
                    action: entry.action.expect("a resolved entry has an action"),
                    origin: Origin::BuiltIn,
                    any: entry.any,
                    written: key == entry.key,
                    leader: false,
                };
                (key, resolved)
            })
            .collect::<HashMap<_, _>>();
        let mut labels: HashMap<Action, Vec<String>> = owner
            .actions()
            .iter()
            .map(|&action| (action, Vec::new()))
            .collect();
        for entry in resolver.entries_in_label_order() {
            let Some(action) = entry.action.filter(|_| entry.advertised) else {
                continue;
            };
            // An entry is shown when it decides the key it is written for, or
            // shares that key's action with an advertised entry that does.
            let shown = resolver
                .resolve(entry.key)
                .is_some_and(|decides| decides.action == Some(action) && decides.advertised);
            if let Some(labels) = labels.get_mut(&action).filter(|_| shown)
                && !labels.iter().any(|label| label == entry.label())
            {
                labels.push(entry.label().to_owned());
            }
        }
        Self {
            keys: Arc::new(keys),
            labels: Arc::new(labels),
            configured: HashSet::new(),
            without_leader: None,
        }
    }

    /// The owner's bindings with a person's lists and the leader applied.
    fn compile(
        owner: Owner,
        assignments: &Assignments,
        leader: KeyStroke,
    ) -> Result<OwnerBindings, String> {
        let mut candidate = Bindings::built_in().owners[&owner].clone();
        Arc::make_mut(&mut candidate.keys)
            .retain(|_, resolved| !assignments.contains_key(&resolved.action));
        let leader_entry = TABLES
            .leader(owner)
            .filter(|entry| !assignments.contains_key(&entry.action));
        if let Some(entry) = leader_entry
            && assignments.iter().any(|(action, keys)| {
                entry.yields_to != Some(*action)
                    && keys
                        .iter()
                        .any(|key| control_key(*key) == control_key(leader))
            })
        {
            return Err("overlapping action bindings".into());
        }
        candidate.configured = assignments.keys().copied().collect();
        for (&action, keys) in assignments {
            Arc::make_mut(&mut candidate.labels)
                .insert(action, keys.iter().map(|key| key.label()).collect());
            for &key in keys {
                let entry = Resolved {
                    action,
                    origin: Origin::Person,
                    any: false,
                    written: true,
                    leader: false,
                };
                // A person's key is exact, and an exact entry wins over an
                // `Any-` entry that reaches the key only through modifiers
                // it ignores. It overlaps a built-in exact entry, the written
                // form of an `Any-` entry, and another of the person's keys.
                if Arc::make_mut(&mut candidate.keys)
                    .insert(control_key(key), entry)
                    .is_some_and(|previous| previous.origin == Origin::Person || previous.written)
                {
                    return Err("overlapping action bindings".into());
                }
            }
        }
        if let Some(entry) = leader_entry {
            candidate.add_leader(entry, leader);
        }
        Ok(candidate)
    }

    fn add_leader(&mut self, entry: LeaderEntry, leader: KeyStroke) {
        let leader_key = control_key(leader);
        if entry.yields_to.is_some()
            && self.keys.get(&leader_key).map(|resolved| resolved.action) == entry.yields_to
        {
            return;
        }
        self.without_leader = Some(Box::new(self.clone()));
        // The old frontend rewrote the effective leader to Escape before
        // owner dispatch. Preserve that precedence for inherited cancel only.
        Arc::make_mut(&mut self.keys).insert(
            leader_key,
            Resolved {
                action: entry.action,
                origin: Origin::BuiltIn,
                any: false,
                written: true,
                leader: true,
            },
        );
        let resolves_to = |keys: &HashMap<KeyStroke, Resolved>, source: &str, action| {
            KeyStroke::parse(source).is_ok_and(|key| {
                keys.get(&control_key(key))
                    .is_some_and(|resolved| resolved.action == action)
            })
        };
        let labels = Arc::make_mut(&mut self.labels);
        for (&action, sources) in labels.iter_mut() {
            sources.retain(|source| resolves_to(&self.keys, source, action));
        }
        // A default spelling can stand for a legacy modifier family. If
        // leader masks its usual spelling, advertise a surviving exact key
        // rather than claiming that the entire action is unbound.
        for (&action, sources) in labels.iter_mut() {
            if sources.is_empty() {
                let mut alternatives = self
                    .keys
                    .iter()
                    .filter(|(_, found)| found.action == action)
                    .map(|(key, _)| key.label())
                    .filter(|label| resolves_to(&self.keys, label, action))
                    .collect::<Vec<_>>();
                alternatives.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
                if let Some(label) = alternatives.into_iter().next() {
                    sources.push(label);
                }
            }
        }
        let sources = labels.entry(entry.action).or_default();
        if !sources
            .iter()
            .any(|source| KeyStroke::parse(source).is_ok_and(|key| control_key(key) == leader_key))
        {
            sources.push(leader.canonical_for_binding().label());
        }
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
        Bindings::with_leader(leader)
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
