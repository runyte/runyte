// SPDX-License-Identifier: MPL-2.0

pub mod descriptor;
pub mod discovery;
pub mod plugin_name;
pub mod supplied;

pub use plugin_name::PluginCommandName;

use std::{fmt, path::PathBuf};

use serde::{Deserialize, Serialize};

/// The editor modes understood by commands and key bindings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Normal,
    Insert,
    Replace,
    Select,
    Command,
    /// Keys read by a filterable list overlay while it owns input.
    ///
    /// The editor never enters this mode: a list opens over whichever mode
    /// was active. It exists so the list's own chords live in the same
    /// registry as every other binding, and so a list scope inherits the
    /// generic list keys rather than the editor's.
    List,
}

impl Mode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "NOR",
            Self::Insert => "INS",
            Self::Replace => "REP",
            Self::Select => "SEL",
            Self::Command => "CMD",
            Self::List => "LST",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandMetadata {
    pub name: &'static str,
    pub description: &'static str,
    pub capability: Option<CommandCapability>,
}

/// Optional editor capability required to execute a command meaningfully.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandCapability {
    Syntax,
    LspDocument,
    LspManager,
    GitProject,
    GitFetchBranch,
    GitMergeActive,
    GitMergeContinue,
    GitConflict,
    GitConflictWhole,
    /// Refresh a discovered repository or retry a failed discovery.
    GitRefresh,
    /// A persistent session host this editor can reach: the platform supports
    /// one and this workspace is running in persistent mode. Everything in the
    /// `session` namespace addresses that host, so in standalone mode the whole
    /// namespace is inert rather than a set of commands that each refuse.
    PersistentSession,
    /// Session catalog controls. Unix requires persistent mode; Windows uses
    /// the owned native catalog service even in a standalone editor.
    SessionControls,
    /// Anything that belongs to a workspace and has no service-level answer
    /// of its own: agent permissions, LSP permission, and plugins. Editor
    /// mode has none of them.
    Workspace,
    /// Integrated terminal sessions, which editor mode does not offer.
    Terminals,
}

/// What the active view must supply for a command to have a target.
///
/// A [`CommandCapability`] says whether a service can run a command at all;
/// a context says whether the view in front of the reader gives it something
/// to act on. The two are separate axes: key hints and help dim by
/// capability, while command discovery also hides a command whose context
/// is absent, and an explicitly typed one explains which context is missing.
///
/// Every context is independent of the arguments a command might be given,
/// so a command that one argument could still make useful is never hidden.
/// Evaluation reads only state the editor already owns, never the filesystem
/// or a process, and treats a pane showing a terminal as having no document,
/// whatever buffer is hidden beneath it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandContext {
    /// A document view rather than a terminal session.
    Document,
    /// A buffer with a file path whose parent directory can host a terminal.
    FileDirectory,
    /// An explorer listing a directory.
    Explorer,
    /// An explorer row naming a directory.
    ExplorerDirectoryEntry,
    /// At least one terminal session, running or retained after it exited.
    TerminalSessions,
    /// A pane showing a terminal session.
    ActiveTerminal,
    /// The terminal in this pane, or the one focused most recently.
    TerminalOutput,
    /// A document to send from and a running terminal to receive it.
    TerminalSend,
    /// An ordinary local file buffer.
    LocalFile,
    /// A document opened through a plugin provider.
    ProviderDocument,
    /// A comparison or comparison mark involving this view.
    Comparison,
    /// A text buffer that can be marked for, or joined to, a comparison.
    ComparableBuffer,
    /// A file inside the current Git working tree.
    GitFile,
    /// A Git diff target: a tracked file, a changed-file row, or a file row
    /// in a revision comparison.
    GitDiffTarget,
    /// Files to stage, unstage or discard: a tracked file or the selected
    /// changed-file rows.
    GitFileChange,
    /// A per-file unstaged Git diff.
    GitUnstagedHunk,
    /// A per-file staged Git diff.
    GitStagedHunk,
    /// One contiguous selection in a saved file.
    GitSelectedLines,
    /// A branch or worktree row to compare against.
    GitComparisonRow,
    /// A branch row to merge.
    GitBranchRow,
    /// A stash row.
    GitStashRow,
    /// The Git network with a later page loaded or available.
    GitNetworkNextPage,
    /// The Git network past its first page.
    GitNetworkPreviousPage,
    /// A loaded Git network page that captured refs.
    GitNetworkRefs,
    /// Queued or running Git work that can be cancelled.
    GitWork,
    /// An editable buffer to filter, with no filter already running.
    PipeTarget,
    /// A running shell filter.
    RunningPipe,
    /// A view with a path to show.
    FilePath,
    /// A view that can be read again from its source.
    Reloadable,
    /// A Markdown document, or the page rendered from one.
    Markdown,
    /// A text view in a frontend that can preview documents.
    Preview,
    /// A writable document.
    Writable,
    /// A writable document that a forced write applies to.
    ForceWritable,
    /// A writable document with somewhere to write without a new path.
    WritableInPlace,
    /// A pane that can close, or the focused directory tree.
    ClosablePane,
    /// A Git repository to review, or an agent review to leave.
    AgentReview,
    /// More than one pane, or an active full-screen view to leave.
    Fullscreen,
    /// A movable pane or directory-tree boundary.
    PaneResize,
    /// A frontend attached to a persistent session host.
    PersistentAttachment,
    /// A launcher that can receive a directory on quit.
    QuitDirectoryHandoff,
    /// A valid configured plugin to stop.
    PluginStop,
    /// A valid, enabled configured plugin not already starting.
    PluginRestart,
}

impl CommandContext {
    pub const ALL: &'static [Self] = &[
        Self::Document,
        Self::FileDirectory,
        Self::Explorer,
        Self::ExplorerDirectoryEntry,
        Self::TerminalSessions,
        Self::ActiveTerminal,
        Self::TerminalOutput,
        Self::TerminalSend,
        Self::LocalFile,
        Self::ProviderDocument,
        Self::Comparison,
        Self::ComparableBuffer,
        Self::GitFile,
        Self::GitDiffTarget,
        Self::GitFileChange,
        Self::GitUnstagedHunk,
        Self::GitStagedHunk,
        Self::GitSelectedLines,
        Self::GitComparisonRow,
        Self::GitBranchRow,
        Self::GitStashRow,
        Self::GitNetworkNextPage,
        Self::GitNetworkPreviousPage,
        Self::GitNetworkRefs,
        Self::GitWork,
        Self::PipeTarget,
        Self::RunningPipe,
        Self::FilePath,
        Self::Reloadable,
        Self::Markdown,
        Self::Preview,
        Self::Writable,
        Self::ForceWritable,
        Self::WritableInPlace,
        Self::ClosablePane,
        Self::AgentReview,
        Self::Fullscreen,
        Self::PaneResize,
        Self::PersistentAttachment,
        Self::QuitDirectoryHandoff,
        Self::PluginStop,
        Self::PluginRestart,
    ];
}

/// Stable identities for commands that currently exist only on the colon
/// surface.  Commands already represented by `EditorCommand` reuse that
/// identity in the command inventory instead of acquiring a second one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ColonCommand {
    ChangeDirectory,
    InitializeWorkspace,
    CloseBuffer,
    DiffDisk,
    DiffRemote,
    DiffOff,
    DiffThis,
    ForceCloseBuffer,
    Format,
    GitCompare,
    GitBranches,
    GitBlame,
    GitBlameFile,
    GitCancel,
    GitCommit,
    GitDiff,
    GitDiffSideBySide,
    GitDiscard,
    GitIndex,
    GitLog,
    GitNetwork,
    GitNetworkHead,
    GitNetworkAll,
    GitNetworkRef,
    GitNetworkChooseRef,
    GitSearchCommits,
    GitRefresh,
    GitStage,
    GitStatus,
    GitStashes,
    GitStashTracked,
    GitStashAll,
    GitStashUntracked,
    GitStashApply,
    GitStashDrop,
    GitStageHunk,
    GitUnstageHunk,
    GitStageLines,
    GitUnstage,
    GitWorktrees,
    ConfigReload,
    KeymapExport,
    MacroSave,
    WriteConfig,
    ForceWriteConfig,
    Grammar,
    LogOpen,
    LspTrust,
    ContextAccess,
    AgentChannel,
    LspRestart,
    LspStatus,
    Notifications,
    Open,
    Path,
    DescribeKey,
    DescribeMode,
    ActionBrowser,
    CopyBinding,
    CopyMacro,
    Detach,
    Quit,
    ForceQuit,
    QuitAll,
    ForceQuitAll,
    TerminateQuitAll,
    QuitHere,
    ForceQuitHere,
    Reload,
    Resize,
    ServiceHealth,
    Pipe,
    PipeCancel,
    Plugins,
    PluginStop,
    PluginRestart,
    WriteQuit,
    WriteBufferClose,
    SessionAttach,
    SessionList,
    SessionStop,
    SessionRename,
    SessionClean,
}

/// Editing grammar selected for interactive input.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GrammarKind {
    /// Runyte's Helix-style selection-first grammar.
    #[default]
    #[serde(alias = "helix")]
    Runyte,
}

impl GrammarKind {
    pub const ALL: &'static [Self] = &[Self::Runyte];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Runyte => "runyte",
        }
    }
}

impl fmt::Display for GrammarKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl std::str::FromStr for GrammarKind {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "runyte" | "helix" => Ok(Self::Runyte),
            _ => Err(()),
        }
    }
}

/// Stable, presentation-neutral groups shared by command discovery surfaces.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandCategory {
    Application,
    Editing,
    Movement,
    Selection,
    Syntax,
    Search,
    View,
    File,
    Git,
    Window,
    Language,
    Clipboard,
    Register,
    Configuration,
    Terminal,
    Help,
}

impl CommandCategory {
    pub const ALL: &'static [Self] = &[
        Self::Application,
        Self::Editing,
        Self::Movement,
        Self::Selection,
        Self::Syntax,
        Self::Search,
        Self::View,
        Self::File,
        Self::Git,
        Self::Window,
        Self::Language,
        Self::Clipboard,
        Self::Register,
        Self::Configuration,
        Self::Terminal,
        Self::Help,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Application => "Application",
            Self::Editing => "Editing",
            Self::Movement => "Movement",
            Self::Selection => "Selection",
            Self::Syntax => "Syntax",
            Self::Search => "Search",
            Self::View => "View",
            Self::File => "File",
            Self::Git => "Git",
            Self::Window => "Window",
            Self::Language => "Language",
            Self::Clipboard => "Clipboard",
            Self::Register => "Register",
            Self::Configuration => "Configuration",
            Self::Terminal => "Terminal",
            Self::Help => "Help",
        }
    }
}

/// How an editor command is exposed by the Phase 0 inventory.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandExposure {
    Bound,
    SharedColon,
    UnsupportedBinding,
    /// No default key and no palette spelling; reached only through a binding
    /// the person configures under `keys`.
    ConfigurableOnly,
    Internal,
}

impl ColonCommand {
    pub const ALL: &'static [Self] = &[
        Self::ChangeDirectory,
        Self::InitializeWorkspace,
        Self::CloseBuffer,
        Self::DiffDisk,
        Self::DiffRemote,
        Self::DiffOff,
        Self::DiffThis,
        Self::ForceCloseBuffer,
        Self::Format,
        Self::GitCompare,
        Self::GitBranches,
        Self::GitBlame,
        Self::GitBlameFile,
        Self::GitCancel,
        Self::GitCommit,
        Self::GitDiff,
        Self::GitDiffSideBySide,
        Self::GitDiscard,
        Self::GitIndex,
        Self::GitLog,
        Self::GitNetwork,
        Self::GitNetworkHead,
        Self::GitNetworkAll,
        Self::GitNetworkRef,
        Self::GitNetworkChooseRef,
        Self::GitSearchCommits,
        Self::GitRefresh,
        Self::GitStage,
        Self::GitStatus,
        Self::GitStashes,
        Self::GitStashTracked,
        Self::GitStashAll,
        Self::GitStashUntracked,
        Self::GitStashApply,
        Self::GitStashDrop,
        Self::GitStageHunk,
        Self::GitUnstageHunk,
        Self::GitStageLines,
        Self::GitUnstage,
        Self::GitWorktrees,
        Self::ConfigReload,
        Self::KeymapExport,
        Self::MacroSave,
        Self::WriteConfig,
        Self::ForceWriteConfig,
        Self::Grammar,
        Self::LspTrust,
        Self::ContextAccess,
        Self::AgentChannel,
        Self::LspRestart,
        Self::LogOpen,
        Self::LspStatus,
        Self::Notifications,
        Self::Open,
        Self::Path,
        Self::DescribeKey,
        Self::DescribeMode,
        Self::ActionBrowser,
        Self::CopyBinding,
        Self::CopyMacro,
        Self::Detach,
        Self::Quit,
        Self::ForceQuit,
        Self::QuitAll,
        Self::ForceQuitAll,
        Self::TerminateQuitAll,
        Self::QuitHere,
        Self::ForceQuitHere,
        Self::Reload,
        Self::Resize,
        Self::ServiceHealth,
        Self::Pipe,
        Self::PipeCancel,
        Self::Plugins,
        Self::PluginStop,
        Self::PluginRestart,
        Self::WriteQuit,
        Self::WriteBufferClose,
        Self::SessionAttach,
        Self::SessionList,
        Self::SessionStop,
        Self::SessionRename,
        Self::SessionClean,
    ];

    pub const fn category(self) -> CommandCategory {
        match self {
            Self::Pipe | Self::PipeCancel => CommandCategory::Editing,
            Self::ChangeDirectory
            | Self::InitializeWorkspace
            | Self::CloseBuffer
            | Self::ForceCloseBuffer
            | Self::Open
            | Self::Reload
            | Self::WriteQuit
            | Self::WriteBufferClose => CommandCategory::File,
            Self::Resize => CommandCategory::Window,
            Self::DiffThis
            | Self::DiffDisk
            | Self::DiffRemote
            | Self::DiffOff
            | Self::Notifications
            | Self::Path
            | Self::DescribeKey
            | Self::DescribeMode
            | Self::ActionBrowser
            | Self::CopyBinding
            | Self::CopyMacro => CommandCategory::View,
            Self::Format | Self::LspTrust | Self::LspRestart | Self::LspStatus => {
                CommandCategory::Language
            }
            Self::GitCompare
            | Self::GitBranches
            | Self::GitBlame
            | Self::GitBlameFile
            | Self::GitCancel
            | Self::GitCommit
            | Self::GitDiff
            | Self::GitDiffSideBySide
            | Self::GitDiscard
            | Self::GitIndex
            | Self::GitNetwork
            | Self::GitNetworkHead
            | Self::GitNetworkAll
            | Self::GitNetworkChooseRef
            | Self::GitNetworkRef
            | Self::GitLog
            | Self::GitSearchCommits
            | Self::GitRefresh
            | Self::GitStage
            | Self::GitStatus
            | Self::GitStashes
            | Self::GitStashTracked
            | Self::GitStashAll
            | Self::GitStashUntracked
            | Self::GitStashApply
            | Self::GitStashDrop
            | Self::GitStageHunk
            | Self::GitUnstageHunk
            | Self::GitStageLines
            | Self::GitUnstage
            | Self::GitWorktrees => CommandCategory::Git,
            Self::Detach
            | Self::Quit
            | Self::ForceQuit
            | Self::QuitAll
            | Self::ForceQuitAll
            | Self::TerminateQuitAll
            | Self::QuitHere
            | Self::ForceQuitHere => CommandCategory::Application,
            Self::ConfigReload
            | Self::MacroSave
            | Self::KeymapExport
            | Self::WriteConfig
            | Self::ForceWriteConfig
            | Self::Grammar
            | Self::ContextAccess
            | Self::AgentChannel
            | Self::LogOpen
            | Self::ServiceHealth
            | Self::Plugins
            | Self::PluginStop
            | Self::PluginRestart => CommandCategory::Configuration,
            Self::SessionAttach
            | Self::SessionList
            | Self::SessionStop
            | Self::SessionRename
            | Self::SessionClean => CommandCategory::Application,
        }
    }
}

macro_rules! editor_commands {
    ($( $variant:ident => ($name:literal, $description:literal) ),+ $(,)?) => {
        /// Stable command identities shared by dispatch, help, and key hints.
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum EditorCommand {
            $( $variant, )+
        }

        impl EditorCommand {
            pub const ALL: &'static [Self] = &[
                $( Self::$variant, )+
            ];

            pub const fn metadata(self) -> CommandMetadata {
                let capability = self.capability();
                match self {
                    $(
                        Self::$variant => CommandMetadata {
                            name: $name,
                            description: $description,
                            capability,
                        },
                    )+
                }
            }

            /// Whether this command consumes the next character as an
            /// operand instead of treating it as another key binding.
            pub const fn takes_character(self) -> bool {
                !matches!(self.action_policy().operands, descriptor::OperandArity::Zero)
            }

            /// Whether the command takes a second character operand after
            /// its first, as `m r` names the pair to replace and then the
            /// pair replacing it.
            pub const fn takes_second_character(self) -> bool {
                matches!(self.action_policy().operands, descriptor::OperandArity::Two)
            }

            /// Whether the semantic command accepts a numeric address or
            /// repetition count. Input grammars own their separate policy
            /// for interpreting a count prefix.
            pub const fn accepts_count(self) -> bool {
                self.action_policy().count.accepts()
            }
        }
    };
}

