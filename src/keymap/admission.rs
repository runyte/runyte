// SPDX-License-Identifier: MPL-2.0
//! Which editor commands act in a view whose pane does not show its buffer
//! as text.
//!
//! A media surface, the directory tree and a terminal each sit in front of a
//! buffer. A command written for text — a word motion, a register, an edit —
//! would reach that hidden buffer and do something nobody can see, so each of
//! these views decides what it answers to. Dispatch reads the rule here to
//! refuse the rest, and help reads it to leave the rest out, so `Space ?`
//! lists exactly the keys that do something in the view it describes.
//!
//! Colon-command and plugin bindings are not editor commands and are always
//! admitted: they run the same in every view.

use super::{BindingScope, BindingTarget};
use crate::command::{CommandCategory, EditorCommand as C, Mode};

/// Whether a binding to `target` does anything in `scope`.
pub fn admits(scope: BindingScope, target: BindingTarget) -> bool {
    match target {
        BindingTarget::Editor(command) => admits_command(scope, command),
        BindingTarget::Colon(_) | BindingTarget::Plugin(_) | BindingTarget::PluginName(_) => true,
    }
}

/// Whether `target` acts on an open merge review.
pub(crate) fn reviews_merge(target: BindingTarget) -> bool {
    matches!(
        target,
        BindingTarget::Editor(
            C::MergeReviewApprove
                | C::MergeReviewCancel
                | C::MergeReviewBack
                | C::MergeReviewEnter
                | C::MergeReviewNext
                | C::MergeReviewPrevious
                | C::MergeReviewLeft
                | C::MergeReviewRight
        )
    )
}

/// Whether `command` does anything in `scope`. Every scope not listed here
/// shows its buffer as text, where every command has its ordinary meaning.
pub fn admits_command(scope: BindingScope, command: C) -> bool {
    if matches!(
        command,
        C::TerminalUndoPaste
            | C::TerminalEnterInput
            | C::TerminalPaste
            | C::TerminalClipboardPasteText
            | C::TerminalSearch
            | C::TerminalSearchRegex
            | C::TerminalSearchNext
            | C::TerminalSearchPrevious
    ) {
        return scope == BindingScope::Terminal;
    }
    if command == C::MediaSelectionClear {
        return scope == BindingScope::Media;
    }
    if command == C::MediaLeave {
        return matches!(scope, BindingScope::Media | BindingScope::PdfPages);
    }
    if command == C::DirectoryPaste {
        return scope == BindingScope::Directory;
    }
    if matches!(
        command,
        C::DirectoryTreeSearch | C::DirectoryTreeSearchNext | C::DirectoryTreeSearchPrevious
    ) {
        return scope.is_tree();
    }
    if command == C::FitSelectionForNormalMode {
        return !scope.is_tree();
    }
    match scope {
        BindingScope::Media => {
            !(addresses_text(command) && !MEDIA.contains(&command))
                && !MEDIA_REFUSED_VIEWS.contains(&command)
        }
        BindingScope::DirectoryTree => TREE.contains(&command) || TREE_PASSES.contains(&command),
        BindingScope::ChangesTree => {
            CHANGES_TREE.contains(&command) || TREE_PASSES.contains(&command)
        }
        BindingScope::Terminal => !(addresses_text(command) && !TERMINAL.contains(&command)),
        _ => true,
    }
}

/// Commands that act on a buffer's text, its selections or its registers,
/// rather than on panes, files or the application.
///
/// Decided by category rather than by name so a command added later is
/// refused by default in these views: the failure that matters is an editing
/// command reaching the document hidden behind them, and silence is the worst
/// way for that to happen. Project-wide search is deliberately not included —
/// it looks past this pane, and its results replace the pane's content anyway.
fn addresses_text(command: C) -> bool {
    matches!(
        command,
        C::Search
            | C::SearchRegex
            | C::SearchCursorForward
            | C::SearchCursorBackward
            | C::SearchCursorWordForward
            | C::SearchCursorWordBackward
            | C::SearchCursorRepeat
            | C::SearchCursorReverse
            | C::SearchNext
            | C::SearchPrevious
            | C::SearchExtendNext
            | C::SearchExtendPrevious
            | C::SearchSelectAllMatches
            | C::SearchSetFromSelection
    ) || matches!(
        command.category(),
        CommandCategory::Editing
            | CommandCategory::Movement
            | CommandCategory::Selection
            | CommandCategory::Syntax
            | CommandCategory::Language
            | CommandCategory::Register
            | CommandCategory::Clipboard
    )
}

