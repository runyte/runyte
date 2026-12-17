// SPDX-License-Identifier: MPL-2.0

//! The general Runyte manual opened by `:help`.
//!
//! Contextual help answers what the active view can do and derives its key
//! rows from the keymap registry. This module answers a different question:
//! how editor concepts fit together. It is one ordinary read-only document so
//! its own movement, search, splits, and jump history remain useful.

use std::fmt::Write as _;

/// Complete guide assembled from the ordered chapter index at build time.
pub const USER_GUIDE: &str = include_str!(concat!(env!("OUT_DIR"), "/user-guide.md"));

use crate::help_document::{HelpDocument, HelpDocumentWriter, HelpRole};
use crate::keymap::{Keymap, default_keymap};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManualTopic {
    Guide,
    GettingStarted,
    Editing,
    MouseAndClipboard,
    Search,
    Regex,
    FilesAndBuffers,
    Workspace,
    PersistentSessions,
    Git,
    LanguageServers,
    Configuration,
    KeyActions,
    Modes,
    Diagnostics,
    Commands,
}

impl ManualTopic {
    pub const ALL: &'static [Self] = &[
        Self::Guide,
        Self::GettingStarted,
        Self::Editing,
        Self::MouseAndClipboard,
        Self::Search,
        Self::Regex,
        Self::FilesAndBuffers,
        Self::Workspace,
        Self::PersistentSessions,
        Self::Git,
        Self::LanguageServers,
        Self::Configuration,
        Self::KeyActions,
        Self::Modes,
        Self::Diagnostics,
        Self::Commands,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Guide => "guide",
            Self::GettingStarted => "getting-started",
            Self::Editing => "editing",
            Self::MouseAndClipboard => "mouse",
            Self::Search => "search",
            Self::Regex => "regex",
            Self::FilesAndBuffers => "files-and-buffers",
            Self::Workspace => "workspace",
            Self::PersistentSessions => "sessions",
            Self::Git => "git",
            Self::LanguageServers => "language-servers",
            Self::Configuration => "configuration",
            Self::KeyActions => "key-actions",
            Self::Modes => "modes",
            Self::Diagnostics => "diagnostics",
            Self::Commands => "commands",
        }
    }

    const fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Guide => &["guide", "manual", "reference"],
            Self::GettingStarted => &["start", "getting-started"],
            Self::Editing => &["edit", "editing", "selections"],
            Self::MouseAndClipboard => &["mouse", "pointer", "clipboard"],
            Self::Search => &["search"],
            Self::Regex => &["regex", "regexp", "regular-expressions"],
            Self::FilesAndBuffers => &["files", "buffers", "files-and-buffers", "panes"],
            Self::Workspace => &["workspace", "workspace-search"],
            Self::PersistentSessions => &[
                "session",
                "sessions",
                "persistent",
                "persistent-sessions",
                "attach",
                "detach",
            ],
            Self::Git => &["git"],
            Self::LanguageServers => &["lsp", "language-server", "language-servers"],
            Self::Configuration => &["config", "configuration", "settings"],
            Self::KeyActions => &["key-actions", "actions", "bindings"],
            Self::Modes => &["modes"],
            Self::Diagnostics => &["diagnostics", "log", "logging", "troubleshooting"],
            Self::Commands => &["command", "commands", "palette"],
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Guide => "Complete user guide",
            Self::GettingStarted => "Getting started",
            Self::Editing => "Editing and selections",
            Self::MouseAndClipboard => "Mouse and clipboard",
            Self::Search => "Search",
            Self::Regex => "Regular expressions",
            Self::FilesAndBuffers => "Files, buffers, and panes",
            Self::Workspace => "Workspace search",
            Self::PersistentSessions => "Persistent sessions",
            Self::Git => "Git",
            Self::LanguageServers => "Language servers",
            Self::Configuration => "Configuration",
            Self::KeyActions => "Bindable actions",
            Self::Modes => "Editing modes",
            Self::Diagnostics => "Diagnostics and logging",
            Self::Commands => "Commands",
        }
    }

    fn heading(self) -> String {
        self.title().to_uppercase()
    }

    const fn body(self) -> &'static str {
        match self {
            Self::Guide => {
                "The complete reference is assembled from docs/user-guide/ at build time."
            }
            Self::Modes => {
                "Editing modes and their properties come from the preset's tables. A table holds its keys, under bind, and its properties, and a table the editor can be in is a mode. A mode is named after its buffer type and role, such as text-normal or directory-select. :describe-mode shows the active mode, its inheritance chain and property sources. These are what a table can have."
            }
            Self::KeyActions => {
                "Action names and eligibility are generated from the command registry."
            }
            Self::GettingStarted => {
                "Runyte is a selection-first modal editor: establish one or more selections, then act on all of them. NORMAL movement replaces the current selection; v enters SELECT mode, where movement extends it. Escape returns to NORMAL mode.\n\n:tutorial opens a guided two-pane introduction with read-only instructions and disposable scratch text. It asks whether to show Vim-like motion spellings, Helix-like motion spellings, or both; the choice changes only the displayed motion spellings, never Runyte's selection behavior or keymap. Its exercises include x/X line selection, buffer types, the explorer, and the complete creation and explicit closing of a terminal session.\n\nPress {prefix:Space} and pause to explore command groups. {binding:Space ?} describes the buffer type under the cursor and generates its key rows from the active keymap. The general manual you are reading is opened by :help, and :help <topic> jumps directly to a section.\n\nUse {binding:Space f} to find files, buffers, and terminals by name or content, {binding:Space e} to explore the active directory, {binding:Space b b} to manage open buffers, and : to search every command by name, alias, category, or description."
            }
            Self::Editing => {
                "Every editing command operates on every selected range. A motion in NORMAL mode replaces each range; v enters SELECT mode so subsequent motions extend them. Multiple ranges are ordinary editor state rather than a special mode, so one change, delete, yank, or paste applies everywhere.\n\nSearch is the quickest way to create a useful multi-selection. An initial search selects every match; editing immediately changes them all. Press n or N first when the intended edit belongs to only one result.\n\nAll buffer mutations are transactions. Undo and redo therefore restore text and selections together rather than replaying direct writes.\n\n{binding:Space s u} (also {binding:Alt-u}) restores the previous selection without editing text; {binding:Space s U} (also {binding:Alt-U}) reapplies it. Every range, direction and primary selection is restored, including whole-line selections. History is independent for each pane and buffer and ends on a text change. Restoration never enters Insert/Replace or reopens a prompt. Counted motions, accepted searches and mouse drags each form one step. Read-only buffers support it; terminal review does not."
            }
            Self::MouseAndClipboard => {
                "Left click focuses a pane and places its caret. Left-clicking an entry in the session strip switches to that running persistent session; the current entry, empty space, and overflow count do nothing. In the directory tree a click selects a row and a double-click acts as Enter, toggling a directory or opening a file. Prompts and overlays retain input ownership. Shift-click extends the current selection, and left-button drag selects text and enters SELECT mode. The wheel scrolls the pane under the pointer; dragging a shared pane border resizes the split.\n\nRight-clicking any current selection copies all current selections to the system clipboard, exactly like {binding:Space c y}, without moving or replacing them. Bare y instead yanks to the selected Runyte register. {binding:Space c p} pastes from the system clipboard over the selection, or after a bare caret, and {binding:Space c P} pastes before it without replacing anything.\n\nA reviewed terminal accepts the same drag-selection and right-click copy gestures. A live terminal that requests SGR mouse input receives its mouse events instead. Runyte's mouse capture replaces the terminal's native text selection; set editor.mouse to false and restart when native selection is preferred."
            }
            Self::Search => {
                "Runyte has two buffer-search flavours. s searches for a case-insensitive literal and / interprets the prompt as a regular expression, which matches case unless the pattern turns that off with (?i).\n\nA search selects every non-overlapping match at once. n and N reduce that result to one selection and cycle forward or backward through the remembered matches.\n\nWith at least two characters selected, a new search is confined to the selected spans. Successive searches therefore narrow. Collapse to a bare caret with ; before searching when the whole buffer should be considered again.\n\n{prefix:Space /} widens those two keys to the whole project without respelling either: {binding:Space / s} mirrors s and {binding:Space / /} mirrors /. The Finder takes f in every menu instead: {binding:Space f}, also spelled {binding:Space / f}, opens it in name mode across files, buffers, and terminals, and Tab switches it to content mode without clearing the query.\n\nThe Finder obeys the project's .gitignore and .ignore files. {binding:Space / a} opens the same Finder over every file the project holds, ignore files not consulted, and {binding:Space / p} asks for a path and roots that unfiltered Finder there, inside the workspace or outside it."
            }
            Self::Regex => {
                "Runyte passes regex queries directly to Rust's regex engine. The opening / is a Runyte key that opens the prompt, not a delimiter around a /pattern/flags expression. Write (?i)hello, not /hello/i, for a case-insensitive match.\n\nCommon syntax\n  .             any character except newline\n  [abc] [^abc]  character classes\n  x|y           alternation\n  (x) (?:x)     capturing and non-capturing groups\n  * + ? {n,m}   repetition; append ? for lazy repetition\n  ^ $ \\A \\z   line/input anchors\n  \\b \\B       word-boundary assertions\n  \\d \\s \\w   Unicode-aware shorthand classes\n  \\p{Greek}    Unicode property or script\n\nInline flags\n  (?i)  case-insensitive\n  (?m)  ^ and $ match line boundaries\n  (?s)  . also matches newline\n  (?R)  CRLF-aware line boundaries when multiline is enabled\n  (?U)  swap greedy and lazy repetition\n  (?u)  Unicode mode; enabled by default\n  (?x)  verbose mode with insignificant whitespace and # comments\n\nFlags may be scoped, as in (?i:hello), or disabled later, as in (?i)hello(?-i:WORLD). Slash-delimited expressions, trailing flags, look-around, and backreferences are not supported. Capturing groups are accepted, but Runyte selects only the complete match.\n\nBare / searches the complete buffer as one string, so (?s)foo.*bar or an explicit \\n may span lines. {binding:Space / /} searches each workspace file one line at a time, so a workspace result never spans lines."
            }
            Self::FilesAndBuffers => {
                "A buffer owns text and editor history; a pane is one view onto a buffer. Splitting creates panes, while buffer switching retargets the active pane without duplicating the buffer. {binding:Space b b} manages open buffers, previews their authoritative text with Ctrl-t, and opens contextual actions with Tab. {prefix:Space w} opens pane commands. :close / :c closes a buffer in place; :quit / :q closes a pane and a buffer displayed only there. From the last pane it exits standalone Runyte or stops a persistent session and returns to a previous running session; :detach returns to the shell while leaving the persistent session running.\n\n{binding:Space f} opens the Finder in name mode across files, buffers, and terminals; Tab switches to content mode over those same source kinds without clearing the query, and Ctrl-t toggles preview in either mode. Explorer rows read [explorer] dirname plus their relative path. :file-picker-directory searches only files beside the active file or explorer. {binding:Space e} opens the active directory as an editable explorer whose text becomes a reviewed filesystem plan only when written.\n\nRead-only generated pages, including this manual, remain ordinary searchable and splittable buffers. Runyte retains the eight most recently active clean special buffers for Ctrl-o/Ctrl-i and Alt-o/Alt-i; activating a ninth retires the least recent detached one. A dirty special buffer remains discoverable. Empty clean scratch buffers still retire immediately after their last pane leaves. The general manual and contextual help both give q a scoped close binding."
            }
            Self::Workspace => {
                "{binding:Space / s} searches workspace text as a case-insensitive literal and {binding:Space / /} searches with a regular expression. Results open one retained [workspace search] special buffer.\n\nWorkspace results are a query-time snapshot. Enter follows the typed file, line, and column represented by a result row; the clean result buffer remains available while it is among the eight most recently active special buffers. Unsaved open buffers are authoritative over their on-disk files, but rerunning the command is required to refresh the result set.\n\nWorkspace matching is line-scoped, reads UTF-8 text files no larger than 4 MiB, skips symlinks and internal directories, respects the hidden-file setting, and retains at most 10,000 results."
            }
            Self::PersistentSessions => {
                "Runyte runs in one of three modes, which the status line names. editor, started with runyte --editor or as runed, edits files and directories with no workspace and no Git, language servers, MCP, plugins or terminals. ide, the default, works in a workspace, and mux keeps that workspace in a local host process of its own. A workspace is one project directory and its editor scope, found from the nearest Git, Jujutsu or Subversion working copy, or else a .runyte directory. Outside one, an ide launch makes the launch directory a workspace by creating .runyte there, except in the home directory, the temporary directory, a directory other accounts can write to or own, or the filesystem root, and except when a target lies outside it; mux refuses, and runyte --init DIRECTORY creates a workspace anywhere and exits. The mode setting chooses the mode of launches that give no mode option. The host owns the editor state and a client TUI displays it, so open and unsaved buffers, selections, registers, syntax state, diagnostics, Git projections, language-server processes, and terminal sessions all outlive the TUI disconnecting. ide mode keeps the same state inside the TUI process itself and loses it on exit. Persistent sessions are available on Unix and Windows, and one host accepts one interactive TUI at a time. The following lifecycle and navigation details describe Unix behavior unless Windows is mentioned explicitly; Windows supports native catalog controls, selected running-session visits, the session strip, and exact directory handoff from Explorer Tab s, the manager directory chooser, a terminal's reported directory, and Git worktree open/create.\n\nrunyte --mux, spelled runyte -a for attach, starts the current project's session when it is not already running and connects to it. mode: mux makes a bare runyte do the same, and --ide overrides that setting for one launch. Naming a workspace attaches from anywhere: runyte --mux [WORKSPACE] accepts the abbreviated ID a listing shows, any other unambiguous ID prefix, the session name, or the project directory, and every lifecycle command takes that same selector. :detach disconnects the TUI and leaves the session running; it needs no force form because it discards nothing. :quit from the last pane, and :quit-all from any pane, stop the session and return to the previously visited available running session. Other running sessions are tried in recent-visit order when necessary; occupied, incompatible, and stopped sessions are skipped. If none can accept the TUI, it returns to the shell. Both ordinary quit commands refuse while the host holds unsaved buffers, live terminal children, or pending --wait requests. :quit-all!! / :qa!! discards unsaved buffers and terminates this workspace’s terminal processes before stopping its persistent session; other protected host work still blocks quitting. :quit-here always returns to the shell.\n\nThe session strip is one row above the editor area listing the running sessions in the manager's order. workspace.session_strip is `auto`, which shows the strip once more than one session is running, `always`, or `hidden`; explicit zen presentation hides it either way. Each entry carries its manager number, when it has one, and its session name, with the current session emphasized. On Windows, the current entry and clicks use exact live-publication identity, so two sessions for one directory stay distinct. A strip too narrow for every entry keeps the current one visible and reports how many it omitted as a trailing `…N`, which elides rather than adds so that it is never read as an entry named N with unread output.\n\nEvery entry carries exactly one state marker, so the names keep the same cells whatever the sessions are doing: `?` when its health is unknown, `!` when a terminal in that session rang the bell, `+` when it has unread terminal output, and `·` when it is quiet. Unknown health outranks a bell, which outranks unread output, so a session that is both ringing and unread shows only `!` and one whose state could not be confirmed shows only `?`. Unread and bell follow the terminals' own viewing rules, and output counts as seen only when a frame carrying it actually reaches an attached TUI: a detached host therefore accumulates unread output even for terminals its retained panes would be showing, and entering a session does not acknowledge the terminals it keeps hidden. `?` means Runyte could not confirm that session's state on its last observation, because the health request went unanswered, the host speaks an incompatible protocol version, or the discovery scan itself failed. It does not mean the session stopped. Nothing else appears in the strip: paths, branches, ages, and counts belong to the manager.\n\n{binding:Shift-Left} and {binding:Shift-Right} visit the previous and next running session in manager order, including unnumbered ones and wrapping at both ends. They are remappable exceptions to child input in Insert and Terminal Insert, and they never start a stopped session or take an attachment another TUI already holds. {binding:Ctrl-w a} alternates between the last two successful attachments, and a failed switch leaves that history intact. If an outer tmux consumes the shifted arrows, release those tmux bindings so Runyte receives them.\n\n{binding:Space 1} through {binding:Space 9} jump directly to numbered running sessions in Normal and Select modes without opening the manager. The shortcuts follow the configured leader, and a missing number reports an error. {binding:Space Space} opens the session manager over running and recently visited sessions, with No., Name, Branch, Path, Last active, and Status columns. While its filter is empty, 1 to 9 attach to the session holding that number and another bare {prefix:Space} closes it; once anything is typed those digits are ordinary filter text. Ctrl-t toggles the preview, Tab opens the selected row's actions, Ctrl-o opens another directory as a session, Ctrl-g reaches the Git worktree workflow, and Ctrl-e inspects the selected session's open destinations. Status reads QUIET only when a compatible running host owns at least one live terminal and every one of them has completed no output line for two minutes; it describes terminal output rather than job completion, and stopped, terminal-free, and incompatible rows leave it empty.\n\n{binding:Space n} opens the Navigator over the destinations already open in the session, its buffers and running terminals, with no filesystem scan; {binding:Space f} remains the Finder. From a terminal running inside a session, runyte -a switches the outer TUI to the workspace of that shell's directory and runyte --wait edits a file in the parent session, returning only once every requested buffer is closed or completed. Outside the editor, runyte --session-list, --session-stop, --session-restart, --session-stop-all, and --session-clean manage sessions directly, and --force makes a refused loss of protected state explicit. A host writes host.log rather than a standalone log, so changing its verbosity means restarting it with runyte --session-restart [WORKSPACE] and repeating any non-default --config PATH."
            }
            Self::Git => {
                "{prefix:Space g} opens Git navigation and refresh commands. The changed-file list, branches, worktrees, log, blame, stashes, and diffs are buffer types of their own rather than terminal output. Open {binding:Space ?} in any of them for its exact row actions and keys.\n\nGit reads and mutations run through Runyte's Git service boundary. Mutations are ordered per repository, and stale results are rejected rather than applied to newer editor or repository state. Cancellation stops waiting and reconciles state; it does not claim rollback.\n\nThe changed-file list distinguishes staged content from unstaged working-tree content. A commit takes the index shown by its Staged section, and writing the generated commit-message buffer performs the commit."
            }
            Self::LanguageServers => {
                "rust-analyzer is configured automatically. To add another language, first install its server executable so it is on PATH, then add the language directly below lsp in ~/.config/runyte/config.yaml (or the path passed with --config):\n\nlsp:\n  markdown:\n    command: marksman\n    args: [\"server\"]\n\nThe language key is Runyte's built-in language name. command is an executable name or absolute path and args is the argument list passed to it; Runyte launches the process directly, without a shell. The older lsp.servers.<language> spelling is still accepted, but servers is only a redundant compatibility wrapper. Server definitions are edited in YAML; {binding:Space o o} can enable or disable LSP as a whole. After changing the file run :config-reload, which adopts the new definitions and restarts only the languages whose definition changed. lsp.enable itself is decided at startup, so turning LSP on or off still means reopening standalone Runyte; a persistent session retains its host's loaded configuration, so use runyte --session-restart [WORKSPACE] and repeat any non-default --config PATH.\n\nLanguage-server commands live under {prefix:Space l}. Definitions, references, implementations, symbols, diagnostics, code actions, hover documentation, completion, formatting, rename, and signature help appear only when the active language and server provide them.\n\nEach document's server runs at the top-most directory between it and the workspace root that holds one of the language's marker files, such as Cargo.toml or pyproject.toml, or else at the workspace root, so one language may run one server per project in the workspace. A roots list in a server definition replaces the built-in markers, and roots: [] keeps every server at the workspace root.\n\nUse :lsp-status to inspect servers that have started or failed, :lsp-restart [language] to restart one from the loaded configuration and find each document's root again, and :service-health to check whether the active document has a configured and attached server. Launch failures appear in :lsp-status after the first attempt and in notifications. Source and package checkouts include copy-ready configurations under docs/lsp/."
            }
            Self::Configuration => {
                "Runyte reads YAML configuration from its platform configuration path. :settings opens the typed setting registry as a read-only buffer; Enter on a row opens the appropriate finite-choice or validated-value prompt. :theme opens theme choices directly.\n\nThe settings page distinguishes changes that apply immediately from those that require restart. Accepted changes are persisted without replacing unrelated YAML settings and comments.\n\n:config-reload re-reads the file this editor loaded, including an explicit --config PATH, for edits made anywhere other than that page. Nothing is watched or polled, and the reload covers only the workspace the command was run in. A file that cannot be parsed, fails validation, or has been deleted is reported with the running configuration left exactly as it was. editor.mouse, lsp.enable, mcp.default_grants, mode, and workspace.state keep the value this process started with and are named as needing a restart; the file's value is still shown as the saved one. Everything else applies at once, including the theme, the keys section behind dispatch, help, and key hints, and notifications.history_limit. A theme that cannot be built keeps the one on screen.\n\nLanguage servers and configured plugins are reconciled rather than restarted wholesale: a definition or plugin entry that did not change keeps its running process, and a plugin holding a job, an activity, a helper process, outstanding cleanup, an unsaved remote document, an unanswered command, local filesystem work, or an open prompt keeps running, and the saved entry takes effect as soon as that work is gone. :plugin-restart, or :plugin-stop for an entry the file no longer enables, applies it sooner.\n\nkeys.variables gives other keys to the variables the presets write their menus with, Leader and Window, and declares variables of your own; every key written with a variable moves with it. key-tables.<table>.bind assigns actions in each table. A string names one action, a list runs actions in order, null removes an exact binding, and a mapping with action and arg supplies an argument. A key can use the variables, as in Leader g x. A control table, such as key-tables.completion.bind, binds the keys of a prompt, menu or other control to that control's own actions, and the top-level pointer section binds mouse gestures by screen region. :help key-actions lists supported names, modes and sequence restrictions. Counts go to the first accepting action in every binding; if none accepts a count, the count is dropped silently and the binding runs.\n\nThe active editing grammar is Runyte. The accepted helix configuration spelling is only a compatibility alias for that same grammar, not a claim of complete Helix compatibility."
            }
            Self::Diagnostics => {
                "Three surfaces answer three different questions. The interaction line reports what the last command did. :notifications keeps bounded workspace-lifetime feedback in memory. :service-health describes optional services right now. The diagnostic log is the fourth: a small local file that survives the process, so a failure can still be read after Runyte is gone.\n\nThe process that owns editor state owns the log. Beneath the configured workspace state directory, normally .runyte, a standalone editor writes standalone-<pid>.log and a persistent host writes host.log, which keeps growing while no TUI is attached. :log-open opens whichever of those belongs to the process holding this workspace, as an ordinary read-only [log] buffer. A client never appends to a host's log.\n\nThe default level records warnings and errors. Start Runyte with -v for info, -vv for debug, and -vvv or more for trace; --log PATH writes somewhere else, and a path that cannot be written is a startup error. An explicit path already owned by another running Runyte process is refused. In persistent mode these belong to host startup: attaching to a running session leaves its logger alone and says so, so use runyte --session-restart [WORKSPACE] -v to change it. :service-health names the owner, level, resolved path, and any write failure; a write failure after startup also leaves one warning in :notifications.\n\nAt most 4 MiB is kept in the active file, with one previous 4 MiB file beside it. A standalone launch keeps the four newest logs left by exited standalone processes, removes older logs and their rotated files, and never touches a live owner's log. Records never contain document text, selections, clipboard or terminal contents, environment values, or language-server message bodies, but they do contain local paths and process metadata: review a log before sharing it."
            }
            Self::Commands => {
                "Press : to open the command palette. It searches canonical names, aliases, usage, descriptions, and categories. Up and Down choose a row, Tab completes it, Enter runs it, and Escape closes the palette.\n\nCommands whose current service is unavailable remain discoverable with the reason they cannot run. Path-valued commands show bounded filesystem hints after their command name. Enter accepts the selected hint as Tab does while the typed path does not exist yet, and runs the command once it does.\n\nUse :tutorial for the guided introduction, :help <topic> to return to a manual section, :about for Runyte's compact front page, :notifications for retained feedback, and {binding:Space ?} for keys and behavior specific to the active view."
            }
        }
    }

    pub fn resolve(value: &str) -> Option<Self> {
        let normalized = value.trim().to_lowercase().replace([' ', '_'], "-");
        Self::ALL
            .iter()
            .copied()
            .find(|topic| topic.aliases().contains(&normalized.as_str()))
    }
}