editor_commands! {
    FitSelectionForNormalMode => ("fit-selection-for-normal-mode", "Fit selection for Normal mode"),
    ModeEnter => ("mode-enter", "Enter a mode, preserving the selection"),
    OpenCommandPalette => ("open-command-palette", "Open the command palette"),

    MoveLeft => ("move-left", "Move left"),
    MoveRight => ("move-right", "Move right"),
    MoveLeftOnLine => ("move-left-on-line", "Move left within the line"),
    MoveRightOnLine => ("move-right-on-line", "Move right within the line"),
    MoveUp => ("move-up", "Move up"),
    MoveDown => ("move-down", "Move down"),
    MoveLineStart => ("move-line-start", "Move to line start"),
    MoveLineEnd => ("move-line-end", "Move to line end"),
    MoveLineEndDown => ("move-line-end-down", "Move to line end, or with a count to the end of a line below"),
    MoveFirstNonWhitespace => (
        "move-first-non-whitespace",
        "Move to first non-whitespace character"
    ),
    MoveFirstNonBlank => ("move-first-non-blank", "As move-first-non-whitespace, but on a line of only blanks move to the last one"),
    MoveFirstNonBlankDown => ("move-first-non-blank-down", "Move as move-first-non-blank, or with a count in a line below"),
    GotoCountedLine => ("goto-counted-line", "Go to the line the count names, in the same column, with one cursor"),
    ExtendByCount => ("extend-by-count", "Extend each selection by one less than the count: characters, or lines in a linewise mode"),
    MoveToPastedText => ("move-to-pasted-text", "Move to the text the last paste put in"),
    MoveToUndoneChange => ("move-to-undone-change", "Right after undo or redo, move to where the change began"),
    MoveFileStart => ("move-file-start", "Move to file start"),
    MoveFileEnd => ("move-file-end", "Move to file end"),
    MoveLastLine => ("move-last-line", "Move to the last document line"),
    MoveWordForward => ("move-word-forward", "Move to next word start"),
    MoveWordBackward => ("move-word-backward", "Move to previous word start"),
    MoveWordEnd => ("move-word-end", "Move to next word end"),
    MoveLongWordForward => ("move-long-word-forward", "Move to next WORD start"),
    MoveLongWordBackward => ("move-long-word-backward", "Move to previous WORD start"),
    MoveLongWordEnd => ("move-long-word-end", "Move to next WORD end"),
    MoveWordOrEmptyRowForward => ("move-word-or-empty-row-forward", "Move to the next word start or empty row"),
    MoveWordOrEmptyRowBackward => ("move-word-or-empty-row-backward", "Move to the previous word start or empty row"),
    MoveLongWordOrEmptyRowForward => ("move-long-word-or-empty-row-forward", "Move to the next WORD start or empty row"),
    MoveLongWordOrEmptyRowBackward => ("move-long-word-or-empty-row-backward", "Move to the previous WORD start or empty row"),
    MoveWordEndForward => ("move-word-end-forward", "Move to the next word end, reading words as Vim does"),
    MoveLongWordEndForward => ("move-long-word-end-forward", "Move to the next WORD end, reading words as Vim does"),
    GotoNextParagraphBoundary => ("goto-next-paragraph-boundary", "Go to the next blank paragraph boundary"),
    GotoPreviousParagraphBoundary => ("goto-previous-paragraph-boundary", "Go to the previous blank paragraph boundary"),
    GotoNextParagraph => ("goto-next-paragraph", "Go to the next paragraph"),
    GotoPreviousParagraph => ("goto-previous-paragraph", "Go to the previous paragraph"),
    FindNextChar => ("find-next-char", "Find next character"),
    FindPreviousChar => ("find-previous-char", "Find previous character"),
    FindTillNextChar => ("find-till-next-char", "Find before next character"),
    FindTillPreviousChar => ("find-till-previous-char", "Find after previous character"),
    FindNextCharOnLine => ("find-next-char-on-line", "Find the next character on this line"),
    FindPreviousCharOnLine => ("find-previous-char-on-line", "Find the previous character on this line"),
    FindTillNextCharOnLine => ("find-till-next-char-on-line", "Find before the next character on this line"),
    FindTillPreviousCharOnLine => ("find-till-previous-char-on-line", "Find after the previous character on this line"),
    RepeatFind => ("repeat-find", "Repeat the last character find"),
    RepeatFindReverse => ("repeat-find-reverse", "Repeat the last character find in reverse"),
    PageUp => ("view-page-up", "Move one page up"),
    PageDown => ("view-page-down", "Move one page down"),
    HalfPageUp => ("view-page-up-half", "Move half a page up"),
    HalfPageDown => ("view-page-down-half", "Move half a page down"),

    InsertCounted => ("insert-counted", "Insert text with a repetition count"),
    BlockSwitchCorner => ("block-switch-corner", "Move to the block's opposite corner"),
    BlockSwitchCornerHorizontal => ("block-switch-corner-horizontal", "Move to the block's other column edge"),
    BlockExtendLineEnd => ("block-extend-line-end", "Extend the block from its left edge to each row's end"),
    BlockCut => ("block-cut", "Cut the visual block"),
    BlockChange => ("block-change", "Change the visual block"),
    BlockYank => ("block-yank", "Yank the visual block"),
    BlockPut => ("block-put", "Replace the visual block with a register"),
    BlockReplace => ("block-replace", "Replace every cell of the visual block"),
    BlockInsert => ("block-insert", "Insert before the visual block on every row"),
    BlockAppend => ("block-append", "Append after the visual block on every row"),
    BlockLowercase => ("block-lowercase", "Lowercase the visual block"),
    BlockUppercase => ("block-uppercase", "Uppercase the visual block"),
    BlockToggleCase => ("block-toggle-case", "Switch case of the visual block"),
    BlockIndent => ("block-indent", "Shift text right from the block's left edge"),
    BlockUnindent => ("block-unindent", "Shift text left from the block's left edge"),
    NumberIncrement => ("number-increment", "Add the count to the number at the cursor"),
    NumberDecrement => ("number-decrement", "Subtract the count from the cursor's number"),
    NumberIncrementProgressive => ("number-increment-progressive", "Add rising multiples of the count to numbers"),
    NumberDecrementProgressive => ("number-decrement-progressive", "Subtract rising multiples of the count"),
    SelectLastVisual => ("select-last-visual", "Reselect this buffer's last Visual area"),
    InsertAtLastInsert => ("insert-at-last-insert", "Insert where Insert last ended"),
    AppendAfter => ("append-after", "Insert after the selection"),
    InsertLineStart => ("insert-line-start", "Insert at line start"),
    InsertLineEnd => ("insert-line-end", "Insert at line end"),
    OpenLineBelow => ("open-line-below", "Open a line below"),
    OpenLineAbove => ("open-line-above", "Open a line above"),
    ReplaceChar => ("replace-char", "Replace selection with a character"),
    SurroundAdd => ("surround-add", "Surround selections with a pair"),
    SurroundReplace => ("surround-replace", "Replace the surrounding pair"),
    SurroundDelete => ("surround-delete", "Delete the surrounding pair"),
    Lowercase => ("lowercase", "Lowercase the selection"),
    Uppercase => ("uppercase", "Uppercase the selection"),
    MoveWordEndBackward => ("move-word-end-backward", "Move to the previous word end"),
    MoveLongWordEndBackward => ("move-long-word-end-backward", "Move to the previous long-word end"),
    ToggleCase => ("toggle-case", "Switch case of the selection"),
    CutCharacters => ("cut-characters", "Cut counted characters on this line"),
    CutCharactersForChange => ("cut-characters-for-change", "Change counted characters on this line"),
    ToggleCaseCharacters => ("toggle-case-characters", "Toggle counted characters and advance"),
    ReplaceCharacters => ("replace-characters", "Replace counted characters on this line"),
    YankLines => ("yank-lines", "Yank counted lines, keeping the caret"),
    SelectionUndo => ("selection-undo", "Undo the last selection change"),
    SelectionRedo => ("selection-redo", "Redo the last selection change"),
    Undo => ("undo", "Undo the last change"),
    Redo => ("redo", "Redo the last change"),
    Yank => ("yank", "Yank the selection or character"),
    YankLine => ("yank-line", "Yank the lines the selection touches"),
    PasteAfterOrReplace => ("paste-after-or-replace", "Replace the selection, or paste after the caret"),
    PasteAfter => ("paste-after", "Paste after the selection or caret"),
    ReplaceWithRegister => ("replace-with-register", "Replace the selection or character"),
    PasteBefore => ("paste-before", "Paste before the selection"),
    PasteBeforeOrReplace => ("paste-before-or-replace", "Replace the selection, or paste before the caret"),
    Reindent => ("reindent", "Reindent the selected lines"),
    Indent => ("indent", "Indent the selected lines"),
    Unindent => ("unindent", "Unindent the selected lines"),
    ToggleComments => ("toggle-comments", "Comment or uncomment the selected lines"),
    CutSelection => ("cut-selection", "Yank, then delete the selection or character"),
    CutSelectionForChange => ("cut-selection-for-change", "Yank, then change the selection or character"),
    CutSelectionOrLinesForChange => ("cut-selection-or-lines-for-change", "Yank, then change the selection, or its whole lines"),
    DeleteSelection => ("delete-selection", "Delete the selection or character without yanking"),
    DeleteSelectionForChange => ("delete-selection-for-change", "Delete without yanking, preserving the insertion seam and mode"),

    SelectLine => ("select-line", "Select the current line, then extend downward"),
    ExtendLineAbove => ("extend-line-above", "Extend whole lines above"),
    ExtendLineBelow => ("extend-line-below", "Extend whole lines below"),
    SelectLineUp => ("select-line-up", "Select the current line, then extend upward"),
    SelectAll => ("select-all", "Select all text"),
    CollapseSelectionStart => ("selection-collapse-start", "Collapse each range to its raw start offset"),
    CollapseSelectionHead => ("selection-collapse-head", "Collapse to the raw head without converting half-open endpoints"),
    CollapseSelection => ("selection-collapse", "Collapse selection to the cursor"),
    FlipSelection => ("selection-flip", "Flip the selection anchor and cursor"),
    ExpandSyntaxSelection => ("syntax-extend-selection", "Extend to the enclosing syntax node"),
    ShrinkSyntaxSelection => ("syntax-shrink-selection", "Shrink the syntax selection"),
    SelectSyntaxParent => ("select-syntax-parent", "Select the enclosing syntax node"),
    SelectSyntaxChild => ("select-syntax-child", "Select the first child syntax node"),
    SelectPreviousSyntaxSibling => (
        "select-previous-syntax-sibling",
        "Select the previous sibling syntax node"
    ),
    SelectNextSyntaxSibling => (
        "select-next-syntax-sibling",
        "Select the next sibling syntax node"
    ),
    SelectSyntaxFunction => ("select-syntax-function", "Select the enclosing function"),
    SelectInsideSyntaxFunction => (
        "select-inside-syntax-function",
        "Select inside the enclosing function"
    ),
    SelectSyntaxClass => ("select-syntax-class", "Select the enclosing class-like item"),
    SelectInsideSyntaxClass => (
        "select-inside-syntax-class",
        "Select inside the enclosing class-like item"
    ),
    SelectSyntaxParameter => ("select-syntax-parameter", "Select the enclosing parameter"),
    SelectInsideSyntaxParameter => (
        "select-inside-syntax-parameter",
        "Select inside the enclosing parameter"
    ),
    SelectAroundParentheses => ("select-around-parentheses", "Select around parentheses"),
    SelectInsideParentheses => ("select-inside-parentheses", "Select inside parentheses"),
    SelectAroundSquareBrackets => ("select-around-square-brackets", "Select around square brackets"),
    SelectInsideSquareBrackets => ("select-inside-square-brackets", "Select inside square brackets"),
    SelectAroundBraces => ("select-around-braces", "Select around braces"),
    SelectInsideBraces => ("select-inside-braces", "Select inside braces"),
    SelectAroundAngleBrackets => ("select-around-angle-brackets", "Select around angle brackets"),
    SelectInsideAngleBrackets => ("select-inside-angle-brackets", "Select inside angle brackets"),
    SelectAroundDoubleQuotes => ("select-around-double-quotes", "Select around double quotes"),
    SelectInsideDoubleQuotes => ("select-inside-double-quotes", "Select inside double quotes"),
    SelectAroundSingleQuotes => ("select-around-single-quotes", "Select around single quotes"),
    SelectInsideSingleQuotes => ("select-inside-single-quotes", "Select inside single quotes"),
    SelectAroundBackticks => ("select-around-backticks", "Select around backticks"),
    SelectInsideBackticks => ("select-inside-backticks", "Select inside backticks"),
    SelectInsideTag => ("select-inside-tag", "Select inside the enclosing tag pair"),
    SelectAroundTag => ("select-around-tag", "Select the enclosing tag pair"),
    SelectWordForChange => ("select-word-for-change", "Select words or whitespace for a change"),
    SelectLongWordForChange => ("select-long-word-for-change", "Select WORDs or whitespace for a change"),
    SelectWordForOperator => ("select-word-for-operator", "Select to the next word start for an operator"),
    SelectLongWordForOperator => ("select-long-word-for-operator", "Select to the next WORD start for an operator"),
    SelectWordForDelete => ("select-word-for-delete", "Select to the next word start for a delete"),
    SelectLongWordForDelete => ("select-long-word-for-delete", "Select to the next WORD start for a delete"),
    SelectLinesForOperator => ("select-lines-for-operator", "Select the counted lines for a doubled operator"),
    SelectLinesDownForOperator => ("select-lines-down-for-operator", "Select the current line and the counted lines below it for an operator"),
    SelectLinesUpForOperator => ("select-lines-up-for-operator", "Select the current line and the counted lines above it for an operator"),
    SelectLinesForDelete => ("select-lines-for-delete", "Take whole lines for a delete over several that leaves only blanks on them"),
    SelectInsideWord => ("select-inside-word", "Select the word under the cursor"),
    SelectAroundWord => (
        "select-around-word",
        "Select the word under the cursor and the space beside it"
    ),
    SelectAroundWordKeepIndent => (
        "select-around-word-keep-indent",
        "Select the word under the cursor and the space beside it, but no indentation"
    ),
    SelectInsideLongWord => ("select-inside-long-word", "Select the WORD under the cursor"),
    SelectAroundLongWord => (
        "select-around-long-word",
        "Select the WORD under the cursor and the space beside it"
    ),
    SelectAroundLongWordKeepIndent => (
        "select-around-long-word-keep-indent",
        "Select the WORD under the cursor and the space beside it, but no indentation"
    ),
    SelectInsideParagraph => ("select-inside-paragraph", "Select the paragraph's lines"),
    SelectAroundParagraph => (
        "select-around-paragraph",
        "Select the paragraph's lines and the blank lines beside them"
    ),
    SelectAroundClosestDelimiter => (
        "select-around-closest-delimiter",
        "Select around the closest delimiter pair"
    ),
    SelectInsideClosestDelimiter => (
        "select-inside-closest-delimiter",
        "Select inside the closest delimiter pair"
    ),
    GotoPreviousSyntaxFunction => (
        "goto-previous-syntax-function",
        "Go to the previous function"
    ),
    GotoNextSyntaxFunction => ("goto-next-syntax-function", "Go to the next function"),
    GotoPreviousSyntaxClass => (
        "goto-previous-syntax-class",
        "Go to the previous class-like item"
    ),
    GotoNextSyntaxClass => ("goto-next-syntax-class", "Go to the next class-like item"),
    GotoPreviousSyntaxParameter => (
        "goto-previous-syntax-parameter",
        "Go to the previous parameter"
    ),
    GotoNextSyntaxParameter => ("goto-next-syntax-parameter", "Go to the next parameter"),
    DocumentOutline => ("syntax-document-outline", "Open the document outline"),
    ToggleSyntaxFold => ("syntax-toggle-fold", "Toggle the syntax fold at the cursor"),
    FoldAllSyntax => ("syntax-fold-all", "Fold every syntax region"),
    UnfoldAllSyntax => ("syntax-unfold-all", "Unfold every syntax region"),

    SplitSelectionAtLineEnds => (
        "selection-split-at-line-ends",
        "Place a cursor at the end of every selected line"
    ),
    SplitSelectionAtLineStarts => (
        "selection-split-at-line-starts",
        "Place a cursor at the start of every selected line"
    ),
    KeepPrimarySelection => ("selection-keep-primary", "Drop every selection except the primary"),
    RemovePrimarySelection => ("selection-remove-primary", "Drop the primary selection"),
    CopySelectionDown => ("selection-copy-down", "Add a cursor on the line below"),
    CopySelectionUp => ("selection-copy-up", "Add a cursor on the line above"),
    CopySelectionDownPadded => (
        "selection-copy-down-padded",
        "Add a cursor on the line below, padding it when needed"
    ),
    CopySelectionUpPadded => (
        "selection-copy-up-padded",
        "Add a cursor on the line above, padding it when needed"
    ),
    RotateSelectionForward => ("selection-rotate-forward", "Make the next selection primary"),
    RotateSelectionBackward => ("selection-rotate-backward", "Make the previous selection primary"),
    RotateSelectionContentsForward => (
        "selection-rotate-contents-forward",
        "Rotate selected text forward"
    ),
    RotateSelectionContentsBackward => (
        "selection-rotate-contents-backward",
        "Rotate selected text backward"
    ),
    KeepMatchingSelections => ("selections-keep-matching", "Keep selections matching a regular expression"),
    RemoveMatchingSelections => ("selections-remove-matching", "Remove selections matching a regular expression"),
    AlignSelections => (
        "selections-align",
        "Pad with spaces so every cursor shares the rightmost column"
    ),
    TrimSelections => ("selections-trim", "Trim whitespace from every selection"),
    TrimTrailingWhitespace => (
        "trim-trailing-whitespace",
        "Delete trailing whitespace from every selected line"
    ),
    HardWrap => ("hard-wrap", "Hard-wrap the selection"),
    Reflow => ("reflow", "Reflow paragraphs in the selection"),
    InsertText => ("insert-text", "Insert literal text at each caret"),
    JoinSelections => ("join-selections", "Join the selected lines with a typed delimiter"),
    JoinLines => ("join-lines", "Join the selected lines, or the line below, with a space"),
    JoinLinesDown => ("join-lines-down", "Join the selected lines, or the counted lines, with a space"),
    FormatTable => ("format-table", "Align the columns of the selected table"),

    Search => ("search", "Search for text, ignoring case"),
    SearchRegex => ("search-regex", "Search with a regular expression"),
    SearchCursorForward => ("search-cursor-forward", "Move to the next regular-expression match"),
    SearchCursorBackward => ("search-cursor-backward", "Move to the previous regular-expression match"),
    SearchCursorWordForward => ("search-cursor-word-forward", "Search forward for the word at the primary caret"),
    SearchCursorWordBackward => ("search-cursor-word-backward", "Search backward for the word at the primary caret"),
    SearchCursorRepeat => ("search-cursor-repeat", "Repeat cursor search in its remembered direction"),
    SearchCursorReverse => ("search-cursor-reverse", "Repeat cursor search in the opposite direction"),
    SearchNext => ("search-next", "Select only the next search match"),
    SearchPrevious => ("search-previous", "Select only the previous search match"),
    SearchExtendNext => ("search-extend-next", "Add the next search match as the primary selection"),
    SearchExtendPrevious => ("search-extend-previous", "Add the previous search match as the primary selection"),
    SearchSelectAllMatches => ("search-select-all-matches", "Select every match of the current search"),
    SearchSetFromSelection => ("search-set-from-selection", "Use the selection or word as the search"),

    MediaShowPage => ("media-show-page", "Display the selected PDF page"),
    MediaZoomIn => ("media-zoom-in", "Zoom into the image or PDF"),
    MediaZoomOut => ("media-zoom-out", "Zoom out of the image or PDF"),
    MediaFit => ("media-fit", "Fit the image or PDF page in its pane"),
    MediaActualSize => ("media-actual-size", "Show media at actual raster size"),
    MediaPanLeft => ("media-pan-left", "Pan media left"),
    MediaPanRight => ("media-pan-right", "Pan media right"),
    MediaMoveUp => ("media-move-up", "Move up in media; previous PDF page at fit"),
    MediaMoveDown => ("media-move-down", "Move down in media; next PDF page at fit"),
    MediaCopySelection => ("media-copy-selection", "Copy selected PDF text or image region"),
    MediaBack => ("media-back", "Fit media, clear selection, or leave preview"),
    MediaSelectAll => ("media-select-all", "Select all PDF text or the whole image"),
    MediaSelectionClear => ("media-selection-clear", "Clear the selected PDF text or image region"),
    MediaLeave => ("media-leave", "Leave the image or PDF for its page list or directory"),

    AlignViewCenter => ("view-align-center", "Center the cursor line in the view"),
    AlignViewTop => ("view-align-top", "Align the cursor line at the top"),
    AlignViewBottom => ("view-align-bottom", "Align the cursor line at the bottom"),
    AlignViewMiddle => ("view-align-middle", "Center the cursor column in the view"),
    ScrollViewDown => ("view-scroll-down", "Scroll the view down"),
    ScrollViewUp => ("view-scroll-up", "Scroll the view up"),
    GotoWindowTop => ("goto-window-top", "Move to the top of the view"),
    GotoWindowCenter => ("goto-window-center", "Move to the center of the view"),
    GotoWindowBottom => ("goto-window-bottom", "Move to the bottom of the view"),
    GotoFile => ("goto-file", "Open the file or web link under the cursor"),
    GotoWord => (
        "goto-word",
        "Label visible words by proximity and jump to one"
    ),
    ToggleSoftWrap => ("toggle-soft-wrap", "Toggle soft wrapping"),
    ToggleWhitespace => ("toggle-whitespace", "Toggle whitespace markers"),
    PreviewDocument => ("preview-document", "Preview selection or buffer (native window)"),
    ToggleMarkdownRender => (
        "toggle-markdown-render",
        "Show a Markdown document as formatted text, or return to its source"
    ),
    ToggleFocus => ("toggle-focus", "Toggle cursor focus fading"),
    ToggleZen => ("toggle-zen", "Toggle the centred, maximized writing view"),
    ToggleZenLeft => ("toggle-zen-left", "Toggle the left-aligned writing view"),
    ToggleZenRight => ("toggle-zen-right", "Toggle the right-aligned writing view"),
    AgentReview => ("agent-review", "Switch between your panes and the review of changes"),
    AgentReviewForm => ("agent-review-form", "Switch the reviewed diff between side by side and unified"),
    AgentReviewOpenFile => ("agent-review-open-file", "Open the reviewed file at this line"),
    AgentReviewTerminal => ("agent-review-terminal", "Choose the terminal below the reviewed diff"),
    AgentReviewHideTerminal => ("agent-review-hide-terminal", "Hide or show the terminal below the reviewed diff"),
    AgentReviewCompare => ("agent-review-compare", "Choose what the changes tree compares"),
    AgentReviewSnapshot => ("agent-review-snapshot", "Take a snapshot of the working tree to compare later changes with"),
    AgentReviewWorktree => ("agent-review-worktree", "Choose the worktree whose changes the agent review shows"),
    AgentFeedback => ("agent-feedback", "Quote the selected lines into the feedback for a terminal"),
    AgentFeedbackSend => ("agent-feedback-send", "Paste the feedback into a terminal without pressing Enter"),
    AgentFeedbackShow => ("agent-feedback-show", "Show or hide the feedback for a terminal"),
    ToggleFullscreen => (
        "toggle-fullscreen",
        "Toggle the active pane across the whole editor area"
    ),

    OpenExplorer => (
        "directory-open",
        "Open file explorer in the active buffer's directory"
    ),
    ToggleDirectoryTree => ("directory-tree-toggle", "Show or hide the directory tree"),
    FocusDirectoryTree => ("directory-tree-focus", "Reveal the active file in the directory tree"),
    DirectoryTreeUp => ("directory-tree-up", "Select the previous tree entry"),
    DirectoryTreeDown => ("directory-tree-down", "Select the next tree entry"),
    DirectoryTreeCollapse => ("directory-tree-collapse", "Collapse the selected directory"),
    DirectoryTreeSelectParent => ("directory-tree-select-parent", "Select the parent directory"),
    DirectoryTreeExpand => ("directory-tree-expand", "Expand the selected directory"),
    DirectoryTreeSelectFirstChild => ("directory-tree-select-first-child", "Select the first visible child"),
    DirectoryPaste => ("directory-paste", "Stage directory entries after the current row, or paste text"),
    DirectoryTreeSearch => ("directory-tree-search", "Search visible tree entry names with a regex"),
    DirectoryTreeSearchNext => ("directory-tree-search-next", "Select the next matching tree entry"),
    DirectoryTreeSearchPrevious => ("directory-tree-search-previous", "Select the previous matching tree entry"),
    DirectoryTreeFirst => ("directory-tree-first", "Select the workspace root"),
    DirectoryTreeLast => ("directory-tree-last", "Select the last visible tree entry"),
    DirectoryTreePageUp => ("directory-tree-page-up", "Move up one tree page"),
    DirectoryTreePageDown => ("directory-tree-page-down", "Move down one tree page"),
    DirectoryTreeOpen => ("directory-tree-open", "Open the selected tree file"),
    DirectoryTreeClose => ("directory-tree-close", "Return focus to the previous pane"),
    DirectoryTreeRefresh => ("directory-tree-refresh", "Refresh the selected tree directory"),
    DirectoryTreeLegend => ("directory-tree-legend", "Toggle the directory tree legend"),
    DirectoryTreeVertical => ("directory-tree-open-vertical", "Open the file in a vertical split"),
    DirectoryTreeHorizontal => ("directory-tree-open-horizontal", "Open the file in a horizontal split"),
    DirectoryTreePane1 => ("directory-tree-pane-1", "Open the file in pane 1"),
    DirectoryTreePane2 => ("directory-tree-pane-2", "Open the file in pane 2"),
    DirectoryTreePane3 => ("directory-tree-pane-3", "Open the file in pane 3"),
    DirectoryTreePane4 => ("directory-tree-pane-4", "Open the file in pane 4"),
    DirectoryTreePane5 => ("directory-tree-pane-5", "Open the file in pane 5"),
    DirectoryTreePane6 => ("directory-tree-pane-6", "Open the file in pane 6"),
    DirectoryTreePane7 => ("directory-tree-pane-7", "Open the file in pane 7"),
    DirectoryTreePane8 => ("directory-tree-pane-8", "Open the file in pane 8"),
    DirectoryTreePane9 => ("directory-tree-pane-9", "Open the file in pane 9"),
    DirectoryTreeNew => ("directory-tree-new", "Create a file or directory"),
    DirectoryTreeRename => ("directory-tree-rename", "Rename the selected entry"),
    DirectoryTreeDelete => ("directory-tree-delete", "Delete the selected entry"),
    DirectoryTreeMove => ("directory-tree-move", "Move the selected entry"),
    OpenWorkingDirectoryExplorer => (
        "directory-open-working-directory",
        "Open file explorer in the working directory"
    ),
    OpenFilePicker => (
        "open-file-picker",
        "Open the finder over the project's files, buffers, and terminals"
    ),
    OpenAllFilesPicker => (
        "open-all-files-picker",
        "Open the finder over the project, including files Git ignores"
    ),
    OpenPathFilePicker => (
        "open-path-file-picker",
        "Open the finder in a chosen path, including files Git ignores"
    ),
    OpenDirectoryFilePicker => (
        "directory-open-file-picker",
        "Fuzzy-find a file or directory below the active directory"
    ),
    OpenFuzzyGrep => (
        "search-open-fuzzy-grep",
        "Open the finder in content mode over files, buffers, and terminals"
    ),
    OpenDirectoryFuzzyGrep => (
        "directory-open-fuzzy-grep",
        "Fuzzy-search file contents below the active directory"
    ),
    OpenDirectoryEntry => ("directory-open-entry", "Open the selected directory entry"),
    OpenParentDirectory => ("directory-open-parent", "Open the parent directory"),
    RefreshDirectory => ("directory-refresh", "Reload the directory from disk"),
    ToggleHiddenFiles => ("directory-toggle-hidden-files", "Show or hide dotfiles"),
    ToggleDirectoryDetails => ("directory-toggle-details", "Show or hide file details in the explorer"),
    ChooseExplorerOrder => ("directory-choose-order", "Choose the order the explorer lists entries in"),
    OpenExplorerSystem => ("directory-open-system", "Open in system file manager"),
    OpenExplorerFinder => ("directory-open-finder", "Open finder in the current directory"),
    OpenChangedFile => ("git-open-changed-file", "Open the file on this line"),
    StageAllChangedFiles => ("git-stage-all-changed-files", "Stage every changed file"),
    CheckoutBranch => ("git-checkout-branch", "Check out this branch locally"),
    CreateBranch => ("git-create-branch", "Create a branch at the one on this line and switch to it"),
    DeleteBranch => ("git-delete-branch", "Delete the branch on this line, after a confirmation"),
    MergeBranch => ("git-merge-branch", "Review merging this branch into the current branch"),
    OpenGitConflicts => ("git-conflicts", "Open unresolved Git conflicts"),
    OpenGitConflict => ("git-open-conflict", "Open this conflict at its first unresolved region"),
    ContinueMerge => ("git-merge-continue", "Review the resolved index and write a merge commit message"),
    AbortMerge => ("git-merge-abort", "Review and confirm aborting the active merge"),
    NextConflict => ("git-conflict-next", "Go to the next unresolved region or file"),
    PreviousConflict => ("git-conflict-previous", "Go to the previous unresolved region or file"),
    KeepConflictCurrent => ("git-conflict-keep-current", "Keep Current in this region as an undoable edit"),
    TakeConflictOther => ("git-conflict-take-other", "Take Other in this region as an undoable edit"),
    InspectConflictSides => ("git-conflict-sides", "Inspect Base, Current and Other index stages"),
    ResolveConflictLiteralMarkers => ("git-conflict-resolve-literal-markers", "Review staging literal marker text as resolved"),
    ResolveConflict => ("git-conflict-resolve", "Review staging this saved file or deletion as resolved"),
    ReturnToGitConflicts => ("git-conflict-list", "Return to the unresolved conflict list"),
    KeepConflictFileCurrent => ("git-conflict-file-current", "Review replacing the whole file with Current"),
    TakeConflictFileOther => ("git-conflict-file-other", "Review replacing the whole file with Other"),
    MergeReviewApprove => ("git-review-approve", "Approve the reviewed Git operation"),
    MergeReviewCancel => ("git-review-cancel", "Cancel this Git review"),
    MergeReviewBack => ("git-review-back", "Return to the Git review"),
    MergeReviewNext => ("git-review-next", "Select the next review row or action"),
    MergeReviewPrevious => ("git-review-previous", "Select the previous review row or action"),
    MergeReviewLeft => ("git-review-left", "Select Approve in the review footer"),
    MergeReviewRight => ("git-review-right", "Select Cancel in the review footer"),
    MergeReviewEnter => ("git-review-enter", "Inspect a change or activate the selected review action"),
    FetchBranch => ("git-fetch-branch", "Fetch this remote branch or local branch upstream"),
    PullBranch => ("git-pull-branch", "Fast-forward the current branch onto what it tracks"),
    PushBranch => ("git-push-branch", "Publish this branch to what it tracks"),
    OpenWorktree => ("git-open-worktree", "Attach to the worktree on this line"),
    CreateWorktree => (
        "git-create-worktree",
        "Create a worktree for this branch; attach in persistent mode"
    ),
    CreateNewWorktree => (
        "git-create-new-worktree",
        "Create a new branch and worktree from this checkout; attach in persistent mode"
    ),
    RemoveWorktree => ("git-remove-worktree", "Remove the worktree on this row, leaving its branch"),
    ReviewWorktree => ("git-review-worktree", "Show the changes of the worktree on this row in the agent review"),
    NextGitNetworkPage => ("git-network-next-page", "Show the next commit network page"),
    PreviousGitNetworkPage => ("git-network-previous-page", "Show the previous commit network page"),
    NextGitLogPage => ("git-log-next-page", "Show the next page of the Git log"),
    PreviousGitLogPage => ("git-log-previous-page", "Show the previous page of the Git log"),
    OpenGitCommit => ("git-open-commit", "Open the commit on this log, network or blame row"),
    OpenWorkspaceSearchResult => (
        "search-open-workspace-result",
        "Open the workspace-search result on this line"
    ),
    OverrideSettingLanguage => ("override-setting-language", "Override indentation for a language"),
    OverrideSettingPattern => ("override-setting-pattern", "Override indentation for a file pattern"),
    RemoveSettingOverride => ("remove-setting-override", "Remove the indentation override"),
    ActivateSetting => ("activate-setting", "Change the setting on this line"),
    OpenSettings => ("open-settings", "Open editor settings"),
    OpenThemeSettings => ("open-theme-settings", "Choose and save the editor theme"),
    SplitVertical => ("pane-split-vertical", "Create a side-by-side split"),
    SplitHorizontal => ("pane-split-horizontal", "Create a stacked split"),
    Save => ("save", "Write the active buffer"),
    ForceSave => ("force-save", "Write the active buffer, replacing an existing file"),
    // Quitting has no key binding on purpose: leaving the editor is a typed
    // decision, so `:quit[!]` and `:q[!]` are the whole surface for it.
    ShowHelp => ("show-help", "Open general or contextual Runyte help"),
    ShowAbout => ("show-about", "Introduce Runyte and show its version"),
    ShowTutorial => ("show-tutorial", "Open the interactive Runyte tutorial"),
    FocusWindowLeft => ("pane-focus-left", "Focus the pane to the left"),
    FocusWindowDown => ("pane-focus-down", "Focus the pane below"),
    FocusWindowUp => ("pane-focus-up", "Focus the pane above"),
    FocusWindowRight => ("pane-focus-right", "Focus the pane to the right"),
    ToggleFloatingPane => ("pane-floating-toggle", "Toggle the last floating pane"),
    NewFloatingPane => ("pane-floating-new", "Create a floating scratch pane"),
    OpenFloatingPane => ("pane-floating-open", "Open this buffer in a new floating pane"),
    ToggleAllFloatingPanes => ("pane-floating-toggle-all", "Show or hide all floating panes"),
    FloatPane => ("pane-float", "Float the active pane"),
    DockPane => ("pane-dock", "Dock the active floating pane"),
    HideFloatingPane => ("pane-floating-hide", "Hide the active floating pane"),
    HideFloatingPanes => ("pane-floating-hide-all", "Hide all floating panes"),
    ToggleFloatingTerminal => ("terminal-floating-toggle", "Toggle the last floating terminal"),
    NewFloatingTerminal => ("terminal-floating-new", "Create a floating terminal"),
    NextFloatingTerminal => ("terminal-floating-next", "Focus the next floating terminal"),
    MovePane => ("pane-move", "Preview moving the active pane"),
    MergePane => ("pane-merge", "Preview merging neighbours into this pane"),
    NextWindow => ("pane-next", "Focus the next pane"),
    SwapWindow => ("pane-swap", "Swap this pane's content with the previously focused pane"),
    MoveWindowLeft => (
        "pane-move-left",
        "Move pane to the left edge, full height"
    ),
    MoveWindowDown => (
        "pane-move-down",
        "Move pane to the bottom edge, full width"
    ),
    MoveWindowUp => (
        "pane-move-up",
        "Move pane to the top edge, full width"
    ),
    MoveWindowRight => (
        "pane-move-right",
        "Move pane to the right edge, full height"
    ),
    CloseWindow => ("pane-close", "Close the active pane"),
    OnlyWindow => ("pane-only", "Close every pane except the active pane"),
    EqualizeWindows => (
        "pane-equalize",
        "Equalize pane widths, then pane heights within each column"
    ),

    TerminalUndoPaste => ("terminal-undo-paste", "Ask the child to erase the last paste"),
    TerminalEnterInput => ("terminal-enter-input", "Return to live terminal input"),
    TerminalPaste => ("terminal-paste", "Send register text to the terminal child"),
    TerminalSendKey => ("terminal-send-key", "Send a key to the program"),
    TerminalClipboardPasteText => ("terminal-clipboard-paste-text", "Send clipboard text to the terminal child"),
    TerminalSearch => ("terminal-search", "Search captured terminal output"),
    TerminalSearchRegex => ("terminal-search-regex", "Search terminal output with a regex"),
    TerminalSearchNext => ("terminal-search-next", "Select the next terminal review match"),
    TerminalSearchPrevious => ("terminal-search-previous", "Select the previous terminal review match"),
    OpenTerminal => ("terminal-open", "Start a terminal in this pane"),
    OpenTerminalFileDirectory => (
        "terminal-open-file-directory",
        "Run a terminal in the active file's directory"
    ),
    OpenTerminalDirectoryRoot => (
        "terminal-open-directory-root",
        "Open a terminal in the directory the explorer shows"
    ),
    OpenTerminalSelectedDirectory => (
        "terminal-open-selected-directory",
        "Run a terminal at the selected directory"
    ),
    OpenTerminalSessionDirectory => (
        "terminal-open-session-directory",
        "Run a terminal at another terminal's last safe directory"
    ),
    OpenTerminalList => ("terminal-open-list", "Show the running terminals"),
    ShowTerminal => ("terminal-show", "Show a terminal by number or name"),
    RenameTerminal => ("terminal-rename", "Name the active terminal session"),
    LeaveTerminal => ("terminal-leave", "Show this pane's buffer again"),
    CopyTerminalOutput => (
        "terminal-copy-output",
        "Open this terminal's output as a buffer"
    ),
    SendToTerminal => ("terminal-send", "Send the selection to a terminal"),

    DeleteWordBackward => ("delete-word-backward", "Delete the previous word"),
    DeleteWordForward => ("delete-word-forward", "Delete the next word"),
    DeleteToLineStart => ("delete-to-line-start", "Delete to the start of the line"),
    DeleteToLineEnd => ("delete-to-line-end", "Delete to the end of the line"),
    DeleteCharBackward => ("delete-char-backward", "Delete the previous character"),
    DeleteCharForward => ("delete-char-forward", "Delete the next character"),
    InsertNewline => ("insert-newline", "Insert a new line"),
    InsertTab => ("insert-indent", "Insert configured indentation"),
    InsertLiteralTab => ("insert-other-indent", "Insert the other indentation style"),
    CommitUndoCheckpoint => ("commit-undo-checkpoint", "Commit an undo checkpoint"),

    GotoDefinition => ("goto-definition", "Go to definition"),
    GotoDeclaration => ("goto-declaration", "Go to declaration"),
    GotoTypeDefinition => ("goto-type-definition", "Go to type definition"),
    GotoReferences => ("goto-references", "Go to references"),
    GotoImplementation => ("goto-implementation", "Go to implementation"),
    NewBuffer => ("new-buffer", "Open a new scratch buffer"),
    OpenNavigator => ("open-navigator", "Navigate open buffers and terminals"),
    PreviousDestination => ("previous-destination", "Return to the previous destination in this pane"),
    PreviousSession => ("session-previous", "Return to the previously visited persistent session"),
    Session1 => ("session-1", "Attach to persistent session 1"),
    Session2 => ("session-2", "Attach to persistent session 2"),
    Session3 => ("session-3", "Attach to persistent session 3"),
    Session4 => ("session-4", "Attach to persistent session 4"),
    Session5 => ("session-5", "Attach to persistent session 5"),
    Session6 => ("session-6", "Attach to persistent session 6"),
    Session7 => ("session-7", "Attach to persistent session 7"),
    Session8 => ("session-8", "Attach to persistent session 8"),
    Session9 => ("session-9", "Attach to persistent session 9"),
    NextRunningSession => ("session-next-running", "Visit the next running persistent session"),
    PreviousRunningSession => ("session-previous-running", "Visit the previous running persistent session"),
    OpenSessionDirectory => ("session-open-directory", "Open a directory as a persistent session"),
    OpenExplorerSession => ("session-open-explorer", "Open persistent session here"),
    OpenExplorerWorkspace => ("directory-open-workspace", "Change to this directory's workspace, making one if needed"),
    OpenBufferPicker => ("open-buffer-picker", "Open the buffer picker"),
    ListAccept => ("list-accept", "Activate the selected row"),
    ListOpenActions => ("list-open-actions", "Open actions or cycle the list"),
    ListBackspace => ("list-backspace", "Delete the last filter character"),
    ListNext => ("list-next", "Select the next row"),
    ListPrevious => ("list-previous", "Select the previous row"),
    ListPageDown => ("list-page-down", "Move the selection one page down"),
    ListPageUp => ("list-page-up", "Move the selection one page up"),
    ListFirst => ("list-first", "Select the first row"),
    ListLast => ("list-last", "Select the last row"),
    ListTogglePreview => ("list-toggle-preview", "Show or hide the preview"),
    ListCloseTarget => ("list-close-target", "Close or stop the selected target"),
    ListClearFilter => ("list-clear-filter", "Clear the filter"),
    ListClose => ("list-close", "Close the list"),
    OpenSessionDestinations => (
        "session-open-destinations",
        "Open the selected running session's destinations"
    ),
    GlobalSearch => ("search-workspace", "Search the workspace, ignoring case"),
    GlobalSearchRegex => (
        "search-workspace-regex",
        "Search the workspace with a regular expression"
    ),
    ShowDocumentation => ("show-documentation", "Show documentation"),
    DocumentSymbols => ("document-symbols", "Open document symbols"),
    WorkspaceSymbols => ("workspace-symbols", "Open workspace symbols"),
    Diagnostics => ("diagnostics", "Open diagnostics"),
    TriggerCompletion => ("trigger-completion", "Ask the language server for completions"),
    JumpBackward => ("jump-backward", "Jump to the previous position"),
    JumpForward => ("jump-forward", "Jump to the next position"),
    JumpBackwardBuffer => (
        "jump-backward-buffer",
        "Jump to the previous buffer or terminal surface"
    ),
    JumpForwardBuffer => (
        "jump-forward-buffer",
        "Jump to the next buffer or terminal surface"
    ),
    RenameSymbol => ("rename-symbol", "Rename symbol"),
    CodeAction => ("code-action", "Apply a code action"),
    ClipboardPasteAfter => ("clipboard-paste-after", "Paste from the system clipboard"),
    ClipboardPasteBefore => ("clipboard-paste-before", "Paste before from the system clipboard"),
    ClipboardYank => ("clipboard-yank", "Yank to the system clipboard"),
    ClipboardPaste => ("clipboard-paste", "Paste an image or text from the clipboard"),
    InsertRegister => ("insert-register", "Insert a register literally at each caret"),
    SelectRegister => ("register-select", "Select a register"),
    RecordMacro => ("macro-record", "Record a macro named by the next key"),
    RecordDefaultMacro => ("macro-record-default", "Start recording the default macro"),
    StopMacroRecording => ("macro-stop-recording", "Stop recording the current macro"),
    ReplayMacro => ("macro-replay", "Replay the macro named by the next key"),
    ReplayMacroOrLast => ("macro-replay-or-last", "Replay a named macro, or the last replayed macro with @"),
    ReplayLastMacro => ("macro-replay-last", "Replay the last replayed macro"),
    RepeatLastChange => ("repeat-last-change", "Repeat the last text change"),
    RepeatLastChangeCommand => ("repeat-last-change-command", "Repeat the last change command, even one that changed nothing"),
    ReplayDefaultMacro => ("macro-replay-default", "Replay the default macro"),
    ListMacros => ("macro-list", "List the recorded macros"),
    ShellPipe => ("shell-pipe", "Pipe the selection through a shell command"),
    MatchPair => ("match-pair", "Go to the matching text delimiter"),
    MatchBracket => ("match-bracket", "Go to the matching syntax bracket"),
}

