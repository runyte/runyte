// SPDX-License-Identifier: MPL-2.0
//! The built-in control tables.
//!
//! These belong to the editor, not to a preset: they exist under
//! `keys.preset: null` exactly as with a preset. They are Rust data rather
//! than an embedded YAML document so that nothing is parsed at startup beyond
//! the short key spellings, and so that every action is checked by the
//! compiler.
//!
//! The tables follow the proposal in
//! `context/plans/completed/key-tables/inventory-0a1-control-defaults.md`,
//! section B: the shared parents `navigation`, `menu`, `prompt`, `picker`,
//! `confirmation` and `pane-preview`, and a leaf table per control, 38
//! names in all. A control that inherits a parent takes the parent's keys
//! and their matching policy (decision D25). Owners that share a table differ
//! only in which actions they have: an entry for an action an owner lacks is
//! skipped there. The leader's role is an entry spelled `Leader` in the
//! tables that had it in 0.5 (see "Variables" in `keymap::ui`), and since
//! the leader became a variable in the session pickers, the plugin picker
//! and the plugin confirmation too, through their parents or their own
//! entry (D25).
//!
//! Hints list an action's keys in the order of the first table in the
//! search that declares a hint order for that action (`hints`), and
//! otherwise in the order its entries are searched. A table declares one
//! where its own entries and its parents' would come out in another order,
//! or where an inherited spelling should not be shown (`pane-merge` hides
//! the shifted directions it inherits, `native-preview` the upper-case
//! `Ctrl-C`). No entry exists only to place or hide a hint.

use super::Action::{self, *};
use super::Owner;
use super::table::Condition;

/// One declared entry: a spelling (keys separated by spaces, or a variable
/// such as `Leader`) and the steps it runs.
pub(crate) struct Decl {
    pub(crate) spelling: &'static str,
    /// The first step; `None` is `null`.
    pub(crate) action: Option<Action>,
    /// The steps after the first.
    pub(crate) then: &'static [Action],
    pub(crate) when: Option<Condition>,
}

impl Decl {
    /// `SPELLING: ACTION`, or `SPELLING: null` for `None`.
    pub(crate) const fn new(spelling: &'static str, action: Option<Action>) -> Self {
        Self {
            spelling,
            action,
            then: &[],
            when: None,
        }
    }

    /// The same entry running `then` after its first step.
    #[cfg(test)]
    pub(crate) const fn then(mut self, then: &'static [Action]) -> Self {
        self.then = then;
        self
    }

    /// The same entry, applying only while `condition` holds.
    pub(crate) const fn when(mut self, condition: Condition) -> Self {
        self.when = Some(condition);
        self
    }
}

const fn bind(spelling: &'static str, action: Action) -> Decl {
    Decl::new(spelling, Some(action))
}

/// `Leader: cancel`.
const LEADER: Decl = bind("Leader", Cancel);

/// `Leader: { steps: [cancel], when: input-empty }`.
const LEADER_WHEN_INPUT_EMPTY: Decl = LEADER.when(Condition::InputEmpty);

pub(crate) struct TableDecl {
    pub(crate) id: TableId,
    pub(crate) parents: &'static [TableId],
    pub(crate) entries: &'static [Decl],
    /// Per action, the spellings hints list, in order; see the module
    /// documentation.
    pub(crate) hints: &'static [(Action, &'static [&'static str])],
}

macro_rules! tables {
    ($($id:ident => $name:literal),* $(,)?) => {
        /// The built-in control tables, in declaration order.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(crate) enum TableId { $($id),* }
        impl TableId {
            pub(crate) const ALL: &'static [TableId] = &[$(TableId::$id),*];
            pub(crate) fn name(self) -> &'static str {
                match self { $(TableId::$id => $name),* }
            }
            /// The built-in control table named `name`.
            pub(crate) fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|id| id.name() == name)
            }
        }
    };
}

