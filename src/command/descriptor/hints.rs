// SPDX-License-Identifier: MPL-2.0
//! Shorter wordings of action descriptions, for the key hint window alone.
use crate::command::{ColonCommand, CommandId, EditorCommand};

impl CommandId {
    /// A wording that leaves room in the key hint window where the action's
    /// description does not fit, alone or beside the reason the action is
    /// unavailable. Help and the action reference show the description.
    pub const fn hint_description(self) -> Option<&'static str> {
        match self {
            Self::Plugin(_) | Self::PluginName(_) => None,
            Self::Editor(command) => editor(command),
            Self::Colon(command) => colon(command),
        }
    }
}

const fn editor(command: EditorCommand) -> Option<&'static str> {
    use EditorCommand as C;
    Some(match command {
        // Sessions, beside "persistent only".
        C::PreviousSession => "Go to the previous session",
        C::Session1 => "Attach to session 1",
        C::Session2 => "Attach to session 2",
        C::Session3 => "Attach to session 3",
        C::Session4 => "Attach to session 4",
        C::Session5 => "Attach to session 5",
        C::Session6 => "Attach to session 6",
        C::Session7 => "Attach to session 7",
        C::Session8 => "Attach to session 8",
        C::Session9 => "Attach to session 9",

        // Panes.
        C::ToggleFullscreen => "Toggle fullscreen for the active pane",
        C::AgentReview => "Switch to or from the agent review",
        C::AgentReviewForm => "Switch between side by side and unified",
        C::AgentReviewHideTerminal => "Hide or show the terminal below",
        C::AgentReviewCompare => "Choose what the tree compares",
        C::AgentReviewSnapshot => "Take a snapshot to compare with",
        C::AgentReviewWorktree => "Choose the worktree to review",
        C::AgentFeedback => "Quote selected lines as feedback",
        C::AgentFeedbackSend => "Paste the feedback into a terminal",
        C::AgentFeedbackShow => "Show or hide the feedback",
        C::SwapWindow => "Swap with the previous pane",
        C::EqualizeWindows => "Equalize pane sizes",

        // Files and search.
        C::OpenExplorer => "Open file explorer in the buffer's directory",
        C::OpenFilePicker => "Open the finder",
        C::OpenAllFilesPicker => "Open the finder, including ignored files",
        C::OpenPathFilePicker => "Open the finder in a chosen path",
        C::GlobalSearchRegex => "Search the workspace with a regex",

        // Text and selections.
        C::JoinSelections => "Join selected lines with a typed delimiter",
        C::SplitSelectionAtLineEnds => "Place a cursor at the end of each line",
        C::SplitSelectionAtLineStarts => "Place a cursor at the start of each line",
        C::AlignSelections => "Align the cursors with spaces",
        C::KeepMatchingSelections => "Keep selections matching a regex",
        C::RemoveMatchingSelections => "Remove selections matching a regex",
        C::GotoWord => "Label visible words and jump to one",
        C::SelectAroundWord => "Select the word and the space beside it",
        C::SelectAroundLongWord => "Select the WORD and the space beside it",
        C::SelectAroundParagraph => "Select the paragraph and its blank lines",

        // Terminals, beside "no workspace".
        C::ToggleFloatingTerminal => "Toggle the floating terminal",
        C::NextFloatingTerminal => "Focus next floating terminal",
        C::RenameTerminal => "Name the active terminal",
        C::CopyTerminalOutput => "Open this terminal's output",
        C::SendToTerminal => "Send selection to a terminal",
        C::TerminalClipboardPasteText => "Send the clipboard text",
        C::OpenTerminalSessionDirectory => "Terminal in another's dir",
        C::OpenTerminalSelectedDirectory => "Terminal in selected dir",

        // Language servers and syntax, beside "no LSP" and "no syntax".
        C::TriggerCompletion => "Ask for completions",
        C::ExpandSyntaxSelection => "Extend to the enclosing node",
        C::SelectSyntaxChild => "Select the first child",
        C::SelectPreviousSyntaxSibling => "Select the previous sibling",
        C::SelectNextSyntaxSibling => "Select the next sibling",
        C::ToggleSyntaxFold => "Toggle the fold at the cursor",
        C::SelectInsideSyntaxFunction => "Select inside the function",
        C::SelectSyntaxClass => "Select the class-like item",
        C::SelectInsideSyntaxClass => "Select inside class-like item",
        C::SelectInsideSyntaxParameter => "Select inside the parameter",
        C::MatchBracket => "Go to the matching bracket",
        C::GotoPreviousSyntaxClass => "Go to previous class-like item",

        C::ResolveConflictLiteralMarkers => "Resolve literal markers",
        _ => return None,
    })
}

const fn colon(command: ColonCommand) -> Option<&'static str> {
    use ColonCommand as C;
    Some(match command {
        C::SessionList => "Open the session manager",
        C::CloseBuffer => "Close the active buffer",
        C::DiffDisk => "Compare the buffer with the file on disk",
        C::DescribeMode => "Inspect the current mode",
        C::Format => "Format the active buffer",
        C::LspRestart => "Restart language servers",

        // Git, beside "no Git" and "no workspace".
        C::GitBranches => "Open the branch list",
        C::GitWorktrees => "Open the worktree list",
        C::GitStashes => "Open the stash list",
        C::GitLog => "Open or refresh the Git log",
        C::GitNetwork => "Open the commit network",
        C::GitSearchCommits => "Fuzzy-search commits",
        C::GitBlameFile => "Blame the whole file",
        C::GitDiff => "Show the file's unstaged diff",
        C::GitDiffSideBySide => "Compare the file side by side",
        C::GitRefresh => "Refresh Git state",
        _ => return None,
    })
}