impl EditorCommand {
    /// Legacy writable-buffer gate. This is not the semantic transaction effect.
    /// See `descriptor().policy.buffer_mutation` for that separate contract.
    ///
    /// A read-only buffer refuses these, so the same predicate has to answer
    /// both "may this run" and "is this worth listing in help". Advertising a
    /// key that only ever reports a refusal is worse than omitting it.
    pub const fn is_mutating(self) -> bool {
        self.action_policy().requires_writable_buffer
    }

    pub const fn capability(self) -> Option<CommandCapability> {
        match self {
            Self::ToggleFloatingTerminal
            | Self::NewFloatingTerminal
            | Self::NextFloatingTerminal => Some(CommandCapability::Terminals),
            Self::PreviousSession
            | Self::Session1
            | Self::Session2
            | Self::Session3
            | Self::Session4
            | Self::Session5
            | Self::Session6
            | Self::Session7
            | Self::Session8
            | Self::Session9
            | Self::NextRunningSession
            | Self::PreviousRunningSession
            | Self::OpenSessionDirectory
            | Self::OpenExplorerSession => Some(CommandCapability::PersistentSession),
            Self::OpenExplorerWorkspace => Some(CommandCapability::Workspace),
            Self::MatchBracket
            | Self::ExpandSyntaxSelection
            | Self::ShrinkSyntaxSelection
            | Self::SelectSyntaxParent
            | Self::SelectSyntaxChild
            | Self::SelectPreviousSyntaxSibling
            | Self::SelectNextSyntaxSibling
            | Self::SelectSyntaxFunction
            | Self::SelectInsideSyntaxFunction
            | Self::SelectSyntaxClass
            | Self::SelectInsideSyntaxClass
            | Self::SelectSyntaxParameter
            | Self::SelectInsideSyntaxParameter
            | Self::GotoPreviousSyntaxFunction
            | Self::GotoNextSyntaxFunction
            | Self::GotoPreviousSyntaxClass
            | Self::GotoNextSyntaxClass
            | Self::GotoPreviousSyntaxParameter
            | Self::GotoNextSyntaxParameter
            | Self::DocumentOutline
            | Self::ToggleSyntaxFold
            | Self::FoldAllSyntax
            | Self::UnfoldAllSyntax => Some(CommandCapability::Syntax),
            Self::GotoDefinition
            | Self::GotoDeclaration
            | Self::GotoTypeDefinition
            | Self::GotoReferences
            | Self::GotoImplementation
            | Self::ShowDocumentation
            | Self::DocumentSymbols
            | Self::WorkspaceSymbols
            | Self::TriggerCompletion
            | Self::RenameSymbol
            | Self::CodeAction => Some(CommandCapability::LspDocument),
            Self::FetchBranch => Some(CommandCapability::GitFetchBranch),
            Self::ContinueMerge => Some(CommandCapability::GitMergeContinue),
            Self::AbortMerge => Some(CommandCapability::GitMergeActive),
            Self::KeepConflictFileCurrent | Self::TakeConflictFileOther => {
                Some(CommandCapability::GitConflictWhole)
            }
            Self::OpenGitConflict
            | Self::NextConflict
            | Self::PreviousConflict
            | Self::KeepConflictCurrent
            | Self::TakeConflictOther
            | Self::InspectConflictSides
            | Self::ResolveConflict
            | Self::ResolveConflictLiteralMarkers => Some(CommandCapability::GitConflict),
            _ if matches!(self.category(), CommandCategory::Git) => {
                Some(CommandCapability::GitProject)
            }
            _ if matches!(self.category(), CommandCategory::Terminal) => {
                Some(CommandCapability::Terminals)
            }
            _ => None,
        }
    }