/// Actions keys may name in a buffer type and mode though no default key
/// there does.
///
/// A live terminal admits only what its default keys reach, and the
/// side-aligned Zen views have no default key. They are named here so a
/// terminal's Insert and Replace tables can bind them as they bind
/// `toggle-zen`.
pub(super) fn keyless(scope: BindingScope, mode: Mode) -> &'static [C] {
    match (scope, mode) {
        (BindingScope::Media | BindingScope::PdfPages, Mode::Normal | Mode::Select) => {
            &[C::MediaBack]
        }
        (BindingScope::Terminal, Mode::Insert | Mode::Replace) => {
            &[C::ToggleZenLeft, C::ToggleZenRight]
        }
        _ => &[],
    }
}

/// Text commands an image or PDF answers to. The media handler owns most of
/// them, including the system-clipboard yank, which copies the media
/// selection; page and file-boundary motions move along the PDF's page rows,
/// which is how a count before `g g` reaches a page. The jump list and macros
/// work across buffers rather than inside this one.
const MEDIA: &[C] = &[
    C::CollapseSelection,
    C::ClipboardYank,
    C::MoveLeft,
    C::MoveRight,
    C::MoveUp,
    C::MoveDown,
    C::PageUp,
    C::PageDown,
    C::HalfPageUp,
    C::HalfPageDown,
    C::MoveFileStart,
    C::MoveFileEnd,
    C::JumpBackward,
    C::JumpForward,
    C::JumpBackwardBuffer,
    C::JumpForwardBuffer,
    C::RecordMacro,
    C::RecordDefaultMacro,
    C::StopMacroRecording,
    C::ReplayMacro,
    C::ReplayMacroOrLast,
    C::ReplayLastMacro,
    C::ReplayDefaultMacro,
    C::ListMacros,
];

/// View commands that would only change how the hidden text is laid out.
const MEDIA_REFUSED_VIEWS: &[C] = &[
    C::AlignViewTop,
    C::AlignViewBottom,
    C::ToggleSoftWrap,
    C::ToggleWhitespace,
    C::PreviewDocument,
];

/// What the focused directory tree handles itself. Steps that only apply a
/// count do nothing there, so the rest of their binding decides.
const TREE: &[C] = &[
    C::ExtendByCount,
    C::GotoCountedLine,
    C::ToggleDirectoryTree,
    C::FocusDirectoryTree,
    C::DirectoryTreeUp,
    C::DirectoryTreeDown,
    C::DirectoryTreeCollapse,
    C::DirectoryTreeSelectParent,
    C::DirectoryTreeExpand,
    C::DirectoryTreeSelectFirstChild,
    C::DirectoryTreeFirst,
    C::DirectoryTreeLast,
    C::DirectoryTreePageUp,
    C::DirectoryTreePageDown,
    C::DirectoryTreeOpen,
    C::DirectoryTreeClose,
    C::DirectoryTreeRefresh,
    C::DirectoryTreeLegend,
    C::DirectoryTreeVertical,
    C::DirectoryTreeHorizontal,
    C::DirectoryTreePane1,
    C::DirectoryTreePane2,
    C::DirectoryTreePane3,
    C::DirectoryTreePane4,
    C::DirectoryTreePane5,
    C::DirectoryTreePane6,
    C::DirectoryTreePane7,
    C::DirectoryTreePane8,
    C::DirectoryTreePane9,
    C::DirectoryTreeNew,
    C::DirectoryTreeRename,
    C::DirectoryTreeDelete,
    C::DirectoryTreeMove,
    C::CloseWindow,
    C::GotoWord,
    C::HalfPageUp,
    C::HalfPageDown,
    C::GotoWindowTop,
    C::GotoWindowCenter,
    C::GotoWindowBottom,
    C::ToggleHiddenFiles,
    C::DirectoryTreeSearch,
    C::DirectoryTreeSearchNext,
    C::DirectoryTreeSearchPrevious,
    C::ShowHelp,
];