pub fn available_topics() -> String {
    ManualTopic::ALL
        .iter()
        .map(|topic| topic.slug())
        .chain(std::iter::once("macros"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render() -> String {
    render_document().text().to_owned()
}

const MANUAL_INTRO: &str = "Help · RUNYTE\n\n\
This is the general Runyte manual. Use {binding:Space ?} for contextual help about\n\
the active view and its registry-backed keys. Use :help <topic> to return\n\
directly to one of the sections below.\n\n\
Topics\n";

pub(crate) fn render_document() -> HelpDocument {
    render_document_for(default_keymap())
}

pub(crate) fn render_document_for(keymap: &Keymap) -> HelpDocument {
    let mut out = String::from(MANUAL_INTRO);
    for topic in ManualTopic::ALL {
        let _ = writeln!(out, "  {:<20} :help {}", topic.title(), topic.slug());
    }
    for topic in ManualTopic::ALL {
        if *topic == ManualTopic::Guide {
            continue;
        }
        let body = if *topic == ManualTopic::KeyActions {
            crate::keymap::actions::reference()
        } else if *topic == ManualTopic::Modes {
            format!(
                "{}\n\n{}",
                topic.body(),
                crate::keymap::mode_schema::reference()
            )
        } else {
            topic.body().to_owned()
        };
        let _ = write!(out, "\n{}\n\n{}\n", topic.heading(), body);
    }
    let (resolved, _) = crate::key_spelling::resolve_leniently(&out, keymap);
    let mut document = HelpDocumentWriter::new();
    document.write_prose(&resolved.text);
    for range in resolved.substitutions {
        document.mark_range(range.start, range.end, HelpRole::KeyBinding);
    }

    for heading in ["Help · RUNYTE", "Topics"] {
        document.mark_since(0, heading, HelpRole::Heading);
    }
    for topic in ManualTopic::ALL {
        document.mark_since(0, &topic.heading(), HelpRole::Heading);
    }

    for command in [
        ":file-picker-directory",
        ":help <topic>",
        ":config-reload",
        ":write-config [path]",
        ":write-config!",
        ":lsp-restart [language]",
        ":notifications",
        ":service-health",
        ":quit-all",
        ":tutorial",
        ":settings",
        ":log-open",
        ":lsp-status",
        ":about",
        ":close",
        ":detach",
        ":theme",
        ":quit",
        ":help",
        ":not",
        ":c!",
        ":c",
        ":q",
        "runyte --session-restart [WORKSPACE]",
    ] {
        document.mark_token_since(0, command, HelpRole::Command);
    }

    for key in [
        "/",
        "Alt-o/Alt-i",
        "Ctrl-o/Ctrl-i",
        "Ctrl-e",
        "Ctrl-g",
        "Ctrl-o",
        "Ctrl-t",
        "Escape",
        "Enter",
        "NORMAL",
        "Tab",
        "x/X",
        "n/N",
        "v",
        "s",
        "/",
        ";",
        ":",
    ] {
        document.mark_token_since(0, key, HelpRole::KeyBinding);
    }

    for path in [
        "~/.config/runyte/config.yaml",
        "docs/lsp/",
        ".runyte/",
        ".runyte",
        "standalone-<pid>.log",
        "host.log",
    ] {
        document.mark_token_since(0, path, HelpRole::FilePath);
    }

    for literal in [
        "editor.mouse",
        "lsp.enable",
        "lsp.servers.<language>",
        "mode: mux",
        "workspace.state",
        "workspace.session_strip",
        "rust-analyzer",
        "--config PATH",
        "--log PATH",
        "--keep-index",
        "--mux",
        "--ide",
        "--editor",
        "--session-stop-all",
        "--session-restart",
        "--session-clean",
        "--session-stop",
        "--session-list",
        "--force",
        "--wait",
        "QUIET",
        "[WORKSPACE]",
        "[explorer]",
        "[RO]",
        "[STALE]",
        "(?i)hello",
        "/hello/i",
        "[abc]",
        "[^abc]",
        "x|y",
        "(?:x)",
        "{n,m}",
        "\\A",
        "\\z",
        "\\b",
        "\\B",
        "\\d",
        "\\s",
        "\\w",
        "\\p{Greek}",
        "(?i)",
        "(?m)",
        "(?s)",
        "(?R)",
        "(?U)",
        "(?u)",
        "(?x)",
        "(?i:hello)",
        "(?-i:WORLD)",
        "\\n",
        "lsp:",
        "markdown:",
        "command: marksman",
        "args: [\"server\"]",
        "PATH",
        "INFO",
        "DEBUG",
        "TRACE",
    ] {
        document.mark_token_since(0, literal, HelpRole::Code);
    }

    document.write_prose("\nCOMPLETE USER GUIDE\n\n");
    document.write_prose(USER_GUIDE);
    document.mark_since(0, "COMPLETE USER GUIDE", HelpRole::Heading);
    document.finish()
}

pub fn topic_offset(text: &str, topic: ManualTopic) -> usize {
    let needle = format!("\n{}\n", topic.heading());
    let byte = text
        .find(&needle)
        .map(|byte| byte + 1)
        .expect("every registered manual topic is rendered");
    text[..byte].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_guide_is_embedded_and_has_a_topic() {
        let rendered = render();
        assert_eq!(ManualTopic::resolve("reference"), Some(ManualTopic::Guide));
        let offset = topic_offset(&rendered, ManualTopic::Guide);
        let guide: String = rendered.chars().skip(offset).collect();
        assert!(guide.ends_with(USER_GUIDE));
        assert!(guide.contains("## License"));
        assert!(guide.contains("### Windows support"));
        assert!(!USER_GUIDE.contains("<!-- navigation -->"));
    }

    #[test]
    fn authored_key_markers_are_complete_and_resolve_in_both_variants() {
        crate::key_spelling::assert_authored_template(MANUAL_INTRO);
        for topic in ManualTopic::ALL {
            crate::key_spelling::assert_authored_template(topic.body());
        }
    }

    #[test]
    fn every_topic_is_indexed_resolvable_and_has_a_unique_heading() {
        let rendered = render();
        for topic in ManualTopic::ALL {
            assert_eq!(ManualTopic::resolve(topic.slug()), Some(*topic));
            assert!(rendered.contains(&format!(":help {}", topic.slug())));
            let heading = format!("\n{}\n", topic.heading());
            assert_eq!(rendered.matches(&heading).count(), 1, "{topic:?}");
            assert_eq!(
                rendered
                    .chars()
                    .skip(topic_offset(&rendered, *topic))
                    .take(topic.heading().chars().count())
                    .collect::<String>(),
                topic.heading()
            );
        }
    }

    #[test]
    fn regex_topic_explains_runyte_delimiters_flags_and_search_scope() {
        let rendered = render();
        let regex = rendered
            .chars()
            .skip(topic_offset(&rendered, ManualTopic::Regex))
            .collect::<String>();
        let regex = regex.split("\nFILES, BUFFERS, AND PANES\n").next().unwrap();
        for required in [
            "(?i)hello, not /hello/i",
            "look-around",
            "backreferences",
            "Bare / searches the complete buffer",
            "Space / / searches each workspace file one line at a time",
        ] {
            assert!(regex.contains(required), "missing {required:?}");
        }
    }

    #[test]
    fn manual_schema_distinguishes_headings_commands_paths_keys_and_code() {
        let rendered = render_document();
        let scope_at = |needle: &str| {
            let byte = rendered.text().find(needle).unwrap();
            let offset = rendered.text()[..byte].chars().count();
            rendered
                .spans()
                .iter()
                .find(|span| span.from <= offset && span.to > offset)
                .map(|span| span.scope.name())
        };

        assert_eq!(scope_at("REGULAR EXPRESSIONS"), Some("markup.heading"));
        assert_eq!(scope_at(":tutorial"), Some("function"));
        assert_eq!(scope_at("Space ?"), Some("keyword"));
        assert_eq!(scope_at("~/.config/runyte/config.yaml"), Some("string"));
        assert_eq!(scope_at("editor.mouse"), Some("markup.raw"));
    }

    #[test]
    fn mouse_topic_explains_selection_and_system_clipboard_copy() {
        let rendered = render();
        let mouse = rendered
            .chars()
            .skip(topic_offset(&rendered, ManualTopic::MouseAndClipboard))
            .collect::<String>();
        let mouse = mouse.split("\nSEARCH\n").next().unwrap();

        for required in [
            "Shift-click extends the current selection",
            "left-button drag selects text",
            "copies all current selections to the system clipboard",
            "exactly like Space c y",
            "reviewed terminal",
            "editor.mouse to false",
        ] {
            assert!(mouse.contains(required), "missing {required:?}");
        }
        assert_eq!(
            ManualTopic::resolve("clipboard"),
            Some(ManualTopic::MouseAndClipboard)
        );
    }

    #[test]
    fn persistent_session_topic_documents_the_strip_markers_and_the_whole_lifecycle() {
        let rendered = render();
        let sessions = rendered
            .chars()
            .skip(topic_offset(&rendered, ManualTopic::PersistentSessions))
            .collect::<String>();
        let sessions = sessions.split("\nGIT\n").next().unwrap();

        // The strip has room for one character of signal, so the legend and
        // its precedence are the part of this topic nothing else states.
        for required in [
            "`!` when a terminal in that session rang the bell",
            "`+` when it has unread terminal output",
            "`·` when it is quiet",
            "`?` when its health is unknown",
            "Unknown health outranks a bell, which outranks unread output",
            "It does not mean the session stopped.",
        ] {
            assert!(sessions.contains(required), "missing {required:?}");
        }

        for required in [
            "runyte --mux",
            "--ide",
            ":detach",
            ":quit-all",
            "workspace.session_strip",
            "Ctrl-w a",
            "Space 1",
            "Space 9",
            "previously visited available running session",
            "QUIET",
            "runyte --wait",
            "--session-clean",
            "host.log",
        ] {
            assert!(sessions.contains(required), "missing {required:?}");
        }

        for alias in ["sessions", "persistent", "attach", "detach"] {
            assert_eq!(
                ManualTopic::resolve(alias),
                Some(ManualTopic::PersistentSessions)
            );
        }
    }

    #[test]
    fn strip_markers_render_as_code_rather_than_as_prose_punctuation() {
        let rendered = render_document();
        let code_at = |needle: &str| {
            let byte = rendered.text().find(needle).unwrap();
            // Step past the opening delimiter onto the marker itself.
            let offset = rendered.text()[..byte].chars().count() + 1;
            rendered
                .spans()
                .iter()
                .find(|span| span.from <= offset && span.to > offset)
                .map(|span| span.scope.name())
        };

        for marker in ["`!`", "`+`", "`·`", "`?`"] {
            assert_eq!(code_at(marker), Some("markup.raw"), "{marker}");
        }
    }

    #[test]
    fn language_server_topic_contains_a_complete_flat_setup_example() {
        let rendered = render();
        let lsp = rendered
            .chars()
            .skip(topic_offset(&rendered, ManualTopic::LanguageServers))
            .collect::<String>();
        let lsp = lsp.split("\nCONFIGURATION\n").next().unwrap();

        for required in [
            "rust-analyzer is configured automatically",
            "lsp:\n  markdown:\n    command: marksman\n    args: [\"server\"]",
            "older lsp.servers.<language> spelling is still accepted",
            ":lsp-status",
            ":lsp-restart [language]",
            ":service-health",
        ] {
            assert!(lsp.contains(required), "missing {required:?}");
        }
    }
}