    pub const fn category(self) -> CommandCategory {
        match self {
            Self::ModeEnter | Self::OpenCommandPalette => CommandCategory::Application,
            Self::FitSelectionForNormalMode
            | Self::MoveLeft
            | Self::MoveRight
            | Self::MoveUp
            | Self::MoveDown
            | Self::MoveLineStart
            | Self::MoveLineEnd
            | Self::MoveLineEndDown
            | Self::MoveFirstNonWhitespace
            | Self::MoveFirstNonBlank
            | Self::MoveFirstNonBlankDown
            | Self::MoveToPastedText
            | Self::MoveToUndoneChange
            | Self::GotoCountedLine
            | Self::ExtendByCount
            | Self::MoveFileStart
            | Self::MoveFileEnd
            | Self::MoveLastLine
            | Self::MoveWordForward
            | Self::MoveWordBackward
            | Self::MoveWordEnd
            | Self::MoveWordEndBackward
            | Self::MoveLongWordEndBackward
            | Self::MoveLongWordForward
            | Self::MoveLongWordBackward
            | Self::MoveLongWordEnd
            | Self::MoveLeftOnLine
            | Self::MoveRightOnLine
            | Self::MoveWordOrEmptyRowForward
            | Self::MoveWordOrEmptyRowBackward
            | Self::MoveLongWordOrEmptyRowForward
            | Self::MoveLongWordOrEmptyRowBackward
            | Self::MoveWordEndForward
            | Self::MoveLongWordEndForward
            | Self::GotoNextParagraph
            | Self::GotoNextParagraphBoundary
            | Self::GotoPreviousParagraphBoundary
            | Self::GotoPreviousParagraph
            | Self::FindNextCharOnLine
            | Self::FindPreviousCharOnLine
            | Self::FindTillNextCharOnLine
            | Self::FindTillPreviousCharOnLine
            | Self::RepeatFind
            | Self::RepeatFindReverse
            | Self::FindNextChar
            | Self::FindPreviousChar
            | Self::FindTillNextChar
            | Self::FindTillPreviousChar
            | Self::PageUp
            | Self::PageDown
            | Self::HalfPageUp
            | Self::HalfPageDown
            | Self::GotoWindowTop
            | Self::GotoWindowCenter
            | Self::GotoWindowBottom
            | Self::GotoFile
            | Self::GotoWord
            | Self::JumpBackward
            | Self::JumpForward
            | Self::JumpBackwardBuffer
            | Self::JumpForwardBuffer => CommandCategory::Movement,
            Self::InsertCounted
            | Self::BlockCut
            | Self::BlockChange
            | Self::BlockYank
            | Self::BlockPut
            | Self::BlockReplace
            | Self::BlockInsert
            | Self::BlockAppend
            | Self::BlockLowercase
            | Self::BlockUppercase
            | Self::BlockToggleCase
            | Self::BlockIndent
            | Self::BlockUnindent
            | Self::NumberIncrement
            | Self::NumberDecrement
            | Self::NumberIncrementProgressive
            | Self::NumberDecrementProgressive
            | Self::InsertAtLastInsert
            | Self::AppendAfter
            | Self::InsertLineStart
            | Self::InsertLineEnd
            | Self::OpenLineBelow
            | Self::OpenLineAbove
            | Self::ReplaceChar
            | Self::SurroundAdd
            | Self::SurroundReplace
            | Self::SurroundDelete
            | Self::ToggleCase
            | Self::Lowercase
            | Self::Uppercase
            | Self::CutCharacters
            | Self::CutCharactersForChange
            | Self::ToggleCaseCharacters
            | Self::ReplaceCharacters
            | Self::YankLines
            | Self::Undo
            | Self::Redo
            | Self::Yank
            | Self::YankLine
            | Self::PasteAfterOrReplace
            | Self::PasteAfter
            | Self::ReplaceWithRegister
            | Self::PasteBefore
            | Self::PasteBeforeOrReplace
            | Self::Reindent
            | Self::Indent
            | Self::Unindent
            | Self::ToggleComments
            | Self::CutSelection
            | Self::CutSelectionForChange
            | Self::CutSelectionOrLinesForChange
            | Self::DeleteSelection
            | Self::DeleteSelectionForChange
            | Self::DeleteWordBackward
            | Self::DeleteWordForward
            | Self::DeleteToLineStart
            | Self::DeleteToLineEnd
            | Self::DeleteCharBackward
            | Self::DeleteCharForward
            | Self::InsertNewline
            | Self::InsertTab
            | Self::InsertLiteralTab
            | Self::CommitUndoCheckpoint
            | Self::ShellPipe => CommandCategory::Editing,
            Self::SelectionUndo
            | Self::SelectionRedo
            | Self::SelectLine
            | Self::SelectLineUp
            | Self::ExtendLineAbove
            | Self::ExtendLineBelow
            | Self::SelectAll
            | Self::CollapseSelection
            | Self::CollapseSelectionStart
            | Self::CollapseSelectionHead
            | Self::FlipSelection
            | Self::BlockSwitchCorner
            | Self::BlockSwitchCornerHorizontal
            | Self::BlockExtendLineEnd
            | Self::SelectLastVisual
            | Self::SplitSelectionAtLineEnds
            | Self::SplitSelectionAtLineStarts
            | Self::KeepPrimarySelection
            | Self::RemovePrimarySelection
            | Self::CopySelectionDown
            | Self::CopySelectionUp
            | Self::CopySelectionDownPadded
            | Self::CopySelectionUpPadded
            | Self::RotateSelectionForward
            | Self::RotateSelectionBackward
            | Self::RotateSelectionContentsForward
            | Self::RotateSelectionContentsBackward
            | Self::KeepMatchingSelections
            | Self::RemoveMatchingSelections
            | Self::AlignSelections
            | Self::TrimSelections
            | Self::SelectAroundParentheses
            | Self::SelectInsideParentheses
            | Self::SelectAroundSquareBrackets
            | Self::SelectInsideSquareBrackets
            | Self::SelectAroundBraces
            | Self::SelectInsideBraces
            | Self::SelectAroundAngleBrackets
            | Self::SelectInsideAngleBrackets
            | Self::SelectAroundDoubleQuotes
            | Self::SelectInsideDoubleQuotes
            | Self::SelectAroundSingleQuotes
            | Self::SelectInsideSingleQuotes
            | Self::SelectAroundBackticks
            | Self::SelectInsideBackticks
            | Self::SelectAroundClosestDelimiter
            | Self::SelectInsideClosestDelimiter
            | Self::SelectInsideTag
            | Self::SelectAroundTag
            | Self::SelectWordForChange
            | Self::SelectLongWordForChange
            | Self::SelectWordForOperator
            | Self::SelectLongWordForOperator
            | Self::SelectWordForDelete
            | Self::SelectLongWordForDelete
            | Self::SelectLinesForOperator
            | Self::SelectLinesDownForOperator
            | Self::SelectLinesUpForOperator
            | Self::SelectLinesForDelete
            | Self::SelectInsideWord
            | Self::SelectAroundWord
            | Self::SelectAroundWordKeepIndent
            | Self::SelectAroundLongWordKeepIndent
            | Self::SelectInsideLongWord
            | Self::SelectAroundLongWord
            | Self::SelectInsideParagraph
            | Self::SelectAroundParagraph => CommandCategory::Selection,
            Self::HardWrap
            | Self::Reflow
            | Self::InsertText
            | Self::JoinSelections
            | Self::JoinLines
            | Self::JoinLinesDown
            | Self::FormatTable
            | Self::TrimTrailingWhitespace => CommandCategory::Editing,
            Self::ExpandSyntaxSelection
            | Self::ShrinkSyntaxSelection
            | Self::SelectSyntaxParent
            | Self::SelectSyntaxChild
            | Self::SelectPreviousSyntaxSibling
            | Self::SelectNextSyntaxSibling
            | Self::SelectSyntaxFunction
            | Self::SelectInsideSyntaxFunction
            | Self::SelectSyntaxClass
            | Self::SelectInsideSyntaxClass
            | Self::SelectSyntaxParameter
            | Self::SelectInsideSyntaxParameter
            | Self::GotoPreviousSyntaxFunction
            | Self::GotoNextSyntaxFunction
            | Self::GotoPreviousSyntaxClass
            | Self::GotoNextSyntaxClass
            | Self::GotoPreviousSyntaxParameter
            | Self::GotoNextSyntaxParameter
            | Self::DocumentOutline
            | Self::ToggleSyntaxFold
            | Self::FoldAllSyntax
            | Self::UnfoldAllSyntax => CommandCategory::Syntax,
            Self::Search
            | Self::SearchRegex
            | Self::SearchCursorForward
            | Self::SearchCursorBackward
            | Self::SearchCursorWordForward
            | Self::SearchCursorWordBackward
            | Self::SearchCursorRepeat
            | Self::SearchCursorReverse
            | Self::SearchNext
            | Self::SearchPrevious
            | Self::SearchExtendNext
            | Self::SearchExtendPrevious
            | Self::SearchSelectAllMatches
            | Self::SearchSetFromSelection
            | Self::OpenFuzzyGrep
            | Self::OpenDirectoryFuzzyGrep
            | Self::GlobalSearch
            | Self::GlobalSearchRegex => CommandCategory::Search,
            Self::MediaShowPage
            | Self::MediaZoomIn
            | Self::MediaZoomOut
            | Self::MediaFit
            | Self::MediaActualSize
            | Self::MediaPanLeft
            | Self::MediaPanRight
            | Self::MediaMoveUp
            | Self::MediaMoveDown
            | Self::MediaCopySelection
            | Self::MediaBack
            | Self::MediaSelectAll
            | Self::MediaSelectionClear
            | Self::MediaLeave
            | Self::AlignViewCenter
            | Self::AlignViewTop
            | Self::AlignViewBottom
            | Self::AlignViewMiddle
            | Self::ScrollViewDown
            | Self::ScrollViewUp => CommandCategory::View,
            Self::ToggleSoftWrap
            | Self::ToggleWhitespace
            | Self::PreviewDocument
            | Self::ToggleMarkdownRender
            | Self::ToggleFocus
            | Self::ToggleZen
            | Self::ToggleZenLeft
            | Self::ToggleZenRight
            | Self::AgentReview
            | Self::AgentReviewForm
            | Self::AgentReviewOpenFile
            | Self::AgentReviewTerminal
            | Self::AgentReviewHideTerminal
            | Self::AgentReviewCompare
            | Self::AgentReviewSnapshot
            | Self::AgentReviewWorktree
            | Self::AgentFeedback
            | Self::AgentFeedbackSend
            | Self::AgentFeedbackShow
            | Self::ToggleFullscreen => CommandCategory::View,
            Self::OpenExplorer
            | Self::ToggleDirectoryTree
            | Self::FocusDirectoryTree
            | Self::DirectoryTreeUp
            | Self::DirectoryTreeDown
            | Self::DirectoryTreeCollapse
            | Self::DirectoryTreeSelectParent
            | Self::DirectoryTreeExpand
            | Self::DirectoryTreeSelectFirstChild
            | Self::DirectoryPaste
            | Self::DirectoryTreeSearch
            | Self::DirectoryTreeSearchNext
            | Self::DirectoryTreeSearchPrevious
            | Self::DirectoryTreeFirst
            | Self::DirectoryTreeLast
            | Self::DirectoryTreePageUp
            | Self::DirectoryTreePageDown
            | Self::DirectoryTreeOpen
            | Self::DirectoryTreeClose
            | Self::DirectoryTreeRefresh
            | Self::DirectoryTreeLegend
            | Self::DirectoryTreeVertical
            | Self::DirectoryTreeHorizontal
            | Self::DirectoryTreePane1
            | Self::DirectoryTreePane2
            | Self::DirectoryTreePane3
            | Self::DirectoryTreePane4
            | Self::DirectoryTreePane5
            | Self::DirectoryTreePane6
            | Self::DirectoryTreePane7
            | Self::DirectoryTreePane8
            | Self::DirectoryTreePane9
            | Self::DirectoryTreeNew
            | Self::DirectoryTreeRename
            | Self::DirectoryTreeDelete
            | Self::DirectoryTreeMove
            | Self::OpenWorkingDirectoryExplorer
            | Self::OpenFilePicker
            | Self::OpenAllFilesPicker
            | Self::OpenPathFilePicker
            | Self::OpenDirectoryFilePicker
            | Self::OpenDirectoryEntry
            | Self::OpenParentDirectory
            | Self::RefreshDirectory
            | Self::ToggleHiddenFiles
            | Self::ToggleDirectoryDetails
            | Self::ChooseExplorerOrder
            | Self::OpenExplorerSystem
            | Self::OpenExplorerFinder
            | Self::Save
            | Self::ForceSave
            | Self::NewBuffer
            | Self::OpenNavigator
            | Self::PreviousDestination
            | Self::PreviousSession
            | Self::Session1
            | Self::Session2
            | Self::Session3
            | Self::Session4
            | Self::Session5
            | Self::Session6
            | Self::Session7
            | Self::Session8
            | Self::Session9
            | Self::NextRunningSession
            | Self::PreviousRunningSession
            | Self::OpenSessionDirectory
            | Self::OpenExplorerSession
            | Self::OpenExplorerWorkspace
            | Self::OpenSessionDestinations
            | Self::OpenBufferPicker => CommandCategory::File,
            Self::ListAccept
            | Self::ListOpenActions
            | Self::ListBackspace
            | Self::ListNext
            | Self::ListPrevious
            | Self::ListPageDown
            | Self::ListPageUp
            | Self::ListFirst
            | Self::ListLast
            | Self::ListTogglePreview
            | Self::ListCloseTarget
            | Self::ListClearFilter
            | Self::ListClose => CommandCategory::View,
            Self::SplitVertical
            | Self::SplitHorizontal
            | Self::FocusWindowLeft
            | Self::FocusWindowDown
            | Self::FocusWindowUp
            | Self::FocusWindowRight
            | Self::ToggleFloatingPane
            | Self::NewFloatingPane
            | Self::OpenFloatingPane
            | Self::ToggleAllFloatingPanes
            | Self::FloatPane
            | Self::DockPane
            | Self::HideFloatingPane
            | Self::HideFloatingPanes
            | Self::ToggleFloatingTerminal
            | Self::NewFloatingTerminal
            | Self::NextFloatingTerminal
            | Self::MovePane
            | Self::MergePane
            | Self::NextWindow
            | Self::SwapWindow
            | Self::MoveWindowLeft
            | Self::MoveWindowDown
            | Self::MoveWindowUp
            | Self::MoveWindowRight
            | Self::CloseWindow
            | Self::OnlyWindow
            | Self::EqualizeWindows => CommandCategory::Window,
            Self::GotoDefinition
            | Self::GotoDeclaration
            | Self::GotoTypeDefinition
            | Self::GotoReferences
            | Self::GotoImplementation
            | Self::ShowDocumentation
            | Self::DocumentSymbols
            | Self::WorkspaceSymbols
            | Self::Diagnostics
            | Self::TriggerCompletion
            | Self::RenameSymbol
            | Self::CodeAction
            | Self::MatchBracket
            | Self::MatchPair => CommandCategory::Language,
            Self::ClipboardPasteAfter
            | Self::ClipboardPasteBefore
            | Self::ClipboardPaste
            | Self::ClipboardYank => CommandCategory::Clipboard,
            Self::SelectRegister
            | Self::InsertRegister
            | Self::RecordMacro
            | Self::RecordDefaultMacro
            | Self::StopMacroRecording
            | Self::ReplayMacro
            | Self::ReplayMacroOrLast
            | Self::ReplayLastMacro
            | Self::RepeatLastChange
            | Self::RepeatLastChangeCommand
            | Self::ReplayDefaultMacro
            | Self::ListMacros => CommandCategory::Register,
            Self::OpenChangedFile
            | Self::StageAllChangedFiles
            | Self::CheckoutBranch
            | Self::CreateBranch
            | Self::DeleteBranch
            | Self::MergeBranch
            | Self::OpenGitConflicts
            | Self::OpenGitConflict
            | Self::ContinueMerge
            | Self::AbortMerge
            | Self::NextConflict
            | Self::PreviousConflict
            | Self::KeepConflictCurrent
            | Self::TakeConflictOther
            | Self::InspectConflictSides
            | Self::ResolveConflict
            | Self::ResolveConflictLiteralMarkers
            | Self::ReturnToGitConflicts
            | Self::KeepConflictFileCurrent
            | Self::TakeConflictFileOther
            | Self::MergeReviewApprove
            | Self::MergeReviewCancel
            | Self::MergeReviewBack
            | Self::MergeReviewNext
            | Self::MergeReviewPrevious
            | Self::MergeReviewLeft
            | Self::MergeReviewRight
            | Self::MergeReviewEnter
            | Self::FetchBranch
            | Self::PullBranch
            | Self::PushBranch => CommandCategory::Git,
            Self::OpenWorktree
            | Self::CreateWorktree
            | Self::CreateNewWorktree
            | Self::RemoveWorktree
            | Self::ReviewWorktree => CommandCategory::Git,
            Self::NextGitNetworkPage
            | Self::PreviousGitNetworkPage
            | Self::NextGitLogPage
            | Self::PreviousGitLogPage
            | Self::OpenGitCommit => CommandCategory::Git,
            Self::OverrideSettingLanguage
            | Self::OverrideSettingPattern
            | Self::RemoveSettingOverride
            | Self::ActivateSetting
            | Self::OpenSettings
            | Self::OpenThemeSettings => CommandCategory::Configuration,
            Self::OpenWorkspaceSearchResult => CommandCategory::View,
            Self::ShowHelp | Self::ShowAbout | Self::ShowTutorial => CommandCategory::Help,
            Self::TerminalUndoPaste
            | Self::TerminalEnterInput
            | Self::TerminalPaste
            | Self::TerminalSendKey
            | Self::TerminalClipboardPasteText
            | Self::TerminalSearch
            | Self::TerminalSearchRegex
            | Self::TerminalSearchNext
            | Self::TerminalSearchPrevious
            | Self::OpenTerminal
            | Self::OpenTerminalFileDirectory
            | Self::OpenTerminalDirectoryRoot
            | Self::OpenTerminalSelectedDirectory
            | Self::OpenTerminalSessionDirectory
            | Self::OpenTerminalList
            | Self::ShowTerminal
            | Self::RenameTerminal
            | Self::LeaveTerminal
            | Self::CopyTerminalOutput
            | Self::SendToTerminal => CommandCategory::Terminal,
        }
    }
}

/// Commands that exist to name an internal editor transition rather than a
/// current user-facing binding or colon spelling.
pub const INTERNAL_EDITOR_COMMANDS: &[EditorCommand] = &[
    EditorCommand::CommitUndoCheckpoint,
    EditorCommand::RefreshDirectory,
];

/// One identity shared by every currently inventoried command surface.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CommandId {
    /// Host-lifetime runtime identity; never serialized as an extension API.
    Plugin(u64),
    /// A plugin command a key table names, looked up when the key is pressed.
    PluginName(PluginCommandName),
    Editor(EditorCommand),
    Colon(ColonCommand),
}

impl From<EditorCommand> for CommandId {
    fn from(command: EditorCommand) -> Self {
        Self::Editor(command)
    }
}

impl From<ColonCommand> for CommandId {
    fn from(command: ColonCommand) -> Self {
        Self::Colon(command)
    }
}