tables! {
    Navigation => "navigation",
    Menu => "menu",
    ContextActions => "context-actions",
    PathActions => "path-actions",
    ProgramActions => "program-actions",
    ListActions => "list-actions",
    Question => "question",
    Path => "path",
    PluginManagerActions => "plugin-manager-actions",
    Prompt => "prompt",
    CommandPrompt => "command-prompt",
    ProgramPrompt => "program-prompt",
    TextConfirmation => "text-confirmation",
    PluginForm => "plugin-form",
    PluginChoice => "plugin-choice",
    Picker => "picker",
    SessionPicker => "session-picker",
    PluginPicker => "plugin-picker",
    Confirmation => "confirmation",
    FilesystemConfirmation => "filesystem-confirmation",
    TreeDestination => "tree-destination",
    ProviderOverwrite => "provider-overwrite",
    PluginConfirmation => "plugin-confirmation",
    TreeDelete => "tree-delete",
    PanePreview => "pane-preview",
    PaneMerge => "pane-merge",
    Completion => "completion",
    PluginPathCompletion => "plugin-path-completion",
    ContextReview => "context-review",
    Prefix => "prefix",
    CharacterInput => "character-input",
    MacroRunning => "macro-running",
    Hover => "hover",
    ContextLauncher => "context-launcher",
    MergeAcknowledgment => "merge-acknowledgment",
    MergePrefix => "merge-prefix",
    NativeWindow => "native-window",
    NativePreview => "native-preview",
}

/// The one place that maps the internal owners onto tables. Owners that
/// share a table are one control in the proposed configuration; a later
/// stage exposes the table names.
pub(crate) fn table_of(owner: Owner) -> TableId {
    use TableId as T;
    match owner {
        Owner::PaneResize | Owner::PaneMove => T::PanePreview,
        Owner::PaneMerge => T::PaneMerge,
        Owner::Completion => T::Completion,
        Owner::ContextActions => T::ContextActions,
        Owner::Path => T::Path,
        Owner::PathActions => T::PathActions,
        Owner::ProgramActions => T::ProgramActions,
        Owner::PluginManagerActions => T::PluginManagerActions,
        Owner::BufferActions | Owner::TerminalActions | Owner::SessionActions => T::ListActions,
        Owner::CommandPrompt => T::CommandPrompt,
        Owner::TextPrompt | Owner::PathPrompt => T::Prompt,
        Owner::ProgramPrompt => T::ProgramPrompt,
        Owner::FilePicker | Owner::Finder => T::Picker,
        Owner::SessionDirectory | Owner::SessionInventory => T::SessionPicker,
        Owner::Confirmation | Owner::StashConfirmation => T::Confirmation,
        Owner::TextConfirmation => T::TextConfirmation,
        Owner::FilesystemConfirmation => T::FilesystemConfirmation,
        Owner::TreeDestination => T::TreeDestination,
        Owner::TreeDelete => T::TreeDelete,
        Owner::ContextReview => T::ContextReview,
        Owner::ListClose | Owner::ProviderReload => T::Question,
        Owner::ProviderOverwrite => T::ProviderOverwrite,
        Owner::PluginConfirmation => T::PluginConfirmation,
        Owner::PluginPicker => T::PluginPicker,
        Owner::PluginForm => T::PluginForm,
        Owner::PluginChoice => T::PluginChoice,
        Owner::PluginPathCompletion => T::PluginPathCompletion,
        Owner::MergeAcknowledgment => T::MergeAcknowledgment,
        Owner::MergePrefix => T::MergePrefix,
        Owner::MacroReplay => T::MacroRunning,
        Owner::Hover => T::Hover,
        Owner::CharacterInput => T::CharacterInput,
        Owner::ContextLauncher => T::ContextLauncher,
        Owner::NativeWindow => T::NativeWindow,
        Owner::NativePreview => T::NativePreview,
        Owner::GrammarPrefix | Owner::KeyHints => T::Prefix,
    }
}

const NONE: &[TableId] = &[];