/// What the focused changes tree handles itself. It has no filesystem actions
/// and one place to open a file, so it takes fewer than [`TREE`].
const CHANGES_TREE: &[C] = &[
    C::ExtendByCount,
    C::GotoCountedLine,
    C::ToggleDirectoryTree,
    C::FocusDirectoryTree,
    C::DirectoryTreeUp,
    C::DirectoryTreeDown,
    C::DirectoryTreeCollapse,
    C::DirectoryTreeSelectParent,
    C::DirectoryTreeExpand,
    C::DirectoryTreeSelectFirstChild,
    C::DirectoryTreeFirst,
    C::DirectoryTreeLast,
    C::DirectoryTreePageUp,
    C::DirectoryTreePageDown,
    C::DirectoryTreeOpen,
    C::DirectoryTreeClose,
    C::DirectoryTreeRefresh,
    C::CloseWindow,
    C::GotoWord,
    C::HalfPageUp,
    C::HalfPageDown,
    C::GotoWindowTop,
    C::GotoWindowCenter,
    C::GotoWindowBottom,
    C::DirectoryTreeSearch,
    C::DirectoryTreeSearchNext,
    C::DirectoryTreeSearchPrevious,
    C::ShowHelp,
];

/// Commands the focused tree hands on to ordinary dispatch. Everything else is
/// refused with a message: the pane behind the tree is not what the person is
/// looking at.
pub(crate) const TREE_PASSES: &[C] = &[
    C::AgentReview,
    C::AgentReviewForm,
    C::AgentReviewOpenFile,
    C::AgentReviewTerminal,
    C::AgentReviewHideTerminal,
    C::AgentReviewCompare,
    C::AgentReviewSnapshot,
    C::AgentReviewWorktree,
    C::AgentFeedback,
    C::AgentFeedbackSend,
    C::AgentFeedbackShow,
    C::ToggleFullscreen,
    C::ToggleZen,
    C::ToggleZenLeft,
    C::ToggleZenRight,
    C::OpenCommandPalette,
    C::FocusWindowLeft,
    C::FocusWindowRight,
    C::FocusWindowUp,
    C::FocusWindowDown,
    C::NextWindow,
];

/// Text commands terminal review answers to, on its captured snapshot. The
/// character-taking ones are resolved before the terminal handler sees them;
/// dedicated terminal actions own child input. Macros record and replay keys
/// rather than text, so the whole set works here: a recording started in a
/// terminal must be one the same pane can stop.
const TERMINAL: &[C] = &[
    C::ClipboardYank,
    C::CollapseSelection,
    C::CopySelectionDown,
    C::CopySelectionUp,
    C::ExtendByCount,
    C::ExtendLineAbove,
    C::ExtendLineBelow,
    C::FindNextChar,
    C::FindPreviousChar,
    C::FindTillNextChar,
    C::FindTillPreviousChar,
    C::GotoCountedLine,
    C::GotoFile,
    C::GotoNextParagraph,
    C::GotoPreviousParagraph,
    C::GotoWindowBottom,
    C::GotoWindowCenter,
    C::GotoWindowTop,
    C::GotoWord,
    C::HalfPageDown,
    C::HalfPageUp,
    C::JumpBackward,
    C::JumpBackwardBuffer,
    C::JumpForward,
    C::JumpForwardBuffer,
    C::KeepPrimarySelection,
    C::ListMacros,
    C::MoveDown,
    C::MoveFileEnd,
    C::MoveFileStart,
    C::MoveFirstNonBlank,
    C::MoveFirstNonWhitespace,
    C::MoveLeft,
    C::MoveLeftOnLine,
    C::MoveLineEnd,
    C::MoveLineEndDown,
    C::MoveLineStart,
    C::MoveLongWordBackward,
    C::MoveLongWordEnd,
    C::MoveLongWordEndForward,
    C::MoveLongWordForward,
    C::MoveLongWordOrEmptyRowBackward,
    C::MoveLongWordOrEmptyRowForward,
    C::MoveRight,
    C::MoveRightOnLine,
    C::MoveUp,
    C::MoveWordBackward,
    C::MoveWordEnd,
    C::MoveWordEndForward,
    C::MoveWordForward,
    C::MoveWordOrEmptyRowBackward,
    C::MoveWordOrEmptyRowForward,
    C::PageDown,
    C::PageUp,
    C::RecordDefaultMacro,
    C::RecordMacro,
    C::ReplayDefaultMacro,
    C::ReplayMacro,
    C::ReplayMacroOrLast,
    C::ReplayLastMacro,
    C::ScrollViewDown,
    C::ScrollViewUp,
    C::SelectAll,
    C::SelectLine,
    C::SelectLineUp,
    C::SelectRegister,
    C::SelectionRedo,
    C::SelectionUndo,
    C::StopMacroRecording,
    C::Yank,
    C::YankLine,
];