impl CommandId {
    /// Platform exclusions shared by execution, the palette, help and hints.
    pub const fn platform_unavailable(self) -> Option<&'static str> {
        if matches!(self, Self::Colon(ColonCommand::SessionClean)) && !cfg!(windows) {
            return Some("native session history cleaning is available on Windows");
        }
        if !cfg!(windows) {
            return None;
        }
        if matches!(
            self,
            Self::Colon(ColonCommand::SessionAttach)
                | Self::Editor(
                    EditorCommand::OpenExplorerSession
                        | EditorCommand::OpenSessionDirectory
                        | EditorCommand::PreviousSession
                        | EditorCommand::Session1
                        | EditorCommand::Session2
                        | EditorCommand::Session3
                        | EditorCommand::Session4
                        | EditorCommand::Session5
                        | EditorCommand::Session6
                        | EditorCommand::Session7
                        | EditorCommand::Session8
                        | EditorCommand::Session9
                        | EditorCommand::NextRunningSession
                        | EditorCommand::PreviousRunningSession
                )
        ) {
            return None;
        }
        if matches!(
            self.capability(),
            Some(CommandCapability::PersistentSession)
        ) {
            return Some("persistent mode is not supported on this platform");
        }
        None
    }

    pub const fn category(self) -> CommandCategory {
        match self {
            Self::Plugin(_) | Self::PluginName(_) => CommandCategory::Editing,
            Self::Editor(command) => command.category(),
            Self::Colon(command) => command.category(),
        }
    }

    pub const fn capability(self) -> Option<CommandCapability> {
        match self {
            Self::Plugin(_) | Self::PluginName(_) => None,
            Self::Editor(command) => command.capability(),
            Self::Colon(ColonCommand::Format) => Some(CommandCapability::LspDocument),
            Self::Colon(ColonCommand::LspRestart | ColonCommand::LspStatus) => {
                Some(CommandCapability::LspManager)
            }
            Self::Colon(ColonCommand::GitRefresh) => Some(CommandCapability::GitRefresh),
            Self::Colon(
                ColonCommand::InitializeWorkspace
                | ColonCommand::LspTrust
                | ColonCommand::ContextAccess
                | ColonCommand::AgentChannel
                | ColonCommand::Plugins
                | ColonCommand::PluginStop
                | ColonCommand::PluginRestart,
            ) => Some(CommandCapability::Workspace),
            Self::Colon(ColonCommand::SessionAttach) => Some(CommandCapability::PersistentSession),
            Self::Colon(
                ColonCommand::SessionList
                | ColonCommand::SessionStop
                | ColonCommand::SessionRename
                | ColonCommand::SessionClean,
            ) => Some(CommandCapability::SessionControls),
            Self::Colon(command) if matches!(command.category(), CommandCategory::Git) => {
                Some(CommandCapability::GitProject)
            }
            Self::Colon(_) => None,
        }
    }

    /// The target the active view must supply, beyond any capability.
    ///
    /// Only command-palette spellings carry a context: it decides discovery
    /// and the explanation an explicitly typed command receives, and keys
    /// reach their workflows' own guards unchanged.
    pub const fn context(self) -> Option<CommandContext> {
        use ColonCommand as Colon;
        use CommandContext as Context;
        use EditorCommand as Editor;

        match self {
            Self::Plugin(_) | Self::PluginName(_) => None,
            Self::Editor(command) => match command {
                Editor::OpenTerminalFileDirectory => Some(Context::FileDirectory),
                Editor::OpenTerminalDirectoryRoot
                | Editor::OpenExplorerSystem
                | Editor::OpenExplorerFinder
                | Editor::OpenExplorerSession
                | Editor::OpenExplorerWorkspace => Some(Context::Explorer),
                Editor::OpenTerminalSelectedDirectory => Some(Context::ExplorerDirectoryEntry),
                Editor::OpenTerminalSessionDirectory
                | Editor::OpenTerminalList
                | Editor::ShowTerminal => Some(Context::TerminalSessions),
                Editor::RenameTerminal => Some(Context::ActiveTerminal),
                Editor::CopyTerminalOutput => Some(Context::TerminalOutput),
                Editor::SendToTerminal => Some(Context::TerminalSend),
                Editor::MergeBranch => Some(Context::GitBranchRow),
                // Their capabilities read the active buffer's conflict or
                // branch row, which a pane showing a terminal does not have.
                Editor::FetchBranch
                | Editor::OpenGitConflict
                | Editor::NextConflict
                | Editor::PreviousConflict
                | Editor::KeepConflictCurrent
                | Editor::TakeConflictOther
                | Editor::InspectConflictSides
                | Editor::ResolveConflict
                | Editor::ResolveConflictLiteralMarkers
                | Editor::KeepConflictFileCurrent
                | Editor::TakeConflictFileOther => Some(Context::Document),
                Editor::NextGitNetworkPage => Some(Context::GitNetworkNextPage),
                Editor::PreviousGitNetworkPage => Some(Context::GitNetworkPreviousPage),
                Editor::DocumentOutline => Some(Context::Document),
                Editor::ToggleMarkdownRender => Some(Context::Markdown),
                Editor::PreviewDocument => Some(Context::Preview),
                Editor::Save => Some(Context::Writable),
                Editor::ForceSave => Some(Context::ForceWritable),
                Editor::CloseWindow => Some(Context::ClosablePane),
                Editor::AgentReview => Some(Context::AgentReview),
                Editor::ToggleFullscreen => Some(Context::Fullscreen),
                _ => None,
            },
            Self::Colon(command) => match command {
                Colon::DiffDisk => Some(Context::LocalFile),
                Colon::DiffRemote => Some(Context::ProviderDocument),
                Colon::DiffOff => Some(Context::Comparison),
                Colon::DiffThis => Some(Context::ComparableBuffer),
                Colon::Format => Some(Context::Document),
                Colon::GitBlame | Colon::GitBlameFile => Some(Context::GitFile),
                Colon::GitDiff | Colon::GitDiffSideBySide => Some(Context::GitDiffTarget),
                Colon::GitStage | Colon::GitUnstage | Colon::GitDiscard => {
                    Some(Context::GitFileChange)
                }
                Colon::GitStageHunk => Some(Context::GitUnstagedHunk),
                Colon::GitUnstageHunk => Some(Context::GitStagedHunk),
                Colon::GitStageLines => Some(Context::GitSelectedLines),
                Colon::GitCompare => Some(Context::GitComparisonRow),
                Colon::GitStashApply | Colon::GitStashDrop => Some(Context::GitStashRow),
                Colon::GitNetworkChooseRef => Some(Context::GitNetworkRefs),
                Colon::GitCancel => Some(Context::GitWork),
                Colon::Pipe => Some(Context::PipeTarget),
                Colon::PipeCancel => Some(Context::RunningPipe),
                Colon::Path => Some(Context::FilePath),
                Colon::Reload => Some(Context::Reloadable),
                Colon::Resize => Some(Context::PaneResize),
                Colon::WriteQuit | Colon::WriteBufferClose => Some(Context::WritableInPlace),
                Colon::Detach => Some(Context::PersistentAttachment),
                Colon::QuitHere | Colon::ForceQuitHere => Some(Context::QuitDirectoryHandoff),
                Colon::PluginStop => Some(Context::PluginStop),
                Colon::PluginRestart => Some(Context::PluginRestart),
                _ => None,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgumentKind {
    Path,
    FreeText,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandArguments {
    None,
    Optional(ArgumentKind),
    Required(ArgumentKind),
}

impl CommandArguments {
    pub const fn accepts_arguments(self) -> bool {
        !matches!(self, Self::None)
    }

    pub const fn is_required(self) -> bool {
        matches!(self, Self::Required(_))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    pub id: CommandId,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub usage: &'static str,
    pub description: &'static str,
    pub arguments: CommandArguments,
}

impl CommandSpec {
    /// Every spelling that resolves to this command, canonical name first.
    pub fn names(&'static self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.name).chain(self.aliases.iter().copied())
    }

    pub const fn category(self) -> CommandCategory {
        self.id.category()
    }

    pub const fn capability(self) -> Option<CommandCapability> {
        self.id.capability()
    }

    pub const fn context(self) -> Option<CommandContext> {
        self.id.context()
    }
}

macro_rules! spec {
    ($id:expr, $name:literal, [$($alias:literal),*], $usage:literal, $description:literal, $arguments:expr) => {
        CommandSpec {
            id: $id,
            name: $name,
            aliases: &[$($alias),*],
            usage: $usage,
            description: $description,
            arguments: $arguments,
        }
    };
}

macro_rules! editor_spec {
    ($command:expr, $name:literal, [$($alias:literal),*], $usage:literal, $arguments:expr) => {
        CommandSpec {
            id: EditorId($command),
            name: $name,
            aliases: &[$($alias),*],
            usage: $usage,
            description: $command.metadata().description,
            arguments: $arguments,
        }
    };
}

use ArgumentKind::{FreeText, Path};
use ColonCommand as Colon;
use CommandArguments::{None as NoArguments, Optional, Required};
use CommandId::{Colon as ColonId, Editor as EditorId};
use EditorCommand as Editor;

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: ColonId(Colon::DescribeMode),
        name: "describe-mode",
        aliases: &[],
        usage: "describe-mode",
        description: "Inspect the current mode and its effective properties",
        arguments: NoArguments,
    },
    CommandSpec {
        id: ColonId(Colon::DescribeKey),
        name: discovery::DESCRIBE_KEY,
        aliases: &[],
        usage: discovery::DESCRIBE_KEY,
        description: "Inspect a key without executing it",
        arguments: NoArguments,
    },
    CommandSpec {
        id: ColonId(Colon::ActionBrowser),
        name: discovery::ACTION_BROWSER,
        aliases: &[],
        usage: discovery::ACTION_BROWSER,
        description: "Browse action descriptors and default keys",
        arguments: NoArguments,
    },
    CommandSpec {
        id: ColonId(Colon::CopyBinding),
        name: discovery::COPY_BINDING,
        aliases: &[],
        usage: discovery::COPY_BINDING,
        description: "Copy the last inspected binding as YAML",
        arguments: NoArguments,
    },
    editor_spec!(
        Editor::OpenNavigator,
        "navigator",
        [],
        "navigator",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenSessionDirectory,
        "session-open-directory",
        [],
        "session-open-directory",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenExplorerSession,
        "session-open-explorer",
        [],
        "session-open-explorer",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenExplorerWorkspace,
        "directory-open-workspace",
        [],
        "directory-open-workspace",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenExplorerSystem,
        "directory-open-system",
        [],
        "directory-open-system",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenExplorerFinder,
        "directory-open-finder",
        [],
        "directory-open-finder",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ChangeDirectory),
        "cd",
        [],
        "cd [path]",
        "Change directory, moving to its workspace when it belongs to another",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::InitializeWorkspace),
        "init",
        [],
        "init [directory]",
        "Make a directory a workspace and move to it",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::SessionAttach),
        "session-attach",
        ["attach"],
        "session-attach <workspace>",
        "Attach to another workspace's persistent session",
        Required(Path)
    ),
    spec!(
        ColonId(Colon::SessionList),
        "session-list",
        ["sl"],
        "session-list",
        "Session manager and native controls",
        NoArguments
    ),
    spec!(
        ColonId(Colon::SessionStop),
        "session-stop",
        [],
        "session-stop [workspace]",
        "Stop a clean persistent session",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::SessionRename),
        "session-rename",
        [],
        "session-rename <workspace> <name>",
        "Rename a persistent session",
        Required(FreeText)
    ),
    spec!(
        ColonId(Colon::SessionClean),
        "session-clean",
        [],
        "session-clean",
        "Clean verified stopped session history",
        NoArguments
    ),
    spec!(
        ColonId(Colon::DiffDisk),
        "diff-disk",
        [],
        "diff-disk",
        "Compare the active file buffer with a fresh disk observation",
        NoArguments
    ),
    spec!(
        ColonId(Colon::DiffRemote),
        "diff-remote",
        [],
        "diff-remote",
        "Compare the active provider document with a fresh read-only remote snapshot",
        NoArguments
    ),
    spec!(
        ColonId(Colon::DiffThis),
        "diff-this",
        ["difft", "dt"],
        "diff-this",
        "Compare this buffer with the next one marked",
        NoArguments
    ),
    spec!(
        ColonId(Colon::DiffOff),
        "diff-off",
        ["do"],
        "diff-off",
        "Close the comparison this buffer is part of",
        NoArguments
    ),
    editor_spec!(
        Editor::CloseWindow,
        "window-close",
        ["wc"],
        "window-close",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenWorkingDirectoryExplorer,
        "explorer",
        ["files"],
        "explorer [path]",
        Optional(Path)
    ),
    editor_spec!(
        Editor::OpenFilePicker,
        "file-picker",
        [],
        "file-picker",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenAllFilesPicker,
        "file-picker-all",
        [],
        "file-picker-all",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenPathFilePicker,
        "file-picker-path",
        [],
        "file-picker-path [path]",
        Optional(Path)
    ),
    editor_spec!(
        Editor::OpenDirectoryFilePicker,
        "file-picker-directory",
        [],
        "file-picker-directory",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenFuzzyGrep,
        "fuzzy-grep",
        [],
        "fuzzy-grep",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenDirectoryFuzzyGrep,
        "fuzzy-grep-directory",
        [],
        "fuzzy-grep-directory",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Format),
        "format",
        ["fmt"],
        "format",
        "Format the active buffer with its language server",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Grammar),
        "grammar",
        [],
        "grammar [runyte]",
        "Report the active Runyte editing grammar",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::ShowHelp,
        "help",
        ["?"],
        "help [topic]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::ToggleFloatingPane,
        "floating",
        [],
        "floating",
        NoArguments
    ),
    editor_spec!(
        Editor::NewFloatingPane,
        "floating-new",
        [],
        "floating-new",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenFloatingPane,
        "floating-open",
        [],
        "floating-open",
        NoArguments
    ),
    editor_spec!(
        Editor::ToggleAllFloatingPanes,
        "floating-toggle-all",
        [],
        "floating-toggle-all",
        NoArguments
    ),
    editor_spec!(Editor::FloatPane, "float", [], "float", NoArguments),
    editor_spec!(Editor::DockPane, "dock", [], "dock", NoArguments),
    editor_spec!(
        Editor::HideFloatingPane,
        "floating-hide",
        [],
        "floating-hide",
        NoArguments
    ),
    editor_spec!(
        Editor::HideFloatingPanes,
        "floating-hide-all",
        [],
        "floating-hide-all",
        NoArguments
    ),
    editor_spec!(
        Editor::ToggleFloatingTerminal,
        "terminal-floating",
        [],
        "terminal-floating",
        NoArguments
    ),
    editor_spec!(
        Editor::NewFloatingTerminal,
        "terminal-floating-new",
        [],
        "terminal-floating-new",
        NoArguments
    ),
    editor_spec!(
        Editor::NextFloatingTerminal,
        "terminal-floating-next",
        [],
        "terminal-floating-next",
        NoArguments
    ),
    editor_spec!(Editor::MovePane, "move", [], "move", NoArguments),
    editor_spec!(Editor::MergePane, "merge", [], "merge", NoArguments),
    editor_spec!(Editor::ShowAbout, "about", [], "about", NoArguments),
    editor_spec!(
        Editor::ShowTutorial,
        "tutorial",
        [],
        "tutorial [reset|sessions|next]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminal,
        "terminal",
        ["t", "term"],
        "terminal [command]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminalFileDirectory,
        "terminal-file-directory",
        [],
        "terminal-file-directory [command]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminalDirectoryRoot,
        "terminal-directory-root",
        [],
        "terminal-directory-root [command]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminalSelectedDirectory,
        "terminal-selected-directory",
        [],
        "terminal-selected-directory [command]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminalSessionDirectory,
        "terminal-session-directory",
        [],
        "terminal-session-directory <number|name>",
        Required(FreeText)
    ),
    editor_spec!(
        Editor::OpenTerminalList,
        "terminals",
        [],
        "terminals",
        NoArguments
    ),
    editor_spec!(
        Editor::ShowTerminal,
        "terminal-show",
        [],
        "terminal-show <number|name>",
        Required(FreeText)
    ),
    editor_spec!(
        Editor::RenameTerminal,
        "terminal-rename",
        [],
        "terminal-rename <name>",
        Required(FreeText)
    ),
    editor_spec!(
        Editor::CopyTerminalOutput,
        "terminal-output",
        [],
        "terminal-output",
        NoArguments
    ),
    editor_spec!(
        Editor::SendToTerminal,
        "terminal-send",
        [],
        "terminal-send [number|name]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::ToggleMarkdownRender,
        "render",
        ["markdown"],
        "render",
        NoArguments
    ),
    editor_spec!(
        Editor::PreviewDocument,
        "preview",
        [],
        "preview",
        NoArguments
    ),
    editor_spec!(Editor::ToggleFocus, "focus", [], "focus", NoArguments),
    editor_spec!(Editor::ToggleZen, "zen", [], "zen", NoArguments),
    editor_spec!(
        Editor::ToggleZenLeft,
        "zen-left",
        [],
        "zen-left",
        NoArguments
    ),
    editor_spec!(
        Editor::ToggleZenRight,
        "zen-right",
        [],
        "zen-right",
        NoArguments
    ),
    editor_spec!(
        Editor::AgentReview,
        "agent-review",
        ["review"],
        "agent-review",
        NoArguments
    ),
    editor_spec!(
        Editor::ToggleFullscreen,
        "fullscreen",
        [],
        "fullscreen",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Pipe),
        "pipe",
        ["|"],
        "pipe <shell-command>",
        "Pipe each selection through a shell command",
        Required(FreeText)
    ),
    spec!(
        ColonId(Colon::PipeCancel),
        "pipe-cancel",
        [],
        "pipe-cancel",
        "Cancel the workspace shell pipe",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Plugins),
        "plugins",
        [],
        "plugins",
        "Inspect configured plugins and their state",
        NoArguments
    ),
    spec!(
        ColonId(Colon::PluginStop),
        "plugin-stop",
        [],
        "plugin-stop <configured-id>",
        "Stop a plugin or cancel its pending restart",
        Required(FreeText)
    ),
    spec!(
        ColonId(Colon::PluginRestart),
        "plugin-restart",
        [],
        "plugin-restart <configured-id>",
        "Restart a configured plugin after cleanup",
        Required(FreeText)
    ),
    spec!(
        ColonId(Colon::ConfigReload),
        "config-reload",
        [],
        "config-reload",
        "Re-read the loaded configuration file without restarting",
        NoArguments
    ),
    spec!(
        ColonId(Colon::CopyMacro),
        "copy-macro",
        [],
        "copy-macro [name | @register [name]]",
        "Copy a configured or recorded macro as YAML",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::MacroSave),
        "macro-save",
        [],
        "macro-save <name> [@register]",
        "Save a recorded macro to a new macros.d file",
        Required(FreeText)
    ),
    spec!(
        ColonId(Colon::KeymapExport),
        "keymap-export",
        [],
        "keymap-export [path]",
        "Export the effective keymap to a new YAML configuration fragment",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::WriteConfig),
        "write-config",
        [],
        "write-config [path]",
        "Write the effective configuration to a new file",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::ForceWriteConfig),
        "write-config!",
        [],
        "write-config! [path]",
        "Write the effective configuration, replacing any existing file",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::ServiceHealth),
        "service-health",
        ["health"],
        "service-health",
        "Inspect optional editor service health",
        NoArguments
    ),
    spec!(
        ColonId(Colon::LogOpen),
        "log-open",
        [],
        "log-open",
        "Open this process's diagnostic log",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Notifications),
        "notifications",
        ["not"],
        "notifications",
        "Open the retained notification history",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Path),
        "path",
        [],
        "path",
        "Show the active buffer's absolute path",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenSettings,
        "config",
        ["settings"],
        "config",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenThemeSettings,
        "theme",
        [],
        "theme [name]",
        Optional(FreeText)
    ),
    editor_spec!(
        Editor::SplitHorizontal,
        "hsplit",
        ["split"],
        "hsplit [path]",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::CloseBuffer),
        "close",
        ["c", "buffer-close", "bc", "close-buffer", "cb"],
        "close",
        "Close the active buffer without changing the pane layout",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ForceCloseBuffer),
        "close!",
        ["c!", "buffer-close!", "bc!"],
        "close!",
        "Close the active buffer and discard its unsaved text",
        NoArguments
    ),
    editor_spec!(
        Editor::NewBuffer,
        "buffer-new",
        ["new"],
        "buffer-new",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitCompare),
        "git-compare",
        [],
        "git-compare",
        "Compare with this branch or worktree",
        NoArguments
    ),
    editor_spec!(
        Editor::MergeBranch,
        "git-merge-branch",
        [],
        "git-merge-branch",
        NoArguments
    ),
    editor_spec!(
        Editor::OpenGitConflicts,
        "git-conflicts",
        [],
        "git-conflicts",
        NoArguments
    ),
    editor_spec!(
        Editor::ContinueMerge,
        "git-merge-continue",
        [],
        "git-merge-continue",
        NoArguments
    ),
    editor_spec!(
        Editor::AbortMerge,
        "git-merge-abort",
        [],
        "git-merge-abort",
        NoArguments
    ),
    editor_spec!(
        Editor::NextConflict,
        "git-conflict-next",
        [],
        "git-conflict-next",
        NoArguments
    ),
    editor_spec!(
        Editor::PreviousConflict,
        "git-conflict-previous",
        [],
        "git-conflict-previous",
        NoArguments
    ),
    editor_spec!(
        Editor::KeepConflictCurrent,
        "git-conflict-keep-current",
        [],
        "git-conflict-keep-current",
        NoArguments
    ),
    editor_spec!(
        Editor::TakeConflictOther,
        "git-conflict-take-other",
        [],
        "git-conflict-take-other",
        NoArguments
    ),
    editor_spec!(
        Editor::InspectConflictSides,
        "git-conflict-sides",
        [],
        "git-conflict-sides",
        NoArguments
    ),
    editor_spec!(
        Editor::ResolveConflictLiteralMarkers,
        "git-conflict-resolve-literal-markers",
        [],
        "git-conflict-resolve-literal-markers",
        NoArguments
    ),
    editor_spec!(
        Editor::ResolveConflict,
        "git-conflict-resolve",
        [],
        "git-conflict-resolve",
        NoArguments
    ),
    editor_spec!(
        Editor::ReturnToGitConflicts,
        "git-conflict-list",
        [],
        "git-conflict-list",
        NoArguments
    ),
    editor_spec!(
        Editor::KeepConflictFileCurrent,
        "git-conflict-file-current",
        [],
        "git-conflict-file-current",
        NoArguments
    ),
    editor_spec!(
        Editor::TakeConflictFileOther,
        "git-conflict-file-other",
        [],
        "git-conflict-file-other",
        NoArguments
    ),
    editor_spec!(
        Editor::FetchBranch,
        "git-fetch-branch",
        [],
        "git-fetch-branch",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitBranches),
        "git-branches",
        [],
        "git-branches",
        "Open the local and remote branch list",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitNetwork),
        "git-network",
        [],
        "git-network",
        "Open or refresh the cached commit network",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitNetworkHead),
        "git-network-head",
        [],
        "git-network-head",
        "Restrict the commit network to current HEAD",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitNetworkAll),
        "git-network-all",
        [],
        "git-network-all",
        "Show all cached refs and HEAD in the commit network",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitNetworkChooseRef),
        "git-network-choose-ref",
        [],
        "git-network-choose-ref",
        "Choose a captured full ref for the commit network",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitNetworkRef),
        "git-network-ref",
        [],
        "git-network-ref <full-ref>",
        "Restrict the commit network to an exact full ref",
        Required(FreeText)
    ),
    editor_spec!(
        Editor::NextGitNetworkPage,
        "git-network-next-page",
        [],
        "git-network-next-page",
        NoArguments
    ),
    editor_spec!(
        Editor::PreviousGitNetworkPage,
        "git-network-previous-page",
        [],
        "git-network-previous-page",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitLog),
        "git-log",
        [],
        "git-log",
        "Open the Git log, or refresh it from its first page",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitSearchCommits),
        "git-search-commits",
        [],
        "git-search-commits",
        "Fuzzy-search commits reachable from HEAD by message, object ID, author, or date",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitBlame),
        "git-blame",
        [],
        "git-blame",
        "Show attribution for the primary line using live buffer text",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitBlameFile),
        "git-blame-file",
        [],
        "git-blame-file",
        "Open full-file attribution using live buffer text",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitWorktrees),
        "git-worktrees",
        [],
        "git-worktrees",
        "Open or refresh the repository worktree list",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitCommit),
        "git-commit",
        [],
        "git-commit",
        "Write a message and commit what is staged",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitDiff),
        "git-diff",
        [],
        "git-diff",
        "Show the active file's unstaged diff",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitDiffSideBySide),
        "git-diff-side-by-side",
        [],
        "git-diff-side-by-side",
        "Compare the two complete versions of the active file",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitDiscard),
        "git-discard",
        [],
        "git-discard",
        "Throw away a file's uncommitted changes, after a confirmation",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitIndex),
        "git-index",
        [],
        "git-index",
        "Review everything staged for the next commit",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitCancel),
        "git-cancel",
        [],
        "git-cancel",
        "Stop the active Git operation and reconcile uncertain mutations",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStatus),
        "git-status",
        [],
        "git-status",
        "Open the changed-file list",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStashes),
        "git-stashes",
        [],
        "git-stashes",
        "Open or refresh the bounded stash list",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStashTracked),
        "git-stash-tracked",
        [],
        "git-stash-tracked <name>",
        "Confirm a tracked-worktree snapshot while keeping the index applied",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::GitStashAll),
        "git-stash-all",
        [],
        "git-stash-all <name>",
        "Confirm a named stash of tracked worktree and index changes",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::GitStashUntracked),
        "git-stash-untracked",
        [],
        "git-stash-untracked <name>",
        "Confirm a named stash including untracked files",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::GitStashApply),
        "git-stash-apply",
        [],
        "git-stash-apply",
        "Confirm applying the selected stash without dropping it",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStashDrop),
        "git-stash-drop",
        [],
        "git-stash-drop",
        "Confirm dropping the selected stash",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStageHunk),
        "git-stage-hunk",
        [],
        "git-stage-hunk",
        "Stage the exact hunk under the cursor",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitUnstageHunk),
        "git-unstage-hunk",
        [],
        "git-unstage-hunk",
        "Unstage the exact hunk under the cursor",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStageLines),
        "git-stage-lines",
        [],
        "git-stage-lines",
        "Stage the supported saved source-line selection",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitStage),
        "git-stage",
        [],
        "git-stage",
        "Stage the active file",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitUnstage),
        "git-unstage",
        [],
        "git-unstage",
        "Unstage the active file",
        NoArguments
    ),
    spec!(
        ColonId(Colon::GitRefresh),
        "git-refresh",
        [],
        "git-refresh",
        "Look for the repository again, then refresh Git state",
        NoArguments
    ),
    spec!(
        ColonId(Colon::LspTrust),
        "lsp-trust",
        [],
        "lsp-trust",
        "Choose LSP permission for this workspace",
        NoArguments
    ),
    spec!(
        ColonId(Colon::AgentChannel),
        "agent-channel",
        [],
        "agent-channel",
        "Show this workspace's agent channel",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ContextAccess),
        "mcp",
        ["context-access"],
        "mcp [identity]",
        "Review MCP permissions and connected agents",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::LspRestart),
        "lsp-restart",
        [],
        "lsp-restart [language]",
        "Restart stopped language servers",
        Optional(FreeText)
    ),
    spec!(
        ColonId(Colon::LspStatus),
        "lsp-status",
        [],
        "lsp-status",
        "Report language server state",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Open),
        "open",
        ["e", "edit"],
        "open <path>",
        "Open a file or directory in the active pane",
        Required(Path)
    ),
    spec!(
        ColonId(Colon::Detach),
        "detach",
        [],
        "detach",
        "Detach the TUI from its persistent session",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Quit),
        "quit",
        ["q"],
        "quit",
        "Close the active pane and its unique buffer, or quit from the last pane",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ForceQuit),
        "quit!",
        ["q!"],
        "quit!",
        "Discard a unique buffer and close its pane, or force quit from the last pane",
        NoArguments
    ),
    spec!(
        ColonId(Colon::QuitAll),
        "quit-all",
        ["qa"],
        "quit-all",
        "Quit if all buffers are saved and no terminal is running",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ForceQuitAll),
        "quit-all!",
        ["qa!"],
        "quit-all!",
        "Quit and discard unsaved buffers, but never terminate terminals",
        NoArguments
    ),
    spec!(
        ColonId(Colon::TerminateQuitAll),
        "quit-all!!",
        ["qa!!"],
        "quit-all!!",
        "Discard unsaved buffers, terminate this workspace's terminals and quit",
        NoArguments
    ),
    spec!(
        ColonId(Colon::QuitHere),
        "quit-here",
        ["qh"],
        "quit-here",
        "Quit and hand the active directory to the shell wrapper",
        NoArguments
    ),
    spec!(
        ColonId(Colon::ForceQuitHere),
        "quit-here!",
        ["qh!"],
        "quit-here!",
        "Discard changes, quit, and hand the active directory to the shell wrapper",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Reload),
        "reload",
        [],
        "reload",
        "Reload the active buffer",
        NoArguments
    ),
    spec!(
        ColonId(Colon::Resize),
        "resize",
        [],
        "resize",
        "Preview pane resizing and extension; Enter applies, Escape cancels",
        NoArguments
    ),
    editor_spec!(
        Editor::DocumentOutline,
        "outline",
        ["syntax-document-outline"],
        "outline",
        NoArguments
    ),
    editor_spec!(
        Editor::SplitVertical,
        "vsplit",
        [],
        "vsplit [path]",
        Optional(Path)
    ),
    editor_spec!(
        Editor::Save,
        "write",
        ["w", "save"],
        "write [path]",
        Optional(Path)
    ),
    editor_spec!(
        Editor::ForceSave,
        "write!",
        ["w!", "save!"],
        "write! [path]",
        Optional(Path)
    ),
    spec!(
        ColonId(Colon::WriteQuit),
        "write-quit",
        ["wq"],
        "write-quit",
        "Write the active buffer, then close its pane or quit if it is the last pane",
        NoArguments
    ),
    spec!(
        ColonId(Colon::WriteBufferClose),
        "write-buffer-close",
        ["wbc"],
        "write-buffer-close",
        "Write and close the active buffer without changing the pane layout",
        NoArguments
    ),
];

/// Stable catalog indexes retain the first authored match, including aliases.
/// They never depend on a keymap, so preset construction can use them safely.
pub(crate) fn command_spec(id: CommandId) -> Option<&'static CommandSpec> {
    static BY_ID: std::sync::LazyLock<std::collections::HashMap<CommandId, &'static CommandSpec>> =
        std::sync::LazyLock::new(|| {
            let mut index = std::collections::HashMap::new();
            for spec in COMMANDS {
                index.entry(spec.id).or_insert(spec);
            }
            index
        });
    BY_ID.get(&id).copied()
}

