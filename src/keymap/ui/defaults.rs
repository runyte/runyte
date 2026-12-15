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
//! `context/plans/active/key-tables/inventory-0a1-control-defaults.md`,
//! section B: the shared parents `navigation`, `menu`, `prompt`, `picker`,
//! `confirmation` and `pane-preview`, and one leaf table per control. Where
//! sharing a parent would change a 0.5 default that has not been approved for
//! change (that inventory's second table in section A), the leaf keeps the
//! 0.5 behaviour with an entry of its own: an exact entry, or `null` to stop
//! an inherited one. Those entries are marked `0.5:` below. `finder`,
//! `session-directory` and `stash-confirmation` are leaves of their own for
//! the same reason; the proposal merged them into their parent.
//!
//! Within an action, entries are declared in the order hints list them (see
//! "Labels" in `keymap::ui`). That couples hint order to declaration order,
//! and these entries exist only because of it; none changes what a key does:
//!
//! - Restated from a parent with the same action, to place them in hints:
//!   - `menu`: `Any-Down`, `Any-Ctrl-n`, `Any-Up`, `Any-Ctrl-p`, `Any-BackTab`
//!     (from `navigation`, so that `j` and `k` sit between them);
//!   - `question`: `Any-BackTab`, `Any-Esc` (from `menu`);
//!   - `plugin-form`: `Any-Esc` (from `prompt`);
//!   - `picker`: `Any-Down`, `Any-Up`, `Any-BackTab` (from `navigation`);
//!   - `session-picker`: `Any-Up`, `Any-Ctrl-p`, `Any-BackTab` (from
//!     `picker` and `navigation`);
//!   - `plugin-picker`: `Any-Esc`, `Any-Down`, `Any-Up`, `Any-BackTab` (from
//!     `picker`, `navigation` and `prompt`);
//!   - `provider-overwrite`, `plugin-confirmation`: `Any-Esc` (from
//!     `confirmation`);
//!   - `pane-merge`: `u` (from `pane-preview`).
//! - `quiet`, to keep a spelling out of hints:
//!   - `pane-merge`: `H`, `Shift-Left`, `L`, `Shift-Right`, `K`, `Shift-Up`,
//!     `J`, `Shift-Down` (restated from `pane-preview` to hide them);
//!   - `native-preview`: `Any-Ctrl-C`, `Any-Super-C`.
//! - `context-review` writes `Shift-Tab` beside `Any-BackTab`, the same key,
//!   so that its hint keeps both spellings.
//!
//! `finder`'s `Tab: toggle-mode` is not in this list: its own `Any-Tab: null`
//! would otherwise stop `picker`'s exact entry, because a table's entries are
//! all tried before its parents'.

use super::Action::{self, *};
use super::Owner;
use super::table::{LeaderCondition, LeaderEntry};

/// One declared entry.
pub(crate) struct Decl {
    pub(crate) spelling: &'static str,
    pub(crate) action: Option<Action>,
    pub(crate) advertised: bool,
}

const fn bind(spelling: &'static str, action: Action) -> Decl {
    Decl {
        spelling,
        action: Some(action),
        advertised: true,
    }
}

/// An entry hints do not show.
const fn quiet(spelling: &'static str, action: Action) -> Decl {
    Decl {
        spelling,
        action: Some(action),
        advertised: false,
    }
}

/// `null`: the key does nothing here and the search stops.
const fn null(spelling: &'static str) -> Decl {
    Decl {
        spelling,
        action: None,
        advertised: false,
    }
}

/// A table's leader placeholder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeaderDecl {
    /// Whatever the parents declare.
    Inherit,
    Entry(LeaderEntry),
    /// `null`: no leader entry here, whatever the parents declare.
    Null,
}

const fn leader(condition: LeaderCondition) -> LeaderDecl {
    LeaderDecl::Entry(LeaderEntry {
        action: Cancel,
        condition,
        yields_to: None,
    })
}

pub(crate) struct TableDecl {
    pub(crate) id: TableId,
    pub(crate) parents: &'static [TableId],
    pub(crate) entries: &'static [Decl],
    pub(crate) leader: LeaderDecl,
}