/// Every built-in table, in `TableId` order.
pub(crate) const TABLES: &[TableDecl] = &[
    // Shared navigation keys, used by menus, pickers and the filesystem
    // review. No control has this table of its own.
    TableDecl {
        id: TableId::Navigation,
        parents: NONE,
        entries: &[
            bind("Any-Down", Next),
            bind("Any-Ctrl-n", Next),
            bind("Any-Up", Previous),
            bind("Any-Ctrl-p", Previous),
            bind("Any-BackTab", Previous),
            bind("Any-PageDown", PageDown),
            bind("Any-Ctrl-d", PageDown),
            bind("Any-PageUp", PageUp),
            bind("Any-Ctrl-u", PageUp),
            bind("Any-Home", First),
            bind("Any-End", Last),
        ],
        hints: &[],
    },
    // The parent of the action menus. Hints put `j` and `k` among the
    // navigation keys.
    TableDecl {
        id: TableId::Menu,
        parents: &[TableId::Navigation],
        entries: &[
            bind("j", Next),
            bind("k", Previous),
            bind("Any-Enter", Accept),
            bind("Any-Tab", Cancel),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
            LEADER,
        ],
        hints: &[
            (Next, &["Down", "Ctrl-n", "j"]),
            (Previous, &["Up", "Ctrl-p", "k", "BackTab"]),
        ],
    },
    TableDecl {
        id: TableId::ContextActions,
        parents: &[TableId::Menu],
        entries: &[],
        hints: &[],
    },
    TableDecl {
        id: TableId::PathActions,
        parents: &[TableId::Menu],
        // The copy targets, which 0.5 read with any modifiers.
        entries: &[
            bind("Any-s", CopyToClipboard),
            bind("Any-r", CopyToRegister),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::ProgramActions,
        parents: &[TableId::Menu],
        entries: &[],
        hints: &[],
    },
    TableDecl {
        id: TableId::ListActions,
        parents: &[TableId::Menu],
        entries: &[bind("Any-Tab", Back)],
        hints: &[],
    },
    // `list-close` and `provider-reload`. Tab moves to the next answer here
    // rather than cancelling.
    TableDecl {
        id: TableId::Question,
        parents: &[TableId::Menu],
        entries: &[bind("Any-Tab", Next)],
        hints: &[(Next, &["Down", "Tab", "Ctrl-n", "j"])],
    },
    TableDecl {
        id: TableId::Path,
        parents: &[TableId::Menu],
        entries: &[bind("Any-Tab", OpenActions)],
        hints: &[],
    },
    // Only `cancel` is read; every other key belongs to the list, so this
    // table has no parent.
    TableDecl {
        id: TableId::PluginManagerActions,
        parents: NONE,
        entries: &[
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
            LEADER_WHEN_INPUT_EMPTY,
        ],
        hints: &[],
    },
    // `text-prompt` and `path-prompt`, and the parent of the other prompts.
    TableDecl {
        id: TableId::Prompt,
        parents: NONE,
        entries: &[
            bind("Any-Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
            bind("Any-Ctrl-s", Save),
            bind("Any-Left", MoveLeft),
            bind("Any-Ctrl-b", MoveLeft),
            bind("Any-Right", MoveRight),
            bind("Any-Ctrl-f", MoveRight),
            bind("Any-Home", MoveStart),
            bind("Any-Ctrl-a", MoveStart),
            bind("Any-End", MoveEnd),
            bind("Any-Ctrl-e", MoveEnd),
            bind("Alt-b", WordLeft),
            bind("Alt-f", WordRight),
            bind("Any-Ctrl-h", DeleteBackward),
            bind("Any-Ctrl-d", DeleteForward),
            bind("Any-Ctrl-w", DeleteWordBackward),
            bind("Any-Ctrl-u", DeleteToStart),
            bind("Any-Ctrl-k", DeleteToEnd),
            bind("Any-Backspace", Backspace),
            bind("Any-Delete", Delete),
            bind("Any-Down", Next),
            bind("Any-Up", Previous),
            bind("Any-BackTab", Previous),
            bind("Any-Tab", Complete),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::CommandPrompt,
        parents: &[TableId::Prompt],
        entries: &[bind("Any-Home", First), bind("Any-End", Last)],
        hints: &[],
    },
    TableDecl {
        id: TableId::ProgramPrompt,
        parents: &[TableId::Prompt],
        entries: &[bind("Any-Tab", OpenActions)],
        hints: &[],
    },
    TableDecl {
        id: TableId::TextConfirmation,
        parents: &[TableId::Prompt],
        entries: &[LEADER_WHEN_INPUT_EMPTY],
        hints: &[],
    },
    TableDecl {
        id: TableId::PluginForm,
        parents: &[TableId::Prompt],
        entries: &[bind("Any-Tab", Next)],
        hints: &[],
    },
    TableDecl {
        id: TableId::PluginChoice,
        parents: &[TableId::PluginForm],
        entries: &[bind("Space", ToggleSelection)],
        hints: &[],
    },
    // `file-picker` and `finder`, and the parent of the other pickers.
    // Navigation is searched before the prompt, so `Ctrl-u`, `Ctrl-d`, `Home`
    // and `End` page and jump rather than edit the query. A plain Tab toggles
    // the finder's mode; the file picker has no `toggle-mode`, so its Tab
    // reaches `Any-Tab: next`, as a modified Tab does in both.
    TableDecl {
        id: TableId::Picker,
        parents: &[TableId::Navigation, TableId::Prompt],
        entries: &[
            bind("Any-Ctrl-s", SplitHorizontal),
            bind("Any-Ctrl-v", SplitVertical),
            bind("Any-Ctrl-t", TogglePreview),
            bind("Tab", ToggleMode),
            bind("Any-Tab", Next),
            LEADER_WHEN_INPUT_EMPTY,
        ],
        hints: &[
            (Next, &["Down", "Tab", "Ctrl-n"]),
            (Previous, &["Up", "BackTab", "Ctrl-p"]),
        ],
    },
    // `session-directory` and `session-inventory`. Only the directory
    // chooser has `enter-directory`; in the inventory Tab reaches `picker`'s
    // `next`.
    TableDecl {
        id: TableId::SessionPicker,
        parents: &[TableId::Picker],
        // The picker's leader entry, which cancels while the filter is
        // empty (D25, decided with the leader as a variable).
        entries: &[bind("Any-Tab", EnterDirectory)],
        hints: &[(Previous, &["Up", "Ctrl-p", "BackTab"])],
    },
    TableDecl {
        id: TableId::PluginPicker,
        parents: &[TableId::Picker],
        entries: &[],
        hints: &[],
    },
    // `confirmation` and `stash-confirmation`, and the parent of the other
    // confirmations.
    TableDecl {
        id: TableId::Confirmation,
        parents: NONE,
        entries: &[
            bind("Any-Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
            // D27: the leader cancels an ordinary confirmation whatever is
            // typed beneath it.
            LEADER,
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::FilesystemConfirmation,
        parents: &[TableId::Confirmation, TableId::Navigation],
        entries: &[bind("P", AcceptPermanent)],
        hints: &[],
    },
    TableDecl {
        id: TableId::TreeDestination,
        parents: &[TableId::Confirmation],
        entries: &[bind("Any-Backspace", Backspace)],
        hints: &[],
    },
    // The leader cancels here as in every confirmation. 0.5 let a leader on
    // `Enter` accept here; such a leader now lands on `confirmation`'s
    // `Enter` and is refused.
    TableDecl {
        id: TableId::ProviderOverwrite,
        parents: &[TableId::Confirmation],
        entries: &[],
        hints: &[],
    },
    // Its keys are written out rather than inherited from `confirmation`:
    // the leader stays out (D25), and its approval rules are its own (only
    // the physical frontend submits to a plugin, every key of a sequence
    // fresh and presented), so no entry written for `confirmation` reaches
    // it.
    TableDecl {
        id: TableId::PluginConfirmation,
        parents: NONE,
        entries: &[
            bind("Any-Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
            // D27, as at the other confirmations.
            LEADER,
        ],
        hints: &[],
    },
    // Enter cancels here, the opposite of `confirmation`, so this table
    // inherits nothing: no removed entry can let Enter reach an `accept`.
    TableDecl {
        id: TableId::TreeDelete,
        parents: NONE,
        entries: &[
            bind("y", Yes),
            bind("Y", Yes),
            bind("n", No),
            bind("N", No),
            bind("Any-Enter", Cancel),
            bind("Any-Esc", Cancel),
            LEADER,
        ],
        hints: &[],
    },
    // `pane-resize` and `pane-move`.
    TableDecl {
        id: TableId::PanePreview,
        parents: NONE,
        entries: &[
            bind("Tab", Next),
            bind("Shift-Tab", Previous),
            bind("Enter", Accept),
            bind("Esc", Cancel),
            bind("u", Back),
            bind("h", MoveLeft),
            bind("Left", MoveLeft),
            bind("l", MoveRight),
            bind("Right", MoveRight),
            bind("k", MoveUp),
            bind("Up", MoveUp),
            bind("j", MoveDown),
            bind("Down", MoveDown),
            bind("H", ExtendLeft),
            bind("Shift-Left", ExtendLeft),
            bind("L", ExtendRight),
            bind("Shift-Right", ExtendRight),
            bind("K", ExtendUp),
            bind("Shift-Up", ExtendUp),
            bind("J", ExtendDown),
            bind("Shift-Down", ExtendDown),
        ],
        hints: &[],
    },
    // A plain direction absorbs the neighbour; the inherited shifted forms
    // do the same, and hints do not show them.
    TableDecl {
        id: TableId::PaneMerge,
        parents: &[TableId::PanePreview],
        entries: &[
            bind("Backspace", Back),
            bind("h", ExtendLeft),
            bind("Left", ExtendLeft),
            bind("l", ExtendRight),
            bind("Right", ExtendRight),
            bind("k", ExtendUp),
            bind("Up", ExtendUp),
            bind("j", ExtendDown),
            bind("Down", ExtendDown),
        ],
        hints: &[
            (Back, &["u", "Backspace"]),
            (ExtendLeft, &["h", "Left"]),
            (ExtendRight, &["l", "Right"]),
            (ExtendUp, &["k", "Up"]),
            (ExtendDown, &["j", "Down"]),
        ],
    },
    TableDecl {
        id: TableId::Completion,
        parents: NONE,
        entries: &[
            bind("Any-Esc", CancelOrContinue),
            bind("Any-Down", Next),
            bind("Any-Ctrl-n", Next),
            bind("Any-Up", Previous),
            bind("Any-Ctrl-p", Previous),
            bind("Any-Tab", Accept),
            bind("Any-Enter", DismissAndContinue),
            bind("Any-Ctrl-c", Cancel),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::PluginPathCompletion,
        parents: NONE,
        entries: &[
            bind("Tab", Accept),
            bind("Enter", AcceptOrContinue),
            bind("Up", Previous),
            bind("Down", Next),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::ContextReview,
        parents: NONE,
        entries: &[
            bind("Down", Next),
            bind("Up", Previous),
            bind("Tab", ToggleSelection),
            bind("Any-BackTab", ToggleSelection),
            bind("Enter", Accept),
            bind("Esc", Cancel),
            bind("Home", First),
            bind("End", Last),
            // Its option keys, which 0.5 read as fixed letters and digits:
            // revoking decides, the rest change the grant before it does.
            bind("x", Revoke),
            bind("r", ToggleRemember),
            bind("n", NextIdentity),
            bind("1", ToggleRead),
            bind("2", ToggleWrite),
            // Its scrolling keys, which 0.5 borrowed from the Normal table:
            // the Runyte preset's page and file motions and the `z` and `Z`
            // view menus' page keys.
            bind("PageUp", PageUp),
            bind("Ctrl-b", PageUp),
            bind("PageDown", PageDown),
            bind("Ctrl-f", PageDown),
            bind("Ctrl-u", HalfPageUp),
            bind("Ctrl-d", HalfPageDown),
            bind("g g", First),
            bind("G", Last),
            bind("g e", Last),
            bind("z PageUp", PageUp),
            bind("z Ctrl-b", PageUp),
            bind("z PageDown", PageDown),
            bind("z Ctrl-f", PageDown),
            bind("z Ctrl-u", HalfPageUp),
            bind("z Ctrl-d", HalfPageDown),
            bind("Z PageUp", PageUp),
            bind("Z Ctrl-b", PageUp),
            bind("Z PageDown", PageDown),
            bind("Z Ctrl-f", PageDown),
            bind("Z Ctrl-u", HalfPageUp),
            bind("Z Ctrl-d", HalfPageDown),
        ],
        hints: &[(ToggleSelection, &["Tab", "Shift-Tab", "BackTab"])],
    },
    // `grammar-prefix` and `key-hints`: both act on the editor's pending
    // sequence, and one table keeps them from sharing a key.
    TableDecl {
        id: TableId::Prefix,
        parents: NONE,
        entries: &[
            bind("Any-Esc", Cancel),
            bind("Any-Backspace", Back),
            bind("Ctrl-n", Next),
            bind("Down", Next),
            bind("Ctrl-p", Previous),
            bind("Up", Previous),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::CharacterInput,
        parents: NONE,
        entries: &[bind("Any-Esc", Cancel)],
        hints: &[],
    },
    TableDecl {
        id: TableId::MacroRunning,
        parents: NONE,
        entries: &[bind("Any-Esc", Cancel), bind("Ctrl-c", Cancel)],
        hints: &[],
    },
    TableDecl {
        id: TableId::Hover,
        parents: NONE,
        entries: &[bind("Enter", Accept)],
        hints: &[],
    },
    TableDecl {
        id: TableId::ContextLauncher,
        parents: NONE,
        entries: &[bind("Tab", OpenActions)],
        hints: &[],
    },
    TableDecl {
        id: TableId::MergeAcknowledgment,
        parents: NONE,
        entries: &[
            bind("Any-Backspace", Backspace),
            bind("Any-Delete", Delete),
            bind("Any-Left", MoveLeft),
            bind("Any-Right", MoveRight),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::MergePrefix,
        parents: NONE,
        entries: &[bind("Any-Esc", ResetAndContinue)],
        hints: &[],
    },
    TableDecl {
        id: TableId::NativeWindow,
        parents: NONE,
        entries: &[
            #[cfg(target_os = "macos")]
            bind("Super-v", PasteText),
            bind("Ctrl-+", FontIncrease),
            bind("Ctrl-=", FontIncrease),
            bind("Ctrl--", FontDecrease),
            bind("Ctrl-V", PasteText),
        ],
        hints: &[],
    },
    TableDecl {
        id: TableId::NativePreview,
        parents: NONE,
        entries: &[
            bind("Ctrl-Left", ForwardPane),
            bind("Ctrl-Right", ForwardPane),
            bind("Ctrl-Up", ForwardPane),
            bind("Ctrl-Down", ForwardPane),
            bind("Ctrl-h", ForwardPane),
            bind("Ctrl-j", ForwardPane),
            bind("Ctrl-k", ForwardPane),
            bind("Ctrl-l", ForwardPane),
            bind("Any-Esc", Back),
            bind("Any-Ctrl-c", Copy),
            bind("Any-Super-c", Copy),
            bind("Any-Ctrl-C", Copy),
            bind("Any-Super-C", Copy),
            // The source's leader and window key keep the preview open,
            // wherever they are; a variable takes no modifiers, so these
            // match exactly, as the keys do in the source.
            bind("Leader", KeepOpenAndContinue),
            bind("Any-:", KeepOpenAndContinue),
            bind("Window", KeepOpenAndContinue),
        ],
        hints: &[(Copy, &["Ctrl-c", "Super-c"])],
    },
];