pub fn resolve_command(name: &str) -> Option<&'static CommandSpec> {
    static BY_NAME: std::sync::LazyLock<
        std::collections::HashMap<&'static str, &'static CommandSpec>,
    > = std::sync::LazyLock::new(|| {
        let mut index = std::collections::HashMap::new();
        for spec in COMMANDS {
            for name in spec.names() {
                index.entry(name).or_insert(spec);
            }
        }
        index
    });
    BY_NAME.get(name).copied()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HelpInvocation {
    ActiveView,
    Manual(Option<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InvocationParameters {
    None,
    Path(PathBuf),
    OptionalPath(Option<PathBuf>),
    OptionalText(Option<String>),
    TemporaryMode(String),
    OneCommandMode(String),
    SessionRename { workspace: PathBuf, name: String },
    Grammar(Option<GrammarKind>),
    Help(HelpInvocation),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CommandExecutionContext {
    count: Option<std::num::NonZeroUsize>,
    character: Option<char>,
    second_character: Option<char>,
}

impl CommandExecutionContext {
    pub const fn resolved(count: std::num::NonZeroUsize, character: Option<char>) -> Self {
        Self {
            count: Some(count),
            character,
            second_character: None,
        }
    }

    /// Supply a literal operand without manufacturing a count prefix.
    pub const fn with_character(self, character: char) -> Self {
        Self {
            character: Some(character),
            ..self
        }
    }

    pub const fn with_count(self, count: std::num::NonZeroUsize) -> Self {
        Self {
            count: Some(count),
            ..self
        }
    }

    /// The same context carrying the operand that followed the first, for a
    /// command whose `takes_second_character` is true.
    pub const fn with_second_character(self, character: char) -> Self {
        Self {
            second_character: Some(character),
            ..self
        }
    }

    /// The explicitly supplied count. `None` is distinct from `Some(1)` for
    /// commands such as `gg`, where `1gg` addresses line one while bare `gg`
    /// addresses the file boundary.
    pub const fn count(self) -> Option<usize> {
        match self.count {
            Some(count) => Some(count.get()),
            None => None,
        }
    }

    pub const fn repetitions(self) -> usize {
        match self.count {
            Some(count) => count.get(),
            None => 1,
        }
    }

    pub const fn character(self) -> Option<char> {
        self.character
    }

    pub const fn second_character(self) -> Option<char> {
        self.second_character
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandInvocation {
    id: CommandId,
    parameters: InvocationParameters,
    execution: CommandExecutionContext,
    unavailable: Option<CommandUnavailable>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandUnavailable {
    Planned(&'static str),
    Unsupported(&'static str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandInvocationError {
    MissingCharacter(EditorCommand),
    UnexpectedCharacter(EditorCommand),
    CountNotSupported(EditorCommand),
    HelpOriginRequired,
    InvalidParameters(CommandId),
}

impl fmt::Display for CommandInvocationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCharacter(command) => {
                write!(
                    formatter,
                    "{} requires a character operand",
                    command.metadata().name
                )
            }
            Self::UnexpectedCharacter(command) => {
                write!(
                    formatter,
                    "{} does not take a character operand",
                    command.metadata().name
                )
            }
            Self::CountNotSupported(command) => {
                write!(
                    formatter,
                    "{} does not support a count",
                    command.metadata().name
                )
            }
            Self::HelpOriginRequired => {
                formatter.write_str("help invocation requires an explicit origin")
            }
            Self::InvalidParameters(id) => write!(formatter, "invalid parameters for {id:?}"),
        }
    }
}

impl std::error::Error for CommandInvocationError {}

impl CommandInvocation {
    fn new(id: CommandId, parameters: InvocationParameters) -> Self {
        Self {
            id,
            parameters,
            execution: CommandExecutionContext::default(),
            unavailable: None,
        }
    }

    /// Validated construction for headless hosts and future protocol
    /// frontends. Every inventory identity is accepted with its corresponding
    /// typed parameters, so callers never need to synthesize colon text.
    pub fn from_parts(
        id: CommandId,
        parameters: InvocationParameters,
        execution: CommandExecutionContext,
    ) -> Result<Self, CommandInvocationError> {
        let valid = match id {
            CommandId::Plugin(_) | CommandId::PluginName(_) => {
                matches!(
                    parameters,
                    InvocationParameters::None | InvocationParameters::OptionalText(_)
                ) && execution == CommandExecutionContext::default()
            }
            CommandId::Editor(EditorCommand::ModeEnter) => {
                matches!(&parameters, InvocationParameters::OptionalText(Some(name)) | InvocationParameters::TemporaryMode(name) | InvocationParameters::OneCommandMode(name) if crate::keymap::mode_graph::valid_name(name).is_ok())
                    && execution == CommandExecutionContext::default()
            }
            CommandId::Editor(EditorCommand::ShowHelp) => {
                matches!(parameters, InvocationParameters::Help(_))
                    && execution == CommandExecutionContext::default()
            }
            CommandId::Editor(
                command @ (EditorCommand::OpenTerminal
                | EditorCommand::OpenTerminalFileDirectory
                | EditorCommand::OpenTerminalDirectoryRoot
                | EditorCommand::OpenTerminalSelectedDirectory
                | EditorCommand::OpenTerminalSessionDirectory
                | EditorCommand::ShowTerminal
                | EditorCommand::RenameTerminal
                | EditorCommand::SendToTerminal),
            ) => {
                // Bindings carry no parameters; named invocations carry the
                // optional command, name, or terminal selector explicitly.
                if matches!(
                    parameters,
                    InvocationParameters::None | InvocationParameters::OptionalText(_)
                ) {
                    validate_editor_execution(command, execution)?;
                    true
                } else {
                    false
                }
            }
            CommandId::Editor(command @ EditorCommand::OpenPathFilePicker) => {
                if matches!(
                    parameters,
                    InvocationParameters::None | InvocationParameters::OptionalPath(_)
                ) {
                    validate_editor_execution(command, execution)?;
                    true
                } else {
                    false
                }
            }
            CommandId::Editor(
                command @ (EditorCommand::OpenThemeSettings | EditorCommand::ShowTutorial),
            ) => {
                if matches!(parameters, InvocationParameters::OptionalText(_)) {
                    validate_editor_execution(command, execution)?;
                    true
                } else {
                    false
                }
            }
            CommandId::Editor(
                EditorCommand::OpenWorkingDirectoryExplorer
                | EditorCommand::SplitVertical
                | EditorCommand::SplitHorizontal
                | EditorCommand::Save
                | EditorCommand::ForceSave,
            ) => {
                if matches!(parameters, InvocationParameters::OptionalPath(_)) {
                    let CommandId::Editor(command) = id else {
                        unreachable!()
                    };
                    validate_editor_execution(command, execution)?;
                    true
                } else {
                    false
                }
            }
            // One key as written in a binding (the step's own check), or
            // the keys of the variable that ends the binding when filled in.
            CommandId::Editor(EditorCommand::TerminalSendKey) => {
                validate_editor_execution(EditorCommand::TerminalSendKey, execution)?;
                matches!(&parameters, InvocationParameters::OptionalText(Some(keys))
                if crate::keymap::KeySequence::parse(keys).is_ok_and(|keys| {
                    (1..=crate::keymap::variables::MAX_KEYS).contains(&keys.as_slice().len())
                }))
            }
            CommandId::Editor(
                command @ (EditorCommand::InsertText | EditorCommand::InsertCounted),
            ) => {
                validate_editor_execution(command, execution)?;
                matches!(&parameters, InvocationParameters::OptionalText(Some(text))
                    if command.supplied_argument().unwrap().validate(text).is_ok())
            }
            CommandId::Editor(command)
                if command
                    .supplied_argument()
                    .is_some_and(|arg| arg.replaces_prompt()) =>
            {
                validate_editor_execution(command, execution)?;
                match &parameters {
                    InvocationParameters::None => true,
                    InvocationParameters::OptionalText(Some(text)) => {
                        command.supplied_argument().unwrap().validate(text).is_ok()
                    }
                    _ => false,
                }
            }
            CommandId::Editor(command) => {
                if !matches!(parameters, InvocationParameters::None) {
                    false
                } else {
                    validate_editor_execution(command, execution)?;
                    true
                }
            }
            CommandId::Colon(command) => {
                if execution != CommandExecutionContext::default() {
                    false
                } else {
                    valid_colon_parameters(command, &parameters)
                }
            }
        };
        if !valid {
            return Err(CommandInvocationError::InvalidParameters(id));
        }
        Ok(Self {
            id,
            parameters,
            execution,
            unavailable: None,
        })
    }

    /// Internal pure mode step; public authoring arrives with mode arguments.
    #[cfg(test)]
    pub(crate) fn mode_entry(mode: Mode) -> Self {
        assert!(matches!(
            mode,
            Mode::Normal | Mode::Select | Mode::Insert | Mode::Replace
        ));
        Self::new(
            CommandId::Editor(EditorCommand::ModeEnter),
            InvocationParameters::OptionalText(Some(
                crate::keymap::actions::mode_name(mode).into(),
            )),
        )
    }

    pub fn editor(
        command: EditorCommand,
        execution: CommandExecutionContext,
    ) -> Result<Self, CommandInvocationError> {
        if command == EditorCommand::ModeEnter {
            return Err(CommandInvocationError::InvalidParameters(
                CommandId::Editor(command),
            ));
        }
        if command == EditorCommand::ShowHelp {
            return Err(CommandInvocationError::HelpOriginRequired);
        }
        validate_editor_execution(command, execution)?;
        let parameters = match command {
            EditorCommand::OpenWorkingDirectoryExplorer
            | EditorCommand::SplitVertical
            | EditorCommand::SplitHorizontal
            | EditorCommand::Save
            | EditorCommand::ForceSave => InvocationParameters::OptionalPath(None),
            EditorCommand::OpenThemeSettings | EditorCommand::ShowTutorial => {
                InvocationParameters::OptionalText(None)
            }
            _ => InvocationParameters::None,
        };
        Ok(Self {
            id: CommandId::Editor(command),
            parameters,
            execution,
            unavailable: None,
        })
    }

    /// Represents a registry binding that has a semantic identity but must
    /// not execute yet. The adapter supplies only the registry availability;
    /// `App::execute` owns the typed outcome and exact user-facing message.
    pub fn unavailable_editor(command: EditorCommand, unavailable: CommandUnavailable) -> Self {
        let parameters = match command {
            EditorCommand::ShowHelp => InvocationParameters::Help(HelpInvocation::ActiveView),
            EditorCommand::OpenWorkingDirectoryExplorer
            | EditorCommand::SplitVertical
            | EditorCommand::SplitHorizontal
            | EditorCommand::Save
            | EditorCommand::ForceSave => InvocationParameters::OptionalPath(None),
            EditorCommand::OpenThemeSettings | EditorCommand::ShowTutorial => {
                InvocationParameters::OptionalText(None)
            }
            _ => InvocationParameters::None,
        };
        Self {
            id: CommandId::Editor(command),
            parameters,
            execution: CommandExecutionContext::default(),
            unavailable: Some(unavailable),
        }
    }

    pub fn help(request: HelpInvocation) -> Self {
        Self::new(
            CommandId::Editor(EditorCommand::ShowHelp),
            InvocationParameters::Help(request),
        )
    }

    /// Builds the same semantic save invocation used by `:write`, without
    /// requiring a caller to manufacture command-line text.
    pub fn save(path: Option<PathBuf>) -> Self {
        Self::new(
            CommandId::Editor(EditorCommand::Save),
            InvocationParameters::OptionalPath(path),
        )
    }

    pub fn split_vertical(path: Option<PathBuf>) -> Self {
        Self::new(
            CommandId::Editor(EditorCommand::SplitVertical),
            InvocationParameters::OptionalPath(path),
        )
    }

    pub fn split_horizontal(path: Option<PathBuf>) -> Self {
        Self::new(
            CommandId::Editor(EditorCommand::SplitHorizontal),
            InvocationParameters::OptionalPath(path),
        )
    }

    pub fn open_explorer(path: Option<PathBuf>) -> Self {
        Self::new(
            CommandId::Editor(EditorCommand::OpenWorkingDirectoryExplorer),
            InvocationParameters::OptionalPath(path),
        )
    }

    pub fn open(path: PathBuf) -> Result<Self, CommandInvocationError> {
        Self::from_parts(
            CommandId::Colon(ColonCommand::Open),
            InvocationParameters::Path(path),
            CommandExecutionContext::default(),
        )
    }

    pub fn lsp_status() -> Self {
        Self::new(
            CommandId::Colon(ColonCommand::LspStatus),
            InvocationParameters::None,
        )
    }

    pub fn service_health() -> Self {
        Self::new(
            CommandId::Colon(ColonCommand::ServiceHealth),
            InvocationParameters::None,
        )
    }

    pub fn lsp_restart(language: Option<String>) -> Result<Self, CommandInvocationError> {
        Self::from_parts(
            CommandId::Colon(ColonCommand::LspRestart),
            InvocationParameters::OptionalText(language),
            CommandExecutionContext::default(),
        )
    }

    pub const fn id(&self) -> CommandId {
        self.id
    }

    pub const fn parameters(&self) -> &InvocationParameters {
        &self.parameters
    }

    pub const fn execution(&self) -> CommandExecutionContext {
        self.execution
    }

    pub fn into_parts(
        self,
    ) -> (
        CommandId,
        InvocationParameters,
        CommandExecutionContext,
        Option<CommandUnavailable>,
    ) {
        (self.id, self.parameters, self.execution, self.unavailable)
    }
}

fn valid_colon_parameters(command: ColonCommand, parameters: &InvocationParameters) -> bool {
    use ColonCommand as Colon;

    match (command, parameters) {
        (
            Colon::CloseBuffer
            | Colon::DiffDisk
            | Colon::DiffRemote
            | Colon::DiffOff
            | Colon::DiffThis
            | Colon::ForceCloseBuffer
            | Colon::Format
            | Colon::GitCompare
            | Colon::GitBranches
            | Colon::GitBlame
            | Colon::GitBlameFile
            | Colon::GitCancel
            | Colon::GitCommit
            | Colon::GitDiff
            | Colon::GitDiffSideBySide
            | Colon::GitDiscard
            | Colon::GitIndex
            | Colon::GitNetwork
            | Colon::GitNetworkHead
            | Colon::GitNetworkChooseRef
            | Colon::GitNetworkAll
            | Colon::GitLog
            | Colon::GitSearchCommits
            | Colon::GitRefresh
            | Colon::GitStage
            | Colon::GitStatus
            | Colon::GitStashes
            | Colon::GitStashApply
            | Colon::GitStashDrop
            | Colon::GitStageHunk
            | Colon::GitUnstageHunk
            | Colon::GitStageLines
            | Colon::GitUnstage
            | Colon::GitWorktrees
            | Colon::ConfigReload
            | Colon::LogOpen
            | Colon::LspStatus
            | Colon::LspTrust
            | Colon::AgentChannel
            | Colon::Notifications
            | Colon::Path
            | Colon::DescribeKey
            | Colon::DescribeMode
            | Colon::ActionBrowser
            | Colon::CopyBinding
            | Colon::ServiceHealth
            | Colon::PipeCancel
            | Colon::Plugins
            | Colon::Detach
            | Colon::Quit
            | Colon::ForceQuit
            | Colon::QuitAll
            | Colon::ForceQuitAll
            | Colon::TerminateQuitAll
            | Colon::QuitHere
            | Colon::ForceQuitHere
            | Colon::Reload
            | Colon::Resize
            | Colon::WriteQuit
            | Colon::WriteBufferClose
            | Colon::SessionList
            | Colon::SessionClean,
            InvocationParameters::None,
        ) => true,
        (
            Colon::GitStashTracked | Colon::GitStashAll | Colon::GitStashUntracked,
            InvocationParameters::OptionalText(value),
        ) => value.as_ref().is_none_or(|value| !value.trim().is_empty()),
        (Colon::Open | Colon::SessionAttach, InvocationParameters::Path(path)) => {
            !path.as_os_str().is_empty()
        }
        (
            Colon::ChangeDirectory
            | Colon::InitializeWorkspace
            | Colon::SessionStop
            | Colon::KeymapExport
            | Colon::WriteConfig
            | Colon::ForceWriteConfig,
            InvocationParameters::OptionalPath(_),
        ) => true,
        (Colon::CopyMacro, InvocationParameters::OptionalText(_)) => true,
        (Colon::MacroSave, InvocationParameters::OptionalText(Some(value))) => {
            crate::keymap::macros::save_arguments(value).is_ok()
        }
        (Colon::SessionRename, InvocationParameters::SessionRename { workspace, name }) => {
            !workspace.as_os_str().is_empty() && !name.trim().is_empty()
        }
        (
            Colon::PluginStop | Colon::PluginRestart,
            InvocationParameters::OptionalText(Some(value)),
        ) => crate::plugin::valid_name(value),
        (Colon::LspRestart | Colon::ContextAccess, InvocationParameters::OptionalText(value)) => {
            value.as_ref().is_none_or(|value| !value.is_empty())
        }
        (Colon::GitNetworkRef, InvocationParameters::OptionalText(Some(value))) => {
            value.starts_with("refs/") && !value.contains(['\0', '\n'])
        }
        (Colon::Pipe, InvocationParameters::OptionalText(Some(value))) => !value.trim().is_empty(),
        (Colon::Grammar, InvocationParameters::Grammar(_)) => true,
        _ => false,
    }
}

fn validate_editor_execution(
    command: EditorCommand,
    execution: CommandExecutionContext,
) -> Result<(), CommandInvocationError> {
    match (command.takes_character(), execution.character()) {
        (true, None) => return Err(CommandInvocationError::MissingCharacter(command)),
        (false, Some(_)) => return Err(CommandInvocationError::UnexpectedCharacter(command)),
        _ => {}
    }
    match (
        command.takes_second_character(),
        execution.second_character(),
    ) {
        (true, None) => return Err(CommandInvocationError::MissingCharacter(command)),
        (false, Some(_)) => return Err(CommandInvocationError::UnexpectedCharacter(command)),
        _ => {}
    }
    if execution.count().is_some_and(|count| count > 1) && !command.accepts_count() {
        return Err(CommandInvocationError::CountNotSupported(command));
    }
    Ok(())
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandParseError {
    Empty,
    Unknown(String),
    Removed {
        name: String,
        replacement: &'static str,
    },
    MissingArgument(&'static str),
    UnexpectedArgument(&'static str),
    UnbalancedPathQuote(&'static str),
    TooManyArguments(&'static str),
    InvalidArgument {
        command: &'static str,
        value: String,
        expected: &'static str,
    },
    InvalidInventory(CommandId),
}

impl fmt::Display for CommandParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("empty command"),
            Self::Unknown(name) => write!(formatter, "unknown command: {name}"),
            Self::Removed { name, replacement } => {
                write!(formatter, "{name} was removed in 0.5; {replacement}")
            }
            Self::MissingArgument(name) => write!(formatter, "{name} requires an argument"),
            Self::UnexpectedArgument(name) => write!(formatter, "{name} does not take arguments"),
            Self::UnbalancedPathQuote(name) => {
                write!(formatter, "{name} has an unbalanced quoted path")
            }
            Self::TooManyArguments(name) => write!(formatter, "{name} has too many arguments"),
            Self::InvalidArgument {
                command,
                value,
                expected,
            } => write!(
                formatter,
                "{command} has invalid argument `{value}`; expected {expected}"
            ),
            Self::InvalidInventory(id) => {
                write!(formatter, "command inventory has no parser for {id:?}")
            }
        }
    }
}

impl std::error::Error for CommandParseError {}

enum ParsedArgument {
    None,
    Path(Option<PathBuf>),
    Text(Option<String>),
}

pub fn parse_colon_command(input: &str) -> Result<CommandInvocation, CommandParseError> {
    let input = input.trim_start();
    if input.is_empty() {
        return Err(CommandParseError::Empty);
    }
    let split = input.find(char::is_whitespace).unwrap_or(input.len());
    let name = &input[..split];
    let remainder = if matches!(name, "pipe" | "|") {
        input[split..].trim_start()
    } else {
        input[split..].trim()
    };
    parse_named_command(name, (!remainder.is_empty()).then_some(remainder))
}

/// Removed bundled actions and their complete, loadable replacement programs.
pub const REMOVED_ACTION_PROGRAMS: &[(&str, &str)] = &[
    (
        "enter-normal-mode",
        "use [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]",
    ),
    (
        "enter-insert-mode",
        "use [{ action: mode-enter, arg: insert }, selection-collapse-start]",
    ),
    (
        "enter-replace-mode",
        "use [{ action: mode-enter, arg: replace }, selection-collapse-head]",
    ),
    (
        "enter-select-mode",
        "use [{ action: mode-enter, arg: select }]",
    ),
    (
        "yank-collapse-normal-mode",
        "use [{ if: { buffer-type: terminal }, then: [yank], else: [yank, selection-collapse] }, { action: mode-enter, arg: normal }]",
    ),
    (
        "yank-line-collapse-normal-mode",
        "use [yank-line, selection-collapse, { action: mode-enter, arg: normal }]",
    ),
    (
        "directory-tree-left",
        "use [{ if: tree-entry-is-root, then: [directory-tree-select-parent], else: [{ if: tree-entry-expanded, then: [directory-tree-collapse], else: [directory-tree-select-parent] }] }]",
    ),
    (
        "directory-tree-right",
        "use [{ if: tree-entry-is-directory, then: [{ if: tree-entry-expanded, then: [directory-tree-select-first-child], else: [directory-tree-expand] }], else: [] }]",
    ),
    (
        "yank-delete-selection",
        "use [cut-selection, { action: mode-enter, arg: normal }]",
    ),
    (
        "yank-change-selection",
        "use [cut-selection-for-change, { action: mode-enter, arg: insert }]",
    ),
    (
        "change-selection",
        "use [delete-selection-for-change, { action: mode-enter, arg: insert }]",
    ),
    (
        "search-selection",
        "use [search-set-from-selection, search-select-all-matches, { action: mode-enter, arg: select }]",
    ),
];

/// Migration advice shared by the palette and key configuration.
pub fn removed_action_replacement(name: &str) -> Option<&'static str> {
    if let Some((_, replacement)) = REMOVED_ACTION_PROGRAMS.iter().find(|(old, _)| *old == name) {
        return Some(replacement);
    }
    match name {
        "page-up" => Some("use view-page-up"),
        "half-page-up" => Some("use view-page-up-half"),
        "scroll-view-up" => Some("use view-scroll-up"),
        "page-down" => Some("use view-page-down"),
        "half-page-down" => Some("use view-page-down-half"),
        "scroll-view-down" => Some("use view-scroll-down"),
        "align-view-center" => Some("use view-align-center"),
        "align-view-top" => Some("use view-align-top"),
        "align-view-bottom" => Some("use view-align-bottom"),
        "align-view-middle" => Some("use view-align-middle"),
        "collapse-selection" => Some("use selection-collapse"),
        "flip-selection" => Some("use selection-flip"),
        "keep-primary-selection" => Some("use selection-keep-primary"),
        "remove-primary-selection" => Some("use selection-remove-primary"),
        "collapse-selection-start" => Some("use selection-collapse-start"),
        "collapse-selection-head" => Some("use selection-collapse-head"),
        "split-selection-at-line-ends" => Some("use selection-split-at-line-ends"),
        "split-selection-at-line-starts" => Some("use selection-split-at-line-starts"),
        "copy-selection-down" => Some("use selection-copy-down"),
        "copy-selection-down-padded" => Some("use selection-copy-down-padded"),
        "copy-selection-up" => Some("use selection-copy-up"),
        "copy-selection-up-padded" => Some("use selection-copy-up-padded"),
        "rotate-selection-forward" => Some("use selection-rotate-forward"),
        "rotate-selection-contents-forward" => Some("use selection-rotate-contents-forward"),
        "rotate-selection-backward" => Some("use selection-rotate-backward"),
        "rotate-selection-contents-backward" => Some("use selection-rotate-contents-backward"),
        "keep-matching-selections" => Some("use selections-keep-matching"),
        "remove-matching-selections" => Some("use selections-remove-matching"),
        "align-selections" => Some("use selections-align"),
        "trim-selections" => Some("use selections-trim"),
        "split-vertical" => Some("use pane-split-vertical"),
        "split-horizontal" => Some("use pane-split-horizontal"),
        "focus-window-left" => Some("use pane-focus-left"),
        "move-window-left" => Some("use pane-move-left"),
        "focus-window-down" => Some("use pane-focus-down"),
        "move-window-down" => Some("use pane-move-down"),
        "focus-window-up" => Some("use pane-focus-up"),
        "move-window-up" => Some("use pane-move-up"),
        "focus-window-right" => Some("use pane-focus-right"),
        "move-window-right" => Some("use pane-move-right"),
        "next-window" => Some("use pane-next"),
        "swap-window" => Some("use pane-swap"),
        "close-window" => Some("use pane-close"),
        "only-window" => Some("use pane-only"),
        "equalize-windows" => Some("use pane-equalize"),
        "syntax-expand-selection" => Some("use syntax-extend-selection"),

        "select-register" => Some("use register-select"),
        "record-macro" => Some("use macro-record"),
        "record-default-macro" => Some("use macro-record-default"),
        "stop-macro-recording" => Some("use macro-stop-recording"),
        "replay-macro" => Some("use macro-replay"),
        "replay-default-macro" => Some("use macro-replay-default"),
        "list-macros" => Some("use macro-list"),
        "global-search" => Some("use search-workspace"),
        "global-search-regex" => Some("use search-workspace-regex"),
        "open-workspace-search-result" => Some("use search-open-workspace-result"),
        "open-fuzzy-grep" => Some("use search-open-fuzzy-grep"),
        "expand-syntax-selection" => Some("use syntax-extend-selection"),
        "shrink-syntax-selection" => Some("use syntax-shrink-selection"),
        "document-outline" => Some("use syntax-document-outline"),
        "toggle-syntax-fold" => Some("use syntax-toggle-fold"),
        "fold-all-syntax" => Some("use syntax-fold-all"),
        "unfold-all-syntax" => Some("use syntax-unfold-all"),
        "open-explorer" => Some("use directory-open"),
        "open-working-directory-explorer" => Some("use directory-open-working-directory"),
        "open-directory-file-picker" => Some("use directory-open-file-picker"),
        "open-directory-fuzzy-grep" => Some("use directory-open-fuzzy-grep"),
        "open-directory-entry" => Some("use directory-open-entry"),
        "open-parent-directory" => Some("use directory-open-parent"),
        "refresh-directory" => Some("use directory-refresh"),
        "toggle-hidden-files" => Some("use directory-toggle-hidden-files"),
        "toggle-directory-details" => Some("use directory-toggle-details"),
        "choose-explorer-order" => Some("use directory-choose-order"),
        "open-explorer-system" => Some("use directory-open-system"),
        "open-explorer-finder" => Some("use directory-open-finder"),
        "open-explorer-workspace" => Some("use directory-open-workspace"),
        "toggle-directory-tree" => Some("use directory-tree-toggle"),
        "focus-directory-tree" => Some("use directory-tree-focus"),
        "open-changed-file" => Some("use git-open-changed-file"),
        "stage-all-changed-files" => Some("use git-stage-all-changed-files"),
        "checkout-branch" => Some("use git-checkout-branch"),
        "create-branch" => Some("use git-create-branch"),
        "delete-branch" => Some("use git-delete-branch"),
        "open-git-conflict" => Some("use git-open-conflict"),
        "pull-branch" => Some("use git-pull-branch"),
        "push-branch" => Some("use git-push-branch"),
        "open-worktree" => Some("use git-open-worktree"),
        "create-worktree" => Some("use git-create-worktree"),
        "create-new-worktree" => Some("use git-create-new-worktree"),
        "remove-worktree" => Some("use git-remove-worktree"),
        "next-git-network-page" => Some("use git-network-next-page"),
        "previous-git-network-page" => Some("use git-network-previous-page"),
        "next-git-log-page" => Some("use git-log-next-page"),
        "previous-git-log-page" => Some("use git-log-previous-page"),
        "open-git-commit" => Some("use git-open-commit"),
        "open-terminal" => Some("use terminal-open"),
        "open-terminal-file-directory" => Some("use terminal-open-file-directory"),
        "open-terminal-directory-root" => Some("use terminal-open-directory-root"),
        "open-terminal-selected-directory" => Some("use terminal-open-selected-directory"),
        "open-terminal-session-directory" => Some("use terminal-open-session-directory"),
        "open-terminal-list" => Some("use terminal-open-list"),
        "show-terminal" => Some("use terminal-show"),
        "rename-terminal" => Some("use terminal-rename"),
        "leave-terminal" => Some("use terminal-leave"),
        "copy-terminal-output" => Some("use terminal-copy-output"),
        "send-to-terminal" => Some("use terminal-send"),
        "previous-session" => Some("use session-previous"),
        "next-running-session" => Some("use session-next-running"),
        "previous-running-session" => Some("use session-previous-running"),
        "open-session-directory" => Some("use session-open-directory"),
        "open-explorer-session" => Some("use session-open-explorer"),
        "open-session-destinations" => Some("use session-open-destinations"),
        "set-search-from-selection" => Some("use search-set-from-selection"),
        _ => None,
    }
}

/// Resolves an inventory identity with a separately framed argument.
pub fn parse_named_command(
    name: &str,
    argument: Option<&str>,
) -> Result<CommandInvocation, CommandParseError> {
    if name.is_empty() {
        return Err(CommandParseError::Empty);
    }
    if let Some(replacement) = removed_action_replacement(name) {
        return Err(CommandParseError::Removed {
            name: name.into(),
            replacement,
        });
    }
    let spec = resolve_command(name).ok_or_else(|| CommandParseError::Unknown(name.to_owned()))?;
    let argument = parse_argument(spec, argument.unwrap_or_default())?;
    invocation_from_parts(spec.id, argument)
}

fn parse_argument(
    spec: &'static CommandSpec,
    value: &str,
) -> Result<ParsedArgument, CommandParseError> {
    match spec.arguments {
        CommandArguments::None if value.is_empty() => Ok(ParsedArgument::None),
        CommandArguments::None => Err(CommandParseError::UnexpectedArgument(spec.name)),
        CommandArguments::Required(_) if value.is_empty() => {
            Err(CommandParseError::MissingArgument(spec.name))
        }
        CommandArguments::Required(ArgumentKind::Path)
        | CommandArguments::Optional(ArgumentKind::Path) => {
            let value = (!value.is_empty())
                .then(|| parse_path_argument(spec.name, value))
                .transpose()?;
            Ok(ParsedArgument::Path(value))
        }
        CommandArguments::Required(ArgumentKind::FreeText)
        | CommandArguments::Optional(ArgumentKind::FreeText) => Ok(ParsedArgument::Text(
            (!value.is_empty()).then(|| value.to_owned()),
        )),
    }
}

fn parse_path_argument(command: &'static str, value: &str) -> Result<PathBuf, CommandParseError> {
    let Some(quote @ ('\'' | '"')) = value.chars().next() else {
        return Ok(PathBuf::from(value));
    };
    if value.len() < 2 || !value.ends_with(quote) {
        return Err(CommandParseError::UnbalancedPathQuote(command));
    }
    let inner = &value[quote.len_utf8()..value.len() - quote.len_utf8()];
    #[cfg(windows)]
    {
        if inner.contains(quote) {
            return Err(CommandParseError::UnbalancedPathQuote(command));
        }
        Ok(PathBuf::from(inner))
    }
    #[cfg(not(windows))]
    {
        let mut unquoted = String::with_capacity(inner.len());
        let mut escaped = false;
        for character in inner.chars() {
            if escaped {
                if character != quote && character != '\\' {
                    unquoted.push('\\');
                }
                unquoted.push(character);
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == quote {
                return Err(CommandParseError::UnbalancedPathQuote(command));
            } else {
                unquoted.push(character);
            }
        }
        if escaped {
            return Err(CommandParseError::UnbalancedPathQuote(command));
        }
        Ok(PathBuf::from(unquoted))
    }
}

fn invocation_from_parts(
    id: CommandId,
    argument: ParsedArgument,
) -> Result<CommandInvocation, CommandParseError> {
    let invalid = || CommandParseError::InvalidInventory(id);
    match id {
        CommandId::Plugin(_) | CommandId::PluginName(_) => Err(invalid()),
        CommandId::Editor(command) => match (command, argument) {
            (EditorCommand::MergeBranch, ParsedArgument::None)
            | (EditorCommand::OpenGitConflicts, ParsedArgument::None)
            | (EditorCommand::ContinueMerge, ParsedArgument::None)
            | (EditorCommand::AbortMerge, ParsedArgument::None)
            | (EditorCommand::NextConflict, ParsedArgument::None)
            | (EditorCommand::PreviousConflict, ParsedArgument::None)
            | (EditorCommand::KeepConflictCurrent, ParsedArgument::None)
            | (EditorCommand::TakeConflictOther, ParsedArgument::None)
            | (EditorCommand::InspectConflictSides, ParsedArgument::None)
            | (EditorCommand::ResolveConflictLiteralMarkers, ParsedArgument::None)
            | (EditorCommand::ResolveConflict, ParsedArgument::None)
            | (EditorCommand::ReturnToGitConflicts, ParsedArgument::None)
            | (EditorCommand::KeepConflictFileCurrent, ParsedArgument::None)
            | (EditorCommand::TakeConflictFileOther, ParsedArgument::None)
            | (EditorCommand::FetchBranch, ParsedArgument::None)
            | (EditorCommand::NextGitNetworkPage, ParsedArgument::None)
            | (EditorCommand::PreviousGitNetworkPage, ParsedArgument::None)
            | (EditorCommand::CloseWindow, ParsedArgument::None)
            | (EditorCommand::OpenFilePicker, ParsedArgument::None)
            | (EditorCommand::OpenAllFilesPicker, ParsedArgument::None)
            | (EditorCommand::OpenDirectoryFilePicker, ParsedArgument::None)
            | (EditorCommand::OpenExplorerSystem, ParsedArgument::None)
            | (EditorCommand::OpenExplorerFinder, ParsedArgument::None)
            | (EditorCommand::OpenFuzzyGrep, ParsedArgument::None)
            | (EditorCommand::OpenDirectoryFuzzyGrep, ParsedArgument::None)
            | (EditorCommand::NewBuffer, ParsedArgument::None)
            | (EditorCommand::OpenSettings, ParsedArgument::None)
            | (EditorCommand::ExpandSyntaxSelection, ParsedArgument::None)
            | (EditorCommand::ShrinkSyntaxSelection, ParsedArgument::None)
            | (EditorCommand::SelectSyntaxParent, ParsedArgument::None)
            | (EditorCommand::SelectSyntaxChild, ParsedArgument::None)
            | (EditorCommand::SelectPreviousSyntaxSibling, ParsedArgument::None)
            | (EditorCommand::SelectNextSyntaxSibling, ParsedArgument::None)
            | (EditorCommand::SelectSyntaxFunction, ParsedArgument::None)
            | (EditorCommand::SelectInsideSyntaxFunction, ParsedArgument::None)
            | (EditorCommand::SelectSyntaxClass, ParsedArgument::None)
            | (EditorCommand::SelectInsideSyntaxClass, ParsedArgument::None)
            | (EditorCommand::SelectSyntaxParameter, ParsedArgument::None)
            | (EditorCommand::SelectInsideSyntaxParameter, ParsedArgument::None)
            | (EditorCommand::SelectAroundParentheses, ParsedArgument::None)
            | (EditorCommand::SelectInsideParentheses, ParsedArgument::None)
            | (EditorCommand::SelectAroundSquareBrackets, ParsedArgument::None)
            | (EditorCommand::SelectInsideSquareBrackets, ParsedArgument::None)
            | (EditorCommand::SelectAroundBraces, ParsedArgument::None)
            | (EditorCommand::SelectInsideBraces, ParsedArgument::None)
            | (EditorCommand::SelectAroundAngleBrackets, ParsedArgument::None)
            | (EditorCommand::SelectInsideAngleBrackets, ParsedArgument::None)
            | (EditorCommand::SelectAroundDoubleQuotes, ParsedArgument::None)
            | (EditorCommand::SelectInsideDoubleQuotes, ParsedArgument::None)
            | (EditorCommand::SelectAroundSingleQuotes, ParsedArgument::None)
            | (EditorCommand::SelectInsideSingleQuotes, ParsedArgument::None)
            | (EditorCommand::SelectAroundBackticks, ParsedArgument::None)
            | (EditorCommand::SelectInsideBackticks, ParsedArgument::None)
            | (EditorCommand::SelectAroundClosestDelimiter, ParsedArgument::None)
            | (EditorCommand::SelectInsideClosestDelimiter, ParsedArgument::None)
            | (EditorCommand::GotoPreviousSyntaxFunction, ParsedArgument::None)
            | (EditorCommand::GotoNextSyntaxFunction, ParsedArgument::None)
            | (EditorCommand::GotoPreviousSyntaxClass, ParsedArgument::None)
            | (EditorCommand::GotoNextSyntaxClass, ParsedArgument::None)
            | (EditorCommand::GotoPreviousSyntaxParameter, ParsedArgument::None)
            | (EditorCommand::GotoNextSyntaxParameter, ParsedArgument::None)
            | (EditorCommand::DocumentOutline, ParsedArgument::None)
            | (EditorCommand::ToggleSyntaxFold, ParsedArgument::None)
            | (EditorCommand::FoldAllSyntax, ParsedArgument::None)
            | (EditorCommand::UnfoldAllSyntax, ParsedArgument::None)
            | (EditorCommand::OpenNavigator, ParsedArgument::None)
            | (EditorCommand::PreviousDestination, ParsedArgument::None)
            | (EditorCommand::PreviousSession, ParsedArgument::None)
            | (EditorCommand::Session1, ParsedArgument::None)
            | (EditorCommand::Session2, ParsedArgument::None)
            | (EditorCommand::Session3, ParsedArgument::None)
            | (EditorCommand::Session4, ParsedArgument::None)
            | (EditorCommand::Session5, ParsedArgument::None)
            | (EditorCommand::Session6, ParsedArgument::None)
            | (EditorCommand::Session7, ParsedArgument::None)
            | (EditorCommand::Session8, ParsedArgument::None)
            | (EditorCommand::Session9, ParsedArgument::None)
            | (EditorCommand::NextRunningSession, ParsedArgument::None)
            | (EditorCommand::PreviousRunningSession, ParsedArgument::None)
            | (EditorCommand::OpenSessionDirectory, ParsedArgument::None)
            | (EditorCommand::OpenExplorerSession, ParsedArgument::None)
            | (EditorCommand::OpenExplorerWorkspace, ParsedArgument::None)
            | (EditorCommand::ToggleFloatingPane, ParsedArgument::None)
            | (EditorCommand::NewFloatingPane, ParsedArgument::None)
            | (EditorCommand::OpenFloatingPane, ParsedArgument::None)
            | (EditorCommand::ToggleAllFloatingPanes, ParsedArgument::None)
            | (EditorCommand::FloatPane, ParsedArgument::None)
            | (EditorCommand::DockPane, ParsedArgument::None)
            | (EditorCommand::HideFloatingPane, ParsedArgument::None)
            | (EditorCommand::HideFloatingPanes, ParsedArgument::None)
            | (EditorCommand::ToggleFloatingTerminal, ParsedArgument::None)
            | (EditorCommand::NewFloatingTerminal, ParsedArgument::None)
            | (EditorCommand::NextFloatingTerminal, ParsedArgument::None)
            | (EditorCommand::MovePane, ParsedArgument::None)
            | (EditorCommand::MergePane, ParsedArgument::None)
            | (EditorCommand::OpenTerminalList, ParsedArgument::None)
            | (EditorCommand::CopyTerminalOutput, ParsedArgument::None) => {
                Ok(CommandInvocation::new(id, InvocationParameters::None))
            }
            (EditorCommand::OpenWorkingDirectoryExplorer, ParsedArgument::Path(path))
            | (EditorCommand::OpenPathFilePicker, ParsedArgument::Path(path)) => Ok(
                CommandInvocation::new(id, InvocationParameters::OptionalPath(path)),
            ),
            (EditorCommand::OpenThemeSettings, ParsedArgument::Text(name)) => Ok(
                CommandInvocation::new(id, InvocationParameters::OptionalText(name)),
            ),
            (EditorCommand::ShowTutorial, ParsedArgument::Text(request)) => Ok(
                CommandInvocation::new(id, InvocationParameters::OptionalText(request)),
            ),
            (EditorCommand::ShowHelp, ParsedArgument::Text(topic)) => {
                Ok(CommandInvocation::help(HelpInvocation::Manual(topic)))
            }
            (
                EditorCommand::SelectionUndo
                | EditorCommand::ExtendLineAbove
                | EditorCommand::ExtendLineBelow
                | EditorCommand::SelectLineUp
                | EditorCommand::SelectionRedo
                | EditorCommand::ShowAbout
                | EditorCommand::PreviewDocument
                | EditorCommand::ToggleMarkdownRender
                | EditorCommand::ToggleFocus
                | EditorCommand::ToggleZen
                | EditorCommand::ToggleZenLeft
                | EditorCommand::ToggleZenRight
                | EditorCommand::AgentReview
                | EditorCommand::ToggleFullscreen,
                ParsedArgument::None,
            ) => Ok(CommandInvocation::new(id, InvocationParameters::None)),
            (
                EditorCommand::OpenTerminal
                | EditorCommand::OpenTerminalFileDirectory
                | EditorCommand::OpenTerminalDirectoryRoot
                | EditorCommand::OpenTerminalSelectedDirectory
                | EditorCommand::OpenTerminalSessionDirectory,
                ParsedArgument::Text(command),
            ) => Ok(CommandInvocation::new(
                id,
                InvocationParameters::OptionalText(command),
            )),
            (
                EditorCommand::ShowTerminal
                | EditorCommand::RenameTerminal
                | EditorCommand::SendToTerminal,
                ParsedArgument::Text(value),
            ) => Ok(CommandInvocation::new(
                id,
                InvocationParameters::OptionalText(value),
            )),
            (
                EditorCommand::SplitHorizontal
                | EditorCommand::SplitVertical
                | EditorCommand::Save
                | EditorCommand::ForceSave,
                ParsedArgument::Path(path),
            ) => Ok(CommandInvocation::new(
                id,
                InvocationParameters::OptionalPath(path),
            )),
            _ => Err(invalid()),
        },
        CommandId::Colon(
            ColonCommand::ChangeDirectory
            | ColonCommand::InitializeWorkspace
            | ColonCommand::SessionStop
            | ColonCommand::KeymapExport
            | ColonCommand::WriteConfig
            | ColonCommand::ForceWriteConfig,
        ) => match argument {
            ParsedArgument::Path(path) => Ok(CommandInvocation::new(
                id,
                InvocationParameters::OptionalPath(path),
            )),
            _ => Err(invalid()),
        },
        CommandId::Colon(command) => {
            match (command, argument) {
                (ColonCommand::SessionAttach, ParsedArgument::Path(Some(path))) => {
                    Ok(CommandInvocation::new(id, InvocationParameters::Path(path)))
                }
                (
                    ColonCommand::CloseBuffer
                    | ColonCommand::DiffDisk
                    | ColonCommand::DiffRemote
                    | ColonCommand::DiffOff
                    | ColonCommand::DiffThis
                    | ColonCommand::ForceCloseBuffer
                    | ColonCommand::Format
                    | ColonCommand::GitCompare
                    | ColonCommand::GitBranches
                    | ColonCommand::GitBlame
                    | ColonCommand::GitBlameFile
                    | ColonCommand::GitCancel
                    | ColonCommand::GitCommit
                    | ColonCommand::GitDiff
                    | ColonCommand::GitDiffSideBySide
                    | ColonCommand::GitDiscard
                    | ColonCommand::GitIndex
                    | ColonCommand::GitNetwork
                    | ColonCommand::GitNetworkHead
                    | ColonCommand::GitNetworkChooseRef
                    | ColonCommand::GitNetworkAll
                    | ColonCommand::GitLog
                    | ColonCommand::GitSearchCommits
                    | ColonCommand::GitRefresh
                    | ColonCommand::GitStage
                    | ColonCommand::GitStatus
                    | ColonCommand::GitStashes
                    | ColonCommand::GitStashApply
                    | ColonCommand::GitStashDrop
                    | ColonCommand::GitStageHunk
                    | ColonCommand::GitUnstageHunk
                    | ColonCommand::GitStageLines
                    | ColonCommand::GitUnstage
                    | ColonCommand::GitWorktrees
                    | ColonCommand::ConfigReload
                    | ColonCommand::LogOpen
                    | ColonCommand::LspStatus
                    | ColonCommand::LspTrust
                    | ColonCommand::AgentChannel
                    | ColonCommand::Notifications
                    | ColonCommand::Path
                    | ColonCommand::DescribeKey
                    | ColonCommand::DescribeMode
                    | ColonCommand::ActionBrowser
                    | ColonCommand::CopyBinding
                    | ColonCommand::ServiceHealth
                    | ColonCommand::PipeCancel
                    | ColonCommand::Plugins
                    | ColonCommand::Detach
                    | ColonCommand::Quit
                    | ColonCommand::ForceQuit
                    | ColonCommand::QuitAll
                    | ColonCommand::ForceQuitAll
                    | ColonCommand::TerminateQuitAll
                    | ColonCommand::QuitHere
                    | ColonCommand::ForceQuitHere
                    | ColonCommand::Reload
                    | ColonCommand::Resize
                    | ColonCommand::WriteQuit
                    | ColonCommand::WriteBufferClose
                    | ColonCommand::SessionList
                    | ColonCommand::SessionClean,
                    ParsedArgument::None,
                ) => Ok(CommandInvocation::new(id, InvocationParameters::None)),
                (
                    ColonCommand::GitStashTracked
                    | ColonCommand::GitStashAll
                    | ColonCommand::GitStashUntracked,
                    ParsedArgument::Text(value),
                ) => Ok(CommandInvocation::new(
                    id,
                    InvocationParameters::OptionalText(value),
                )),
                (ColonCommand::Open, ParsedArgument::Path(Some(path))) => {
                    Ok(CommandInvocation::new(id, InvocationParameters::Path(path)))
                }
                (ColonCommand::CopyMacro, ParsedArgument::Text(value)) => Ok(
                    CommandInvocation::new(id, InvocationParameters::OptionalText(value)),
                ),
                (ColonCommand::MacroSave, ParsedArgument::Text(Some(value)))
                    if crate::keymap::macros::save_arguments(&value).is_ok() =>
                {
                    Ok(CommandInvocation::new(
                        id,
                        InvocationParameters::OptionalText(Some(value)),
                    ))
                }
                (ColonCommand::SessionRename, ParsedArgument::Text(Some(value))) => {
                    let (workspace, name) = parse_session_rename(command, &value)?;
                    Ok(CommandInvocation::new(
                        id,
                        InvocationParameters::SessionRename { workspace, name },
                    ))
                }
                (
                    ColonCommand::PluginStop | ColonCommand::PluginRestart,
                    ParsedArgument::Text(Some(value)),
                ) if crate::plugin::valid_name(&value) => Ok(CommandInvocation::new(
                    id,
                    InvocationParameters::OptionalText(Some(value)),
                )),
                (ColonCommand::GitNetworkRef, ParsedArgument::Text(Some(value))) => Ok(
                    CommandInvocation::new(id, InvocationParameters::OptionalText(Some(value))),
                ),
                (ColonCommand::Pipe, ParsedArgument::Text(Some(value))) => Ok(
                    CommandInvocation::new(id, InvocationParameters::OptionalText(Some(value))),
                ),
                (
                    ColonCommand::LspRestart | ColonCommand::ContextAccess,
                    ParsedArgument::Text(value),
                ) => Ok(CommandInvocation::new(
                    id,
                    InvocationParameters::OptionalText(value),
                )),
                (ColonCommand::Grammar, ParsedArgument::Text(value)) => {
                    let grammar = value
                        .map(|value| {
                            value
                                .parse()
                                .map_err(|()| CommandParseError::InvalidArgument {
                                    command: "grammar",
                                    value,
                                    expected: "runyte",
                                })
                        })
                        .transpose()?;
                    Ok(CommandInvocation::new(
                        id,
                        InvocationParameters::Grammar(grammar),
                    ))
                }
                _ => Err(invalid()),
            }
        }
    }
}

fn parse_session_rename(
    command: ColonCommand,
    value: &str,
) -> Result<(PathBuf, String), CommandParseError> {
    let command_name = COMMANDS
        .iter()
        .find(|spec| spec.id == CommandId::Colon(command))
        .map(|spec| spec.name)
        .expect("session rename command is inventoried");
    let (selector, remainder) = if let Some(quote @ ('\'' | '"')) = value.chars().next() {
        let mut escaped = false;
        let mut closing = None;
        for (index, character) in value.char_indices().skip(1) {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == quote {
                closing = Some(index + character.len_utf8());
                break;
            }
        }
        let closing = closing.ok_or(CommandParseError::UnbalancedPathQuote(command_name))?;
        let selector = parse_path_argument(command_name, &value[..closing])?;
        let after_selector = &value[closing..];
        if after_selector
            .chars()
            .next()
            .is_some_and(|character| !character.is_whitespace())
        {
            return Err(CommandParseError::InvalidArgument {
                command: command_name,
                value: value.to_owned(),
                expected: "WORKSPACE NAME",
            });
        }
        (selector, after_selector.trim())
    } else {
        let split = value.find(char::is_whitespace).unwrap_or(value.len());
        (PathBuf::from(&value[..split]), value[split..].trim())
    };
    if selector.as_os_str().is_empty() || remainder.is_empty() {
        return Err(CommandParseError::InvalidArgument {
            command: command_name,
            value: value.to_owned(),
            expected: "WORKSPACE NAME",
        });
    }
    Ok((selector, remainder.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, path::PathBuf};

    use super::*;

    #[test]
    fn syntax_category_and_capability_are_one_exhaustive_command_set() {
        let syntax_commands = [
            EditorCommand::ExpandSyntaxSelection,
            EditorCommand::ShrinkSyntaxSelection,
            EditorCommand::SelectSyntaxParent,
            EditorCommand::SelectSyntaxChild,
            EditorCommand::SelectPreviousSyntaxSibling,
            EditorCommand::SelectNextSyntaxSibling,
            EditorCommand::SelectSyntaxFunction,
            EditorCommand::SelectInsideSyntaxFunction,
            EditorCommand::SelectSyntaxClass,
            EditorCommand::SelectInsideSyntaxClass,
            EditorCommand::SelectSyntaxParameter,
            EditorCommand::SelectInsideSyntaxParameter,
            EditorCommand::GotoPreviousSyntaxFunction,
            EditorCommand::GotoNextSyntaxFunction,
            EditorCommand::GotoPreviousSyntaxClass,
            EditorCommand::GotoNextSyntaxClass,
            EditorCommand::GotoPreviousSyntaxParameter,
            EditorCommand::GotoNextSyntaxParameter,
            EditorCommand::DocumentOutline,
            EditorCommand::ToggleSyntaxFold,
            EditorCommand::FoldAllSyntax,
            EditorCommand::UnfoldAllSyntax,
        ];
        for command in EditorCommand::ALL {
            let expected = syntax_commands.contains(command);
            assert_eq!(command.category() == CommandCategory::Syntax, expected);
            assert_eq!(
                command.capability() == Some(CommandCapability::Syntax),
                expected || *command == EditorCommand::MatchBracket
            );
            assert_eq!(command.metadata().capability, command.capability());
        }
        for spec in COMMANDS {
            assert_eq!(spec.capability(), spec.id.capability());
        }
    }

    #[test]
    fn command_metadata_names_are_unique_and_nonempty() {
        let mut names = HashSet::new();
        for command in EditorCommand::ALL {
            let metadata = command.metadata();
            assert!(!metadata.description.is_empty());
            assert!(names.insert(metadata.name));
        }
        assert_eq!(EditorCommand::InsertTab.metadata().name, "insert-indent");
        assert_eq!(
            EditorCommand::InsertLiteralTab.metadata().name,
            "insert-other-indent"
        );
        assert!(!names.contains("insert-tab"));
        assert!(!names.contains("insert-literal-tab"));
    }

    /// `ColonCommand::ALL` is the identity inventory used by exhaustive
    /// audits. A live palette command omitted here can evade every future
    /// check that begins from the enum rather than from the presentation
    /// table, so the two sets must stay identical.
    #[test]
    fn colon_command_inventory_matches_the_palette_registry() {
        let identities = ColonCommand::ALL.iter().copied().collect::<HashSet<_>>();
        assert_eq!(identities.len(), ColonCommand::ALL.len());

        let registered_commands = COMMANDS
            .iter()
            .filter_map(|spec| match spec.id {
                CommandId::Colon(command) => Some(command),
                CommandId::Editor(_) | CommandId::Plugin(_) | CommandId::PluginName(_) => None,
            })
            .collect::<Vec<_>>();
        let registered = registered_commands.iter().copied().collect::<HashSet<_>>();
        assert_eq!(registered.len(), registered_commands.len());
        assert_eq!(identities, registered);
        assert!(identities.contains(&ColonCommand::Path));
    }

    /// Selection editing and keystroke navigation stay on their keys rather
    /// than in the palette. Their action names remain bindable, because
    /// `keys` resolves actions from `EditorCommand::ALL`, not this registry.
    #[test]
    fn keystroke_only_actions_have_no_palette_spelling() {
        for command in [
            EditorCommand::ExtendLineAbove,
            EditorCommand::ExtendLineBelow,
            EditorCommand::SelectLineUp,
            EditorCommand::SelectionUndo,
            EditorCommand::SelectionRedo,
            EditorCommand::PreviousDestination,
            EditorCommand::PreviousSession,
            EditorCommand::Session1,
            EditorCommand::Session2,
            EditorCommand::Session3,
            EditorCommand::Session4,
            EditorCommand::Session5,
            EditorCommand::Session6,
            EditorCommand::Session7,
            EditorCommand::Session8,
            EditorCommand::Session9,
            EditorCommand::NextRunningSession,
            EditorCommand::PreviousRunningSession,
        ] {
            let name = command.metadata().name;
            assert!(
                COMMANDS
                    .iter()
                    .all(|spec| spec.id != CommandId::Editor(command)),
                "{name} is back in the palette"
            );
            assert_eq!(
                parse_colon_command(name),
                Err(CommandParseError::Unknown(name.to_owned()))
            );
        }
    }

    /// A context missing from `CommandContext::ALL` would never be captured,
    /// so every command needing it would be offered everywhere. The match has
    /// no wildcard: a new variant fails to compile here until it is placed.
    #[test]
    fn command_context_inventory_names_every_variant_once() {
        use CommandContext as Context;
        let position = |context: Context| match context {
            Context::Document => 0,
            Context::FileDirectory => 1,
            Context::Explorer => 2,
            Context::ExplorerDirectoryEntry => 3,
            Context::TerminalSessions => 4,
            Context::ActiveTerminal => 5,
            Context::TerminalOutput => 6,
            Context::TerminalSend => 7,
            Context::LocalFile => 8,
            Context::ProviderDocument => 9,
            Context::Comparison => 10,
            Context::ComparableBuffer => 11,
            Context::GitFile => 12,
            Context::GitDiffTarget => 13,
            Context::GitFileChange => 14,
            Context::GitUnstagedHunk => 15,
            Context::GitStagedHunk => 16,
            Context::GitSelectedLines => 17,
            Context::GitComparisonRow => 18,
            Context::GitBranchRow => 19,
            Context::GitStashRow => 20,
            Context::GitNetworkNextPage => 21,
            Context::GitNetworkPreviousPage => 22,
            Context::GitNetworkRefs => 23,
            Context::GitWork => 24,
            Context::PipeTarget => 25,
            Context::RunningPipe => 26,
            Context::FilePath => 27,
            Context::Reloadable => 28,
            Context::Markdown => 29,
            Context::Preview => 30,
            Context::Writable => 31,
            Context::ForceWritable => 32,
            Context::WritableInPlace => 33,
            Context::ClosablePane => 34,
            Context::AgentReview => 35,
            Context::Fullscreen => 36,
            Context::PaneResize => 37,
            Context::PersistentAttachment => 38,
            Context::QuitDirectoryHandoff => 39,
            Context::PluginStop => 40,
            Context::PluginRestart => 41,
        };
        let mut seen = [false; 42];
        for context in Context::ALL {
            let index = position(*context);
            assert!(!seen[index], "{context:?} is listed twice");
            seen[index] = true;
        }
        assert!(seen.iter().all(|seen| *seen), "every context is captured");
        for spec in COMMANDS {
            if let Some(context) = spec.context() {
                assert!(Context::ALL.contains(&context), "{}", spec.name);
            }
        }
    }

    #[test]
    fn command_palette_spellings_are_globally_unique() {
        let mut spellings = HashSet::new();
        for spec in COMMANDS {
            for spelling in spec.names() {
                assert!(
                    spellings.insert(spelling),
                    "duplicate command-palette spelling: {spelling}"
                );
            }
        }
    }

    #[test]
    fn shared_editor_inventory_uses_the_semantic_command_description() {
        let mut shared = HashSet::new();
        for spec in COMMANDS {
            let CommandId::Editor(command) = spec.id else {
                continue;
            };
            assert!(
                shared.insert(command),
                "duplicate shared editor identity: {command:?}"
            );
            assert_eq!(
                spec.description,
                command.metadata().description,
                "description drift for shared editor identity {command:?}"
            );
        }
        assert!(
            !shared.is_empty(),
            "command inventory has no shared identities"
        );
    }

    #[test]
    fn settings_and_theme_commands_use_the_new_public_spellings() {
        assert!(
            COMMANDS
                .iter()
                .filter(|spec| spec.id != CommandId::Editor(EditorCommand::DocumentOutline))
                .flat_map(CommandSpec::names)
                .all(|name| !name.starts_with("syntax-")),
            "structural editing commands must only be exposed through editor bindings"
        );
        assert!(matches!(
            parse_colon_command("syntax-expand"),
            Err(CommandParseError::Unknown(name)) if name == "syntax-expand"
        ));

        let session_list = resolve_command("session-list").unwrap();
        assert_eq!(session_list.aliases, &["sl"]);
        assert_eq!(resolve_command("sl").unwrap().id, session_list.id);
        let session_attach = resolve_command("session-attach").unwrap();
        assert_eq!(session_attach.aliases, &["attach"]);
        assert_eq!(resolve_command("attach").unwrap().id, session_attach.id);
        for removed in [
            "workspace-list",
            "wls",
            "workspace-start",
            "workspace-stop",
            "wst",
            "workspace-attach",
            "wat",
            "session-start",
        ] {
            assert!(
                resolve_command(removed).is_none(),
                "{removed} still resolves"
            );
        }

        let config = resolve_command("config").unwrap();
        assert_eq!(config.id, CommandId::Editor(EditorCommand::OpenSettings));
        assert_eq!(config.aliases, &["settings"]);
        assert_eq!(resolve_command("settings").unwrap().id, config.id);

        let theme = resolve_command("theme").unwrap();
        assert_eq!(
            theme.id,
            CommandId::Editor(EditorCommand::OpenThemeSettings)
        );
        assert_eq!(
            theme.arguments,
            CommandArguments::Optional(ArgumentKind::FreeText)
        );

        for retired in ["config-menu", "settings-theme", "theme-list"] {
            assert!(
                resolve_command(retired).is_none(),
                ":{retired} still resolves"
            );
        }
    }

    #[test]
    fn terminal_is_reachable_as_t_term_and_terminal() {
        let terminal = resolve_command("terminal").unwrap();
        assert_eq!(terminal.aliases, &["t", "term"]);
        for spelling in ["t", "term", "terminal"] {
            assert_eq!(
                resolve_command(spelling).unwrap().id,
                terminal.id,
                ":{spelling} must open a terminal"
            );
            assert_eq!(
                parse_colon_command(spelling),
                Ok(CommandInvocation::new(
                    CommandId::Editor(EditorCommand::OpenTerminal),
                    InvocationParameters::OptionalText(None)
                ))
            );
            assert_eq!(
                parse_colon_command(&format!("{spelling} htop")),
                Ok(CommandInvocation::new(
                    CommandId::Editor(EditorCommand::OpenTerminal),
                    InvocationParameters::OptionalText(Some("htop".to_owned()))
                ))
            );
        }
    }

    #[test]
    fn required_and_argumentless_commands_are_validated_from_the_schema() {
        for spec in COMMANDS {
            match spec.arguments {
                CommandArguments::Required(_) => assert_eq!(
                    parse_colon_command(spec.name),
                    Err(CommandParseError::MissingArgument(spec.name))
                ),
                CommandArguments::None => assert_eq!(
                    parse_colon_command(&format!("{} unexpected", spec.name)),
                    Err(CommandParseError::UnexpectedArgument(spec.name))
                ),
                CommandArguments::Optional(_) => {}
            }
        }
        assert_eq!(parse_colon_command("  "), Err(CommandParseError::Empty));
        assert_eq!(
            parse_colon_command("not-a-command"),
            Err(CommandParseError::Unknown("not-a-command".to_owned()))
        );
    }

    #[test]
    fn quoted_paths_are_balanced_unescaped_and_kept_as_one_argument() {
        assert_eq!(
            parse_colon_command(r#"open "folder with spaces/żółw.txt""#),
            Ok(CommandInvocation::new(
                CommandId::Colon(ColonCommand::Open),
                InvocationParameters::Path(PathBuf::from("folder with spaces/żółw.txt"))
            ))
        );
        assert_eq!(
            parse_colon_command(r#"write 'folder with spaces/note.txt'"#),
            Ok(CommandInvocation::save(Some(PathBuf::from(
                "folder with spaces/note.txt"
            ))))
        );
        #[cfg(not(windows))]
        assert_eq!(
            parse_colon_command(r#"open "folder/quote\"name.txt""#),
            Ok(CommandInvocation::new(
                CommandId::Colon(ColonCommand::Open),
                InvocationParameters::Path(PathBuf::from("folder/quote\"name.txt"))
            ))
        );
        assert_eq!(
            parse_colon_command(r#"open "unterminated"#),
            Err(CommandParseError::UnbalancedPathQuote("open"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn quoted_windows_paths_preserve_backslashes_and_unc_roots() {
        for path in [
            r"C:\folder with spaces\café.txt",
            r"\\server\share\file.txt",
            r"\\?\C:\long path\",
            r"C:\",
        ] {
            let invocation = parse_colon_command(&format!("open \"{path}\"")).unwrap();
            assert_eq!(
                invocation.parameters(),
                &InvocationParameters::Path(PathBuf::from(path))
            );
        }
    }

    #[test]
    fn session_commands_parse_optional_workspaces_and_typed_renames() {
        assert_eq!(
            parse_colon_command("session-stop api")
                .unwrap()
                .parameters(),
            &InvocationParameters::OptionalPath(Some(PathBuf::from("api")))
        );
        assert_eq!(
            parse_colon_command("session-rename api Backend API")
                .unwrap()
                .parameters(),
            &InvocationParameters::SessionRename {
                workspace: PathBuf::from("api"),
                name: "Backend API".to_owned(),
            }
        );
        assert_eq!(
            parse_colon_command(r#"session-rename "old session" New Name"#)
                .unwrap()
                .parameters(),
            &InvocationParameters::SessionRename {
                workspace: PathBuf::from("old session"),
                name: "New Name".to_owned(),
            }
        );
        assert!(matches!(
            parse_colon_command("session-rename only-one-part"),
            Err(CommandParseError::InvalidArgument {
                command: "session-rename",
                expected: "WORKSPACE NAME",
                ..
            })
        ));
        assert!(matches!(
            parse_colon_command(r#"session-rename "old session"New Name"#),
            Err(CommandParseError::InvalidArgument {
                command: "session-rename",
                expected: "WORKSPACE NAME",
                ..
            })
        ));
    }

    #[test]
    fn shared_commands_have_one_canonical_invocation_shape() {
        let direct_save = CommandInvocation::save(None);
        let editor_save =
            CommandInvocation::editor(EditorCommand::Save, CommandExecutionContext::default())
                .unwrap();
        assert_eq!(parse_colon_command("write"), Ok(direct_save.clone()));
        assert_eq!(editor_save, direct_save);
        assert_eq!(
            parse_colon_command("vsplit folder/note.txt"),
            Ok(CommandInvocation::split_vertical(Some(PathBuf::from(
                "folder/note.txt"
            ))))
        );
        assert_eq!(
            parse_colon_command("explorer folder"),
            Ok(CommandInvocation::open_explorer(Some(PathBuf::from(
                "folder"
            ))))
        );
    }

    #[test]
    fn typed_construction_preserves_named_optional_argument_invocations() {
        for (name, argument) in [
            ("terminal", "htop"),
            ("terminal-file-directory", "htop"),
            ("terminal-directory-root", "htop"),
            ("terminal-selected-directory", "htop"),
            ("terminal-session-directory", "1"),
            ("terminal-show", "1"),
            ("terminal-rename", "build"),
            ("terminal-send", "1"),
            ("file-picker-path", "src"),
        ] {
            for argument in [None, Some(argument)] {
                // Required arguments are exercised with their supplied value.
                let Ok(parsed) = parse_named_command(name, argument) else {
                    assert!(argument.is_none(), "{name}");
                    continue;
                };
                assert_eq!(
                    CommandInvocation::from_parts(
                        parsed.id(),
                        parsed.parameters().clone(),
                        parsed.execution(),
                    ),
                    Ok(parsed.clone()),
                    "{name} {argument:?}"
                );
                let CommandId::Editor(command) = parsed.id() else {
                    unreachable!()
                };
                let keyboard =
                    CommandInvocation::editor(command, CommandExecutionContext::default()).unwrap();
                assert_eq!(
                    CommandInvocation::from_parts(
                        keyboard.id(),
                        keyboard.parameters().clone(),
                        keyboard.execution(),
                    ),
                    Ok(keyboard),
                    "{name} keyboard invocation"
                );
                assert!(
                    CommandInvocation::from_parts(
                        parsed.id(),
                        InvocationParameters::Grammar(None),
                        parsed.execution(),
                    )
                    .is_err()
                );
                assert!(
                    CommandInvocation::from_parts(
                        parsed.id(),
                        parsed.parameters().clone(),
                        CommandExecutionContext::resolved(std::num::NonZeroUsize::MIN, Some('x')),
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn typed_construction_accepts_the_entire_named_command_inventory() {
        for spec in COMMANDS {
            let argument = match spec.arguments {
                CommandArguments::None | CommandArguments::Optional(_) => None,
                CommandArguments::Required(ArgumentKind::Path) => Some("folder/note.txt"),
                CommandArguments::Required(ArgumentKind::FreeText) => Some(match spec.id {
                    CommandId::Colon(ColonCommand::SessionRename) => "workspace name",
                    CommandId::Colon(ColonCommand::GitNetworkRef) => "refs/heads/main",
                    _ => "example",
                }),
            };
            let parsed = parse_named_command(spec.name, argument).unwrap();
            assert_eq!(
                CommandInvocation::from_parts(
                    parsed.id(),
                    parsed.parameters().clone(),
                    parsed.execution(),
                ),
                Ok(parsed),
                "{}",
                spec.name
            );
        }
        for command in [
            ColonCommand::GitStashTracked,
            ColonCommand::GitStashAll,
            ColonCommand::GitStashUntracked,
        ] {
            for name in ["", "   "] {
                assert!(
                    CommandInvocation::from_parts(
                        CommandId::Colon(command),
                        InvocationParameters::OptionalText(Some(name.to_owned())),
                        CommandExecutionContext::default(),
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn short_write_and_scratch_buffer_spellings_resolve_to_the_shared_identity() {
        for name in ["buffer-new", "new"] {
            assert_eq!(
                parse_colon_command(name),
                Ok(CommandInvocation::editor(
                    EditorCommand::NewBuffer,
                    CommandExecutionContext::default()
                )
                .unwrap()),
                ":{name} must open a scratch buffer"
            );
            assert_eq!(resolve_command(name).unwrap().name, "buffer-new");
        }
        for name in ["write", "w", "save"] {
            assert_eq!(
                parse_colon_command(name),
                Ok(CommandInvocation::save(None)),
                ":{name} must write the active buffer"
            );
            assert_eq!(resolve_command(name).unwrap().name, "write");
        }
        for name in ["write!", "w!", "save!"] {
            assert_eq!(
                parse_colon_command(&format!("{name} note.txt")),
                Ok(CommandInvocation::new(
                    CommandId::Editor(EditorCommand::ForceSave),
                    InvocationParameters::OptionalPath(Some(PathBuf::from("note.txt")))
                )),
                ":{name} must force-write the given path"
            );
            assert_eq!(resolve_command(name).unwrap().name, "write!");
        }
    }

    #[test]
    fn execution_context_resolves_character_operands_and_command_counts() {
        let three = std::num::NonZeroUsize::new(3).unwrap();
        let one = std::num::NonZeroUsize::MIN;
        let find = CommandExecutionContext::resolved(one, Some('x'));
        assert!(CommandInvocation::editor(EditorCommand::FindNextChar, find).is_ok());
        assert_eq!(
            CommandInvocation::editor(
                EditorCommand::FindTillPreviousChar,
                CommandExecutionContext::resolved(three, Some('x'))
            ),
            Err(CommandInvocationError::CountNotSupported(
                EditorCommand::FindTillPreviousChar
            ))
        );

        let line = CommandExecutionContext::resolved(three, None);
        assert!(CommandInvocation::editor(EditorCommand::MoveFileStart, line).is_ok());
        assert!(CommandInvocation::editor(EditorCommand::MoveFileEnd, line).is_ok());
        assert_eq!(
            CommandInvocation::editor(
                EditorCommand::FindPreviousChar,
                CommandExecutionContext::default()
            ),
            Err(CommandInvocationError::MissingCharacter(
                EditorCommand::FindPreviousChar
            ))
        );
        assert_eq!(
            CommandInvocation::editor(EditorCommand::Save, line),
            Err(CommandInvocationError::CountNotSupported(
                EditorCommand::Save
            ))
        );
        assert_eq!(
            CommandInvocation::editor(
                EditorCommand::MoveRight,
                CommandExecutionContext::resolved(three, Some('x'))
            ),
            Err(CommandInvocationError::UnexpectedCharacter(
                EditorCommand::MoveRight
            ))
        );

        let from = CommandExecutionContext::resolved(one, Some('('));
        assert!(
            CommandInvocation::editor(
                EditorCommand::SurroundReplace,
                from.with_second_character('[')
            )
            .is_ok()
        );
        assert_eq!(
            CommandInvocation::editor(EditorCommand::SurroundReplace, from),
            Err(CommandInvocationError::MissingCharacter(
                EditorCommand::SurroundReplace
            ))
        );
        assert_eq!(
            CommandInvocation::editor(
                EditorCommand::SurroundDelete,
                from.with_second_character('[')
            ),
            Err(CommandInvocationError::UnexpectedCharacter(
                EditorCommand::SurroundDelete
            ))
        );
    }

    #[test]
    fn help_invocations_distinguish_context_from_manual_topics() {
        let help = parse_colon_command("help").unwrap();
        let question_mark = parse_colon_command("?").unwrap();
        assert_eq!(help, question_mark, ":help and :? must be exact aliases");
        assert_eq!(
            help.parameters(),
            &InvocationParameters::Help(HelpInvocation::Manual(None))
        );
        assert_eq!(
            parse_colon_command("help regex").unwrap().parameters(),
            &InvocationParameters::Help(HelpInvocation::Manual(Some("regex".to_owned())))
        );
        assert_eq!(
            CommandInvocation::help(HelpInvocation::ActiveView).parameters(),
            &InvocationParameters::Help(HelpInvocation::ActiveView)
        );
        assert_eq!(
            CommandInvocation::editor(EditorCommand::ShowHelp, CommandExecutionContext::default()),
            Err(CommandInvocationError::HelpOriginRequired)
        );
    }

    #[test]
    fn grammar_command_parses_typed_choices_and_rejects_unknown_names() {
        assert_eq!(
            parse_colon_command("grammar helix").unwrap().parameters(),
            &InvocationParameters::Grammar(Some(GrammarKind::Runyte))
        );
        assert_eq!(
            parse_colon_command("grammar").unwrap().parameters(),
            &InvocationParameters::Grammar(None)
        );
        assert!(matches!(
            parse_colon_command("grammar vim"),
            Err(CommandParseError::InvalidArgument {
                command: "grammar",
                ..
            })
        ));
        assert!(matches!(
            parse_colon_command("grammar emacs"),
            Err(CommandParseError::InvalidArgument {
                command: "grammar",
                ..
            })
        ));
    }
}