macro_rules! tables {
    ($($id:ident => $name:literal),* $(,)?) => {
        /// The built-in control tables, in declaration order.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(crate) enum TableId { $($id),* }
        impl TableId {
            #[cfg(test)]
            pub(crate) const ALL: &'static [TableId] = &[$(TableId::$id),*];
            pub(crate) fn name(self) -> &'static str {
                match self { $(TableId::$id => $name),* }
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
    Finder => "finder",
    SessionPicker => "session-picker",
    SessionDirectory => "session-directory",
    PluginPicker => "plugin-picker",
    Confirmation => "confirmation",
    StashConfirmation => "stash-confirmation",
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
        Owner::FilePicker => T::Picker,
        Owner::Finder => T::Finder,
        Owner::SessionDirectory => T::SessionDirectory,
        Owner::SessionInventory => T::SessionPicker,
        Owner::Confirmation => T::Confirmation,
        Owner::StashConfirmation => T::StashConfirmation,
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
        leader: LeaderDecl::Inherit,
    },
    // The parent of the action menus. The navigation keys are repeated here
    // so that `j` and `k` sit between them in hints.
    TableDecl {
        id: TableId::Menu,
        parents: &[TableId::Navigation],
        entries: &[
            bind("Any-Down", Next),
            bind("Any-Ctrl-n", Next),
            bind("j", Next),
            bind("Any-Up", Previous),
            bind("Any-Ctrl-p", Previous),
            bind("k", Previous),
            bind("Any-BackTab", Previous),
            bind("Any-Enter", Accept),
            bind("Any-Tab", Cancel),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
        ],
        leader: leader(LeaderCondition::Always),
    },
    TableDecl {
        id: TableId::ContextActions,
        parents: &[TableId::Menu],
        entries: &[
            // 0.5: the context menu has no Ctrl-n or Ctrl-p.
            null("Any-Ctrl-n"),
            null("Any-Ctrl-p"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::PathActions,
        parents: &[TableId::Menu],
        entries: &[
            // 0.5: the path menu has no Ctrl-n or Ctrl-p.
            null("Any-Ctrl-n"),
            null("Any-Ctrl-p"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ProgramActions,
        parents: &[TableId::Menu],
        entries: &[
            // 0.5: the "open with" menu has no j or k.
            null("j"),
            null("k"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ListActions,
        parents: &[TableId::Menu],
        entries: &[
            bind("Any-Tab", Back),
            // 0.5: the row menus of lists have no j or k.
            null("j"),
            null("k"),
        ],
        leader: LeaderDecl::Inherit,
    },
    // `list-close` and `provider-reload`. Their 0.5 keys are exact, so the
    // table restates them and stops every wider inherited spelling.
    TableDecl {
        id: TableId::Question,
        parents: &[TableId::Menu],
        entries: &[
            bind("Down", Next),
            bind("Tab", Next),
            bind("Ctrl-n", Next),
            bind("Up", Previous),
            bind("Any-BackTab", Previous),
            bind("Ctrl-p", Previous),
            bind("Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Ctrl-c", Cancel),
            // 0.5: exact keys only; nothing else accepts or moves.
            null("Any-Down"),
            null("Any-Tab"),
            null("Any-Ctrl-n"),
            null("Any-Up"),
            null("Any-Ctrl-p"),
            null("Any-Enter"),
            null("Any-Ctrl-c"),
            null("j"),
            null("k"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::Path,
        parents: &[TableId::Menu],
        entries: &[bind("Any-Tab", OpenActions)],
        leader: LeaderDecl::Inherit,
    },
    // Only `cancel` is read; every other key belongs to the list, so this
    // table has no parent.
    TableDecl {
        id: TableId::PluginManagerActions,
        parents: NONE,
        entries: &[bind("Any-Esc", Cancel), bind("Any-Ctrl-c", Cancel)],
        leader: leader(LeaderCondition::InputOverlayDismissible),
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
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::CommandPrompt,
        parents: &[TableId::Prompt],
        entries: &[bind("Any-Home", First), bind("Any-End", Last)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ProgramPrompt,
        parents: &[TableId::Prompt],
        entries: &[bind("Any-Tab", OpenActions)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::TextConfirmation,
        parents: &[TableId::Prompt],
        entries: &[
            // 0.5: no prompt line-editing aliases.
            null("Any-Ctrl-b"),
            null("Any-Ctrl-f"),
            null("Any-Ctrl-a"),
            null("Any-Ctrl-e"),
        ],
        leader: leader(LeaderCondition::InputOverlayDismissible),
    },
    TableDecl {
        id: TableId::PluginForm,
        parents: &[TableId::Prompt],
        entries: &[
            bind("Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Ctrl-c", Cancel),
            bind("Any-Tab", Next),
            // 0.5: Enter and Ctrl-c are exact; no prompt line-editing
            // aliases.
            null("Any-Enter"),
            null("Any-Ctrl-c"),
            null("Any-Ctrl-b"),
            null("Any-Ctrl-f"),
            null("Any-Ctrl-a"),
            null("Any-Ctrl-e"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::PluginChoice,
        parents: &[TableId::PluginForm],
        entries: &[
            bind("Left", MoveLeft),
            bind("Right", MoveRight),
            bind("Space", ToggleSelection),
            // 0.5: Left and Right are exact here.
            null("Any-Left"),
            null("Any-Right"),
        ],
        leader: LeaderDecl::Inherit,
    },
    // `file-picker`, and the parent of the other pickers. Navigation is
    // searched before the prompt, so `Ctrl-u`, `Ctrl-d`, `Home` and `End`
    // page and jump rather than edit the query.
    TableDecl {
        id: TableId::Picker,
        parents: &[TableId::Navigation, TableId::Prompt],
        entries: &[
            bind("Any-Ctrl-s", SplitHorizontal),
            bind("Any-Ctrl-v", SplitVertical),
            bind("Any-Ctrl-t", TogglePreview),
            bind("Any-Down", Next),
            bind("Tab", ToggleMode),
            bind("Any-Tab", Next),
            bind("Any-Up", Previous),
            bind("Any-BackTab", Previous),
        ],
        leader: leader(LeaderCondition::QueryEmpty),
    },
    TableDecl {
        id: TableId::Finder,
        parents: &[TableId::Picker],
        entries: &[
            bind("Tab", ToggleMode),
            // 0.5: a modified Tab does nothing in the finder.
            null("Any-Tab"),
        ],
        leader: LeaderDecl::Inherit,
    },
    // `session-inventory`, and the parent of `session-directory`.
    TableDecl {
        id: TableId::SessionPicker,
        parents: &[TableId::Picker],
        entries: &[
            bind("Any-Up", Previous),
            bind("Any-Ctrl-p", Previous),
            bind("Any-BackTab", Previous),
            // 0.5: Tab does nothing in the session inventory.
            null("Any-Tab"),
        ],
        leader: LeaderDecl::Null,
    },
    TableDecl {
        id: TableId::SessionDirectory,
        parents: &[TableId::SessionPicker],
        entries: &[bind("Any-Tab", EnterDirectory)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::PluginPicker,
        parents: &[TableId::Picker],
        entries: &[
            bind("Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Ctrl-c", Cancel),
            bind("Any-Down", Next),
            bind("Ctrl-n", Next),
            bind("Any-Up", Previous),
            bind("Any-BackTab", Previous),
            bind("Ctrl-p", Previous),
            // 0.5: Enter, Ctrl-c, Ctrl-n and Ctrl-p are exact; Tab does
            // nothing.
            null("Any-Enter"),
            null("Any-Ctrl-c"),
            null("Any-Ctrl-n"),
            null("Any-Ctrl-p"),
            null("Any-Tab"),
        ],
        leader: LeaderDecl::Null,
    },
    // `confirmation`, and the parent of the other confirmations.
    TableDecl {
        id: TableId::Confirmation,
        parents: NONE,
        entries: &[
            bind("Any-Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Any-Ctrl-c", Cancel),
        ],
        leader: leader(LeaderCondition::InputOverlayDismissible),
    },
    TableDecl {
        id: TableId::StashConfirmation,
        parents: &[TableId::Confirmation],
        entries: &[
            // 0.5: Ctrl-c does not cancel a stash confirmation.
            null("Any-Ctrl-c"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::FilesystemConfirmation,
        parents: &[TableId::Confirmation, TableId::Navigation],
        entries: &[
            // 0.5: Shift-Tab does nothing in the filesystem review.
            null("Any-BackTab"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::TreeDestination,
        parents: &[TableId::Confirmation],
        entries: &[
            bind("Any-Backspace", Backspace),
            // 0.5: Ctrl-c does not cancel the pane-number question.
            null("Any-Ctrl-c"),
        ],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ProviderOverwrite,
        parents: &[TableId::Confirmation],
        entries: &[
            bind("Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Ctrl-c", Cancel),
            // 0.5: Enter and Ctrl-c are exact; no other key overwrites.
            null("Any-Enter"),
            null("Any-Ctrl-c"),
        ],
        leader: LeaderDecl::Entry(LeaderEntry {
            action: Cancel,
            condition: LeaderCondition::Always,
            yields_to: Some(Accept),
        }),
    },
    TableDecl {
        id: TableId::PluginConfirmation,
        parents: &[TableId::Confirmation],
        entries: &[
            bind("Enter", Accept),
            bind("Any-Esc", Cancel),
            bind("Ctrl-c", Cancel),
            // 0.5: Enter and Ctrl-c are exact; no other key confirms.
            null("Any-Enter"),
            null("Any-Ctrl-c"),
        ],
        leader: LeaderDecl::Null,
    },
    // Enter cancels here, the opposite of `confirmation`, so this table
    // inherits nothing: no removed entry can let Enter reach an `accept`.
    TableDecl {
        id: TableId::TreeDelete,
        parents: NONE,
        entries: &[bind("Any-Enter", Cancel), bind("Any-Esc", Cancel)],
        leader: leader(LeaderCondition::InputOverlayDismissible),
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
        leader: LeaderDecl::Inherit,
    },
    // A plain direction absorbs the neighbour; the inherited shifted forms
    // do the same and are not shown.
    TableDecl {
        id: TableId::PaneMerge,
        parents: &[TableId::PanePreview],
        entries: &[
            bind("u", Back),
            bind("Backspace", Back),
            bind("h", ExtendLeft),
            bind("Left", ExtendLeft),
            bind("l", ExtendRight),
            bind("Right", ExtendRight),
            bind("k", ExtendUp),
            bind("Up", ExtendUp),
            bind("j", ExtendDown),
            bind("Down", ExtendDown),
            quiet("H", ExtendLeft),
            quiet("Shift-Left", ExtendLeft),
            quiet("L", ExtendRight),
            quiet("Shift-Right", ExtendRight),
            quiet("K", ExtendUp),
            quiet("Shift-Up", ExtendUp),
            quiet("J", ExtendDown),
            quiet("Shift-Down", ExtendDown),
        ],
        leader: LeaderDecl::Inherit,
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
        leader: LeaderDecl::Inherit,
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
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ContextReview,
        parents: NONE,
        entries: &[
            bind("Down", Next),
            bind("Up", Previous),
            bind("Tab", ToggleSelection),
            bind("Shift-Tab", ToggleSelection),
            bind("Any-BackTab", ToggleSelection),
            bind("Enter", Accept),
            bind("Esc", Cancel),
            bind("Home", First),
            bind("End", Last),
        ],
        leader: LeaderDecl::Inherit,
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
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::CharacterInput,
        parents: NONE,
        entries: &[bind("Any-Esc", Cancel)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::MacroRunning,
        parents: NONE,
        entries: &[bind("Any-Esc", Cancel), bind("Ctrl-c", Cancel)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::Hover,
        parents: NONE,
        entries: &[bind("Enter", Accept)],
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::ContextLauncher,
        parents: NONE,
        entries: &[bind("Tab", OpenActions)],
        leader: LeaderDecl::Inherit,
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
        leader: LeaderDecl::Inherit,
    },
    TableDecl {
        id: TableId::MergePrefix,
        parents: NONE,
        entries: &[bind("Any-Esc", ResetAndContinue)],
        leader: LeaderDecl::Inherit,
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
        leader: LeaderDecl::Inherit,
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
            quiet("Any-Ctrl-C", Copy),
            quiet("Any-Super-C", Copy),
            bind("Any-Space", KeepOpenAndContinue),
            bind("Any-:", KeepOpenAndContinue),
            bind("Any-Ctrl-w", KeepOpenAndContinue),
        ],
        leader: LeaderDecl::Inherit,
    },
];
