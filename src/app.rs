// SPDX-License-Identifier: MPL-2.0

use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    ffi::{OsStr, OsString},
    fs,
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use anyhow::{Result, bail, ensure};
use regex::{Regex, RegexBuilder};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

#[cfg(any(unix, windows))]
use crate::workspace::MAX_WORKSPACE_NUMBER;
#[cfg(any(unix, windows))]
use crate::workspace::{SessionPreview, WorkspaceEvent, WorkspaceRow, WorkspaceServiceHandle};

use crate::{
    buffer::{
        BinaryFileError, Buffer, BufferKind, FileObservation, FileObservationEvent,
        FileObservationRequest, GeneratedViewIdentity, ObservationApply, Position,
        WorkspaceSearchTarget,
    },
    clipboard::SystemClipboard,
    command::{
        ArgumentKind, COMMANDS, ColonCommand, CommandArguments, CommandCategory,
        CommandExecutionContext, CommandId, CommandInvocation, CommandSpec, CommandUnavailable,
        EditorCommand, HelpInvocation, InvocationParameters, resolve_command,
    },
    config::{self, Config, RunMode, Theme, ThemeAppearance},
    content_alignment::{ContentAlignment, ContentLayout, Horizontal},
    diff::{Alignment, Side},
    diff_view::{DiffSession, DiffSide, MAX_DIFF_BYTES},
    directory_buffer::{DirectoryTransfer, ListingView},
    directory_listing::DirectoryListings,
    external_open::{self, ProgramCache},
    file_picker::{
        CONTENT_ENTRY_LIMIT, FilePicker, FilePickerEvent, FilePickerKind, FilePreview, FileScanner,
        PickerTarget, scan_files,
    },
    finder::{
        FinderMatchSource, FinderMode, FinderTarget, ResourceFinder, ResourceItem, ResourceKind,
        ResourceTarget,
    },
    fs_plan::{
        ApplyReport, DeletionMode, EntryKind, FsOperation, FsPlan, SystemTrash, TransferMode,
        TrashBackend,
    },
    git::{
        BlameLine, BlameRequest, BlameSource, Branch, BranchDeletionPlan, BranchList,
        BufferRevisionGuard, CommitDetail, CommitSearchResult, CommitSummary,
        DeletionAuthorization, DiffScope, FileComparison, GitMutation, GitOperation, GitProvider,
        GitRequestId, GitResponse, GitServiceEvent, GitServiceHandle, GitServiceProgress,
        GitServiceState, GitTracker, LineChange, LogCursor, LogPage, LogRequest,
        MAX_BLAME_INPUT_BYTES, MAX_BLAME_LINES, PartialStageSelection, PatchHunk, RefreshSpec,
        RemoteBranch, Repository, RepositoryGeneration, RepositorySnapshot, StashEntry,
        StashMutation, StashScope, StatusSide, Worktree, WorktreeCreate, WorktreeRemovalPlan,
    },
    help::HelpTopic,
    input::{
        InputEvent, KeyCode, KeyStroke, Modifiers, PointerButton, PointerEvent, PointerEventKind,
    },
    input_grammar::{
        ActiveGrammar, EditorIntent, GrammarContext, GrammarNotice, GrammarOutput, InputGrammar,
        LineDirection, RangeIntent,
    },
    jump_labels::{JumpLabels, Press},
    jumplist::{Jump, JumpList, SelectionSemantics},
    keymap::{BindingScope, BindingTarget, ContextAction, KeySequence, Keymap, keymap_for},
    launch::{LaunchPosition, LaunchTarget},
    layout::{Axis, Edge, Layout, Rect},
    lsp::{
        ActionEntry, Capabilities, ChangeSync, Completion, DiagnosticStore, DocumentEdit,
        DocumentSync, Encoding, LspCommand, LspEvent, LspHandle, LspRange, RequestKind, Response,
        ServerId, SignatureContext, SignatureLine, TextDocumentContentChangeEvent,
        checked_lsp_range, from_lsp_position, from_lsp_range, inside_server_ending,
        to_lsp_position,
    },
    notification::{
        NotificationCenter, NotificationCounts, NotificationDraft, NotificationSeverity,
    },
    picker::{ListPicker, ListPurpose, PickerItem},
    project_root,
    selection::{Range, Selection},
    service_health::{
        AppCapabilitySnapshot, CommandAvailability, ServiceHealthEntry, ServiceHealthSnapshot,
        ServiceState, persistent_session_availability,
    },
    settings::{PreviewPolicy, SettingId, SettingType, SettingValue, persist_setting},
    startup::{StartupPhase, StartupTrace},
    structural_selection::{
        ExpansionHistory, HistoryReset, ShrinkResult, enclosing_delimiter, navigate_text_object,
        select_delimiter, select_text_object, transform_selection,
    },
    syntax::{
        DelimiterPair, DocumentSyntax, LanguageId, Outline, OutlineItem, OutlineKind, ParseRequest,
        Registry, RegistryError, Scope, Span, StaleSyntax, SyntaxError, SyntaxEvent,
        SyntaxFoldRange, SyntaxHandle, SyntaxObject, SyntaxObjectPart, SyntaxSelectionRange,
        SyntaxSelectionTransform,
    },
    terminal::{
        DefaultColors, SentTextUndo, TerminalId, TerminalLineId, TerminalOutput, TerminalRequest,
        TerminalSession, TerminalSessions,
    },
    text::{Assoc, Change, LineEnding, Offset, Text, Transaction},
    text_object::{self, Part as TextObjectPart},
    tutorial::{MotionHints, TutorialState},
    word_index::WordIndexHandle,
    workspace_search::{
        WorkspaceMatch, WorkspaceSearchEvent, WorkspaceSearchRequest, WorkspaceSearchService,
        WorkspaceSearchSnapshot,
    },
};

pub use crate::command::Mode;

#[derive(Clone, Debug)]
struct ReplaceStep {
    before: Selection,
    after: Selection,
    inverse: Transaction,
}

/// The Insert session `a` opened, with the carets as its last edit left them.
///
/// Escape steps back onto the last appended character only while the carets
/// are still exactly there: a motion, a click, or a pane switch in Insert mode
/// ends the record, so the caret then stays where it was put, as after `i`.
#[derive(Clone, Debug)]
struct AppendInsert {
    pane: usize,
    buffer: usize,
    revision: u64,
    carets: Selection,
}

#[derive(Clone, Debug)]
struct ReplaceSession {
    buffer: usize,
    steps: Vec<ReplaceStep>,
}

/// One bounded, cancellable pass over live editor-owned content.
///
/// Files keep using the background filesystem scanner. Buffers and terminals
/// cannot be handed to that scanner without copying their complete live text,
/// so the event loop advances this cursor in small row slices instead.
#[derive(Debug)]
struct FinderContentScan {
    query: String,
    sources: Arc<[FinderContentSource]>,
    source: usize,
    row: usize,
    /// Characters of leading buffer indentation already visited for the
    /// current row. Long indentation advances across slices rather than
    /// making one slice traverse the whole row.
    column: usize,
    retirements: Vec<TerminalContentRetirement>,
    retirement: usize,
    limited: bool,
    /// Whether this pass is re-reading rows it has just dropped. A pass over
    /// a new query starts from nothing, so every row it finds is progress; a
    /// refresh starts by dropping what it is about to find again, so what it
    /// passes through are holes and none of them is worth showing.
    refilling: bool,
    #[cfg(test)]
    drop_observer: Option<std::sync::mpsc::Sender<std::thread::ThreadId>>,
}

#[cfg(test)]
impl Drop for FinderContentScan {
    fn drop(&mut self) {
        if let Some(observer) = self.drop_observer.take() {
            let _ = observer.send(std::thread::current().id());
        }
    }
}

/// How often a picker or finder header may change the counts it shows.
///
/// Scanner and ranker progress arrives far faster than a header can be read.
/// A count that changes at the frame rate is not information, and because it
/// sits inside the title every digit it gains or loses also shifts the words
/// after it. One second is slow enough to read a number and fast enough to
/// say the work is moving.
const PICKER_PROGRESS_INTERVAL: Duration = Duration::from_secs(1);

/// How often the picker's rows may change under the reader.
///
/// A rank is answered far faster than a list can be read, so showing each
/// answer the moment it lands turns the whole list over on every keystroke.
/// The rows are what the reader is choosing from, so they move on their own
/// clock instead; a key that acts on the list publishes the newest answer
/// before it runs, and nothing is ever accepted from a list the ranker has
/// already replaced.
const PICKER_LIST_INTERVAL: Duration = Duration::from_millis(250);

/// The counts a picker or finder header shows, and when they were published.
///
/// Held rather than read live so the header changes on its own slow clock
/// instead of on whatever the scanner happened to deliver this frame.
#[derive(Clone, Copy, Debug)]
struct PickerProgress {
    matches: usize,
    candidates: usize,
    published: Instant,
}

/// One terminal's prior matches, moved into a merge cursor in constant time.
///
/// Both sequences are in retained-row order. Advancing them together lets a
/// refresh distinguish retained and evicted stable line identities without
/// first building a set containing every retained line.
#[derive(Debug)]
struct TerminalContentRetirement {
    terminal: TerminalId,
    items: Vec<(TerminalLineId, usize)>,
    item: usize,
    retained_row: usize,
    retained_until: usize,
}

#[derive(Clone, Debug)]
enum FinderContentSource {
    Buffer {
        buffer: usize,
        label: String,
        path: Option<PathBuf>,
    },
    Terminal {
        terminal: TerminalId,
        label: String,
        /// The first retained row this pass has not read. A refresh reads
        /// only what the child has added since, so the rows before it keep
        /// the results they already produced instead of being dropped and
        /// found again.
        from: usize,
    },
}

/// How much of one terminal the finder has read, and what it read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalContentMark {
    /// Lines that had left the top of the screen when the finder last looked.
    /// The count only grows while a screen lives, so the difference names
    /// exactly the rows that have arrived since.
    retired: u64,
    /// The width those rows were read at. Narrowing a grid truncates every
    /// retained line in place and leaves its identity alone, so rows read at
    /// another width no longer say what the finder recorded them as saying
    /// and cannot be told apart by identity.
    columns: usize,
}

impl FinderContentSource {
    /// Where a pass enters this source.
    const fn first_row(&self) -> usize {
        match self {
            Self::Buffer { .. } => 0,
            Self::Terminal { from, .. } => *from,
        }
    }
}

// Application behavior is grouped by editor-level workflow below. These
// modules coordinate the lower-level owners imported above; they do not take
// over Git processes, LSP transport, terminal emulation, buffer mutation, or
// snapshot rendering from those existing boundaries.
mod binding_modes;
mod command_context;
mod completion_support;
mod config_reload;
mod config_write;
mod confirmations;
mod control_input;
mod counted_insert;
mod cursor_search;
mod directory_tree;
mod editing;
mod external_opening;
mod feedback;
mod file_workflows;
mod list_close;
mod live_diff;
mod review_comparison;
mod review_snapshots;
mod review_worktree;
pub(crate) use file_workflows::{ProviderSavePreview, ProviderSavePreviewLimit};
mod action_discovery;
mod action_menus;
mod arrangements;
mod changes_tree;
pub(crate) mod context_access;
mod floating;
mod git_comparison;
mod git_fetch;
mod git_merge_review;
mod git_merges;
mod git_network;
mod git_workflows;
mod input;
mod language_workflows;
mod lsp_trust_workflows;
mod macro_authoring;
mod media_views;
mod mouse_autoscroll;
mod movement;
mod native_input;
mod navigation_workflows;
mod owner_program;
mod pane_drag;
mod pane_move;
mod pane_resize;
mod repeat_change;
use navigation_workflows::DestinationScope;
mod context_privacy;
mod diff_work;
mod editor_mode;
mod indentation_workflows;
mod number_increment;
mod picker_workflows;
pub(crate) mod pipe;
mod plugin_documents;
mod plugin_filesystem;
pub(crate) mod plugin_interaction;
mod plugin_manager;
pub(crate) mod plugin_provider_overwrite;
pub(crate) mod plugin_providers;
pub(crate) mod plugin_recovery;
mod plugin_views;
pub(crate) mod plugin_workflows;
mod presentation;
mod program_history;
mod prompt_cancel;
mod prompt_continuation;
mod prompt_editing;
mod prompt_input;
mod search_history;
mod search_preview;
mod selection_history;
mod settings_workflows;
mod supplied_actions;
mod surround;
mod syntax_workflows;
mod terminal_workflows;
mod tutorial_workflows;
mod view_position;
mod visual_block;
mod visual_marks;
mod workspace_change;
mod workspace_startup;
mod workspace_workflows;

use completion_support::*;
use git_workflows::GitWorkflowState;
use movement::*;
use prompt_editing::*;

/// Frontend-independent regions allocated for one complete frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FrameGeometry {
    pub screen: Rect,
    pub editor: Rect,
    /// Global status line below the editor area.
    pub status: Rect,
    /// Interaction line reserved for prompts and action echo.
    pub message: Rect,
}

/// Immutable geometry and viewport values for one prepared pane.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedPane {
    /// Compact title strip instead of a full frame.
    pub compact: bool,
    /// This tile owns the shared separator on its left edge.
    pub left_separator: bool,
    pub pane_id: usize,
    pub area: Rect,
    pub body: Rect,
    pub buffer_id: usize,
    /// Set when this pane shows a live terminal instead of its buffer.
    ///
    /// The buffer id stays alongside it: it names the document the pane goes
    /// back to, not anything the terminal is drawn from.
    pub terminal: Option<TerminalId>,
    pub drawable: bool,
    pub body_width: usize,
    pub body_height: usize,
    pub line_digits: usize,
    pub signs: bool,
    /// Whether this pane reserves a column for Git change marks.
    pub changes: bool,
    pub gutter_width: usize,
    /// Cells left for text after the gutter and any content indent.
    pub text_width: usize,
    /// Cells reserved for a presentation-only prefix before buffer text.
    pub row_prefix_width: usize,
    /// Display cells skipped from the start of that presentation-only prefix.
    pub row_prefix_scroll: usize,
    /// Blank cells between the gutter and the text of every row, held open by
    /// this buffer's [content alignment](crate::content_alignment).
    ///
    /// Zero for everything but a generated page that asked to be centred. It
    /// is presentation only: no offset in the buffer moves, so a column means
    /// what it says and a frontend translates a pointer through this one
    /// value.
    pub content_indent: usize,
    pub scroll_row: usize,
    pub scroll_wrap: usize,
    pub scroll_col: usize,
    pub wrap_width: usize,
    /// The central fold- and wrap-aware row projection consumed by snapshots
    /// and frontends. No renderer is allowed to derive a second viewport.
    pub rows: Vec<PreparedRow>,
}

/// One screen row in a prepared pane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedRow {
    /// The line this row shows, or `None` for a diff pane's filler: a row
    /// held open so the line facing it on the other side stays level, which
    /// belongs to no line of this buffer and can be clicked, labelled, or
    /// moved to no more than the blank area below the last line can.
    pub document_row: Option<usize>,
    /// Ordinary text is one contiguous segment. A rendered table segment
    /// names a row of cell fragments in its cached pane-width geometry.
    pub segment: Option<crate::wrap::Segment>,
    pub continuation: bool,
    /// Whether this logical row anchors a pane-local collapsed syntax region.
    pub folded: bool,
    /// Number of complete document lines hidden after this row.
    pub folded_lines: Option<usize>,
    /// Whether this row is blank space held open by content alignment.
    ///
    /// Padding and a diff's filler are both rows belonging to no line, so
    /// neither can be clicked, labelled, or moved to. They differ in what
    /// they say: filler stands for lines the other side of a comparison has,
    /// and padding stands for nothing at all, which is why a frontend draws
    /// one hatched and the other blank.
    pub padding: bool,
}

impl PreparedRow {
    /// A row of blank space above or below vertically centred content.
    fn padding() -> Self {
        Self {
            document_row: None,
            segment: None,
            continuation: false,
            folded: false,
            folded_lines: None,
            padding: true,
        }
    }
}

/// Owned result of preparing all pane viewports for one frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedView {
    pub(crate) session_strip: Option<crate::session_strip::PreparedSessionStrip>,
    pub geometry: FrameGeometry,
    pub tree_area: Option<Rect>,
    pub tree_rows: Vec<PathBuf>,
    pub panes: Vec<PreparedPane>,
}

impl PreparedView {
    pub fn pane(&self, pane_id: usize) -> Option<&PreparedPane> {
        self.panes.iter().find(|pane| pane.pane_id == pane_id)
    }
}

/// A pane temporarily presented across the complete editor area, and the way
/// its content is laid out while it is.
///
/// The ordinary layout and its panes stay intact underneath, so toggling the
/// view off restores them exactly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MaximizedPane {
    pub pane: usize,
    pub view: MaximizedView,
}

/// Which of the maximized presentations a pane is showing.
///
/// They differ only in the content layout the pane's text is given: the
/// geometry each one takes is the same complete editor area. The three Zen
/// views share one text width and differ only in where that column sits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaximizedView {
    /// `:zen`: the text is centred in a viewport `editor.zen_width` wide.
    Zen,
    /// `:zen-left`: the same viewport against the left side of the pane.
    ZenLeft,
    /// `:zen-right`: the same viewport against the right side of the pane.
    ZenRight,
    /// `:fullscreen`: the pane keeps the content layout it has in a split, so
    /// the only change is how much room it has.
    Fullscreen,
}

impl MaximizedView {
    /// Names the view as a status message refers to it.
    fn label(self) -> &'static str {
        match self {
            Self::Zen | Self::ZenLeft | Self::ZenRight => "zen mode",
            Self::Fullscreen => "the full-screen view",
        }
    }

    /// Where a Zen view places its text column, or `None` for a view that
    /// leaves the content layout alone.
    ///
    /// Every question about Zen is asked through this, so the three variants
    /// cannot drift apart in anything but the side they name.
    pub(crate) fn zen_alignment(self) -> Option<Horizontal> {
        match self {
            Self::Zen => Some(Horizontal::Center),
            Self::ZenLeft => Some(Horizontal::Left),
            Self::ZenRight => Some(Horizontal::Right),
            Self::Fullscreen => None,
        }
    }

    /// Whether this is one of the Zen views.
    pub(crate) fn is_zen(self) -> bool {
        self.zen_alignment().is_some()
    }
}

/// Stable identity of an already-open resource in this workspace host.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OpenDestination {
    Buffer(usize),
    Terminal(TerminalId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenDestinationEntry {
    pub destination: OpenDestination,
    pub label: String,
    pub detail: String,
}

/// Exact origin of a toggle, including markup with no character on the page.
#[derive(Clone, Debug)]
struct MarkdownOrigin {
    source: usize,
    source_offset: usize,
    page_offset: usize,
    page_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProgramOwner {
    binding_generation: u64,
    named_mode: Option<crate::keymap::mode_graph::ModeId>,
    buffer_revision: u64,
    selection_revision: u64,
    mode: Mode,
    scope: crate::keymap::BindingScope,
    selection: Option<selection_history::Origin>,
}

/// The column a run of vertical motions keeps while it crosses shorter rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VerticalGoal {
    /// A column, or a screen column where rows are wrapped.
    Column(usize),
    /// The end of each row, after Vim's `$`.
    RowEnd,
}

/// Valid while the selection and text are those the last motion left.
#[derive(Clone, Debug)]
struct VerticalGoals {
    buffer_revision: u64,
    selection_revision: u64,
    goals: Vec<(crate::text::Offset, VerticalGoal)>,
}

/// One of an operator's row ranges, and the column its operand starts at.
#[derive(Clone, Copy, Debug)]
struct OperandRows {
    first: usize,
    last: usize,
    column: usize,
}

#[derive(Clone, Debug)]
pub struct Pane {
    /// A paused binding belongs to this pane, never to the next focused view.
    program_selection_origin: Option<selection_history::Origin>,
    program_owner: Option<ProgramOwner>,
    pub buffer: usize,
    /// Show the PDF page projection instead of its native preview in this pane.
    pdf_page_list: Option<usize>,
    /// Buffers previously displayed by this pane, oldest to newest.
    ///
    /// Buffer fallback is view-local: closing a shared buffer can reveal a
    /// different predecessor in each pane without coupling it to jumps.
    buffer_history: Vec<usize>,
    saved_view_positions: BTreeMap<usize, view_position::ViewPosition>,
    destination_history: Vec<OpenDestination>,
    /// The live terminal this pane shows instead of its buffer, if any.
    ///
    /// A terminal is not a document — no rope, no undo, no disk state — so it
    /// is a second thing a pane can contain rather than a twenty-third
    /// [`BufferKind`](crate::buffer::BufferKind). `buffer` keeps its ordinary
    /// meaning while this is set: it is the document the pane returns to when
    /// the terminal ends or is switched away from.
    pub terminal: Option<TerminalId>,
    /// The document an outside request put over a live terminal in this pane,
    /// and the terminal it covered.
    ///
    /// A `--wait` request arrives from a program running inside that very
    /// terminal, so the pane stopped showing it without anyone in the editor
    /// asking it to. Finishing with that document therefore uncovers the
    /// terminal again instead of closing a pane the person never opened.
    /// Navigating this pane anywhere else is that ask, and clears it.
    ///
    /// The document is named because the return is owed for it alone: a pane
    /// that has moved on to some other buffer owes nothing, and retiring that
    /// other buffer must not reveal a terminal nobody asked for.
    covered_terminal: Option<(usize, TerminalId)>,
    pub selection: Selection,
    selection_history: BTreeMap<usize, selection_history::History>,
    markdown_origin: Option<MarkdownOrigin>,
    /// The model used by the operation that most recently produced this
    /// selection. This is provenance, not a coordinate witness: two different
    /// operations can intentionally produce equal ranges with different
    /// semantics.
    selection_semantics: SelectionSemantics,
    /// Bumped only when an operation semantically produces a selection.
    /// Coordinate mapping through a text transaction deliberately does not
    /// bump this revision.
    selection_revision: u64,
    /// The columns `j` and `k` return to on a row long enough for them.
    vertical_goals: Option<VerticalGoals>,
    /// The rows an operator takes. `selection-collapse-start` goes to their
    /// columns while they are still selected.
    operand_rows: Vec<OperandRows>,
    /// Monotonic source binding, independent of selection and scroll changes.
    pub(crate) binding_generation: u64,
    pub scroll_row: usize,
    /// Wrapped sub-row within `scroll_row`; always zero when wrapping is off.
    pub scroll_wrap: usize,
    pub scroll_col: usize,
    /// A successful local line-structure edit requests one layout-time reset.
    horizontal_reset: Option<(usize, u64)>,
    prepared_soft_wrap: Option<bool>,
    horizontal_check: Option<HorizontalScrollCheck>,
    /// Horizontal scroll within a presentation-only row prefix. Buffer text
    /// keeps using `scroll_col`, so this never changes document coordinates.
    pub row_prefix_scroll: usize,
    /// Last rendered text width, used so visual-line motions and rendering
    /// share the same wrapping boundary.
    pub wrap_width: usize,
    pub preserve_scroll: bool,
    /// Where this pane has been. Per-pane rather than global because a jump is
    /// a property of a view: two panes looking at the same buffer have
    /// genuinely different histories.
    pub jumps: JumpList,
    /// Revision-tagged structural expansions for this view only.
    syntax_history: ExpansionHistory,
    /// Collapsed syntax ranges belong to this view, not to the shared buffer.
    folds: FoldState,
    /// The one directory buffer this pane browses with, retargeted as it
    /// walks the tree.
    ///
    /// Per-pane rather than global so two panes can still show two different
    /// directories, and singular so walking a deep tree leaves one explorer in
    /// the buffer list instead of one entry per directory visited.
    pub directory_buffer: Option<usize>,
    /// Most recent explorer directory this pane displayed, retained after the
    /// ephemeral explorer buffer itself is retired for `:quit-here`.
    last_explorer_directory: Option<PathBuf>,
}

impl Pane {
    pub fn shows_pdf_pages(&self) -> bool {
        self.pdf_page_list == Some(self.buffer)
    }

    fn new(buffer: usize) -> Self {
        Self {
            buffer,
            pdf_page_list: None,
            program_selection_origin: None,
            program_owner: None,
            buffer_history: Vec::new(),
            saved_view_positions: BTreeMap::new(),
            destination_history: Vec::new(),
            terminal: None,
            covered_terminal: None,
            selection: Selection::point(0),
            selection_history: BTreeMap::new(),
            markdown_origin: None,
            selection_semantics: SelectionSemantics::Runyte,
            selection_revision: 0,
            vertical_goals: None,
            operand_rows: Vec::new(),
            binding_generation: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            scroll_col: 0,
            horizontal_reset: None,
            prepared_soft_wrap: None,
            horizontal_check: None,
            row_prefix_scroll: 0,
            wrap_width: 1,
            preserve_scroll: false,
            jumps: JumpList::default(),
            syntax_history: ExpansionHistory::default(),
            folds: FoldState::default(),
            directory_buffer: None,
            last_explorer_directory: None,
        }
    }

    fn retarget(&mut self, buffer: usize) {
        self.pdf_page_list = None;
        self.markdown_origin = None;
        self.remember_destination(OpenDestination::Buffer(buffer));
        // Even retargeting to the buffer already named leaves the terminal:
        // asking for a document is asking to stop looking at a terminal.
        self.terminal = None;
        self.covered_terminal = None;
        if self.buffer != buffer {
            if self.saved_view_positions.contains_key(&self.buffer) {
                self.saved_view_positions
                    .insert(self.buffer, view_position::ViewPosition::capture(self));
            }
            self.remember_buffer(self.buffer);
            self.buffer = buffer;
            self.selection_semantics = SelectionSemantics::Runyte;
            self.selection_revision = self.selection_revision.wrapping_add(1);
            self.row_prefix_scroll = 0;
            self.syntax_history.clear();
            self.folds.clear();
        }
    }

    fn destination(&self) -> OpenDestination {
        self.terminal.map_or(
            OpenDestination::Buffer(self.buffer),
            OpenDestination::Terminal,
        )
    }

    fn remember_destination(&mut self, next: OpenDestination) {
        let current = self.destination();
        if current != next {
            self.binding_generation = self.binding_generation.wrapping_add(1);
            self.destination_history.retain(|item| *item != current);
            self.destination_history.push(current);
        }
    }

    fn remember_buffer(&mut self, buffer: usize) {
        self.buffer_history.retain(|previous| *previous != buffer);
        self.buffer_history.push(buffer);
    }

    /// Replaces a retired backing buffer without exposing a covered terminal
    /// or adding the retired identity back to history.
    fn replace_closed_buffer(&mut self, buffer: usize) {
        self.markdown_origin = None;
        if self.buffer != buffer {
            self.binding_generation = self.binding_generation.wrapping_add(1);
        }
        self.buffer = buffer;
        self.selection_semantics = SelectionSemantics::Runyte;
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.syntax_history.clear();
        self.folds.clear();
    }

    /// Offset of the primary caret.
    pub fn head(&self) -> Offset {
        self.selection.primary().head
    }

    pub(crate) fn selection_semantics(&self) -> SelectionSemantics {
        self.selection_semantics
    }

    fn mark_selection_semantics(&mut self, semantics: SelectionSemantics) {
        self.selection_semantics = semantics;
    }

    fn replace_selection(&mut self, selection: Selection) {
        self.selection = selection;
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Replaces a selection whose extent alone changes. The carets stay, so
    /// vertical motions still return to their column.
    fn replace_selection_extent(&mut self, selection: Selection) {
        let previous = self.selection_revision;
        self.replace_selection(selection);
        let revision = self.selection_revision;
        if let Some(goals) = self.vertical_goals.as_mut()
            && goals.selection_revision == previous
        {
            goals.selection_revision = revision;
        }
    }

    /// View coordinate of the primary caret.
    pub fn cursor(&self, buffer: &Buffer) -> Position {
        buffer.position_of(self.head())
    }
}

/// Where a pane would show a directory, before it has committed to showing it.
enum PaneDirectory {
    /// A buffer the editor already holds.
    Existing(usize),
    /// A listing read for this navigation, not yet part of the editor. Boxed
    /// because a buffer dwarfs the index it is the alternative to.
    New(Box<Buffer>),
}

#[derive(Clone, Debug, Default)]
struct FoldState {
    collapsed: Vec<SyntaxFoldRange>,
}

impl FoldState {
    fn clear(&mut self) {
        self.collapsed.clear();
    }
}

#[derive(Clone, Copy, Debug)]
struct ResolvedFold {
    source: SyntaxFoldRange,
    anchor_row: usize,
    first_hidden_row: usize,
    end_hidden_row: usize,
}

impl ResolvedFold {
    fn hidden_lines(self) -> usize {
        self.end_hidden_row.saturating_sub(self.first_hidden_row)
    }

    fn hides(self, row: usize) -> bool {
        row >= self.first_hidden_row && row < self.end_hidden_row
    }
}

fn adjust_scroll(pane: &mut Pane, cursor: Position, height: usize, offset: usize) {
    if height == 0 {
        return;
    }
    if !pane.preserve_scroll {
        if cursor.row < pane.scroll_row + offset {
            pane.scroll_row = cursor.row.saturating_sub(offset);
        } else if cursor.row >= pane.scroll_row + height.saturating_sub(offset.min(height / 2)) {
            pane.scroll_row = cursor.row + offset + 1 - height;
        }
    }
}

/// All inputs to horizontal visibility, including the resulting scroll. Idle
/// frames reuse this check without touching document text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HorizontalScrollCheck {
    buffer: usize,
    binding: u64,
    revision: u64,
    cursor: Position,
    width: usize,
    tab_width: usize,
    scroll_col: usize,
}

fn adjust_horizontal_scroll(
    pane: &mut Pane,
    buffer: &Buffer,
    cursor: Position,
    width: usize,
    tab_width: usize,
) {
    let mut check = HorizontalScrollCheck {
        buffer: pane.buffer,
        binding: pane.binding_generation,
        revision: buffer.revision(),
        cursor,
        width,
        tab_width,
        scroll_col: pane.scroll_col,
    };
    if pane.horizontal_check == Some(check) {
        return;
    }
    let line_start = buffer.line_to_offset(cursor.row);
    let line = buffer
        .text()
        .rope()
        .slice(line_start..line_start + buffer.line_len(cursor.row));
    pane.scroll_col =
        crate::wrap::horizontal_scroll(line, cursor.col, pane.scroll_col, width, tab_width);
    check.scroll_col = pane.scroll_col;
    pane.horizontal_check = Some(check);
}

fn adjust_scroll_wrapped(
    pane: &mut Pane,
    buffer: &Buffer,
    cursor: Position,
    height: usize,
    width: usize,
    offset: usize,
    tab_width: usize,
) {
    if height == 0 || width == 0 {
        return;
    }
    pane.scroll_row = pane.scroll_row.min(buffer.last_row());
    let start_count = crate::wrap::line_segments(buffer, pane.scroll_row, width, tab_width).len();
    pane.scroll_wrap = pane.scroll_wrap.min(start_count.saturating_sub(1));
    if !pane.preserve_scroll {
        if let Some(layout) = crate::wrap::table_layout(buffer, cursor.row, width, tab_width)
            && layout.width > width
        {
            let x = layout.position(cursor.col).1;
            if x < pane.scroll_col {
                pane.scroll_col = x;
            } else if x >= pane.scroll_col + width {
                pane.scroll_col = x + 1 - width;
            }
        } else {
            pane.scroll_col = 0;
        }
    }
    if pane.preserve_scroll {
        return;
    }

    let cursor_segment =
        crate::wrap::line_segment_index(buffer, cursor.row, cursor.col, width, tab_width);
    let distance = crate::wrap::visual_distance(
        buffer,
        pane.scroll_row,
        pane.scroll_wrap,
        cursor.row,
        cursor_segment,
        width,
        tab_width,
        height,
    );
    let top_margin = offset.min(height / 2);
    let bottom = height.saturating_sub(offset.min(height / 2) + 1);
    let needs_top = distance.is_none_or(|distance| distance < top_margin);
    let needs_bottom = distance.is_some_and(|distance| distance > bottom);
    if needs_top || needs_bottom {
        let amount = if needs_top { top_margin } else { bottom };
        (pane.scroll_row, pane.scroll_wrap) = crate::wrap::move_visual_start_backward(
            buffer,
            cursor.row,
            cursor_segment,
            amount,
            width,
            tab_width,
        );
    }
}

fn fold_hiding_row(folds: &[ResolvedFold], row: usize) -> Option<ResolvedFold> {
    folds
        .iter()
        .copied()
        .filter(|fold| fold.hides(row))
        .min_by_key(|fold| (fold.anchor_row, std::cmp::Reverse(fold.end_hidden_row)))
}

fn previous_visible_row(folds: &[ResolvedFold], row: usize) -> usize {
    let mut candidate = row.saturating_sub(1);
    loop {
        match fold_hiding_row(folds, candidate) {
            Some(fold) if candidate > 0 => candidate = fold.anchor_row,
            Some(_) => return 0,
            None => return candidate,
        }
    }
}

fn next_visible_row(folds: &[ResolvedFold], row: usize, last_row: usize) -> usize {
    let origin = row;
    let mut candidate = row.saturating_add(1).min(last_row);
    while let Some(fold) = fold_hiding_row(folds, candidate) {
        if fold.end_hidden_row > last_row {
            return origin;
        }
        candidate = fold.end_hidden_row;
    }
    candidate
}

/// One pane's side of a live diff, as the row projection needs it.
///
/// The two panes of a session are handed the same `start`, and that is the
/// entirety of how they stay level with each other: each one independently
/// projects the same stretch of the aligned row space, showing its own lines
/// where it has them and filler where it does not.
#[derive(Clone, Copy)]
struct DiffProjection<'a> {
    alignment: &'a Alignment,
    side: Side,
    /// Where this viewport starts in the aligned row space.
    start: usize,
}

/// The aligned-space projection for a pane, borrowed from the sessions alone.
///
/// Taking the sessions rather than the whole editor is what lets a caller hold
/// this across a mutable borrow of the panes it is about to project.
fn diff_projection(diffs: &[DiffSession], pane_id: usize) -> Option<DiffProjection<'_>> {
    let session = diffs.iter().find(|session| session.has_pane(pane_id))?;
    Some(DiffProjection {
        alignment: session.alignment(),
        side: session.side_of_pane(pane_id)?,
        start: session.aligned_start(),
    })
}

/// One deterministic projection powers viewport preparation, snapshots,
/// motions, scrolling, jump labels, and future pointer hit-testing.
#[allow(clippy::too_many_arguments)]
fn project_visible_rows(
    buffer: &Buffer,
    folds: &[ResolvedFold],
    start_row: usize,
    start_segment: usize,
    height: usize,
    width: usize,
    tab_width: usize,
    soft_wrap: bool,
    diff: Option<DiffProjection<'_>>,
) -> Vec<PreparedRow> {
    // A diff pane walks the aligned row space instead of the document's own
    // rows, because that is the space in which the two sides correspond. It
    // is still this function that produces the rows: there is one projection,
    // with two ways of choosing which row comes next.
    if let Some(diff) = diff {
        return project_aligned_rows(buffer, diff, height);
    }
    let mut rows = Vec::with_capacity(height);
    let mut row = start_row.min(buffer.last_row());
    if let Some(fold) = fold_hiding_row(folds, row) {
        row = fold.anchor_row;
    }
    let mut initial_segment = start_segment;
    while rows.len() < height && row < buffer.len_lines() {
        if let Some(fold) = fold_hiding_row(folds, row) {
            row = fold.end_hidden_row;
            initial_segment = 0;
            continue;
        }
        let folded_lines = folds
            .iter()
            .filter(|fold| fold.anchor_row == row)
            .map(|fold| fold.hidden_lines())
            .max()
            .filter(|lines| *lines > 0);
        if soft_wrap {
            let spans = crate::wrap::line_segments(buffer, row, width, tab_width);
            for (segment, span) in spans.iter().copied().enumerate().skip(initial_segment) {
                if rows.len() == height {
                    break;
                }
                rows.push(PreparedRow {
                    document_row: Some(row),
                    segment: Some(span),
                    continuation: segment > 0,
                    folded: folded_lines.is_some(),
                    folded_lines: (segment + 1 == spans.len())
                        .then_some(folded_lines)
                        .flatten(),
                    padding: false,
                });
            }
        } else {
            rows.push(PreparedRow {
                document_row: Some(row),
                segment: None,
                continuation: false,
                folded: folded_lines.is_some(),
                folded_lines,
                padding: false,
            });
        }
        let next = next_visible_row(folds, row, buffer.last_row());
        if next == row {
            break;
        }
        row = next;
        initial_segment = 0;
    }
    rows
}

/// The rows one side of a diff shows, walking the aligned row space.
///
/// Wrapping is off in a diff pane and folds are cleared when a session opens,
/// so every aligned row is exactly one screen row: either a line this side
/// has, or filler standing in for lines only the other side has.
fn project_aligned_rows(
    buffer: &Buffer,
    diff: DiffProjection<'_>,
    height: usize,
) -> Vec<PreparedRow> {
    let mut rows = Vec::with_capacity(height);
    for aligned in diff.start.. {
        if rows.len() == height {
            break;
        }
        // A text that does not end with a line break has no row after its
        // last line. Where the other side goes on, that place is filler like
        // the rows below it.
        let row = diff
            .alignment
            .row_at(diff.side, aligned)
            .filter(|row| *row < buffer.len_lines());
        // From the bottom of the alignment on there is nothing left to show,
        // and the rows below are the frontend's own blank area, not filler.
        if row.is_none() && aligned >= diff.alignment.height() {
            break;
        }
        match row {
            Some(row) => rows.push(PreparedRow {
                document_row: Some(row),
                segment: None,
                continuation: false,
                folded: false,
                folded_lines: None,
                padding: false,
            }),
            None => rows.push(PreparedRow {
                document_row: None,
                segment: None,
                continuation: false,
                folded: false,
                folded_lines: None,
                padding: false,
            }),
        }
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn move_projected_start_backward(
    buffer: &Buffer,
    folds: &[ResolvedFold],
    mut row: usize,
    mut segment: usize,
    mut amount: usize,
    width: usize,
    tab_width: usize,
    soft_wrap: bool,
) -> (usize, usize) {
    while amount > 0 {
        if soft_wrap && segment > 0 {
            segment -= 1;
        } else if row > 0 {
            let previous = previous_visible_row(folds, row);
            if previous == row {
                break;
            }
            row = previous;
            segment = if soft_wrap {
                crate::wrap::line_segments(buffer, row, width, tab_width)
                    .len()
                    .saturating_sub(1)
            } else {
                0
            };
        } else {
            break;
        }
        amount -= 1;
    }
    (row, segment)
}

#[derive(Clone, Debug)]
struct DirectoryView {
    selection: Selection,
    scroll_row: usize,
    scroll_wrap: usize,
    scroll_col: usize,
    row_prefix_scroll: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DirectoryReloadConfirmation {
    buffer: usize,
    destination: Option<PathBuf>,
    /// Entry to select after navigation completes. Parent navigation carries
    /// the directory being left through the confirmation so an accepted
    /// discard behaves exactly like an immediate `-`.
    focus_entry: Option<PathBuf>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileReloadConfirmation {
    buffer: usize,
    path: PathBuf,
    generation: u64,
    observation: FileObservation,
}

impl FileReloadConfirmation {
    fn message(&self, stale: bool, keymap: &Keymap, accept: &str, cancel: &str) -> String {
        let mut message = format!(
            "Reload {} and discard unsaved Runyte changes and their undo history?",
            self.path.display()
        );
        if stale {
            message.push('\n');
            message.push_str(&crate::key_spelling::resolve_text(
                crate::key_spelling::actionable::FILE_RELOAD_NOTE,
                keymap,
            ));
        }
        message.push_str(&format!("\n{accept} confirms.\n{cancel} cancels."));
        message
    }
}

impl DirectoryReloadConfirmation {
    fn message(&self, accept: &str, cancel: &str) -> String {
        match self.destination.as_deref() {
            Some(path) => format!(
                "Discard unsaved directory edits and open {}?\n{accept} confirms.\n{cancel} cancels.",
                path.display()
            ),
            None => {
                format!(
                    "Discard unsaved directory edits and refresh?\n{accept} confirms.\n{cancel} cancels."
                )
            }
        }
    }
}

impl DirectoryView {
    fn from_pane(pane: &Pane) -> Self {
        Self {
            selection: pane.selection.clone(),
            scroll_row: pane.scroll_row,
            scroll_wrap: pane.scroll_wrap,
            scroll_col: pane.scroll_col,
            row_prefix_scroll: pane.row_prefix_scroll,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    LineEnd,
    FileStart,
    FileEnd,
    WordForward,
    WordBack,
    WordEnd,
    WordEndBackward,
    LongWordEndBackward,
    LongWordForward,
    LongWordBack,
    LongWordEnd,
    /// Vim's `h` and `l`, which stay within the row.
    LeftOnLine,
    RightOnLine,
    /// `RightOnLine` for an exclusive operand, ending just past the row's
    /// last character.
    RightPastLine,
    /// Vim's Normal-mode `w`, `b`, `W` and `B`, which stop on empty rows.
    WordOrEmptyRowForward,
    WordOrEmptyRowBack,
    LongWordOrEmptyRowForward,
    LongWordOrEmptyRowBack,
    /// Vim's `e` and `E`, which read words with Vim's blanks.
    WordEndForward,
    LongWordEndForward,
    NextParagraphBoundary,
    PreviousParagraphBoundary,
    NextParagraph,
    PreviousParagraph,
    FirstNonWhitespace,
    FirstNonBlank,
    PageUp,
    PageDown,
    HalfPageUp,
    HalfPageDown,
    WindowTop,
    WindowCenter,
    WindowBottom,
}

#[derive(Clone, Copy, Debug)]
enum ViewAlignment {
    Top,
    Center,
    Bottom,
}

/// How a search pattern is turned into matches.
///
/// The two literal flavours escape the pattern before compiling it, which is
/// what lets someone search for `foo(` or `a.b` without knowing that a regular
/// expression is involved at all.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchMode {
    #[default]
    Insensitive,
    Sensitive,
    Regex,
}

impl SearchMode {
    /// The parenthetical a prompt label uses to name this flavour.
    const fn qualifier(self) -> &'static str {
        match self {
            Self::Insensitive => "",
            Self::Sensitive => " (case-sensitive)",
            Self::Regex => " (regex)",
        }
    }

    fn compile(self, pattern: &str) -> Result<Regex, regex::Error> {
        match self {
            Self::Insensitive => RegexBuilder::new(&regex::escape(pattern))
                .case_insensitive(true)
                .build(),
            Self::Sensitive => Regex::new(&regex::escape(pattern)),
            Self::Regex => Regex::new(pattern),
        }
    }
}

/// The committed search, and the region `n`/`N` are allowed to walk.
#[derive(Clone, Debug, Default)]
struct SearchQuery {
    pattern: String,
    mode: SearchMode,
    /// The buffer and spans the search was scoped to. `None` searches all of
    /// the active buffer.
    ///
    /// Scoping is what keeps a search that started inside a selection from
    /// wandering out of it when `n` wraps.
    region: Option<SearchRegion>,
    /// The word a search for whole words finds. `pattern` is then only how the
    /// search is spelled: a regular expression's `\b` knows no word classes, so
    /// `\b日本\b` would not find the word in `日本は`.
    whole_word: Option<String>,
}

impl SearchQuery {
    /// Every match in `buffer`, confined to `region` as [`buffer_matches`] is.
    fn matches(
        &self,
        buffer: &Buffer,
        region: Option<&[(Offset, Offset)]>,
    ) -> Result<Vec<Range>, regex::Error> {
        let Some(word) = &self.whole_word else {
            return buffer_matches(buffer, &self.pattern, self.mode, region);
        };
        // Most matches of a short word are inside a longer one. The bytes around
        // a match show that without a lookup in the rope, so only the rest have
        // their word classes read.
        let text = buffer.to_string();
        let mut matches =
            text_matches_where(&text, word, SearchMode::Sensitive, region, |from, to| {
                !inside_ascii_word(&text, from) && !inside_ascii_word(&text, to)
            })?;
        // Matches include their last character. A word is one run of one class,
        // so a rejected match never hides a whole word that overlaps it.
        matches.retain(|found| is_whole_word(buffer, found.from(), found.to() + 1));
        Ok(matches)
    }
}

#[derive(Clone, Debug)]
struct SearchRegion {
    buffer: usize,
    spans: Vec<Range>,
    semantics: SelectionSemantics,
}

/// Exact pane selection installed by the most recent Runyte search action.
/// A semantic selection revision makes this presentation self-invalidating:
/// motions and selection commands replace the ranges and therefore stop being
/// rendered as pristine search results, while transaction coordinate mapping
/// deliberately preserves it.
#[derive(Clone, Copy, Debug)]
struct SearchSelectionPresentation {
    pane: usize,
    revision: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PromptKind {
    #[default]
    Command,
    /// Runyte's three search flavours, which select every match at once.
    Search(SearchMode),
    /// A directional cursor motion whose accepted pattern resumes its program.
    CursorSearch {
        backward: bool,
    },
    /// Search over an immutable retained terminal snapshot rather than the
    /// buffer hidden behind the pane.
    TerminalSearch(SearchMode),
    GlobalSearch(SearchMode),
    /// Keeps or drops selections by regular expression. `keep` distinguishes
    /// `Space s k` from `Space s r`; the editing model is otherwise identical.
    FilterSelections {
        keep: bool,
    },
    /// Collects the new name for `textDocument/rename`. Reuses the search
    /// prompt's editing model rather than adding a third text-entry surface.
    Rename,
    /// Collects a new persistent-session name for the chosen workspace.
    SessionRename,
    SessionNumber,
    /// Collects a new name for one terminal session, named by the list the
    /// prompt was opened from rather than by whatever pane is active.
    TerminalRename,
    SaveClosePath {
        buffer: usize,
        revision: u64,
    },
    /// Selects the program a binary file should be handed to. Reuses the same
    /// editing model, with the default and recently chosen programs above it.
    ExternalProgram,
    /// Collects the name of a branch to create at the selected one.
    NewBranch,
    NewWorktreeBranch,
    WorktreeDestination,
    /// Collects the literal text every line break inside the selection is
    /// replaced with. Empty is a legal answer and joins the lines directly,
    /// which is why this prompt cannot reuse the "pattern is empty" refusal the
    /// search prompts share.
    JoinDelimiter,
    /// Collects a non-enumerated setting value in a popup.
    SettingValue(SettingId),
    IndentationValue(SettingId),
    IndentationPattern(SettingId),
    /// Collects the directory the finder should be rooted at. Completes over
    /// the filesystem as it is typed, and accepts a path outside the
    /// workspace, which is the point of it.
    FinderPath,
    DirectoryTreeAction(TreePromptAction),
    DirectoryTreeSearch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TreePromptAction {
    New,
    Rename,
    Move,
}

#[derive(Clone, Debug)]
struct GeneralWorktreeRow {
    worktree: Worktree,
}

/// A persistent session standing on something a deletion is about to remove.
///
/// A session is meaningless without the worktree it was opened on, and a
/// worktree is meaningless without its branch, so removing either takes the
/// session with it. This is what the confirmation names so the compound action
/// is visible before it is accepted, rather than discovered afterwards as a
/// host left running on a directory that is no longer there.
#[derive(Clone, Debug, Eq, PartialEq)]
struct AttachedSession {
    name: String,
    number: Option<u8>,
    /// The project root as the catalog holds it, resolved while the directory
    /// still exists. The record has to be reachable after the directory is
    /// gone, and a path can no longer be canonicalized then.
    root: PathBuf,
}

impl AttachedSession {
    /// How the session is named in a confirmation: by its digit when it has
    /// one, because that is the name the reader presses.
    fn describe(&self) -> String {
        match self.number {
            Some(number) => format!("session {number} ({})", self.name),
            None => format!("session {}", self.name),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WorktreeRemovalConfirmation {
    plan: WorktreeRemovalPlan,
    /// The running session on this worktree, when there is one.
    session: Option<AttachedSession>,
    #[cfg(windows)]
    reviewed_live: Option<crate::workspace::WorkspaceSelection>,
    input: String,
    cursor: usize,
}

/// How far a compound worktree removal has got.
///
/// The host owns the worktree directory and the runtime state inside it, so it
/// has to be down before Git is asked to remove that directory. Each stage
/// therefore waits for the previous one's event rather than being issued
/// together with it.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WorktreeTeardownStage {
    /// Waiting for the session to stop. Nothing on disk has changed yet, so a
    /// failure here leaves the worktree exactly as it was.
    Stopping,
    /// Waiting for Git to report that the directory is gone. With the Git
    /// service attached the removal is queued rather than performed, and its
    /// guarded re-check can still refuse; nothing below this level may happen
    /// until it has actually succeeded.
    Removing,
    /// The worktree is gone; only its history record is still to follow.
    Forgetting,
    /// The session record and worktree are gone; the exact final branch
    /// mutation still owns this cascade until Git reports its outcome.
    BranchDeleting,
}

#[cfg(unix)]
impl WorktreeTeardown {
    /// Whether a stop result for `selector` belongs to this teardown. The
    /// catalog answers with the selector it was given, which is the resolved
    /// root the teardown asked to stop.
    fn awaits_stop(&self, generation: u64, selector: &Path) -> bool {
        self.stage == WorktreeTeardownStage::Stopping
            && self.workspace_request_generation == Some(generation)
            && self.root == selector
    }

    /// Whether a finished `git worktree remove` is this teardown's own. The
    /// mutation is matched by the path it removed, which is the plan's, not the
    /// resolved catalog root the stop and forget use.
    fn awaits_removal(&self, request: Option<GitRequestId>, path: &Path) -> bool {
        self.stage == WorktreeTeardownStage::Removing
            && self.git_request == request
            && self.plan.path == path
    }

    fn awaits_forget(&self, generation: u64, path: &Path) -> bool {
        self.stage == WorktreeTeardownStage::Forgetting
            && self.workspace_request_generation == Some(generation)
            && self.root == path
    }

    fn awaits_branch_deletion(&self, request: Option<GitRequestId>, branch: &str) -> bool {
        self.stage == WorktreeTeardownStage::BranchDeleting
            && self.git_request == request
            && self
                .branch
                .as_ref()
                .is_some_and(|plan| plan.branch == branch)
    }
}

#[cfg(unix)]
#[derive(Clone, Debug)]
struct WorktreeTeardown {
    plan: WorktreeRemovalPlan,
    authorization: DeletionAuthorization,
    /// The session being taken down, or `None` when the worktree had only a
    /// history record and no running host.
    session: Option<AttachedSession>,
    /// The catalog identity to forget once the directory is gone. Always
    /// present, because a worktree that was ever opened as a workspace holds a
    /// number whether or not a host is running in it now.
    root: PathBuf,
    /// The branch to delete once its worktree is gone, when this teardown was
    /// reached from the branch list rather than the worktree list.
    branch: Option<BranchDeletionPlan>,
    /// The stop or forget request this stage is waiting for. Workspace list
    /// refreshes have their own generations and must not make a destructive
    /// cascade ignore the reply to a request it already sent.
    workspace_request_generation: Option<u64>,
    /// The exact asynchronous Git removal this cascade is waiting for. Path
    /// equality alone cannot distinguish a stale or duplicate completion from
    /// the mutation that belongs to this confirmed action.
    git_request: Option<GitRequestId>,
    stage: WorktreeTeardownStage,
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeWorktreeStage {
    Preparing,
    Removing,
    Forgetting,
    BranchDeleting,
}

/// A confirmed Windows worktree removal retains the project lease from
/// native host shutdown through Git and history cleanup. Only its exact
/// request completions may advance the cascade.
#[cfg(windows)]
#[derive(Debug)]
struct NativeWorktreeTeardown {
    plan: WorktreeRemovalPlan,
    authorization: DeletionAuthorization,
    generation: u64,
    git_request: Option<GitRequestId>,
    lease: Option<crate::workspace::windows_endpoint::ProjectLease>,
    stopped_session: Option<AttachedSession>,
    branch: Option<BranchDeletionPlan>,
    stage: NativeWorktreeStage,
}

#[cfg(windows)]
#[derive(Clone, Debug)]
struct PendingNativeWorktreeReview {
    plan: WorktreeRemovalPlan,
    branch: Option<BranchDeletionPlan>,
    generation: u64,
    source_buffer: usize,
    interaction_generation: u64,
}

#[cfg(unix)]
#[derive(Clone, Debug)]
struct PendingWorktreeRemovalCheck {
    plan: WorktreeRemovalPlan,
    authorization: Option<DeletionAuthorization>,
    /// Present before the confirmation is first shown. Once confirmation has
    /// been accepted, the second health check belongs to that explicit action
    /// even though its overlay has closed.
    origin: Option<(usize, u64)>,
    /// The branch whose deletion this removal is one level of, when it was
    /// reached from the branch list. It also settles which list the origin
    /// gate reads: the row still under the cursor is a branch there, not a
    /// worktree.
    branch: Option<BranchDeletionPlan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GitDiscardConfirmation {
    paths: Vec<PathBuf>,
    skipped_untracked: usize,
}

impl GitDiscardConfirmation {
    fn message(&self, accept: &str, cancel: &str) -> String {
        let what = match self.paths.as_slice() {
            [only] => only.display().to_string(),
            many => format!("{} paths", many.len()),
        };
        let mut sentences = vec![format!("Press {accept} to discard changes to {what}.")];
        if self.skipped_untracked > 0 {
            sentences.push(format!(
                "{} untracked file{} will be left alone.",
                self.skipped_untracked,
                if self.skipped_untracked == 1 { "" } else { "s" }
            ));
        }
        sentences.push("This cannot be undone.".to_owned());
        sentences.push(format!("{cancel} keeps them."));
        sentences.join("\n")
    }
}

/// The levels below a branch that deleting it has to take with it.
///
/// A worktree is meaningless without the branch it has checked out, so the
/// branch list no longer refuses a checked-out branch and asks the reader to
/// go and dismantle it by hand. It offers the whole cascade instead, named in
/// full before it is accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
struct BranchCascade {
    worktree: WorktreeRemovalPlan,
    /// The running session on that worktree, when there is one.
    session: Option<AttachedSession>,
    #[cfg(windows)]
    reviewed_live: Option<crate::workspace::WorkspaceSelection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BranchDeletionConfirmation {
    plan: BranchDeletionPlan,
    /// The worktree and session that go with this branch, when it has one
    /// checked out.
    cascade: Option<BranchCascade>,
    input: String,
    cursor: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum BranchSwitch {
    Checkout {
        branch: String,
    },
    Create {
        branch: String,
        start: String,
    },
    Track {
        branch: String,
        upstream: RemoteBranch,
    },
}

impl BranchSwitch {
    fn branch(&self) -> &str {
        match self {
            Self::Checkout { branch }
            | Self::Create { branch, .. }
            | Self::Track { branch, .. } => branch,
        }
    }

    fn message(&self, cancel: &str) -> String {
        let action = match self {
            Self::Checkout { branch } => format!("Switch to branch {branch}."),
            Self::Create { branch, .. } => format!("Create and switch to branch {branch}."),
            Self::Track { branch, upstream } => {
                format!(
                    "Create branch {branch} tracking {} and switch to it.",
                    upstream.name
                )
            }
        };
        format!(
            "{action}\nA terminal session is still running in this workspace and will keep using the same working directory while Git replaces files.\nType {} exactly to continue.\n{cancel} keeps the current branch.",
            self.branch()
        )
    }

    fn cancelled_message(&self) -> &'static str {
        match self {
            Self::Checkout { .. } => "checkout cancelled; the branch was not changed",
            Self::Create { .. } | Self::Track { .. } => {
                "branch creation cancelled; nothing was changed"
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum BranchStart {
    Local(String),
    Remote(RemoteBranch),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BranchSwitchConfirmation {
    repository: Repository,
    action: BranchSwitch,
    input: String,
    cursor: usize,
}

impl BranchDeletionConfirmation {
    /// A cascade always asks for typed text. What the branch tip alone would
    /// have settled for says nothing about the worktree and the session that
    /// go with it.
    fn typed(&self) -> bool {
        self.plan.required_authorization == DeletionAuthorization::Typed || self.cascade.is_some()
    }

    fn message(&self, accept: &str, cancel: &str) -> String {
        let mut sentences = vec![format!("Delete branch {}.", self.plan.branch)];
        if let Some(cascade) = &self.cascade {
            sentences.push("This also:".to_owned());
            if let Some(session) = &cascade.session {
                sentences.push(format!("  · stops and forgets {}", session.describe()));
            }
            sentences.push(format!(
                "  · removes worktree {}",
                crate::git::display_path(&cascade.worktree.path)
            ));
        }
        if !self.plan.retaining_branches.is_empty() {
            sentences.push(format!(
                "Its commits are retained by local branch{} {}.",
                if self.plan.retaining_branches.len() == 1 {
                    ""
                } else {
                    "es"
                },
                self.plan.retaining_branches.join(", ")
            ));
        }
        if let Some(upstream) = &self.plan.upstream {
            let state = upstream.divergence.map_or_else(
                || "is gone".to_owned(),
                |divergence| {
                    format!(
                        "is {} commit(s) ahead and {} behind",
                        divergence.ahead, divergence.behind
                    )
                },
            );
            sentences.push(format!(
                "Cached upstream {} {state}; fetch to refresh this information.",
                upstream.name
            ));
        }
        if self.cascade.is_some() {
            sentences.push(format!("Type {} exactly to continue.", self.plan.branch));
        } else if self.typed() {
            sentences.push(format!(
                "Its tip is not retained by another known branch; type {} exactly to continue.",
                self.plan.branch
            ));
        } else {
            sentences.push(format!("Press {accept} to continue."));
        }
        sentences.push(format!("{cancel} keeps it."));
        sentences.join("\n")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct GitStashConfirmation {
    repository: Repository,
    mutation: StashMutation,
    message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ConfirmationOverlay {
    title: &'static str,
    accept: &'static str,
    message: String,
    input: Option<(String, usize)>,
}

impl WorktreeRemovalConfirmation {
    /// A compound action always asks for typed text, whatever the worktree's
    /// own Git state would have settled for on its own. Stopping somebody's
    /// running editor is not a thing to agree to with one keystroke meant for
    /// a clean directory.
    fn typed(&self) -> bool {
        self.plan.required_authorization == DeletionAuthorization::Typed || self.session.is_some()
    }

    fn expected(&self) -> String {
        self.plan
            .branch
            .clone()
            .unwrap_or_else(|| crate::git::display_path(&self.plan.path))
    }

    fn message(&self, accept: &str, cancel: &str) -> String {
        let branch_note = self.plan.branch.as_deref().map_or_else(
            || "No branch will be deleted".to_owned(),
            |branch| format!("Branch {branch} will remain"),
        );
        let mut lines = vec![format!(
            "Remove worktree {}.",
            crate::git::display_path(&self.plan.path)
        )];
        if let Some(session) = &self.session {
            lines.push(format!(
                "This also stops and forgets {}.",
                session.describe()
            ));
        }
        lines.push(format!("{branch_note}."));
        if let Some(upstream) = &self.plan.upstream {
            let state = upstream.divergence.map_or_else(
                || "is gone".to_owned(),
                |divergence| {
                    format!(
                        "is {} commit(s) ahead and {} behind",
                        divergence.ahead, divergence.behind
                    )
                },
            );
            lines.push(format!(
                "Cached upstream {} {state}; fetch to refresh this information.",
                upstream.name
            ));
        }
        if self.typed() {
            lines.push(format!("Type {} exactly to continue.", self.expected()));
        } else {
            lines.push(format!("Press {accept} to continue."));
        }
        lines.push(format!("{cancel} keeps it."));
        lines.join("\n")
    }
}

/// What a pull found when it could not fast-forward: commits on both sides,
/// and the offer to replay the local ones on top of the remote ones.
///
/// A fast-forward is silent because it decides nothing — the branch had no
/// commits of its own to lose. A rebase does decide something: it rewrites the
/// commits held here, which stay reachable from the reflog but no longer under
/// the identities that were pushed anywhere else. So this asks, and says how
/// much it would replay.
#[derive(Clone, Debug, Eq, PartialEq)]
struct PullRebaseConfirmation {
    branch: String,
    upstream: String,
    ahead: usize,
    behind: usize,
}

impl PullRebaseConfirmation {
    fn message(&self, accept: &str, cancel: &str) -> String {
        let Self {
            branch,
            upstream,
            ahead,
            behind,
        } = self;
        format!(
            "Branch {branch} and {upstream} have both moved on.\nPress {accept} to replay {ahead} local \
             commit{} on top of the {behind} on {upstream}.\nA conflict undoes the replay and \
             changes nothing.\n{cancel} leaves the branch as it is.",
            if *ahead == 1 { "" } else { "s" }
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct LogViewRequest {
    /// Existing view that requested a continuation; `None` is an explicit
    /// first open and is allowed to create the view when it completes.
    buffer: Option<usize>,
    /// Page this request will display once it completes. A response for any
    /// other page is stale — the person paged again while it was running.
    page: usize,
}

/// Presentation-neutral result of running one semantic command.
///
/// Commands still update `App` immediately; this value lets a terminal,
/// headless host, or future RPC frontend understand what kind of interaction
/// the command produced without reverse-engineering editor fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandOutcome {
    Completed,
    Status(String),
    UserError(String),
    Unavailable(String),
    Confirmation(String),
    Prompt(PromptKind),
    AsynchronousRequest(Option<String>),
}

/// What a failed operation says about editor and dependency health.
///
/// This stays separate from notification presentation so fallible operations
/// can preserve their meaning without depending on a particular frontend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FailureClass {
    /// A normal negative outcome such as an unavailable action or no match.
    Routine,
    /// Runyte stopped an operation to protect newer, read-only, or unsafe state.
    Protective,
    /// An external command, I/O operation, protocol peer, or invariant failed.
    Fault,
}

/// An expected refusal propagated through the generic command boundary.
///
/// Unclassified `anyhow::Error` values remain faults. Commands use this type
/// only when their producer knows that the negative outcome is expected.
#[derive(Debug)]
pub(crate) struct CommandRefusal {
    class: FailureClass,
    message: String,
}

impl CommandRefusal {
    pub(crate) fn routine(message: impl Into<String>) -> Self {
        Self {
            class: FailureClass::Routine,
            message: message.into(),
        }
    }

    pub(crate) const fn class(&self) -> FailureClass {
        self.class
    }
}

impl std::fmt::Display for CommandRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CommandRefusal {}

/// Whether pointer input changed anything represented by an editor frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerOutcome {
    Changed,
    Unchanged,
}

#[derive(Clone, Debug)]
struct SettingPreview {
    setting: SettingId,
    override_scope: Option<crate::indentation::Scope>,
    original_config: Config,
    original_theme: Theme,
    original_theme_name: String,
    original_mode: Mode,
    original_binding_mode: Option<String>,
}

#[derive(Clone, Debug)]
enum SettingsView {
    Values(Box<SettingPreview>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PointerDrag {
    DirectoryTreeResize,
    Selection {
        pane: usize,
        buffer: usize,
        anchor: Offset,
    },
    TerminalSelection {
        pane: usize,
        terminal: TerminalId,
        anchor: Offset,
    },
    Resize {
        first: usize,
        second: usize,
        axis: Axis,
        last_column: u16,
        last_row: u16,
    },
    /// An Alt-drag carrying `pane` to wherever it is released.
    MovePane {
        button: PointerButton,
        pane: usize,
        expand: bool,
        drop: Option<pane_drag::PaneDrop>,
    },
}

#[derive(Clone, Debug)]
struct CommandState {
    status_revision: u64,
    unavailable_revision: u64,
    prompt_revision: u64,
    confirmation_revision: u64,
    lsp_requests: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommandOutcomeHint {
    Infer,
    Unavailable,
    Asynchronous,
}

impl CommandState {
    fn capture(app: &App) -> Self {
        Self {
            status_revision: app.status_revision,
            unavailable_revision: app.unavailable_revision,
            prompt_revision: app.prompt_revision,
            confirmation_revision: app.confirmation_revision,
            lsp_requests: app.lsp_requests.len(),
        }
    }

    fn outcome(self, app: &App, hint: CommandOutcomeHint) -> CommandOutcome {
        let status_changed = self.status_revision != app.status_revision;
        let asynchronous =
            app.lsp_requests.len() > self.lsp_requests || hint == CommandOutcomeHint::Asynchronous;

        if hint == CommandOutcomeHint::Unavailable
            || self.unavailable_revision != app.unavailable_revision
        {
            return CommandOutcome::Unavailable(app.status.clone());
        }
        if status_changed && app.status_error {
            return CommandOutcome::UserError(app.status.clone());
        }
        if self.confirmation_revision != app.confirmation_revision {
            return CommandOutcome::Confirmation(app.status.clone());
        }
        if self.prompt_revision != app.prompt_revision {
            return CommandOutcome::Prompt(app.prompt_kind);
        }
        if asynchronous {
            return CommandOutcome::AsynchronousRequest(status_changed.then(|| app.status.clone()));
        }
        if status_changed {
            return CommandOutcome::Status(app.status.clone());
        }
        CommandOutcome::Completed
    }
}

#[derive(Clone, Debug)]
pub struct FsConfirmation {
    pub origin: FsConfirmationOrigin,
    pub plan: FsPlan,
    /// Operation currently being reviewed. Its plan identity survives redraw
    /// and terminal resize; frontends derive only the visible window.
    pub selected: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FsConfirmationOrigin {
    Explorer { buffer: usize },
    Plugin { buffer: usize },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferAction {
    Float,
    BringHere,
    CloseHidden,
    Save,
    Discard,
    Close,
}

impl BufferAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Float => "Float",
            Self::BringHere => "Bring into active pane",
            Self::CloseHidden => "Close hidden buffers",
            Self::Save => "Save",
            Self::Discard => "Discard changes",
            Self::Close => "Close",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BufferActionMenu {
    pub buffer: usize,
    pub actions: Vec<BufferAction>,
    pub selected: usize,
}

#[derive(Clone, Debug)]
struct ContextActionMenu {
    actions: Vec<ContextAction>,
    selected: usize,
}

impl ContextActionMenu {
    fn selected_action(&self) -> Option<ContextAction> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

/// What the workspace picker offers for one row, followed by what it offers
/// whichever row is selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(unix), allow(dead_code))]
enum SessionAction {
    Open,
    Rename,
    Number,
    Close,
    ForceClose,
    Forget,
    OpenDirectory,
    Destinations,
    Worktrees,
}

#[cfg_attr(not(unix), allow(dead_code))]
impl SessionAction {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Rename => "Rename",
            Self::Number => "Renumber",
            Self::Close => "Close",
            Self::ForceClose => "Force close",
            Self::Forget => "Forget",
            Self::OpenDirectory => "Open directory…",
            Self::Destinations => "Open destinations",
            Self::Worktrees => "Git worktrees",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Open => "Attach to this persistent session",
            Self::Rename => "Change this persistent session's name",
            Self::Number => "Set the 1-9 shortcut that reaches it, or clear it",
            Self::Close => "Stop this persistent session",
            Self::ForceClose => "End protected buffers, waiters, and live terminals",
            Self::Forget => "Remove this stopped session's visited-history record",
            Self::OpenDirectory => "Visit or start the persistent session of a directory",
            Self::Destinations => "Browse this running session's open buffers and terminals",
            Self::Worktrees => "Open the Git worktree workflow",
        }
    }

    /// The manager chord this action shares, for the actions that do not
    /// depend on the selected row. Row actions have none.
    fn manager_target(self) -> Option<crate::keymap::BindingTarget> {
        match self {
            Self::OpenDirectory => Some(EditorCommand::OpenSessionDirectory.into()),
            Self::Destinations => Some(EditorCommand::OpenSessionDestinations.into()),
            Self::Worktrees => Some(crate::command::ColonCommand::GitWorktrees.into()),
            Self::Open
            | Self::Rename
            | Self::Number
            | Self::Close
            | Self::ForceClose
            | Self::Forget => None,
        }
    }
}

/// Reads a session number from a prompt answer.
///
/// An empty answer clears the number rather than being a mistake.
#[cfg(any(unix, windows))]
fn parse_session_number(value: &str) -> Result<Option<u8>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let number = value.parse::<u8>().map_err(|_| {
        format!("a session number must be a digit from 1 to {MAX_WORKSPACE_NUMBER}")
    })?;
    if (1..=MAX_WORKSPACE_NUMBER).contains(&number) {
        Ok(Some(number))
    } else {
        Err(format!(
            "a session number must be a digit from 1 to {MAX_WORKSPACE_NUMBER}"
        ))
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(not(unix), allow(dead_code))]
struct SessionActionMenu {
    selection: crate::workspace::WorkspaceSelection,
    actions: Vec<SessionAction>,
    selected: usize,
    force_armed: bool,
    /// The last request sent from this menu. Its answer closes the menu.
    request: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalAction {
    Float,
    CloseExited,
    OpenSessionDirectory,
    Show,
    Rename,
    Close,
    ForceKill,
    Create,
}

impl TerminalAction {
    fn label(self) -> &'static str {
        match self {
            Self::CloseExited => "Close all exited terminals",
            Self::OpenSessionDirectory => "Open this terminal's directory as persistent session",
            Self::Float => "Float",
            Self::Show => "Bring into active pane",
            Self::Rename => "Rename",
            Self::Close => "Close",
            Self::ForceKill => "Force kill",
            Self::Create => "Create",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::CloseExited => "Remove retained output of every exited terminal",
            Self::OpenSessionDirectory => "Attach to the last validated reported directory",
            Self::Float => "Show this terminal in a floating pane",
            Self::Show => "Show this session in the active pane",
            Self::Rename => "Name this session",
            Self::Close => "End and forget this session",
            Self::ForceKill => "Kill the terminal process group and discard its output (confirm)",
            Self::Create => "Create a shell in the working directory",
        }
    }
}

#[derive(Clone, Debug)]
struct TerminalActionMenu {
    id: TerminalId,
    actions: Vec<TerminalAction>,
    selected: usize,
    close_armed: bool,
}

impl TerminalActionMenu {
    fn selected_action(&self) -> Option<TerminalAction> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
impl SessionActionMenu {
    fn selected_action(&self) -> Option<SessionAction> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

/// Where `:path` can send the active buffer's absolute path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathClipboardTarget {
    System,
    Register,
}

impl PathClipboardTarget {
    fn label(self) -> &'static str {
        match self {
            Self::System => "copy to system clipboard",
            Self::Register => "copy to Runyte register",
        }
    }

    /// The row's identity in the menu's snapshot, stable whatever keys the
    /// target has.
    fn identity(self) -> &'static str {
        match self {
            Self::System => "s",
            Self::Register => "r",
        }
    }

    /// The path menu's action for this target, whose keys its table gives.
    fn action(self) -> crate::keymap::ui::Action {
        match self {
            Self::System => crate::keymap::ui::Action::CopyToClipboard,
            Self::Register => crate::keymap::ui::Action::CopyToRegister,
        }
    }
}

/// The read-only `:path` popup, showing the active buffer's absolute path.
#[derive(Clone, Debug)]
struct PathPopup {
    path: String,
}

/// The `Tab`-opened menu of copy targets nested inside the `:path` popup.
#[derive(Clone, Debug)]
struct PathActionMenu {
    actions: Vec<PathClipboardTarget>,
    selected: usize,
}

impl PathActionMenu {
    fn selected_action(&self) -> Option<PathClipboardTarget> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

impl BufferActionMenu {
    pub fn selected_action(&self) -> Option<BufferAction> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramChoice {
    pub program: String,
    pub system: bool,
    pub remembered: bool,
    pub is_default: bool,
}

impl ProgramChoice {
    fn launch_value(&self) -> String {
        if self.system {
            String::new()
        } else {
            self.program.clone()
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgramAction {
    Delete,
    SetDefault,
}

impl ProgramAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Delete => "Delete",
            Self::SetDefault => "Set as default",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProgramActionMenu {
    pub choice: ProgramChoice,
    pub actions: Vec<ProgramAction>,
    pub selected: usize,
}

impl ProgramActionMenu {
    pub fn selected_action(&self) -> Option<ProgramAction> {
        self.actions
            .get(self.selected.min(self.actions.len().saturating_sub(1)))
            .copied()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Register {
    text: String,
    linewise: bool,
    directory: Option<DirectoryRegister>,
    /// Display width of a blockwise register; its lines paste as a rectangle.
    block: Option<usize>,
    /// Whether a carriage return before a line feed is a character of the
    /// text, as in the LF buffer it was copied from, rather than half of a
    /// line break.
    literal_returns: bool,
}

impl Register {
    /// What `literal_returns` is for text copied out of `buffer`.
    ///
    /// The text does not matter: a return at its end may come to stand before
    /// a line feed when the register is repeated or appended to.
    fn literal_returns_in(buffer: &Buffer) -> bool {
        !buffer.text().pairs_returns()
    }

    /// Rewrites the line breaks as line feeds alone, which leaves every
    /// carriage return a character.
    fn make_returns_literal(&mut self) {
        self.text = LineEnding::Lf.convert(&self.text, self.literal_returns);
        self.literal_returns = true;
    }

    /// The ending this register's line breaks get in `buffer`, or `None` when
    /// neither has any.
    ///
    /// A buffer without a line break takes the ending of the buffer the text
    /// came from, or the one most of its lines have if it came from elsewhere.
    fn line_ending_in(&self, buffer: &Buffer) -> Option<LineEnding> {
        buffer.text().line_ending().or_else(|| {
            let ending = LineEnding::of(&self.text)?;
            Some(if self.literal_returns {
                LineEnding::Lf
            } else {
                ending
            })
        })
    }

    /// This register with its line breaks written as `buffer` writes them.
    fn for_buffer(&self, buffer: &Buffer) -> Self {
        let Some(ending) = self.line_ending_in(buffer) else {
            return self.clone();
        };
        Self {
            text: ending.convert(&self.text, self.literal_returns),
            literal_returns: ending == LineEnding::Lf,
            ..self.clone()
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DirectoryRegister {
    entries: Vec<DirectoryTransfer>,
    mode: TransferMode,
}

/// The completion popup.
///
/// `anchor` is where the request was made. Filtering happens locally against
/// what has been typed since, so the popup narrows while the person keeps
/// typing instead of waiting for another round trip.
#[derive(Clone, Debug)]
pub struct CompletionState {
    pub items: Vec<Completion>,
    pub selected: usize,
    pub buffer: usize,
    pub anchor: Offset,
    pub filter: String,
    pub source: CompletionSource,
    /// Present only for an explicit `Ctrl-x` language-completion session.
    /// The identity rejects responses from cancelled or superseded sessions.
    explicit_session: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompletionSource {
    Language,
    Path,
    Word,
}

/// Bounds how many candidates one path popup keeps from each of its
/// at-most-two distinct path roots, so a full directory on one root cannot
/// crowd out the other's names.
///
/// The bound is on what is kept, not on what is read: every entry of the
/// directory is offered to the typed prefix first, because a directory read
/// returns names in whatever order the filesystem holds them, and cutting
/// that order short would hide matches for no reason a person could see.
const PATH_COMPLETION_ITEM_LIMIT_PER_ROOT: usize = 512;
/// The same bound for the command palette's path argument rows.
const COMMAND_PATH_HINT_LIMIT: usize = 512;
/// Bounds one word-completion popup's candidate count, independent of the
/// worker's own per-buffer memory bound.
const WORD_COMPLETION_ITEM_LIMIT: usize = 200;

impl CompletionState {
    pub fn visible_indices(&self) -> Vec<usize> {
        let query = self.filter.to_lowercase();
        let mut indices: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let filter = item.filter_text.as_deref().unwrap_or(&item.label);
                (query.is_empty() || filter.to_lowercase().starts_with(&query)).then_some(index)
            })
            .collect();
        if self.source == CompletionSource::Language {
            indices.sort_by(|left, right| {
                let left = &self.items[*left];
                let right = &self.items[*right];
                left.sort_text
                    .as_deref()
                    .unwrap_or(&left.label)
                    .cmp(right.sort_text.as_deref().unwrap_or(&right.label))
            });
        }
        indices
    }

    pub fn selected_item(&self) -> Option<&Completion> {
        let indices = self.visible_indices();
        indices
            .get(self.selected.min(indices.len().saturating_sub(1)))
            .and_then(|index| self.items.get(*index))
    }

    fn step(&mut self, forward: bool) {
        let count = self.visible_indices().len();
        if count == 0 {
            return;
        }
        let current = self.selected.min(count - 1);
        self.selected = if forward {
            (current + 1) % count
        } else {
            (current + count - 1) % count
        };
    }
}

/// The signature-help popup.
#[derive(Clone, Debug)]
pub struct SignatureState {
    pub signatures: Vec<SignatureLine>,
}

/// The hover popup.
#[derive(Clone, Debug)]
pub struct HoverState {
    pub lines: Vec<String>,
}

const HOVER_PEEK_ROWS: usize = 12;

fn hover_content_rows(editor_height: u16) -> usize {
    usize::from(
        editor_height
            .min(HOVER_PEEK_ROWS as u16 + 2)
            .saturating_sub(2),
    )
}

/// What a language server's negotiated handshake means for its documents.
#[derive(Clone, Debug)]
struct ServerState {
    name: String,
    generation: u64,
    encoding: Encoding,
    sync: DocumentSync,
    capabilities: Capabilities,
}

/// A document the editor has told a language server about.
#[derive(Clone, Debug)]
struct DocumentState {
    server: ServerId,
    path: PathBuf,
    version: i32,
    /// A manager-queue refusal means the server did not see the previous
    /// change. The next accepted update must therefore carry the whole file.
    desynced: bool,
}

/// What the editor intends to do with a response it is waiting for.
#[derive(Clone, Debug)]
enum PendingRequest {
    /// Jump to the result, or offer a picker when there is more than one.
    Goto {
        label: &'static str,
    },
    Hover,
    Completion {
        buffer: usize,
        anchor: Offset,
        explicit_session: Option<u64>,
    },
    Signature,
    Symbols {
        title: &'static str,
        path: PathBuf,
    },
    CodeActions,
    /// Apply the resulting edits. `path` fills in the document for a
    /// formatting response, which is scoped to one file and carries no URI.
    Edits {
        label: &'static str,
        path: PathBuf,
    },
}

impl PendingRequest {
    /// Requests tied to one transient source position. A newer request in the
    /// same group makes an older response unusable and should cancel it at the
    /// protocol boundary instead of retaining server work indefinitely.
    fn transient_group(&self) -> Option<u8> {
        match self {
            Self::Hover => Some(0),
            Self::Completion { .. } => Some(1),
            Self::Signature => Some(2),
            _ => None,
        }
    }

    fn source_revision_must_match(&self) -> bool {
        matches!(
            self,
            Self::Goto { .. }
                | Self::Hover
                | Self::Completion { .. }
                | Self::Signature
                | Self::Edits { .. }
                | Self::CodeActions
        ) || matches!(self, Self::Symbols { path, .. } if !path.as_os_str().is_empty())
    }
}

/// A request together with the buffer that originated it.
///
/// The origin survives even for protocol responses that carry no document
/// path (notably resolved code actions), so closing a buffer can retire every
/// response that could otherwise act on its former contents.
#[derive(Clone, Debug)]
struct TrackedRequest {
    buffer: usize,
    revision: u64,
    documents: HashMap<PathBuf, (usize, u64)>,
    pending: PendingRequest,
    cancelled: bool,
    server: Option<(ServerId, u64)>,
    /// The action that asked, whose echo the answer may take over.
    action: Option<u64>,
}

#[derive(Clone, Debug)]
struct ActionSource {
    buffer: usize,
    revision: u64,
    documents: HashMap<PathBuf, (usize, u64)>,
    server: ServerId,
    generation: u64,
}

impl TrackedRequest {
    fn new(buffer: usize, revision: u64, pending: PendingRequest) -> Self {
        Self {
            buffer,
            revision,
            documents: HashMap::new(),
            pending,
            cancelled: false,
            server: None,
            action: None,
        }
    }

    fn with_action(mut self, action: Option<u64>) -> Self {
        self.action = action;
        self
    }

    fn with_documents(mut self, documents: HashMap<PathBuf, (usize, u64)>) -> Self {
        self.documents = documents;
        self
    }

    fn with_server(mut self, server: ServerId, generation: u64) -> Self {
        self.server = Some((server, generation));
        self
    }
}

/// A command paired with the spelling that matched what was typed.
///
/// Aliases are real command names, so a prefix that only an alias matches is
/// listed under that alias rather than under a canonical name the person is
/// not typing: `:sp` offers `:split`, not `:hsplit`.
#[derive(Clone, Debug)]
pub struct CommandMatch<'a> {
    pub spec: MatchedCommandSpec<'a>,
    pub name: &'a str,
    pub category: CommandCategory,
}

/// Borrowed discovery metadata for either a built-in or runtime command.
/// Runtime strings live with their registration; no leaked static allocations.
#[derive(Clone, Copy, Debug)]
pub struct MatchedCommandSpec<'a> {
    pub id: CommandId,
    pub name: &'a str,
    pub aliases: &'a [&'a str],
    pub usage: &'a str,
    pub description: &'a str,
    pub arguments: CommandArguments,
}

#[derive(Clone, Debug)]
struct ActionFeedback {
    id: u64,
    spelling: String,
    text: String,
    /// Whether `text` reports a failure rather than a success, an
    /// unavailable action, or a warning/informational result. Drives
    /// `interaction_line_error`, the same error/non-error styling
    /// distinction the notification center already makes.
    is_error: bool,
}

/// One filesystem entry offered while a path-valued command argument is typed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathHint {
    /// The path spelling that will replace the argument, retaining `~` and
    /// relative prefixes so completion does not unexpectedly rewrite intent.
    pub value: String,
    /// The entry's own name, which is the part completion would add. The base
    /// already typed is implied by the prompt, so a row shows this rather
    /// than repeating the whole spelling `value` carries.
    pub name: String,
    pub detail: String,
    pub is_directory: bool,
}

impl CommandMatch<'_> {
    fn new(spec: &'static CommandSpec, name: &'static str) -> Self {
        Self {
            spec: MatchedCommandSpec {
                id: spec.id,
                name: spec.name,
                aliases: spec.aliases,
                usage: spec.usage,
                description: spec.description,
                arguments: spec.arguments,
            },
            name,
            category: spec.category(),
        }
    }

    fn canonical(spec: &'static CommandSpec) -> Self {
        Self::new(spec, spec.name)
    }

    /// The usage line retitled with the matched spelling.
    pub fn usage(&self) -> String {
        match self.spec.usage.strip_prefix(self.spec.name) {
            Some(rest) => format!("{}{rest}", self.name),
            None => self.spec.usage.to_owned(),
        }
    }

    /// The command's remaining spellings, canonical name included.
    pub fn other_names(&self) -> Vec<&str> {
        std::iter::once(self.spec.name)
            .chain(self.spec.aliases.iter().copied())
            .filter(|name| *name != self.name)
            .collect()
    }
}

type DirectoryOpener = Box<dyn Fn(&Path) -> Result<external_open::Dispatch> + Send + Sync>;

type BrowserOpener = Box<dyn Fn(&str) -> Result<external_open::Dispatch> + Send + Sync>;
type ProgramOpener = Box<dyn Fn(&str, &Path) -> Result<external_open::Dispatch> + Send + Sync>;

/// Host-owned capabilities and outbound service work used by the editor.
///
/// Keeping these handles together makes the core coordinator constructible
/// with inert ports while the terminal application can attach live services.
/// The value is crate-visible only so the headless facade can explicitly
/// choose isolated ports; its fields and operations remain narrow.
pub(crate) struct HostPorts {
    browser: BrowserOpener,
    directory_opener: DirectoryOpener,
    program_opener: ProgramOpener,
    clipboard: Box<dyn SystemClipboard>,
    edition: crate::cli::Edition,
    trash: std::sync::Arc<dyn TrashBackend>,
    lsp: Option<LspHandle>,
    /// The Git boundary, absent when no `git` executable was found. Every Git
    /// surface is off in that case rather than reporting failures.
    git: Option<Box<dyn GitProvider>>,
    git_service: Option<GitServiceHandle>,
    #[cfg(any(unix, windows))]
    workspace_service: Option<WorkspaceServiceHandle>,
    word_index: Option<WordIndexHandle>,
}

impl HostPorts {
    fn live(environment: crate::cli::Environment) -> Self {
        let mut ports = Self::isolated(crate::clipboard::live_clipboard(environment.window));
        ports.edition = environment.edition;
        ports.browser = Box::new(external_open::dispatch_browser);
        ports.directory_opener = Box::new(|path| external_open::dispatch("", path));
        ports.program_opener = Box::new(external_open::dispatch);
        ports
    }

    pub(crate) fn isolated(clipboard: Box<dyn SystemClipboard>) -> Self {
        Self {
            clipboard,
            edition: crate::cli::Edition::Terminal,
            browser: Box::new(|_| bail!("browser opening is unavailable in an isolated editor")),
            directory_opener: Box::new(|_| {
                bail!("system file manager opening is unavailable in an isolated editor")
            }),
            program_opener: Box::new(|_, _| {
                bail!("external program opening is unavailable in an isolated editor")
            }),
            trash: std::sync::Arc::new(SystemTrash),
            lsp: None,
            git: None,
            git_service: None,
            #[cfg(any(unix, windows))]
            workspace_service: None,
            word_index: None,
        }
    }

    fn replace_clipboard(&mut self, clipboard: Box<dyn SystemClipboard>) {
        self.clipboard = clipboard;
    }

    fn replace_trash(&mut self, trash: Box<dyn TrashBackend>) {
        self.trash = trash.into();
    }

    fn trash(&self) -> &dyn TrashBackend {
        self.trash.as_ref()
    }

    /// Substitutes the Git boundary.
    ///
    /// Only tests need this: the live provider is chosen once, when the ports
    /// are built. A test that swapped it later would be describing an editor
    /// nobody runs.
    #[cfg(test)]
    pub(crate) fn replace_git(&mut self, git: Box<dyn GitProvider>) {
        self.git = Some(git);
    }

    fn clipboard(&mut self) -> &mut dyn SystemClipboard {
        self.clipboard.as_mut()
    }

    fn attach_lsp(&mut self, handle: LspHandle) {
        self.lsp = Some(handle);
    }

    fn has_lsp(&self) -> bool {
        self.lsp.is_some()
    }

    fn send_lsp(&self, command: LspCommand) -> Option<bool> {
        Some(self.lsp.as_ref()?.send(command))
    }

    fn attach_word_index(&mut self, handle: WordIndexHandle) {
        self.word_index = Some(handle);
    }

    fn word_index(&self) -> Option<&WordIndexHandle> {
        self.word_index.as_ref()
    }
}

/// What a commit message buffer says above the file list.
///
/// Git's own wording, near enough: the instructions belong with the message
/// being written rather than in documentation somebody would have to go and
/// find while the buffer is open in front of them.
const COMMIT_INSTRUCTIONS: &str = "\
# Write this buffer to commit it, or `:c!` to abandon an edited message.
# Lines starting with '#' are not part of the message.
";

type DiffRowIdentity = (String, String, usize);

fn diff_row_identity(text: &str, target: usize) -> Option<DiffRowIdentity> {
    let mut hunk = String::new();
    let mut occurrence = 0usize;
    let lines = text.lines().collect::<Vec<_>>();
    let line = *lines.get(target)?;
    for candidate in lines.iter().take(target + 1) {
        if candidate.starts_with("@@") {
            hunk = (*candidate).to_owned();
            occurrence = 0;
        }
        if *candidate == line {
            occurrence += 1;
        }
    }
    Some((hunk, line.to_owned(), occurrence))
}

fn diff_row_for_identity(text: &str, identity: &DiffRowIdentity) -> Option<usize> {
    let (wanted_hunk, wanted_line, wanted_occurrence) = identity;
    let mut hunk = String::new();
    let mut occurrence = 0usize;
    for (row, line) in text.lines().enumerate() {
        if line.starts_with("@@") {
            hunk = line.to_owned();
        }
        if hunk == *wanted_hunk && line == wanted_line {
            occurrence += 1;
            if occurrence == *wanted_occurrence {
                return Some(row);
            }
        }
    }
    None
}

/// The message a commit buffer holds, with its comments and surrounding blank
/// lines removed.
///
/// Comment stripping matches what Git does after an editor session, which is
/// also why a line of the message itself cannot begin with `#`.
fn commit_message_body(text: &str) -> String {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Register the unnamed macro is recorded into.
///
/// Named registers are addressed by the key that names them, so the default
/// one needs a register no key would reach by accident: `@` is the register
/// Helix and Vim already spell macros with.
const DEFAULT_MACRO_REGISTER: char = '@';

/// Work admitted by one top-level macro invocation, including raw events,
/// counted command repetitions, text characters, and nested macros.
const MAX_MACRO_REPLAY_WORK: usize = 10_000;

/// Work returned to the host as one cooperative macro-replay slice.
const MACRO_REPLAY_BATCH_INPUTS: usize = 128;

/// Largest grammar-level range count allowed to execute as one action. Range
/// intents carry stateful semantics that cannot always be split into repeated
/// count-one commands, so larger counts are refused before they take effect.
const MAX_MACRO_REPLAY_ATOMIC_REPETITIONS: usize = MACRO_REPLAY_BATCH_INPUTS;

/// Defensive bound on distinct nested macro frames. Cycles are rejected
/// earlier with their register chain; this still bounds malformed state.
const MAX_MACRO_REPLAY_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
enum MacroReplayIdentity {
    Recorded(char),
    RepeatChange,
    Configured(crate::keymap::macros::Binding),
}
impl std::fmt::Display for MacroReplayIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Recorded(register) => write!(f, "{register}"),
            Self::RepeatChange => f.write_str("repeat-last-change"),
            Self::Configured(crate::keymap::macros::Binding::Named(name)) => write!(f, "{name}"),
            Self::Configured(crate::keymap::macros::Binding::Inline(_)) => {
                f.write_str("inline macro")
            }
        }
    }
}

#[derive(Clone, Debug)]
struct MacroReplayFrame {
    register: MacroReplayIdentity,
    inputs: Vec<InputEvent>,
    repetitions_remaining: usize,
    next_input: usize,
    prefix: Option<(Option<usize>, char)>,
}

#[derive(Clone, Debug)]
struct MacroReplayCommand {
    invocation: CommandInvocation,
    repetitions_remaining: usize,
    program_undo: Option<program_history::ProgramUndo>,
}

#[derive(Clone, Debug)]
enum MacroReplayAction {
    Input(InputEvent),
    Command(
        CommandInvocation,
        Option<program_history::ProgramUndo>,
        bool,
    ),
}

#[derive(Clone, Debug)]
struct MacroReplay {
    root_register: MacroReplayIdentity,
    frames: Vec<MacroReplayFrame>,
    commands: Vec<MacroReplayCommand>,
    remaining_work: usize,
    processed_work: usize,
    abort_reason: Option<String>,
    last_action_error: bool,
}

#[derive(Clone, Debug)]
struct PendingWorkspaceSearch {
    id: u64,
    pattern: String,
    mode: SearchMode,
    started_at: Instant,
    /// The directory an editor-mode search covers, kept with the request
    /// because the results buffer it opens has no directory of its own.
    /// `None` for a workspace search, which covers the project root.
    directory: Option<PathBuf>,
    /// The action that asked, whose echo the answer may take over.
    action: Option<u64>,
}

/// Clean special buffers retained across pane switches. A working set this
/// size covers the generated views a task moves between — help, the explorer,
/// Git views, workspace results — so back/forward navigation reaches all of
/// them, while still keeping the buffer picker from accumulating every
/// generated view a session ever opened.
const SPECIAL_BUFFER_RETENTION_LIMIT: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceSwitchTarget {
    UserSelector(PathBuf),
    Selected(crate::workspace::WorkspaceSelection),
    Previous,
}

/// A typed switch target together with the editor directory in which any user
/// selector was entered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceSwitchRequest {
    pub visit: Option<DestinationVisit>,
    pub running_only: bool,
    pub target: WorkspaceSwitchTarget,
    pub working_directory: PathBuf,
    /// The destination's working directory becomes `working_directory` once
    /// attached, as `:cd` promises.
    pub arrive_in_working_directory: bool,
}

/// An ide editor asking to be replaced by one rooted in another workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceRelaunchRequest {
    pub root: PathBuf,
    pub directory: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DestinationVisit {
    pub incarnation: String,
    pub destination: OpenDestination,
}

/// What an editor-level exit means to a persistent session host.
///
/// Standalone mode only reads [`App::should_quit`]. A persistent host also
/// needs the intent: `:detach` leaves its state alive, while an ordinary quit
/// asks the host itself to end after its lifecycle guards pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PersistentExitRequest {
    Detach,
    Quit { force: bool },
    QuitTerminatingTerminals,
}

pub struct App {
    pub config: Config,
    /// Last successfully loaded or settings-written configuration. Runtime
    /// state stays separate so restart-required settings remain truthful.
    persisted_config: Config,
    pub theme: Theme,
    pub(crate) inactive_theme: Option<Theme>,
    pub theme_name: String,
    /// The exact YAML document settings writes patch. Set only by the config
    /// loader, and injectable through `note_loaded_config` for isolated tests.
    config_path: Option<PathBuf>,
    /// Where `:write-config` writes when it is given no path: the per-user
    /// configuration file, even when `--config` loaded another. `None` under
    /// `cfg(test)` so unit tests cannot reach the person's own configuration;
    /// an integration test that runs the command must point it at temporary
    /// storage.
    pub default_config_target: Option<PathBuf>,
    /// Whether a file has ever been read from [`Self::config_path`] in this
    /// session. It separates the two things an absent file can mean to a
    /// reload: a configuration that was deleted, which must not silently reset
    /// a running editor, and one that was never there, where reloading a file
    /// created since startup is exactly what someone is asking for.
    config_file_read: bool,
    pub buffers: Vec<Buffer>,
    /// Current syntax trees, indexed alongside `buffers`. `None` means the
    /// buffer has no known language, its parse failed, or its tree is held by
    /// `stale_syntax` while a background parse is pending.
    pub syntax: Vec<Option<DocumentSyntax>>,
    /// Semantic colour spans for generated pages, keyed by their stable
    /// buffer arena slot. These are independent of parsed document syntax and
    /// leave the underlying searchable buffer text unchanged.
    generated_highlights: HashMap<usize, Vec<Span>>,
    pub(crate) generated_highlights_revision: u64,
    /// Last visible syntax query per pane. Snapshot preparation can reuse it
    /// when only selection or cursor presentation changed.
    pub(crate) visible_highlights: RefCell<HashMap<usize, crate::snapshot::VisibleHighlightCache>>,
    /// At most one owned snapshot per visible document pane. Keys are checked
    /// against presentation inputs before reusing a pane on the next frame.
    pub(crate) visible_pane_snapshots: RefCell<HashMap<usize, crate::snapshot::CachedPaneSnapshot>>,
    #[cfg(test)]
    pub(crate) visible_pane_rebuilds: std::cell::Cell<usize>,
    markdown_positions: HashMap<usize, crate::markdown::PositionMap>,
    /// The source revision each rendered page was last rendered from, so a
    /// page reached again without an edit in between is not rendered again.
    markdown_rendered_from: HashMap<usize, u64>,
    /// Stale trees retain translated highlighting but expose no structural
    /// query while their replacement is being parsed.
    stale_syntax: HashMap<usize, StaleSyntax>,
    syntax_worker: Option<SyntaxHandle>,
    /// Explicitly deferred even before the production worker is attached.
    defer_syntax: bool,
    pending_syntax: HashMap<usize, ParseRequest>,
    failed_syntax: HashMap<usize, String>,
    next_syntax_generation: u64,
    pub registry: Arc<Registry>,
    /// Every terminal this editor owns, live or finished.
    ///
    /// Held beside the buffers rather than among them: a session outlives the
    /// pane that showed it, so closing a split or opening a file leaves the
    /// child running and reachable from the terminal list.
    pub terminals: TerminalSessions,
    /// Terminals in the order their panes last took focus, most recent last,
    /// so a send from a document pane has an answer when no single terminal
    /// is on screen. Exited sessions stay listed; each reader decides whether
    /// one of those will do.
    focused_terminals: Vec<TerminalId>,
    pub panes: HashMap<usize, Pane>,
    pub layout: Layout,
    floating: floating::FloatingPanes,
    /// The agent review and whichever arrangement of panes isn't visible.
    review: arrangements::AgentReview,
    placement_preview: Option<pane_move::PlacementPreview>,
    pub active_pane: usize,
    /// Sidebar focus is independent of the ordinary pane layout.
    pub directory_tree: crate::directory_tree::DirectoryTree,
    directory_tree_previous_mode: Mode,
    directory_tree_previous_binding_mode: Option<String>,
    directory_tree_geometry: Option<(Rect, Rect)>,
    /// The tree entry the last left press landed on, and when. A second
    /// press on the same entry soon enough opens it as Enter does.
    directory_tree_click: Option<(
        PathBuf,
        Instant,
        PointerButton,
        crate::keymap::pointer_actions::Bindings,
    )>,
    /// The pane temporarily presented across the complete editor area by
    /// one of the Zen commands or `:fullscreen`, if any is active.
    maximized: Option<MaximizedPane>,
    /// Live side-by-side comparisons. A pane and a buffer belong to at most
    /// one of these, so a session is identified by either.
    pub diffs: Vec<DiffSession>,
    /// The buffer `:diff-this` armed, waiting for a second one to compare it
    /// with. Cleared when the pairing happens, when the same buffer arms
    /// again, or when the buffer goes away.
    pending_diff: Option<usize>,
    pub mode: Mode,
    binding_mode: Option<binding_modes::ActiveMode>,
    /// The reversible overwrite trail owned by a live Replace-mode edit.
    replace_session: Option<ReplaceSession>,
    /// The live Insert session `a` opened. Escape then steps each caret back
    /// onto the last inserted character, as Helix does, instead of leaving it
    /// on the character after the insertion.
    append_insert: Option<AppendInsert>,
    counted_insert: Option<counted_insert::Session>,
    /// The active pane's Visual-block rectangle, while a block mode owns it.
    visual_block: Option<visual_block::BlockState>,
    /// A motion is running against the rectangle's corner alone.
    block_motion: bool,
    last_paste: Option<editing::LastPaste>,
    last_undo: Option<search_history::LastUndo>,
    /// An Insert or Replace session whose end has not set `gi`'s mark yet.
    insert_mark_pending: bool,
    /// Replication owed to a block's other rows when Insert ends.
    block_insert: Option<visual_block::BlockInsert>,
    counted_insert_replay: Option<counted_insert::ReplayBudget>,
    /// A freshly converted empty Markdown item can lose its alignment in one
    /// further Backspace, including when no earlier sibling identifies it.
    list_alignments: Vec<editing::ListAlignment>,
    pub command: String,
    pub command_cursor: usize,
    pub command_selection: usize,
    /// The command chosen by moving through the palette, with the text it
    /// was chosen for. Palette rows depend on the view, so one can move or
    /// vanish while the palette is open; the selection follows the command
    /// rather than its row. See [`App::selected_command_row`].
    command_selection_anchor: Option<(String, CommandId)>,
    pub prompt_kind: PromptKind,
    directory_tree_prompt_target: Option<PathBuf>,
    directory_tree_delete: Option<FsPlan>,
    directory_tree_legend: std::cell::RefCell<Option<directory_tree::TreeLegendCache>>,
    pub(crate) directory_tree_jump_paths: Vec<PathBuf>,
    pub(crate) directory_tree_destination: Option<directory_tree::TreeDestination>,
    /// Static native input feedback; rejected text never enters presentation.
    prompt_input_error: Option<&'static str>,
    /// The binary file waiting for a program to open it, set while
    /// `PromptKind::ExternalProgram` is collecting one.
    pub external_target: Option<PathBuf>,
    pending_external_opens: Vec<external_opening::Pending>,
    /// Allow the local graphical frontend to present read-only media buffers.
    pub native_media: bool,
    pub(crate) document_previews: HashMap<usize, crate::document_preview::DocumentPreview>,
    preview_generation: u64,
    pub media_requests: std::collections::VecDeque<crate::media::ViewRequest>,
    media_views: media_views::MediaViews,
    /// Programs previously chosen for binary files and their persisted default.
    pub programs: ProgramCache,
    /// The mode the command palette was opened from.
    ///
    /// The palette leaves the editor in Normal mode whatever it was opened
    /// from, so a command that needs to describe where the reader came from
    /// has to be told; nothing else can recover it.
    prompt_origin_mode: Mode,
    prompt_origin_binding_mode: Option<String>,
    /// What cancelling the prompt collapses. Held only while one is open.
    prompt_selection: Option<prompt_cancel::PromptSelection>,
    prompt_revision: u64,
    pub picker: Option<FilePicker>,
    /// The project finder's merged name/content coordinator. Directory-scoped
    /// pickers leave this absent and remain files-only.
    pub finder: Option<ResourceFinder>,
    finder_content_scan: Option<FinderContentScan>,
    /// The counts the picker and finder headers show, held still between
    /// refreshes. See [`App::pace_picker_progress`].
    picker_progress: Option<PickerProgress>,
    /// The ranked answer the reader has not been shown yet, and when the
    /// rows they are reading last changed. See
    /// [`App::publish_paced_picker_rows`].
    held_rank: Option<FilePickerEvent>,
    picker_rows_published: Option<Instant>,
    /// When a content query that has outgrown its corpus may re-scan for it.
    /// See [`App::restart_content_scan_if_needed`].
    content_rescan_due: Option<Instant>,
    /// Live sources are rebuilt when the finder corpus changes, not for each
    /// content-query keystroke. Restarting a query clones this shared table in
    /// constant time and resets only the bounded scan cursor.
    finder_content_sources: Arc<[FinderContentSource]>,
    finder_content_suppressed_paths: Arc<HashSet<PathBuf>>,
    /// Terminals whose output the finder has not read yet. Output marks a
    /// terminal here and nothing more; the event loop decides when the finder
    /// is allowed to look, so a running child cannot rebuild the list on every
    /// chunk it writes.
    finder_dirty_terminals: HashSet<TerminalId>,
    /// How much of each terminal the finder has already read. Absent means
    /// nothing has been read and the next pass takes the whole session.
    finder_terminal_marks: HashMap<TerminalId, TerminalContentMark>,
    file_scanner: Option<FileScanner>,
    next_file_scan_id: u64,
    workspace_search: Option<WorkspaceSearchService>,
    next_workspace_search_id: u64,
    pending_workspace_search: Option<PendingWorkspaceSearch>,
    /// A filesystem plan waiting for a separate, explicit confirmation.
    pub fs_confirmation: Option<FsConfirmation>,
    confirmation_revision: u64,
    /// A directory buffer whose unsaved edits are about to be discarded, and
    /// where it should go afterwards: `None` re-reads the same directory,
    /// `Some(path)` resumes a navigation the edits were blocking.
    directory_reload_confirmation: Option<DirectoryReloadConfirmation>,
    file_reload_confirmation: Option<FileReloadConfirmation>,
    /// Symbols, references, diagnostics, and code actions, which are all the
    /// same list-and-filter interaction.
    pub list: Option<ListPicker>,
    /// Contextual actions for the selected row of the buffer picker.
    pub buffer_action_menu: Option<BufferActionMenu>,
    /// Registry-backed actions for the row or buffer under the editor caret.
    context_action_menu: Option<ContextActionMenu>,
    /// Contextual actions for a remembered external program.
    pub program_action_menu: Option<ProgramActionMenu>,
    /// The active buffer's absolute path, shown by `:path`.
    path_popup: Option<PathPopup>,
    /// The `Tab`-opened copy-target menu nested inside the `:path` popup.
    path_action_menu: Option<PathActionMenu>,
    /// An editable buffer whose unsaved text will be reset after a separate Enter.
    list_close: Option<list_close::CloseTarget>,
    buffer_discard_confirmation: Option<usize>,
    /// Repository-relative paths whose uncommitted changes will be thrown
    /// away after a separate Enter. The one confirmation in the editor that
    /// guards something no history can return.
    git_discard_confirmation: Option<GitDiscardConfirmation>,
    /// Retired buffer identities. Buffer indices are durable within an editor
    /// process because panes, jumps, and asynchronous LSP responses carry
    /// them, so closure tombstones an identity instead of shifting the arena.
    closed_buffers: HashSet<usize>,
    /// Live special buffers from least to most recently active.
    ///
    /// Dirty and visible buffers may temporarily exceed the clean retention
    /// limit: neither can be discarded safely merely because another special
    /// buffer was opened.
    special_buffer_recency: Vec<usize>,
    /// The next buffer id `sync_word_index` has not yet indexed. Buffer ids
    /// are append-only and never reused, so a monotonic cursor checked once
    /// per frame is enough to index every newly opened buffer exactly once
    /// without a hook at every `self.buffers.push` call site.
    word_index_next_buffer: usize,
    /// Startup positions for buffers that have not yet been activated.
    ///
    /// Positions stay one-based until activation so they can be clamped
    /// against the then-current Unicode text without retaining byte offsets.
    launch_positions: HashMap<usize, LaunchPosition>,
    pub completion: Option<CompletionState>,
    pub signature: Option<SignatureState>,
    pub hover: Option<HoverState>,
    pub diagnostics: DiagnosticStore,
    pub status: String,
    pub status_error: bool,
    /// Workspace-lifetime notifications. The persistent host owns `App`, so
    /// this history survives TUI detach/reattach but is never written to disk.
    notifications: NotificationCenter,
    /// Background application notifications rebuild retained documents once
    /// at the next presentation checkpoint, without an idle timer.
    notifications_refresh_pending: bool,
    /// Presentation-only action echo for the last interactive command.
    /// Notifications never replace it; the next interaction does.
    action_feedback: Option<ActionFeedback>,
    /// Why something did not open while a prompt covered the message line. It
    /// is shown as the prompt closes, and never later.
    reason_after_prompt: Option<ActionFeedback>,
    /// The last input was a repeat that would have accepted something, and the
    /// interaction line says so until the next one.
    refused_repeat: bool,
    /// The keys of a control binding typed so far (`control_input`).
    pending_control: Option<control_input::PendingControl>,
    /// Bumped whenever a control that reads keys is opened, so that a
    /// pending prefix never carries over to a new instance of the same kind
    /// (`control_input`).
    control_epoch: u64,
    /// The key being handled is one the system repeats.
    repeated_key: bool,
    /// Runs after each step of a control binding, for tests of what a step
    /// may open.
    #[cfg(test)]
    after_control_step: Option<fn(&mut App)>,
    /// The physical-input authority each plugin invocation was submitted
    /// with, for tests of which step of a binding may carry it.
    #[cfg(test)]
    plugin_submission_physical: Vec<bool>,
    workspace_startup: workspace_startup::WorkspaceStartup,
    /// Interactive action currently dispatching. Asynchronous requests retain
    /// this identity so their completion cannot rewrite a newer action echo.
    active_action_id: Option<u64>,
    /// Set only while dispatching an unmodified physical Enter. Native plugin
    /// handoffs may consume authority captured in this scope.
    plugin_physical_input: bool,
    /// The input being handled is a key the person pressed, neither repeated
    /// by the system nor replayed.
    fresh_key_input: bool,
    next_action_id: u64,
    /// When the person last acted in the editor.
    ///
    /// Automatic Git refresh waits for a short quiet period after this, so
    /// reconciliation does not move a projection cursor mid-navigation.
    last_interaction: Instant,
    /// Lazy grammar configurations already reported to the user, keyed by
    /// public language identity and canonical/injection-free variant.
    reported_registry_errors: HashSet<(LanguageId, bool)>,
    status_revision: u64,
    unavailable_revision: u64,
    pub should_quit: bool,
    persistent_exit_request: Option<PersistentExitRequest>,
    /// Directory handed to a cooperating shell wrapper after `:quit-here`.
    quit_directory: Option<PathBuf>,
    /// Whether the launcher supplied the channel needed to change its shell.
    quit_directory_handoff: bool,
    pub areas: HashMap<usize, Rect>,
    /// The open help window, holding the topic it was opened for.
    ///
    /// The topic is captured rather than derived at render time because the
    /// command palette has already returned to Normal mode by the time `:?`
    /// runs, and the reader asked for help about the view they were in.
    /// The directory used by `:cd`, relative file commands, and `Space E`.
    ///
    /// This is deliberately separate from `project_root`: changing where the
    /// explorer starts must not silently retarget language servers, the
    /// persistent session host, or global search.
    pub working_directory: PathBuf,
    /// Captured once so path expansion and hints agree throughout a session,
    /// and so tests can inject a disposable home without mutating the process
    /// environment shared by concurrently running tests.
    home_directory: Option<PathBuf>,
    /// Directory listings kept for path completion. Behind a cell because the
    /// palette computes its rows while drawing, from a shared editor, and
    /// re-reading a large directory once per frame is the cost this exists to
    /// avoid.
    path_listings: RefCell<DirectoryListings>,
    pub project_root: PathBuf,
    pub state_root: PathBuf,
    home_workspace: bool,
    #[cfg(any(unix, windows))]
    pub(crate) context_store_policy: Option<crate::workspace::context::storage::ContextStorePolicy>,
    #[cfg(windows)]
    pub(crate) context_store_location: Option<crate::workspace::context::storage::StorageLocation>,
    #[cfg(any(unix, windows))]
    private_context_buffers: RefCell<HashSet<usize>>,
    #[cfg(any(unix, windows))]
    /// Observed private inodes remain excluded after their store entry moves.
    /// `None` means the bounded inventory was exhausted, so scans fail closed.
    private_context_file_identities: RefCell<Option<HashSet<[u8; 24]>>>,
    #[cfg(any(unix, windows))]
    private_context_inventory: Rc<RefCell<context_privacy::ContextPrivacyInventory>>,
    /// Editor mode: a standalone session with no workspace. `project_root`
    /// then only names the launch directory, which relative paths are
    /// displayed against; nothing scoped to a project reads it, and
    /// `state_root` is never created. Every workspace-scoped service checks
    /// this instead.
    editor_mode: bool,
    /// Whether the editor process runs as root. Captured once at launch so
    /// confirmations that act on the filesystem can say so.
    running_as_root: bool,
    /// Resolved once from the configured OS-known-folder policy. Plugin state
    /// workers receive this captured boundary rather than re-reading ambient
    /// paths after the workspace owner starts.
    pub(crate) plugin_state_anchor: Option<PathBuf>,
    /// What Git says about the project and about each open file. Marks are
    /// derived here rather than asked for again on every edit.
    git: GitTracker,
    diff_worker: diff_work::Worker,
    /// Git-service bookkeeping and the typed rows behind generated Git views.
    git_state: GitWorkflowState,
    network: git_network::NetworkState,
    /// The branch a confirmed `D` would delete, and whether deleting it needs
    /// to be forced because its commits are not reachable from `HEAD`.
    git_branch_deletion: Option<BranchDeletionConfirmation>,
    /// A checkout or branch creation that needs exact-name authorization
    /// because a terminal child remains live in this workspace.
    git_branch_switch: Option<BranchSwitchConfirmation>,
    merge_ui: git_merges::MergeUi,
    /// The drift a refused pull reported, held while the reader decides
    /// whether to replay their commits on top of it.
    git_pull_rebase: Option<PullRebaseConfirmation>,
    /// The branch a new one would start from, held while its name is typed.
    git_branch_start: Option<BranchStart>,
    /// The typed path a confirmed `D` would remove from the worktree list.
    /// Never reconstructed from the lossy row text.
    git_worktree_removal: Option<WorktreeRemovalConfirmation>,
    #[cfg(unix)]
    pending_worktree_removal: Option<PendingWorktreeRemovalCheck>,
    /// A confirmed removal partway through taking its session down with it.
    #[cfg(unix)]
    worktree_teardown: Option<WorktreeTeardown>,
    #[cfg(windows)]
    native_worktree_teardown: Option<NativeWorktreeTeardown>,
    #[cfg(windows)]
    pending_native_worktree_review: Option<PendingNativeWorktreeReview>,
    #[cfg(unix)]
    worktree_removal_generation: u64,
    #[cfg(windows)]
    native_worktree_removal_generation: u64,
    /// The action that hears what becomes of the worktree removal in progress.
    /// Its steps wait for the session service and for Git in turn.
    #[cfg(any(unix, windows))]
    worktree_removal_action: Option<u64>,
    /// The latest request to change a session and the action that asked.
    #[cfg(any(unix, windows))]
    session_request: Option<(u64, u64)>,
    git_worktree_start: Option<String>,
    git_worktree_new_branch: Option<String>,
    git_worktree_upstream: Option<String>,
    git_stash_confirmation: Option<GitStashConfirmation>,
    session_navigation: workspace_workflows::SessionNavigationState,
    destination_recency: Vec<OpenDestination>,
    navigator_selection_lost: bool,
    parent_wait_buffers: HashMap<usize, usize>,
    parent_wait_actions: Vec<(usize, bool)>,
    parent_wait_origins: HashMap<usize, (usize, TerminalId)>,
    workspace_switch: Option<WorkspaceSwitchRequest>,
    workspace_relaunch: Option<WorkspaceRelaunchRequest>,
    /// A persistent session can keep owning its buffers after a TUI detaches or
    /// switches roots. Standalone mode leaves this false because replacing its
    /// process would otherwise lose that text.
    persistent_session: bool,
    #[cfg(windows)]
    current_native_publication: Option<crate::workspace::WorkspaceSelection>,
    #[cfg(any(unix, windows))]
    workspace_rows: Vec<WorkspaceRow>,
    /// This workspace's own session number, retained for the owned snapshot.
    ///
    /// Held separately from `workspace_rows` because attached clients still
    /// receive the version-29 wire field. Both ultimately read the same
    /// per-user catalog.
    pub workspace_number: Option<u8>,
    #[cfg(any(unix, windows))]
    workspace_generation: u64,
    #[cfg(any(unix, windows))]
    next_workspace_status_poll: Instant,
    #[cfg(any(unix, windows))]
    workspace_preview_generation: u64,
    #[cfg(any(unix, windows))]
    workspace_preview_target: Option<crate::workspace::WorkspaceSelection>,
    #[cfg(any(unix, windows))]
    workspace_previews:
        HashMap<crate::workspace::WorkspaceSelection, Result<SessionPreview, String>>,
    #[cfg(any(unix, windows))]
    workspace_pending_selection: Option<(u64, crate::workspace::WorkspaceSelection)>,
    #[cfg(any(unix, windows))]
    workspace_pending_forget: Option<(u64, crate::workspace::WorkspaceSelection)>,
    #[cfg(any(unix, windows))]
    workspace_pending_selector: Option<u64>,
    #[cfg(windows)]
    workspace_pending_clean: Option<u64>,
    #[cfg(any(unix, windows))]
    session_rename_target: Option<crate::workspace::WorkspaceSelection>,
    /// The terminal a pending rename prompt names. Renaming is reached from
    /// the terminal list, which does not attach the terminal it acts on, so
    /// the prompt cannot read its subject from the active pane.
    terminal_rename_target: Option<TerminalId>,
    #[cfg(any(unix, windows))]
    session_number_target: Option<crate::workspace::WorkspaceSelection>,
    /// The session-manager row restored after its Renumber prompt closes.
    #[cfg(any(unix, windows))]
    session_manager_return_target: Option<crate::workspace::WorkspaceSelection>,
    #[cfg(windows)]
    session_manager_selection_lost: bool,
    session_action_menu: Option<SessionActionMenu>,
    terminal_action_menu: Option<TerminalActionMenu>,
    /// The buffer a commit message was opened over, returned to once the
    /// commit is made. Writing a message is a detour, and a detour should end
    /// where it started rather than wherever closing a buffer happens to land.
    commit_origin: Option<usize>,
    ports: HostPorts,
    registers: HashMap<char, Register>,
    selected_register: char,
    step_extend: Option<bool>,
    step_exclusive: bool,
    last_character_find: Option<search_history::CharacterFind>,
    macros: HashMap<char, Vec<InputEvent>>,
    recording_macro: Option<char>,
    last_recorded_macro: Option<char>,
    last_replayed_macro: Option<char>,
    /// Recorded events whose key sequence has not resolved yet.
    ///
    /// The sequence that stops a recording is itself typed while recording is
    /// still on, so its keys arrive here first and are dropped rather than
    /// appended once the recording ends. Everything else joins the macro the
    /// moment its sequence completes, in the order it arrived.
    macro_staging: Vec<InputEvent>,
    macro_replay: Option<MacroReplay>,
    macro_replay_generation: u64,
    last_change: Option<Arc<repeat_change::Change>>,
    last_change_command: Option<Arc<repeat_change::Change>>,
    change_unit: Option<repeat_change::ChangeUnit>,
    capturing_change_input: bool,
    change_register_prefix: Option<char>,
    repeat_undo: Option<Vec<usize>>,
    /// Bounded composed-program repetitions already charged to the replay budget.
    atomic_program_replay: bool,
    program_undo: Option<program_history::ProgramUndo>,
    executing_program: bool,
    /// Last successfully invoked command reached through the effective leader
    /// namespace. The semantic invocation is replayed against current state;
    /// window-prefix aliases never enter this history.
    /// Live `goto-word` jump labels, painted over the active pane until two
    /// keystrokes name one or a stray key spends them.
    pub jump: Option<JumpLabels>,
    /// Temporary mode entry authored by the default line/paragraph programs.
    /// Holds the editing role and named binding identity to restore when the
    /// gesture ends. Whole-line extent lives independently on the selection.
    line_select: Option<binding_modes::TemporaryMode>,
    command_mode: Option<binding_modes::OneCommandMode>,
    submode_return: Option<binding_modes::TemporaryMode>,
    carried_prefix_owner: Option<binding_modes::TemporaryMode>,
    selection_action_depth: usize,
    selection_history_epoch: u64,
    /// Selection history of each terminal's review, which belongs to the
    /// terminal rather than to the pane showing it.
    terminal_selection_history: BTreeMap<TerminalId, selection_history::History>,
    selection_drag_origin: Option<selection_history::Origin>,
    selection_prompt_origin: Option<selection_history::PromptOrigin>,
    pub(crate) pipe: pipe::State,
    pub(crate) plugins: plugin_workflows::Plugins,
    keymap: Arc<Keymap>,
    describe_key: Option<action_discovery::Capture>,
    described_binding: Option<String>,
    discovery_buffer: Option<usize>,
    /// Precompiled variants indexed by `editor.fast_pane_keys` when the
    /// optional key-remapping section exists.
    configured_keymaps: Option<[Arc<Keymap>; 2]>,
    keymap_compilation: (KeymapConfiguration, ConfiguredKeymaps),
    grammar: ActiveGrammar,
    /// Cursor and scroll state per directory, keyed by path rather than by
    /// buffer: one explorer buffer now stands for every directory a pane has
    /// visited, so the buffer cannot say which view belongs to which listing.
    directory_views: HashMap<PathBuf, DirectoryView>,
    search: SearchQuery,
    cursor_search_backward: bool,
    prompt_continuation: Option<prompt_continuation::PromptContinuation>,
    /// The preview of an accepted search prompt, until its search has run.
    accepted_search_preview: Option<search_preview::SearchPreview>,
    search_selection: Option<SearchSelectionPresentation>,
    /// Set by an action that finished without an error but also without the
    /// result a bound sequence would build on, such as `search-next` finding
    /// nothing. The rest of the sequence is skipped rather than run against a
    /// selection the step never chose.
    sequence_halted: bool,
    /// What an open `s` or `/` prompt would select if accepted now.
    search_preview: Option<search_preview::SearchPreview>,
    next_pane: usize,
    /// Monotonic pane-history clock used to resolve directional focus when
    /// several panes share the requested edge.
    pane_history_clock: u64,
    /// Creation order is kept separately because a pane that has never been
    /// active still needs a deterministic recency rank.
    pane_opened_at: HashMap<usize, u64>,
    pane_activated_at: HashMap<usize, u64>,
    /// The pane focus occupied immediately before `active_pane`.
    ///
    /// Activation ranks answer spatial tie-breaks, but cannot distinguish a
    /// closed immediate predecessor from an older surviving pane. Pane swap
    /// needs that distinction so it can refuse rather than silently fall back.
    previously_focused_pane: Option<usize>,
    lsp_trust: Option<crate::lsp_trust::TrustStore>,
    lsp_trust_error: Option<String>,
    pub(crate) context_ui: context_access::ContextUi,
    lsp_workspace_allowed: bool,
    lsp_servers: HashMap<ServerId, ServerState>,
    lsp_documents: HashMap<usize, DocumentState>,
    /// The server root each language's documents in one directory use, kept
    /// because finding it reads the filesystem. Cleared when configuration
    /// is reloaded and when servers are restarted, the two moments a reader
    /// expects a new marker file or a changed `roots` to take effect.
    lsp_roots: RefCell<HashMap<(String, PathBuf), PathBuf>>,
    lsp_requests: HashMap<u64, TrackedRequest>,
    /// Protocol replies that must not be lost when the manager queue is
    /// briefly full. Retried from the frame lifecycle and before new work.
    pending_lsp_replies: VecDeque<LspCommand>,
    /// What each row of `list` stands for, indexed by `PickerItem::index`.
    list_actions: Vec<ListAction>,
    /// Which registry-backed settings surface owns the shared list picker.
    settings_view: Option<SettingsView>,
    indentation_prompt_scope: Option<crate::indentation::Scope>,
    indentation_prompt_hint: Option<String>,
    settings_origin_buffer: Option<usize>,
    pane_resize: Option<pane_resize::ResizePreview>,
    pointer_drag: Option<PointerDrag>,
    /// A consumed Alt-left press owns its trailing reports even after cancellation.
    pane_pointer_owned: bool,
    pane_pointer_button: Option<PointerButton>,
    /// The release and drags of a link click remain editor-owned even when
    /// navigation opens a popup or changes the pane underneath the pointer.
    pointer_link_pressed: Option<PointerButton>,
    pointer_autoscroll: Option<mouse_autoscroll::Autoscroll>,
    /// Code actions backing a code-action picker.
    lsp_actions: Vec<ActionEntry>,
    /// The buffer revision against which the visible code actions were
    /// computed. A chosen action must not edit text that has since changed.
    lsp_action_source: Option<ActionSource>,
    tutorial: Option<TutorialState>,
    next_lsp_token: u64,
    next_completion_session: u64,
}

impl App {
    pub fn file_monitor_requests(&self) -> Vec<FileObservationRequest> {
        self.buffers
            .iter()
            .enumerate()
            .filter(|(buffer, _)| !self.closed_buffers.contains(buffer))
            .filter_map(|(buffer, value)| value.file_observation_request(buffer))
            .collect()
    }

    pub(crate) fn apply_file_observation(&mut self, event: FileObservationEvent) {
        if event.buffer >= self.buffers.len()
            || self.closed_buffers.contains(&event.buffer)
            || self.document_mutation_pending(event.buffer)
        {
            return;
        }
        let result = self.buffers[event.buffer].apply_file_observation(&event);
        if !matches!(result, ObservationApply::Stale { .. }) {
            self.note_context_buffer_acceptance(event.buffer);
        }
        if !matches!(result, ObservationApply::Stale { notify: true }) {
            return;
        }
        let shown = event
            .path
            .strip_prefix(&self.project_root)
            .unwrap_or(&event.path)
            .display();
        let explorer = self.buffers[event.buffer].is_directory();
        let body = match &event.observation {
            FileObservation::Text { .. } => {
                format!(
                    "{shown} changed on disk · {} compares · {} reloads",
                    self.key_text(crate::key_spelling::actionable::COMPARE_DISK),
                    self.key_text(crate::key_spelling::actionable::RELOAD)
                )
            }
            FileObservation::Directory { .. } => {
                format!(
                    "{shown} no longer lists what the explorer shows · {} refreshes it",
                    self.key_text(crate::key_spelling::actionable::RELOAD)
                )
            }
            FileObservation::Deleted if explorer => {
                format!("{shown} was removed on disk · the explorer kept its listing")
            }
            FileObservation::Deleted => {
                format!("{shown} was deleted on disk · saving recreates it")
            }
            FileObservation::Binary { .. } => {
                format!("{shown} became binary on disk · Runyte kept the text buffer")
            }
            FileObservation::Unreadable { message } => {
                format!("{shown} cannot be read from disk ({message}) · Runyte kept the buffer")
            }
        };
        self.push_notification(NotificationDraft::new(
            NotificationSeverity::Warning,
            "Files",
            "External file change",
            body,
        ));
        if self.finder.is_some() {
            self.rebuild_resource_finder();
        }
    }

    /// The executable edition that owns this editor state.
    pub fn edition(&self) -> crate::cli::Edition {
        self.ports.edition
    }

    pub fn new(config: Config, file: Option<PathBuf>) -> Result<Self> {
        Self::new_with_targets(config, file.into_iter().map(LaunchTarget::new).collect())
    }

    /// Builds editor state with every requested startup file already open.
    pub fn new_with_targets(mut config: Config, targets: Vec<LaunchTarget>) -> Result<Self> {
        config.startup_safety = Some(crate::workspace_state::StartupSafety::for_startup(
            config.startup_safety.take(),
            || {
                [config::default_config_root(), external_open::cache_root()]
                    .into_iter()
                    .flatten()
                    .collect()
            },
        ));
        let _startup_safety =
            crate::workspace_state::StartupSafety::close_on_exit(config.startup_safety.as_ref());
        let launch_directory = std::env::current_dir()?;
        let project_root = Self::discover_startup_workspace(
            &config,
            &launch_directory,
            user_home_directory().as_deref(),
        )?;
        Self::new_in_project_with_targets(config, targets, project_root)
    }

    fn discover_startup_workspace(
        config: &Config,
        launch_directory: &Path,
        home: Option<&Path>,
    ) -> Result<PathBuf> {
        let safety = crate::workspace_state::StartupSafety::for_startup(
            config.startup_safety.clone(),
            Vec::new,
        );
        let project_root = project_root::discover_with_home_safety(
            launch_directory,
            &config.workspace.state,
            &safety,
        )?
        .map(|workspace| workspace.root)
        .ok_or_else(|| {
            anyhow::anyhow!(
                project_root::WorkspaceRequirement::new(
                    if config.mode() == crate::config::RunMode::Mux {
                        project_root::WorkspaceMode::Mux
                    } else {
                        project_root::WorkspaceMode::Ide
                    },
                    false
                )
                .refusal(launch_directory, None, home)
            )
        })?;
        Ok(project_root)
    }

    /// Builds editor state after startup has discovered or explicitly
    /// confirmed the directory that owns project-scoped runtime data.
    pub fn new_in_project(
        config: Config,
        file: Option<PathBuf>,
        project_root: impl AsRef<Path>,
    ) -> Result<Self> {
        Self::new_in_project_with_targets(
            config,
            file.into_iter().map(LaunchTarget::new).collect(),
            project_root,
        )
    }

    /// Builds editor state with multiple launch targets after project
    /// discovery has completed.
    pub fn new_in_project_with_targets(
        config: Config,
        targets: Vec<LaunchTarget>,
        project_root: impl AsRef<Path>,
    ) -> Result<Self> {
        let mut startup = StartupTrace::new();
        Self::new_in_project_with_targets_and_trace(config, targets, project_root, &mut startup)
    }

    /// Builds editor state while recording optional startup milestones.
    pub fn new_in_project_with_trace(
        config: Config,
        file: Option<PathBuf>,
        project_root: impl AsRef<Path>,
        startup: &mut StartupTrace,
    ) -> Result<Self> {
        Self::new_in_project_with_targets_and_trace(
            config,
            file.into_iter().map(LaunchTarget::new).collect(),
            project_root,
            startup,
        )
    }

    /// Builds editor state for all startup targets while recording optional
    /// milestones. Every open is attempted before this function returns, so
    /// callers can enter the terminal only after launch failures are known.
    pub fn new_in_project_with_targets_and_trace(
        config: Config,
        targets: Vec<LaunchTarget>,
        project_root: impl AsRef<Path>,
        startup: &mut StartupTrace,
    ) -> Result<Self> {
        let _startup_safety =
            crate::workspace_state::StartupSafety::close_on_exit(config.startup_safety.as_ref());
        let project_root = project_root.as_ref().canonicalize()?;
        Self::new_with_boundaries(
            config,
            targets,
            project_root,
            startup,
            std::env::current_dir()?,
            ProgramCache::load(external_open::cache_root()),
            HostPorts::live(crate::cli::Environment::default()),
            false,
            false,
        )
    }

    /// Editor mode: standalone, with no workspace. `launch_directory`
    /// only anchors displayed relative paths; its state directory is neither
    /// validated nor created, because nothing will be written there.
    pub fn new_editor_with_deferred_syntax(
        config: Config,
        targets: Vec<LaunchTarget>,
        launch_directory: impl AsRef<Path>,
        startup: &mut StartupTrace,
    ) -> Result<Self> {
        Self::new_editor_with_frontend(
            config,
            targets,
            launch_directory,
            startup,
            crate::cli::Environment::default(),
        )
    }

    pub(crate) fn new_editor_with_frontend(
        config: Config,
        targets: Vec<LaunchTarget>,
        launch_directory: impl AsRef<Path>,
        startup: &mut StartupTrace,
        environment: crate::cli::Environment,
    ) -> Result<Self> {
        let _startup_safety =
            crate::workspace_state::StartupSafety::close_on_exit(config.startup_safety.as_ref());
        Self::new_with_boundaries(
            config,
            targets,
            launch_directory.as_ref().canonicalize()?,
            startup,
            std::env::current_dir()?,
            ProgramCache::load(external_open::cache_root()),
            HostPorts::live(environment),
            true,
            true,
        )
    }

    /// Production startup loads text without awaiting any initial syntax tree.
    pub fn new_in_project_with_deferred_syntax(
        config: Config,
        targets: Vec<LaunchTarget>,
        project_root: impl AsRef<Path>,
        startup: &mut StartupTrace,
    ) -> Result<Self> {
        Self::new_in_project_with_frontend(
            config,
            targets,
            project_root,
            startup,
            crate::cli::Environment::default(),
        )
    }

    pub(crate) fn new_in_project_with_frontend(
        config: Config,
        targets: Vec<LaunchTarget>,
        project_root: impl AsRef<Path>,
        startup: &mut StartupTrace,
        environment: crate::cli::Environment,
    ) -> Result<Self> {
        let _startup_safety =
            crate::workspace_state::StartupSafety::close_on_exit(config.startup_safety.as_ref());
        Self::new_with_boundaries(
            config,
            targets,
            project_root.as_ref().canonicalize()?,
            startup,
            std::env::current_dir()?,
            ProgramCache::load(external_open::cache_root()),
            HostPorts::live(environment),
            true,
            false,
        )
    }

    /// Deterministic construction seam for the public headless test facade.
    ///
    /// The caller owns an existing isolated root. No project discovery, user
    /// preference/cache lookup, or host clipboard implementation enters this
    /// path.
    pub(crate) fn new_in_isolated_project(
        project_root: impl AsRef<Path>,
        ports: HostPorts,
    ) -> Result<Self> {
        Self::new_in_isolated_project_with_syntax(project_root, ports, false)
    }

    pub(crate) fn new_in_isolated_project_with_syntax(
        project_root: impl AsRef<Path>,
        ports: HostPorts,
        defer_syntax: bool,
    ) -> Result<Self> {
        Self::new_configured_in_isolated_project(
            project_root,
            ports,
            defer_syntax,
            Config::default(),
        )
    }

    pub(crate) fn new_configured_in_isolated_project(
        project_root: impl AsRef<Path>,
        ports: HostPorts,
        defer_syntax: bool,
        mut config: Config,
    ) -> Result<Self> {
        let project_root = project_root.as_ref().canonicalize()?;
        let mut startup = StartupTrace::new();
        config.startup_safety = Some(crate::test_support::fixture_startup_safety(&project_root));
        Self::new_with_boundaries(
            config,
            Vec::new(),
            project_root.clone(),
            &mut startup,
            project_root.clone(),
            ProgramCache::default(),
            ports,
            defer_syntax,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_boundaries(
        mut config: Config,
        targets: Vec<LaunchTarget>,
        project_root: PathBuf,
        startup: &mut StartupTrace,
        working_directory: PathBuf,
        programs: ProgramCache,
        ports: HostPorts,
        defer_syntax: bool,
        editor_mode: bool,
    ) -> Result<Self> {
        let _startup_safety =
            crate::workspace_state::StartupSafety::close_on_exit(config.startup_safety.as_ref());
        let (theme_name, theme) = config.startup_theme()?;
        startup.mark(StartupPhase::ThemeResolved);
        let captured = config.startup_safety.take();
        let safety = (!editor_mode).then(|| {
            crate::workspace_state::StartupSafety::for_startup(captured.clone(), || {
                [config::default_config_root(), external_open::cache_root()]
                    .into_iter()
                    .flatten()
                    .collect()
            })
        });
        let state_location = match safety.as_ref() {
            Some(safety) => project_root::resolve_state_location_with_safety(
                &project_root,
                &config.workspace.state,
                safety,
            )?,
            None => project_root::StateLocation::in_tree(&project_root, &config.workspace.state),
        };
        let home_workspace = safety
            .as_ref()
            .is_some_and(|safety| safety.is_home(&project_root))
            && project_root::exact_origin_with_safety(
                &project_root,
                &config.workspace.state,
                safety.as_deref().unwrap(),
            )? == project_root::WorkspaceOrigin::Home;
        // Capture the default context location and its provenance before the
        // startup reservation closes. A home VCS checkout qualifies too.
        #[cfg(any(unix, windows))]
        let context_store_policy = safety
            .as_ref()
            .and_then(|safety| safety.context_policy(&project_root));
        #[cfg(windows)]
        let context_store_location = safety.as_ref().and_then(|safety| safety.context_location());
        let state_root = state_location.as_path().to_owned();
        let plugin_state_anchor = state_location.plugin_anchor(
            crate::plugin::state::resolve_anchor(config.workspace.state_anchor)?,
        );
        if let Some(safety) = safety {
            let admission = safety.validate(&project_root, &state_location);
            safety.close();
            admission?;
        } else if let Some(captured) = captured {
            captured.close();
        }
        let registry = Arc::new(Registry::new());
        startup.mark(StartupPhase::LanguageRegistryReady);
        let OpenedLaunchTargets {
            buffers,
            syntax,
            launch_positions,
            binary_argument,
        } = open_launch_targets(
            targets,
            &working_directory,
            &registry,
            ListingView::from_config(&config.editor),
            startup,
            defer_syntax,
        )?;
        let registry_errors = registry.errors();
        let configured_help = ":? or <help-key> for help";
        let mut status = startup_status(&registry_errors, configured_help);
        let mut status_error = !registry_errors.is_empty();
        let startup_notification_error = !registry_errors.is_empty();
        let grammar = ActiveGrammar::new(config.editor.grammar);
        let initial_mode = grammar.preferred_mode().unwrap_or(Mode::Normal);
        let reported_registry_errors = registry_errors
            .iter()
            .map(|error| (error.language, error.plain))
            .collect();
        let mut panes = HashMap::new();
        panes.insert(0, Pane::new(0));
        let persisted_config = config.clone();
        let notification_limit = config.notifications.history_limit;
        let keymap_compilation = (
            KeymapConfiguration::from(&config),
            compile_configured_keymaps(&config),
        );
        let ConfiguredKeymaps {
            keymaps: configured_keymaps,
            errors: key_errors,
            advice: key_advice,
            rejected: key_rejection_count,
        } = keymap_compilation.1.clone();
        if !key_errors.is_empty() {
            // A leftover keybinds.d alone rejects no entry; the notification
            // says what it is.
            if key_rejection_count == 0 {
                status.push_str(" · key binding configuration reported");
            } else {
                status.push_str(&format!(
                    " · {}",
                    crate::keymap::configured::rejected_entries(key_rejection_count)
                ));
            }
            status_error = true;
        }
        let keymap = configured_keymaps
            .as_ref()
            .map(|maps| Arc::clone(&maps[usize::from(config.editor.fast_pane_keys)]))
            .unwrap_or_else(|| keymap_for(config.editor.fast_pane_keys));
        let keymap = Arc::new(
            keymap
                .with_indent_style(config.editor.indent)
                .with_indent_overrides(
                    !config.indentation.languages.is_empty()
                        || !config.indentation.files.is_empty(),
                ),
        );
        let live_help = crate::key_spelling::resolve_text(
            crate::key_spelling::actionable::STARTUP_HELP,
            &keymap,
        );
        status = status.replace(configured_help, &live_help);
        let startup_notification = startup_notification_error.then(|| status.clone());
        let inactive_theme = config
            .focus
            .inactive_theme
            .as_deref()
            .and_then(|name| config.resolve_theme(name).ok());
        let mut app = Self {
            inactive_theme,
            config,
            persisted_config,
            theme,
            theme_name,
            config_path: None,
            default_config_target: if cfg!(test) {
                None
            } else {
                crate::config::default_config_path()
            },
            config_file_read: false,
            buffers,
            syntax,
            generated_highlights: HashMap::new(),
            generated_highlights_revision: 0,
            visible_highlights: RefCell::new(HashMap::new()),
            visible_pane_snapshots: RefCell::new(HashMap::new()),
            #[cfg(test)]
            visible_pane_rebuilds: std::cell::Cell::new(0),
            markdown_positions: HashMap::new(),
            markdown_rendered_from: HashMap::new(),
            stale_syntax: HashMap::new(),
            syntax_worker: None,
            defer_syntax,
            pending_syntax: HashMap::new(),
            failed_syntax: HashMap::new(),
            next_syntax_generation: 1,
            registry,
            terminals: TerminalSessions::new(),
            focused_terminals: Vec::new(),
            panes,
            layout: Layout::Pane(0),
            floating: floating::FloatingPanes::default(),
            review: arrangements::AgentReview::default(),
            placement_preview: None,
            diffs: Vec::new(),
            pending_diff: None,
            active_pane: 0,
            directory_tree: crate::directory_tree::DirectoryTree::new(project_root.clone()),
            directory_tree_previous_mode: initial_mode,
            directory_tree_previous_binding_mode: None,
            directory_tree_geometry: None,
            directory_tree_click: None,
            maximized: None,
            mode: initial_mode,
            binding_mode: None,
            replace_session: None,
            append_insert: None,
            counted_insert: None,
            visual_block: None,
            block_motion: false,
            last_paste: None,
            last_undo: None,
            insert_mark_pending: false,
            block_insert: None,
            counted_insert_replay: None,
            list_alignments: Vec::new(),
            command: String::new(),
            command_cursor: 0,
            command_selection: 0,
            command_selection_anchor: None,
            prompt_kind: PromptKind::Command,
            directory_tree_prompt_target: None,
            directory_tree_delete: None,
            directory_tree_legend: Default::default(),
            directory_tree_jump_paths: Vec::new(),
            directory_tree_destination: None,
            prompt_input_error: None,
            picker: None,
            finder: None,
            finder_content_scan: None,
            picker_progress: None,
            held_rank: None,
            picker_rows_published: None,
            content_rescan_due: None,
            finder_content_sources: Arc::from([]),
            finder_content_suppressed_paths: Arc::new(HashSet::new()),
            finder_dirty_terminals: HashSet::new(),
            finder_terminal_marks: HashMap::new(),
            file_scanner: None,
            next_file_scan_id: 1,
            workspace_search: None,
            next_workspace_search_id: 1,
            pending_workspace_search: None,
            fs_confirmation: None,
            confirmation_revision: 0,
            directory_reload_confirmation: None,
            file_reload_confirmation: None,
            list: None,
            buffer_action_menu: None,
            context_action_menu: None,
            program_action_menu: None,
            path_popup: None,
            path_action_menu: None,
            list_close: None,
            buffer_discard_confirmation: None,
            git_discard_confirmation: None,
            closed_buffers: HashSet::new(),
            special_buffer_recency: Vec::new(),
            word_index_next_buffer: 0,
            launch_positions,
            completion: None,
            signature: None,
            hover: None,
            diagnostics: DiagnosticStore::default(),
            status,
            status_error,
            notifications: NotificationCenter::new(notification_limit),
            notifications_refresh_pending: false,
            action_feedback: None,
            reason_after_prompt: None,
            refused_repeat: false,
            pending_control: None,
            control_epoch: 0,
            repeated_key: false,
            #[cfg(test)]
            after_control_step: None,
            #[cfg(test)]
            plugin_submission_physical: Vec::new(),
            workspace_startup: workspace_startup::WorkspaceStartup::constructing(),
            active_action_id: None,
            plugin_physical_input: false,
            fresh_key_input: false,
            next_action_id: 1,
            last_interaction: Instant::now(),
            reported_registry_errors,
            status_revision: 0,
            unavailable_revision: 0,
            should_quit: false,
            persistent_exit_request: None,
            quit_directory: None,
            quit_directory_handoff: false,
            areas: HashMap::new(),
            working_directory,
            home_directory: user_home_directory(),
            path_listings: RefCell::default(),
            external_target: None,
            pending_external_opens: Vec::new(),
            native_media: false,
            document_previews: HashMap::new(),
            preview_generation: 0,
            media_requests: Default::default(),
            media_views: Default::default(),
            programs,
            prompt_origin_mode: Mode::Normal,
            prompt_origin_binding_mode: None,
            prompt_selection: None,
            prompt_revision: 0,
            project_root,
            state_root,
            home_workspace,
            #[cfg(any(unix, windows))]
            context_store_policy,
            #[cfg(windows)]
            context_store_location,
            #[cfg(any(unix, windows))]
            private_context_buffers: RefCell::new(HashSet::new()),
            #[cfg(any(unix, windows))]
            private_context_file_identities: RefCell::new(Some(HashSet::new())),
            #[cfg(any(unix, windows))]
            private_context_inventory: Rc::new(RefCell::new(
                context_privacy::ContextPrivacyInventory::default(),
            )),
            editor_mode,
            running_as_root: false,
            plugin_state_anchor,
            git: GitTracker::new(),
            diff_worker: diff_work::Worker::new(),
            git_state: GitWorkflowState::default(),
            network: git_network::NetworkState::default(),
            git_branch_deletion: None,
            git_branch_switch: None,
            merge_ui: git_merges::MergeUi::default(),
            git_pull_rebase: None,
            git_branch_start: None,
            git_worktree_removal: None,
            #[cfg(unix)]
            pending_worktree_removal: None,
            #[cfg(unix)]
            worktree_teardown: None,
            #[cfg(windows)]
            native_worktree_teardown: None,
            #[cfg(windows)]
            pending_native_worktree_review: None,
            #[cfg(unix)]
            worktree_removal_generation: 0,
            #[cfg(windows)]
            native_worktree_removal_generation: 0,
            #[cfg(any(unix, windows))]
            worktree_removal_action: None,
            #[cfg(any(unix, windows))]
            session_request: None,
            git_worktree_start: None,
            git_worktree_new_branch: None,
            git_worktree_upstream: None,
            git_stash_confirmation: None,
            session_navigation: Default::default(),
            destination_recency: Vec::new(),
            navigator_selection_lost: false,
            parent_wait_buffers: HashMap::new(),
            parent_wait_actions: Vec::new(),
            parent_wait_origins: HashMap::new(),
            workspace_switch: None,
            workspace_relaunch: None,
            persistent_session: false,
            #[cfg(windows)]
            current_native_publication: None,
            #[cfg(any(unix, windows))]
            workspace_rows: Vec::new(),
            workspace_number: None,
            #[cfg(any(unix, windows))]
            workspace_generation: 0,
            #[cfg(any(unix, windows))]
            next_workspace_status_poll: Instant::now(),
            #[cfg(any(unix, windows))]
            workspace_preview_generation: 0,
            #[cfg(any(unix, windows))]
            workspace_preview_target: None,
            #[cfg(any(unix, windows))]
            workspace_previews: HashMap::new(),
            #[cfg(any(unix, windows))]
            workspace_pending_selection: None,
            #[cfg(any(unix, windows))]
            workspace_pending_forget: None,
            #[cfg(any(unix, windows))]
            workspace_pending_selector: None,
            #[cfg(windows)]
            workspace_pending_clean: None,
            #[cfg(any(unix, windows))]
            session_rename_target: None,
            terminal_rename_target: None,
            #[cfg(any(unix, windows))]
            session_number_target: None,
            #[cfg(any(unix, windows))]
            session_manager_return_target: None,
            #[cfg(windows)]
            session_manager_selection_lost: false,
            session_action_menu: None,
            terminal_action_menu: None,
            commit_origin: None,
            ports,
            registers: HashMap::new(),
            selected_register: '"',
            step_extend: None,
            step_exclusive: false,
            last_character_find: None,
            macros: HashMap::new(),
            recording_macro: None,
            last_recorded_macro: None,
            last_replayed_macro: None,
            macro_staging: Vec::new(),
            macro_replay: None,
            macro_replay_generation: 0,
            last_change: None,
            last_change_command: None,
            change_unit: None,
            capturing_change_input: false,
            change_register_prefix: None,
            repeat_undo: None,
            atomic_program_replay: false,
            program_undo: None,
            executing_program: false,
            jump: None,
            line_select: None,
            command_mode: None,
            submode_return: None,
            carried_prefix_owner: None,
            selection_action_depth: 0,
            selection_history_epoch: 0,
            terminal_selection_history: BTreeMap::new(),
            selection_drag_origin: None,
            selection_prompt_origin: None,
            keymap,
            pipe: Default::default(),
            plugins: Default::default(),
            configured_keymaps,
            keymap_compilation,
            describe_key: None,
            described_binding: None,
            discovery_buffer: None,
            grammar,
            directory_views: HashMap::new(),
            search: SearchQuery::default(),
            cursor_search_backward: false,
            prompt_continuation: None,
            accepted_search_preview: None,
            search_selection: None,
            sequence_halted: false,
            search_preview: None,
            next_pane: 1,
            pane_history_clock: 1,
            pane_opened_at: HashMap::from([(0, 1)]),
            pane_activated_at: HashMap::from([(0, 1)]),
            previously_focused_pane: None,
            lsp_trust: None,
            lsp_trust_error: None,
            context_ui: Default::default(),
            lsp_workspace_allowed: false,
            lsp_servers: HashMap::new(),
            lsp_documents: HashMap::new(),
            lsp_roots: RefCell::default(),
            lsp_requests: HashMap::new(),
            pending_lsp_replies: VecDeque::new(),
            list_actions: Vec::new(),
            settings_view: None,
            indentation_prompt_scope: None,
            indentation_prompt_hint: None,
            settings_origin_buffer: None,
            pane_resize: None,
            pointer_drag: None,
            pane_pointer_owned: false,
            pane_pointer_button: None,
            pointer_link_pressed: None,
            pointer_autoscroll: None,
            lsp_actions: Vec::new(),
            lsp_action_source: None,
            tutorial: None,
            next_lsp_token: 1,
            next_completion_session: 1,
        };
        // Classify accepted startup text while its private-store link is
        // still observable. Later unlinking or retargeting cannot declassify it.
        let _privacy_batch = app.context_privacy_batch();
        for buffer in 0..app.buffers.len() {
            app.note_context_buffer_acceptance(buffer);
        }
        if defer_syntax {
            for buffer in 0..app.buffers.len() {
                app.reparse_whole(buffer);
            }
        }
        app.sync_terminal_default_colors();
        app.terminals
            .set_scrollback_lines(app.config.terminal.scrollback_lines);
        if let Some(message) = startup_notification {
            app.push_notification(NotificationDraft::new(
                NotificationSeverity::Error,
                "Startup",
                "Startup configuration",
                message,
            ));
        }
        app.notify_key_errors(&key_errors, &key_advice);
        app.apply_pending_launch_position(0);
        app.attach_repository();
        if let Some(path) = binary_argument {
            app.ask_for_external_program(path);
        }
        app.finish_workspace_startup();
        app.apply_mode_selection_extent();
        startup.mark(StartupPhase::AppReady);
        Ok(app)
    }

    /// Installs the background word-completion index. Buffers already open
    /// when this is called are picked up by the next `prepare_view` sweep.
    pub fn attach_word_index(&mut self, handle: WordIndexHandle) {
        self.ports.attach_word_index(handle);
    }

    fn word_index_notify_update(&mut self, buffer_id: usize) {
        if let Some(handle) = self.ports.word_index() {
            handle.notify_update(buffer_id, self.buffers[buffer_id].text().clone());
        }
    }

    fn word_index_notify_remove(&mut self, buffer_id: usize) {
        if let Some(handle) = self.ports.word_index() {
            handle.notify_remove(buffer_id);
        }
    }

    /// Indexes every buffer opened since the last call. Buffer ids are
    /// append-only, so this catches every one of the many `self.buffers.push`
    /// call sites (file open, directory adoption, scratch, virtual views,
    /// Git views, commit message, split staging) without a hook at each.
    fn sync_word_index(&mut self) {
        if self.ports.word_index().is_none() {
            // No worker attached yet: leave the cursor where it is rather
            // than marking buffers seen without ever indexing them, so
            // attaching later still catches everything already open.
            return;
        }
        while self.word_index_next_buffer < self.buffers.len() {
            let id = self.word_index_next_buffer;
            self.word_index_next_buffer += 1;
            if self.closed_buffers.contains(&id) || self.buffers[id].is_read_only() {
                continue;
            }
            self.word_index_notify_update(id);
        }
    }
}

/// Formats the `· failed: …` / `· unavailable: …` clause appended to a
/// failed or unavailable action's echo.
///
/// The message is written in full here, untruncated: the echo is composed
/// at command-dispatch time, far from any render pass, and several
/// producers (a Git mutation's asynchronous failure, for one) run with no
/// frame in flight at all, so there is no line width to measure against
/// even in principle. `src/ui.rs`'s `draw_status` truncates the composed
/// line to whatever space the current frame actually has, which is also
/// the one place a multiline message is cut to its first line.
fn outcome_clause(outcome: &str, message: &str) -> String {
    format!(" · {outcome}: {message}")
}

/// What a picker row stands for.
#[derive(Clone, Debug)]
enum ListAction {
    ActionDetails(String),
    PluginEntry(usize),
    PluginLifecycle(crate::plugin::manager::Intent),
    PluginManagerBack,
    /// An application view action as the menu offered it. The view may redraw
    /// while the menu is open; the choice stays valid while it would still
    /// act on the same rows under the same query.
    PluginCommand {
        command: u64,
        buffer: usize,
        rows: Option<Vec<String>>,
        query_revision: Option<String>,
    },
    Destination(OpenDestination),
    /// A terminal to show below the reviewed diff.
    ReviewTerminal(TerminalId),
    /// A terminal to send the feedback to.
    FeedbackRecipient(TerminalId),
    /// Something for the changes tree to compare, or a list to choose it from.
    ReviewComparison(review_comparison::ReviewChoice),
    /// A worktree for the agent review to read.
    ReviewWorktree(Box<Worktree>),
    LspTrust {
        allowed: bool,
        remember: bool,
    },
    Jump(crate::lsp::Location),
    OpenPath(PathBuf),
    /// A file offered for a Markdown link, and the heading it names.
    OpenPathAtHeading(PathBuf, String),
    CodeAction(usize),
    Indentation(indentation_workflows::Action),
    SettingValue {
        setting: SettingId,
        value: SettingValue,
    },
    /// One explorer setting's value, chosen from the explorer's own list.
    ///
    /// Separate from `SettingValue` because it takes the explorer's path: it
    /// carries no preview to roll back, it must reach every open listing, and
    /// a configuration file that cannot be written does not withhold it.
    ExplorerSetting {
        setting: SettingId,
        value: SettingValue,
    },
    SyntaxOutline {
        buffer: usize,
        target: SyntaxSelectionRange,
    },
    Macro(char),
    ConfiguredMacro(String),
    CopyMacro(String),
    SaveMacro(char),
    MacroListBack,
    GitCommit(String),
    GitNetworkRef(String),
    CheckoutGitBranch(String),
    WorktreeGitBranch(String),
    TutorialMotionHints(MotionHints),
    #[cfg(any(unix, windows))]
    Workspace(usize),
}

/// What a session shows beside its name in the terminal list.
///
/// The end of its output rather than all of it: two shells in the same
/// directory are told apart by what was last run in them, and a picker that
/// rendered five thousand lines to show the last twenty would make opening the
/// list cost more than using it.
fn terminal_preview(session: &TerminalSession) -> String {
    const PREVIEW_LINES: usize = 200;

    let rows = session.plain_line_count();
    (rows.saturating_sub(PREVIEW_LINES)..rows)
        .filter_map(|row| session.plain_line(row))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(any(unix, windows))]
/// The manager's right column: what this session is, as a fixed set of fields.
///
/// Every row answers the same questions in the same order, so two sessions can
/// be compared by reading down one place rather than across two sentences. A
/// value nothing can answer is `-`, which is deliberately not the same as `0`:
/// a host that did not reply to the bounded health request may still be
/// holding unsaved work, and a row must not read as clean because it was
/// quiet.
///
/// Buffer and terminal *contents* are not here. They were, and at this width a
/// snippet of a pane is neither readable as text nor useful as identity.
fn session_picker_preview(
    row: &WorkspaceRow,
    preview: Option<&Result<SessionPreview, String>>,
    loading: bool,
    active: &str,
    can_open: bool,
) -> String {
    // A successful health reply populates every live field, including
    // confirmed zeroes. A timed-out reply leaves them unknown, and that is a
    // different answer from zero.
    let health_available = row.unsaved_buffers.is_some()
        && row.open_buffers.is_some()
        && row.pending_wait_requests.is_some()
        && row.plugin_jobs.is_some()
        && row.activity_leases.is_some()
        && row.live_terminals.is_some()
        && row.terminal_sessions.is_some()
        && row.interactive_attached.is_some();
    let mut status = row.state_label();
    if row.missing_directory {
        status.push_str(" · missing directory");
    }
    if row.running && row.incompatible_protocol.is_none() && !health_available {
        status.push_str(" · health unavailable");
    }

    let terminals = match (row.live_terminals, row.terminal_sessions) {
        (Some(live), Some(total)) => {
            let exited = total.saturating_sub(live);
            if exited > 0 {
                format!("{live} ({exited} exited)")
            } else {
                live.to_string()
            }
        }
        _ => "-".to_owned(),
    };
    let count =
        |value: Option<usize>| value.map_or_else(|| "-".to_owned(), |value| value.to_string());
    let attached = row.interactive_attached.map_or_else(
        || "-".to_owned(),
        |attached| if attached { "yes" } else { "no" }.to_owned(),
    );
    // Panes are the one field a host answers only when asked, because the
    // request that carries them is made for the selected row alone.
    let panes = match (row.running, preview, loading) {
        (false, _, _) => "-".to_owned(),
        (true, Some(Ok(preview)), _) => preview.layout_panes.to_string(),
        (true, Some(Err(_)), _) | (true, None, false) => "-".to_owned(),
        (true, None, true) => "…".to_owned(),
    };
    let git = row.git.as_ref();
    let branch = git
        .and_then(|facts| facts.branch.clone())
        .unwrap_or_else(|| "-".to_owned());
    let directory = crate::git::display_path(&row.project_root);
    let worktree = if git.is_some_and(|facts| facts.worktree.is_some()) {
        "yes".to_owned()
    } else {
        "no".to_owned()
    };
    let remote = git
        .and_then(|facts| facts.remote.clone())
        .unwrap_or_else(|| "-".to_owned());

    let mut lines = vec![format!("Active: {active}")];
    for (field, value) in [
        ("Status", status),
        ("Panes", panes),
        ("Terminals", terminals),
        ("Unread terminals", count(row.unread_terminals)),
        (
            "Bell",
            row.terminal_bell
                .map_or("-", |bell| if bell { "yes" } else { "no" })
                .to_owned(),
        ),
        ("Buffers", count(row.open_buffers)),
        ("Unsaved", count(row.unsaved_buffers)),
        ("Waiting", count(row.pending_wait_requests)),
        ("Plugin jobs", count(row.plugin_jobs)),
        ("Activities", count(row.activity_leases)),
        ("Attached", attached),
        ("Branch", branch),
        ("Directory", directory),
        ("Worktree", worktree),
        ("Repo", remote),
    ] {
        lines.push(format!("{field:<10}  {value}"));
    }
    for lease in &row.activities {
        lines.push(format!(
            "Activity    {} · {} · {}",
            lease.owner,
            lease.title,
            lease.state.label()
        ));
    }
    if let Some(protocol) = row.incompatible_protocol {
        lines.push(String::new());
        lines.push(format!(
            "This host speaks protocol {protocol}; nothing but stopping it can reach it."
        ));
    } else if !row.running {
        lines.push(String::new());
        if can_open {
            lines.push("No live editor state; opening this row starts the session.".to_owned());
        } else {
            lines.push("No live editor state; attachment is unavailable here.".to_owned());
        }
    }
    if let Some(Err(error)) = preview {
        lines.push(String::new());
        lines.push(format!("Pane count unavailable: {error}"));
    }
    lines.join("\n")
}

#[cfg(any(unix, windows))]
/// A short, single-unit age for the session manager and its preview.
///
/// Rounding happens before choosing the next larger unit, so 59 minutes and
/// one second reads `1h ago`, not `60min ago`; the same boundary rule turns
/// 23 hours and one second into `1day ago`.
fn compact_session_elapsed(last_active_unix_seconds: Option<u64>, now: u64) -> String {
    let Some(last_active) = last_active_unix_seconds else {
        return "-".to_owned();
    };
    let elapsed = now.saturating_sub(last_active);
    let minutes = elapsed.div_ceil(60);
    if minutes < 60 {
        return format!("{minutes}min ago");
    }
    let hours = minutes.div_ceil(60);
    if hours < 24 {
        return format!("{hours}h ago");
    }
    let days = hours.div_ceil(24);
    let unit = if days == 1 { "day" } else { "days" };
    format!("{days}{unit} ago")
}

#[cfg(any(unix, windows))]
/// Whole-session activity status shown after the last-active age.
///
/// The latest live-terminal baseline is sufficient because `QUIET` requires
/// every live terminal to have crossed the interval. Protected application
/// work takes precedence over terminal quietness. Missing health, stopped rows,
/// and incompatible hosts deliberately make no claim about application work.
fn terminal_output_status(row: &WorkspaceRow, now: u64) -> &'static str {
    if row.running && row.incompatible_protocol.is_none() {
        if row
            .activities
            .iter()
            .any(|lease| lease.state == crate::service_health::ActivityLeaseState::Cancelling)
        {
            return "CANCELLING";
        }
        if row.activity_leases.is_some_and(|count| count > 0) {
            return "ACTIVE";
        }
        if row.plugin_jobs.is_some_and(|count| count > 0) {
            return "WORKING";
        }
    }
    let Some(last_line) = row.terminal_line_activity_unix_seconds else {
        return "";
    };
    if row.running
        && row.incompatible_protocol.is_none()
        && row.live_terminals.is_some_and(|count| count > 0)
        && now.saturating_sub(last_line)
            >= crate::workspace::TERMINAL_OUTPUT_QUIET_INTERVAL.as_secs()
    {
        "QUIET"
    } else {
        ""
    }
}

/// A bounded view of authoritative buffer text for picker previews.
///
/// This deliberately reads the in-memory buffer rather than its path, so an
/// unsaved file, generated page, scratch buffer, or directory projection is
/// previewed exactly as it would be after opening it.
fn buffer_preview(buffer: &Buffer) -> String {
    const PREVIEW_LINES: usize = 512;
    const PREVIEW_COLUMNS: usize = 512;

    buffer
        .lines()
        .take(PREVIEW_LINES)
        .map(|line| line.chars().take(PREVIEW_COLUMNS).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The program a bare terminal request runs.
fn default_terminal_program() -> OsString {
    #[cfg(any(unix, windows))]
    {
        crate::terminal::pty::default_shell()
    }
    #[cfg(not(any(unix, windows)))]
    {
        OsString::from("cmd.exe")
    }
}

/// The name a terminal carries until its child sets a title of its own.
fn program_label(program: &OsStr) -> String {
    Path::new(program)
        .file_name()
        .unwrap_or(program)
        .to_string_lossy()
        .into_owned()
}

fn outline_kind_label(kind: OutlineKind) -> &'static str {
    match kind {
        OutlineKind::Module => "module",
        OutlineKind::Type => "type",
        OutlineKind::Class => "class",
        OutlineKind::Struct => "struct",
        OutlineKind::Enum => "enum",
        OutlineKind::Actor => "actor",
        OutlineKind::Extension => "extension",
        OutlineKind::Alias => "alias",
        OutlineKind::Concept => "concept",
        OutlineKind::Interface => "interface",
        OutlineKind::Function => "function",
        OutlineKind::Method => "method",
        OutlineKind::Subscript => "subscript",
        OutlineKind::Property => "property",
        OutlineKind::Constant => "constant",
        OutlineKind::Macro => "macro",
        OutlineKind::Heading => "heading",
    }
}

const OUTLINE_DETAIL_MAX_BYTES: usize = 256;
const OUTLINE_DETAIL_MAX_CELLS: usize = 120;
const OUTLINE_BREADCRUMB_SEPARATOR: &str = " › ";
const OUTLINE_BREADCRUMB_ELLIPSIS: &str = "… › ";

fn outline_item_detail(items: &[OutlineItem], index: usize) -> String {
    let kind = outline_kind_label(items[index].kind);
    let prefix = format!("{kind} · ");
    let byte_budget = OUTLINE_DETAIL_MAX_BYTES.saturating_sub(prefix.len());
    let cell_budget = OUTLINE_DETAIL_MAX_CELLS.saturating_sub(display_cells(&prefix));
    let mut nearest = Vec::new();
    let mut parent = items[index].parent;
    while let Some(parent_index) = parent {
        let parent_item = &items[parent_index];
        nearest.push(parent_item.name.as_ref());
        parent = parent_item.parent;
    }
    if nearest.is_empty() {
        return kind.to_owned();
    }

    // Walk from the nearest parent outward. The nearest names are the useful
    // disambiguators, so distant ancestors are the first thing the bounded
    // row drops. Kept names are reversed only when rendering the conventional
    // root-to-parent breadcrumb.
    let mut kept = Vec::<String>::new();
    let mut used_bytes = 0usize;
    let mut used_cells = 0usize;
    let mut outer_omitted = false;
    for (position, name) in nearest.iter().enumerate() {
        let separator_bytes = usize::from(!kept.is_empty()) * OUTLINE_BREADCRUMB_SEPARATOR.len();
        let separator_cells =
            usize::from(!kept.is_empty()) * display_cells(OUTLINE_BREADCRUMB_SEPARATOR);
        let outer_remains = position + 1 < nearest.len();
        let reserved_bytes = usize::from(outer_remains) * OUTLINE_BREADCRUMB_ELLIPSIS.len();
        let reserved_cells =
            usize::from(outer_remains) * display_cells(OUTLINE_BREADCRUMB_ELLIPSIS);
        let name_cells = display_cells(name);
        if used_bytes
            .saturating_add(separator_bytes)
            .saturating_add(name.len())
            .saturating_add(reserved_bytes)
            <= byte_budget
            && used_cells
                .saturating_add(separator_cells)
                .saturating_add(name_cells)
                .saturating_add(reserved_cells)
                <= cell_budget
        {
            kept.push((*name).to_owned());
            used_bytes += separator_bytes + name.len();
            used_cells += separator_cells + name_cells;
            continue;
        }

        if kept.is_empty() {
            outer_omitted = outer_remains;
            let marker_bytes = usize::from(outer_omitted) * OUTLINE_BREADCRUMB_ELLIPSIS.len();
            let marker_cells =
                usize::from(outer_omitted) * display_cells(OUTLINE_BREADCRUMB_ELLIPSIS);
            kept.push(bounded_outline_component(
                name,
                byte_budget.saturating_sub(marker_bytes),
                cell_budget.saturating_sub(marker_cells),
            ));
        } else {
            outer_omitted = true;
        }
        break;
    }
    outer_omitted |= kept.len() < nearest.len();
    kept.reverse();
    let breadcrumb = kept.join(OUTLINE_BREADCRUMB_SEPARATOR);
    let marker = if outer_omitted {
        OUTLINE_BREADCRUMB_ELLIPSIS
    } else {
        ""
    };
    let detail = format!("{prefix}{marker}{breadcrumb}");
    debug_assert!(detail.len() <= OUTLINE_DETAIL_MAX_BYTES);
    debug_assert!(display_cells(&detail) <= OUTLINE_DETAIL_MAX_CELLS);
    detail
}

fn bounded_outline_component(value: &str, max_bytes: usize, max_cells: usize) -> String {
    if value.len() <= max_bytes && display_cells(value) <= max_cells {
        return value.to_owned();
    }
    const ELLIPSIS: &str = "…";
    let byte_budget = max_bytes.saturating_sub(ELLIPSIS.len());
    let cell_budget = max_cells.saturating_sub(display_cells(ELLIPSIS));
    let mut bounded = String::new();
    let mut cells = 0usize;
    for cluster in value.graphemes(true) {
        let width = crate::grapheme::width(cluster).max(1);
        if bounded.len() + cluster.len() > byte_budget || cells + width > cell_budget {
            break;
        }
        bounded.push_str(cluster);
        cells += width;
    }
    if max_bytes >= ELLIPSIS.len() && max_cells >= display_cells(ELLIPSIS) {
        bounded.push_str(ELLIPSIS);
    }
    bounded
}

fn display_cells(value: &str) -> usize {
    value
        .graphemes(true)
        .map(|cluster| crate::grapheme::width(cluster).max(1))
        .sum()
}

/// Terminal cells before a character boundary, including tab expansion. A
/// cluster counts once, by its whole width; a zero-width one still takes a
/// cell so a caret on it has somewhere to be.
fn visual_column(line: &str, column: usize, tab_width: usize) -> usize {
    let tab_width = tab_width.max(1);
    crate::grapheme::starts(line.chars())
        .take(column)
        .fold(0, |cell, (character, width)| {
            cell + if character == '\t' {
                tab_width - cell % tab_width
            } else {
                width.map_or(0, |width| width.max(1))
            }
        })
}

/// Finds the character that occupies a display column: the start of a
/// cluster, never a code point inside one. Callers pad a short line first, so
/// the target always has a character to land on.
fn column_at_visual_column(line: &str, target: usize, tab_width: usize) -> usize {
    let mut cell = 0;
    for (column, (character, width)) in crate::grapheme::starts(line.chars()).enumerate() {
        let Some(width) = width else {
            continue;
        };
        let next = cell
            + if character == '\t' {
                tab_width.max(1) - cell % tab_width.max(1)
            } else {
                width.max(1)
            };
        if target < next {
            return column;
        }
        cell = next;
    }
    line.chars().count().saturating_sub(1)
}

fn outline_status(outline: &Outline) -> Option<String> {
    match (!outline.issues.is_empty(), outline.truncated) {
        (false, false) => None,
        (true, false) => Some(format!(
            "document outline is degraded ({} syntax issue{})",
            outline.issues.len(),
            if outline.issues.len() == 1 { "" } else { "s" }
        )),
        (false, true) => Some("document outline is truncated".to_owned()),
        (true, true) => Some(format!(
            "document outline is degraded ({} syntax issue{}) and truncated",
            outline.issues.len(),
            if outline.issues.len() == 1 { "" } else { "s" }
        )),
    }
}

impl PendingRequest {
    fn label(&self) -> &'static str {
        match self {
            Self::Goto { label } | Self::Edits { label, .. } => label,
            Self::Hover => "documentation",
            Self::Completion { .. } => "completion",
            Self::Signature => "signature help",
            Self::Symbols { title, .. } => title,
            Self::CodeActions => "code actions",
        }
    }
}

fn response_name(response: &Response) -> &'static str {
    match response {
        Response::Locations(_) => "location",
        Response::Hover(_) => "hover",
        Response::Completions(_) => "completion",
        Response::Signatures(_) => "signature",
        Response::Symbols(_) => "symbol",
        Response::Actions(_) => "code action",
        Response::Edits { .. } | Response::ActionEdits { .. } => "edit",
        Response::Empty => "empty",
        Response::Failed(_) => "failed",
    }
}

fn edit_summary(
    label: &str,
    (files, edits, _synchronized): (usize, usize, bool),
    skipped: usize,
) -> String {
    let mut message = format!(
        "{label} {edits} change{} in {files} file{}",
        if edits == 1 { "" } else { "s" },
        if files == 1 { "" } else { "s" }
    );
    if skipped > 0 {
        // Creating, renaming, and deleting files is a filesystem mutation, and
        // V4 keeps those behind an explicit plan rather than a language
        // server's say-so.
        message.push_str(&format!(
            " · {skipped} file operation{} not performed",
            if skipped == 1 { "" } else { "s" }
        ));
    }
    message
}

/// A path shortened against the working directory, for picker rows.
fn display_path(path: &Path) -> String {
    std::env::current_dir()
        .ok()
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The two columns shown by the open-buffer manager.
///
/// Files and explorers lead with the final path component so similarly named
/// buffers line up, while the second column retains their complete identity.
/// Generated and pathless buffers already carry structural names and have no
/// second-column path to show.
fn buffer_picker_columns(buffer: &Buffer, project_root: &Path, active: bool) -> (String, String) {
    let (mut label, detail) = match &buffer.kind {
        BufferKind::File | BufferKind::Directory => {
            let label = buffer.path.as_deref().map_or_else(
                || buffer.display_name(),
                |path| {
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                },
            );
            let detail = buffer.path.as_deref().map_or_else(String::new, |path| {
                let relative = path.strip_prefix(project_root).unwrap_or(path);
                if relative.as_os_str().is_empty() {
                    ".".to_owned()
                } else {
                    relative.display().to_string()
                }
            });
            let label = if buffer.is_directory() {
                format!("[explorer] {label}")
            } else {
                label
            };
            (label, detail)
        }
        _ => (buffer.display_name(), String::new()),
    };
    if active {
        label = format!("*{label}*");
    }
    if buffer.dirty {
        label.push_str(" [+]");
    }
    if buffer.external_file_status().is_stale() {
        label.push_str(" [STALE]");
    }
    if buffer.is_read_only() {
        label.push_str(" [RO]");
    }
    (label, detail)
}

/// Equivalent spellings of a resource path. The picker keeps these as
/// separate fields so every query term can match the representation a person
/// naturally types without making the displayed row repeat the same path.
fn resource_path_fields(path: &Path, project_root: &Path, home: Option<&Path>) -> Vec<String> {
    let mut fields = vec![path.display().to_string()];
    if let Ok(relative) = path.strip_prefix(project_root) {
        fields.push(if relative.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            relative.display().to_string()
        });
    }
    if let Some(home) = home
        && let Ok(relative) = path.strip_prefix(home)
    {
        fields.push(if relative.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", relative.display())
        });
    }
    if let Some(name) = path.file_name() {
        fields.push(name.to_string_lossy().into_owned());
    }
    fields
}

/// Every match of `query` in `buffer`, in buffer order, as selection ranges
/// whose head sits on the match's last character.
///
/// Matching runs over the whole buffer text rather than line by line so a
/// regular expression can span lines. Ranges point forward — anchor on the
/// first character, head on the last — so the caret lands where typing
/// continues from rather than where the match began.
///
/// `region`, when present, confines matches to those half-open spans: it is how
/// a search started inside a selection stays inside it, including when `n`
/// wraps.
fn buffer_matches(
    buffer: &Buffer,
    pattern: &str,
    mode: SearchMode,
    region: Option<&[(Offset, Offset)]>,
) -> Result<Vec<Range>, regex::Error> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    text_matches(&buffer.to_string(), pattern, mode, region)
}

/// [`buffer_matches`] over text already flattened out of its buffer, so a
/// caller searching the same revision repeatedly copies the rope only once.
fn text_matches(
    text: &str,
    pattern: &str,
    mode: SearchMode,
    region: Option<&[(Offset, Offset)]>,
) -> Result<Vec<Range>, regex::Error> {
    text_matches_where(text, pattern, mode, region, |_, _| true)
}

/// Whether the byte offset `at` certainly falls inside a word, judged from the
/// ASCII around it alone. False when anything else is near enough to matter: a
/// mark after a digit may make it a keycap, and a character such as U+0600 takes
/// the letter after it into its own cluster.
fn inside_ascii_word(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let in_word = |at: usize| {
        bytes
            .get(at)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    };
    at > 0
        && in_word(at - 1)
        && in_word(at)
        && (at == 1 || bytes[at - 2].is_ascii())
        && bytes.get(at + 1).is_none_or(u8::is_ascii)
}

/// [`text_matches`], of those matches whose half-open byte span `keep` accepts.
fn text_matches_where(
    text: &str,
    pattern: &str,
    mode: SearchMode,
    region: Option<&[(Offset, Offset)]>,
    keep: impl Fn(usize, usize) -> bool,
) -> Result<Vec<Range>, regex::Error> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let matcher = mode.compile(pattern)?;
    let mut ranges = Vec::new();
    let regions = region.map(|spans| {
        let mut spans = spans.to_vec();
        spans.sort_unstable();
        spans
    });
    let mut region_index = 0;
    let mut covered_until = None;
    // Matches arrive in order and never overlap, so one running byte-to-char
    // cursor replaces re-counting the prefix for every match.
    let mut byte_cursor = 0;
    let mut char_cursor = 0;
    for found in matcher.find_iter(text) {
        if !keep(found.start(), found.end()) {
            continue;
        }
        char_cursor += text[byte_cursor..found.start()].chars().count();
        byte_cursor = found.start();
        let start = char_cursor;
        let end = start + text[found.start()..found.end()].chars().count();
        if let Some(spans) = &regions {
            // Every region that starts by this match remains eligible. Keep
            // the furthest individual end; combining overlapping spans would
            // incorrectly admit a match that no one selection contained.
            while let Some(&(from, to)) = spans.get(region_index)
                && from <= start
            {
                covered_until = Some(covered_until.map_or(to, |end: usize| end.max(to)));
                region_index += 1;
            }
            if covered_until.is_none_or(|to| end > to) {
                continue;
            }
        }
        ranges.push(if end == start {
            Range::point(start)
        } else {
            Range::new(start, end - 1)
        });
    }
    Ok(ranges)
}

/// The character spans a search region confines matches to in `buffer`.
fn region_spans(buffer: &Buffer, region: &SearchRegion) -> Vec<(Offset, Offset)> {
    region
        .spans
        .iter()
        .map(|range| match region.semantics {
            SelectionSemantics::Runyte => operative_span(buffer, range),
            SelectionSemantics::HalfOpen | SelectionSemantics::ExclusiveMotion => {
                (range.from(), range.to())
            }
        })
        .collect()
}

/// Which of `matches` a search started from `cursor` leads with: the first at
/// or after it, so `n` continues from the caret rather than from the top of
/// the file, or the first of all when every match is behind it.
fn primary_match(matches: &[Range], cursor: Offset) -> usize {
    matches
        .iter()
        .position(|range| range.from() >= cursor)
        .unwrap_or(0)
}

const fn syntax_object_label(object: SyntaxObject) -> &'static str {
    match object {
        SyntaxObject::Function => "function",
        SyntaxObject::Class => "class",
        SyntaxObject::Parameter => "parameter",
        SyntaxObject::Section => "section",
        SyntaxObject::Paragraph => "paragraph",
    }
}

const fn syntax_object_part_label(part: SyntaxObjectPart) -> &'static str {
    match part {
        SyntaxObjectPart::Around => "around",
        SyntaxObjectPart::Inside => "inside",
    }
}

fn resolved_operation_path(root: &Path, path: &Path) -> PathBuf {
    let joined = root.join(path);
    let Some(parent) = joined.parent() else {
        return joined;
    };
    let Ok(parent) = fs::canonicalize(parent) else {
        return joined;
    };
    joined
        .file_name()
        .map_or_else(|| parent.clone(), |name| parent.join(name))
}

fn mapped_applied_path(root: &Path, path: &Path, operations: &[FsOperation]) -> Option<PathBuf> {
    let mut mapped = path.to_path_buf();
    let mut changed = false;
    for operation in operations {
        let (from, to, kind) = match operation {
            FsOperation::Rename { from, to, kind } | FsOperation::Move { from, to, kind } => (
                resolved_operation_path(root, from),
                resolved_operation_path(root, to),
                *kind,
            ),
            FsOperation::Create { .. } | FsOperation::Copy { .. } | FsOperation::Delete { .. } => {
                continue;
            }
        };
        if mapped == from {
            mapped = to;
            changed = true;
        } else if kind == EntryKind::Directory
            && let Ok(suffix) = mapped.strip_prefix(&from)
        {
            mapped = to.join(suffix);
            changed = true;
        }
    }
    changed.then_some(mapped)
}

fn rect_contains(rect: Rect, column: u16, row: u16) -> bool {
    column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

fn pointer_pane(view: &PreparedView, column: u16, row: u16) -> Option<usize> {
    view.panes
        .iter()
        .rev()
        .find(|pane| rect_contains(pane.area, column, row))
        .map(|pane| pane.pane_id)
}

fn pointer_resize_pair(view: &PreparedView, column: u16, row: u16) -> Option<(usize, usize, Axis)> {
    for (index, first) in view.panes.iter().enumerate() {
        for second in view.panes.iter().skip(index + 1) {
            let first_right = first.area.x.saturating_add(first.area.width);
            let second_right = second.area.x.saturating_add(second.area.width);
            let first_bottom = first.area.y.saturating_add(first.area.height);
            let second_bottom = second.area.y.saturating_add(second.area.height);
            let vertical_overlap = first.area.y < second_bottom && second.area.y < first_bottom;
            let horizontal_overlap = first.area.x < second_right && second.area.x < first_right;
            let row_is_on_shared_edge =
                row >= first.area.y.max(second.area.y) && row < first_bottom.min(second_bottom);
            let column_is_on_shared_edge =
                column >= first.area.x.max(second.area.x) && column < first_right.min(second_right);

            if vertical_overlap && row_is_on_shared_edge && first_right == second.area.x {
                if column == second.area.x
                    || (!second.compact && column.saturating_add(1) == second.area.x)
                {
                    return Some((first.pane_id, second.pane_id, Axis::Horizontal));
                }
            } else if vertical_overlap
                && row_is_on_shared_edge
                && second_right == first.area.x
                && (column == first.area.x
                    || (!first.compact && column.saturating_add(1) == first.area.x))
            {
                return Some((second.pane_id, first.pane_id, Axis::Horizontal));
            }
            if horizontal_overlap && column_is_on_shared_edge && first_bottom == second.area.y {
                if row == second.area.y
                    || (!second.compact && row.saturating_add(1) == second.area.y)
                {
                    return Some((first.pane_id, second.pane_id, Axis::Vertical));
                }
            } else if horizontal_overlap
                && column_is_on_shared_edge
                && second_bottom == first.area.y
                && (row == first.area.y
                    || (!first.compact && row.saturating_add(1) == first.area.y))
            {
                return Some((second.pane_id, first.pane_id, Axis::Vertical));
            }
        }
    }
    None
}

fn enclosing_area(rectangles: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    let mut rectangles = rectangles.into_iter();
    let first = rectangles.next()?;
    let (left, top, right, bottom) = rectangles.fold(
        (
            first.x,
            first.y,
            first.x.saturating_add(first.width),
            first.y.saturating_add(first.height),
        ),
        |(left, top, right, bottom), rectangle| {
            (
                left.min(rectangle.x),
                top.min(rectangle.y),
                right.max(rectangle.x.saturating_add(rectangle.width)),
                bottom.max(rectangle.y.saturating_add(rectangle.height)),
            )
        },
    );
    Some(Rect {
        x: left,
        y: top,
        width: right.saturating_sub(left),
        height: bottom.saturating_sub(top),
    })
}

fn absolute(path: PathBuf) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

/// The person's home directory, or `None` where the environment does not name
/// one. Public because the launch path needs the same answer the editor uses
/// before an `App` exists.
pub fn user_home_directory() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|home| !home.is_empty())
                .map(PathBuf::from)
        })
}

fn expand_home_path(path: PathBuf, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return path;
    };
    if path == Path::new("~") {
        return home.to_path_buf();
    }
    path.strip_prefix("~")
        .map_or(path.clone(), |remainder| home.join(remainder))
}

fn unclosed_or_complete_quoted_path(argument: &str) -> &str {
    let Some(quote @ ('\'' | '"')) = argument.chars().next() else {
        return argument;
    };
    let inner = &argument[quote.len_utf8()..];
    inner.strip_suffix(quote).unwrap_or(inner)
}

fn is_path_separator(character: char) -> bool {
    character == std::path::MAIN_SEPARATOR || cfg!(windows) && character == '/'
}

fn quote_path_hint(value: &str, preferred_quote: Option<char>, directory: bool) -> (String, bool) {
    let preferred_quote = if cfg!(windows) && preferred_quote == Some('\'') && value.contains('\'')
    {
        Some('"')
    } else {
        preferred_quote
    };
    let quote = preferred_quote.or_else(|| value.chars().any(char::is_whitespace).then_some('"'));
    let Some(quote) = quote else {
        return (value.to_owned(), false);
    };
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if !cfg!(windows) && (character == quote || character == '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    (format!("{quote}{escaped}{quote}"), directory)
}

fn open_or_new(path: &Path, view: ListingView) -> Result<Buffer> {
    let path = absolute(path.to_path_buf())?;
    if path.is_dir() {
        Buffer::open_directory(&path, view)
    } else if path.exists() {
        Buffer::open(&path)
    } else {
        let mut buffer = Buffer::scratch();
        buffer.path = Some(path);
        buffer.kind = crate::buffer::BufferKind::File;
        Ok(buffer)
    }
}

fn open_or_new_at_identity(
    path: &Path,
    expected_identity: &Path,
    view: ListingView,
) -> Result<Buffer> {
    let buffer = open_or_new(path, view)?;
    ensure!(
        crate::path_safety::path_identity(path)?.as_path() == expected_identity,
        "{} changed its resolved identity while it was being opened; retry the open",
        path.display()
    );
    Ok(buffer)
}

fn workspace_edit_path_identity(path: &Path) -> Result<PathBuf> {
    let resolved = crate::path_safety::canonicalize_existing_prefix(path)?;
    let mut normalized = PathBuf::new();
    for component in resolved.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    Ok(normalized)
}

/// Opens every distinct text target; production defers their syntax work.
///
/// Existing paths are canonicalized for identity. Nonexistent absolute paths
/// retain their exact component sequence so symlink-sensitive `..` traversal
/// keeps its filesystem meaning. Binary targets retain the historical
/// external-program prompt and do not become text buffers.
struct OpenedLaunchTargets {
    buffers: Vec<Buffer>,
    syntax: Vec<Option<DocumentSyntax>>,
    launch_positions: HashMap<usize, LaunchPosition>,
    binary_argument: Option<PathBuf>,
}

fn open_launch_targets(
    targets: Vec<LaunchTarget>,
    working_directory: &Path,
    registry: &Registry,
    view: ListingView,
    startup: &mut StartupTrace,
    defer_syntax: bool,
) -> Result<OpenedLaunchTargets> {
    let mut buffers = Vec::new();
    let mut syntax = Vec::new();
    let mut launch_positions = HashMap::new();
    let mut buffer_by_path = HashMap::new();
    let mut seen_paths = HashSet::new();
    let mut binary_argument = None;

    for target in targets {
        let path = resolve_launch_path(target.path, working_directory);
        let identity = crate::path_safety::path_identity(&path)?;
        if let Some(buffer) = buffer_by_path.get(&identity).copied() {
            if let Some(position) = target.position {
                launch_positions.entry(buffer).or_insert(position);
            }
            continue;
        }
        if !seen_paths.insert(identity.clone()) {
            continue;
        }
        if external_open::looks_binary(&path) {
            ensure!(
                binary_argument.is_none(),
                "multiple binary startup targets are not supported; open binary files one at a time"
            );
            binary_argument = Some(path);
            continue;
        }

        let buffer = match open_or_new_at_identity(&path, &identity, view) {
            Ok(buffer) => buffer,
            Err(error) if error.is::<BinaryFileError>() => {
                ensure!(
                    binary_argument.is_none(),
                    "multiple binary startup targets are not supported; open binary files one at a time"
                );
                binary_argument = Some(path);
                continue;
            }
            Err(error) => return Err(error),
        };
        let buffer_id = buffers.len();
        if let Some(position) = target.position {
            launch_positions.insert(buffer_id, position);
        }
        if buffers.is_empty() {
            startup.mark(StartupPhase::InitialBufferOpened);
        }
        let parsed = (!defer_syntax)
            .then(|| parse_buffer(&buffer, registry))
            .flatten();
        if buffers.is_empty() && parsed.is_some() {
            startup.mark(StartupPhase::InitialSyntaxReady);
        }
        syntax.push(parsed);
        buffers.push(buffer);
        buffer_by_path.insert(identity, buffer_id);
    }

    if buffers.is_empty() {
        let scratch = Buffer::scratch();
        startup.mark(StartupPhase::InitialBufferOpened);
        syntax.push(None);
        buffers.push(scratch);
    }
    Ok(OpenedLaunchTargets {
        buffers,
        syntax,
        launch_positions,
        binary_argument,
    })
}

fn resolve_launch_path(path: PathBuf, working_directory: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path
    } else {
        working_directory.join(path)
    };
    if let Ok(canonical) = absolute.canonicalize() {
        return canonical;
    }

    absolute
}

fn selection_for_launch_position(buffer: &Buffer, position: LaunchPosition) -> Selection {
    let row = position.line.get().saturating_sub(1).min(buffer.last_row());
    let col = position
        .column
        .map_or(0, |column| column.get().saturating_sub(1));
    let position = buffer.clamp(Position::new(row, col), false);
    Selection::point(buffer.offset_of(position))
}

/// Resolves the one syntax/LSP language identity owned by a buffer.
fn buffer_language(buffer: &Buffer, registry: &Registry) -> Option<LanguageId> {
    if buffer.is_read_only() || buffer.is_directory() {
        return None;
    }
    buffer
        .provider()
        .and_then(|document| document.syntax_hint.as_deref())
        .and_then(|hint| registry.language_for_name(hint))
        .or_else(|| registry.language_for_document(buffer.path.as_deref(), buffer.text()))
}

/// Parses a buffer if its path or bounded first-line metadata maps to a known
/// language.
///
/// Returns `None` for unknown documents, read-only virtual buffers, directory
/// projections, and failed parses — all of which render as plain text.
fn parse_buffer(buffer: &Buffer, registry: &Registry) -> Option<DocumentSyntax> {
    let language = buffer_language(buffer, registry)?;
    DocumentSyntax::new(buffer.text(), language, registry)
}

/// The two keymaps a `keys` section compiles to, and why entries were refused.
///
/// `fast_pane_keys` selects between them at dispatch time, so both are built
/// from the same section and an error is attributed to a variant only when it
/// belongs to just one of them.
#[derive(Clone)]
pub(crate) struct ConfiguredKeymaps {
    pub keymaps: Option<[Arc<Keymap>; 2]>,
    pub errors: Vec<String>,
    /// Reports that keep what was written; see `CompiledKeymap::advice`.
    pub advice: Vec<String>,
    pub rejected: usize,
}

// YAML mappings compare without order, but the first of two equivalent key
// spellings wins during compilation. Preserve order at every nesting level.
#[derive(Clone)]
struct OrderedKeymapValue(serde_yaml::Value);

impl PartialEq for OrderedKeymapValue {
    fn eq(&self, other: &Self) -> bool {
        fn ordered_eq(left: &serde_yaml::Value, right: &serde_yaml::Value) -> bool {
            use serde_yaml::Value;
            match (left, right) {
                (Value::Mapping(left), Value::Mapping(right)) => {
                    left.len() == right.len()
                        && left
                            .iter()
                            .zip(right)
                            .all(|((lk, lv), (rk, rv))| ordered_eq(lk, rk) && ordered_eq(lv, rv))
                }
                (Value::Sequence(left), Value::Sequence(right)) => {
                    left.len() == right.len()
                        && left.iter().zip(right).all(|(l, r)| ordered_eq(l, r))
                }
                (Value::Tagged(left), Value::Tagged(right)) => {
                    left.tag == right.tag && ordered_eq(&left.value, &right.value)
                }
                _ => left == right,
            }
        }
        ordered_eq(&self.0, &other.0)
    }
}

// Keep this key in sync with every Config input read by compile_configuration.
// Mode source locations affect diagnostics; YAML alone is not a sufficient key.
#[derive(Clone, PartialEq)]
struct KeymapConfiguration {
    mode_sources: BTreeMap<Vec<String>, crate::config::KeySourceLocation>,
    selecting_motions: bool,
    selecting_motions_authored: bool,
    /// The text of the preset file, which `keys` only names.
    preset: Option<String>,
    preset_errors: Vec<String>,
    macro_errors: Vec<String>,
    macro_conflicts: BTreeMap<String, String>,
    fragment_errors: Vec<String>,
    keys: Option<OrderedKeymapValue>,
    tables: Option<OrderedKeymapValue>,
    pointer: Option<OrderedKeymapValue>,
    /// Whether the removed `modes` and `namespaces` are there, which is
    /// reported. What they hold is not read.
    removed_modes: bool,
    removed_namespaces: bool,
    unread_tables: bool,
    buffer_types: Option<OrderedKeymapValue>,
}
impl From<&Config> for KeymapConfiguration {
    fn from(config: &Config) -> Self {
        Self {
            mode_sources: config
                .key_sources
                .0
                .iter()
                .filter(|(path, _)| path.first().is_some_and(|part| part == "modes"))
                .map(|(path, location)| (path.clone(), location.clone()))
                .collect(),
            selecting_motions: config.editor.selecting_motions,
            selecting_motions_authored: config.editor.selecting_motions_authored,
            preset: config
                .preset_file
                .as_ref()
                .map(|preset| preset.source.clone()),
            preset_errors: config.preset_errors.clone(),
            macro_errors: config.macro_errors.clone(),
            macro_conflicts: config.macro_conflicts.clone(),
            fragment_errors: config.fragment_errors.clone(),
            keys: config.keys.clone().map(OrderedKeymapValue),
            tables: config.tables.clone().map(OrderedKeymapValue),
            pointer: config.pointer.clone().map(OrderedKeymapValue),
            removed_modes: config.removed_modes.is_some(),
            removed_namespaces: config.removed_namespaces.is_some(),
            unread_tables: config.unread_tables.is_some(),
            buffer_types: config.buffer_types.clone().map(OrderedKeymapValue),
        }
    }
}
impl App {
    pub(crate) fn key_configuration_errors(&self) -> &[String] {
        &self.keymap_compilation.1.errors
    }

    fn keymaps_for_reload(&mut self, config: &Config) -> ConfiguredKeymaps {
        let source = KeymapConfiguration::from(config);
        if self.keymap_compilation.0 != source {
            self.keymap_compilation = (source, compile_configured_keymaps(config));
        }
        self.keymap_compilation.1.clone()
    }
}

struct KeymapMemo {
    entries: Mutex<VecDeque<(KeymapConfiguration, Arc<OnceLock<ConfiguredKeymaps>>)>>,
}

impl KeymapMemo {
    const CAPACITY: usize = 8;

    const fn new() -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
        }
    }

    fn get_or_init(
        &self,
        key: KeymapConfiguration,
        compile: impl FnOnce() -> ConfiguredKeymaps,
    ) -> ConfiguredKeymaps {
        let cell = {
            let mut entries = self.entries.lock().expect("keymap memo lock poisoned");
            let cell = if let Some(position) = entries.iter().position(|(stored, _)| *stored == key)
            {
                entries.remove(position).expect("located entry").1
            } else {
                if entries.len() == Self::CAPACITY {
                    entries.pop_front();
                }
                Arc::new(OnceLock::new())
            };
            entries.push_back((key, Arc::clone(&cell)));
            cell
        };
        // Compilation can recurse through fallbacks or panic. Neither holds
        // the memo lock; a panic leaves this cell available for another try.
        cell.get_or_init(compile).clone()
    }
}

/// Compiles the `keys` section exactly as startup does.
///
/// Startup and configuration reload share this so a binding accepted at one
/// cannot be refused at the other, which is what keeps dispatch, help, and
/// key hints reading the same registry after a reload.
pub(crate) fn compile_configured_keymaps(config: &Config) -> ConfiguredKeymaps {
    static MEMO: KeymapMemo = KeymapMemo::new();
    let key = KeymapConfiguration::from(config);
    let compile = |key| MEMO.get_or_init(key, || compile_configured_keymaps_uncached(config));
    // Tests run side by side, each on a thread of its own, and between them
    // compile far more configurations than the memo keeps. Each test keeps
    // what it compiled for itself too, where no other test reads it.
    #[cfg(test)]
    {
        thread_local! {
            static TEST_MEMO: KeymapMemo = const { KeymapMemo::new() };
        }
        TEST_MEMO.with(|memo| memo.get_or_init(key.clone(), || compile(key)))
    }
    #[cfg(not(test))]
    compile(key)
}

fn compile_configured_keymaps_uncached(config: &Config) -> ConfiguredKeymaps {
    use crate::keymap::configured::{FlowCheck, has_mistake};
    let marker = match config.verified_keymaps.as_ref() {
        Some(store)
            if crate::keymap::configured::may_run_flow(config)
                && crate::keymap::configured::removed_members(config).is_empty() =>
        {
            crate::verified_keymaps::Store::key(config).map(|key| (store, key))
        }
        _ => None,
    };
    let mut flow = if marker
        .as_ref()
        .is_some_and(|(store, key)| store.contains(key))
    {
        FlowCheck::Trusted
    } else {
        FlowCheck::verifying()
    };
    let mut errors = Vec::new();
    let mut advice = Vec::new();
    let mut rejected = 0;
    let keymaps = (!config.editor.selecting_motions
        || config.keys.is_some()
        || config.tables.is_some()
        || config.pointer.is_some()
        || config.removed_modes.is_some()
        || config.removed_namespaces.is_some()
        || config.unread_tables.is_some()
        || config.buffer_types.is_some()
        || !config.macro_errors.is_empty()
        || !config.fragment_errors.is_empty())
    .then(|| {
        let defaults = keymap_for(false);
        let fast = keymap_for(true);
        let normal =
            crate::keymap::configured::compile_configuration_checked(config, &defaults, &mut flow);
        let fast =
            crate::keymap::configured::compile_configuration_checked(config, &fast, &mut flow);
        if normal.errors == fast.errors {
            errors.extend(normal.errors.iter().cloned());
        } else {
            for error in normal
                .errors
                .iter()
                .filter(|error| has_mistake(&fast.errors, error))
            {
                errors.push(error.clone());
            }
            errors.extend(
                normal
                    .errors
                    .iter()
                    .filter(|error| !has_mistake(&fast.errors, error))
                    .map(|error| format!("fast_pane_keys=false: {error}")),
            );
            errors.extend(
                fast.errors
                    .iter()
                    .filter(|error| !has_mistake(&normal.errors, error))
                    .map(|error| format!("fast_pane_keys=true: {error}")),
            );
        }
        // Labelled as the errors are: what both variants report as it is,
        // and what only one does with the variant's name.
        advice.extend(
            normal
                .advice
                .iter()
                .map(|line| match fast.advice.contains(line) {
                    true => line.clone(),
                    false => format!("fast_pane_keys=false: {line}"),
                }),
        );
        advice.extend(
            fast.advice
                .iter()
                .filter(|line| !normal.advice.contains(line))
                .map(|line| format!("fast_pane_keys=true: {line}")),
        );
        // A directory or a member that is no longer read rejects no entry of
        // the keys. Both are known from the configuration itself, so its
        // reports are told apart by what they are rather than by their text,
        // which a key's own report could end with.
        let removed = crate::keymap::configured::removed_members(config);
        rejected = crate::keymap::configured::rejected_entry_count(
            normal
                .errors
                .iter()
                .chain(&fast.errors)
                .filter(|error| !config.fragment_errors.contains(error))
                .filter(|error| !removed.contains(error))
                .map(String::as_str),
        );
        [normal.keymap, fast.keymap]
    });
    if flow.recordable()
        && let Some((store, key)) = marker
    {
        store.record(&key);
    }
    ConfiguredKeymaps {
        keymaps,
        errors,
        advice,
        rejected,
    }
}

fn startup_status(errors: &[RegistryError], help: &str) -> String {
    if errors.is_empty() {
        help.to_owned()
    } else {
        format!("{help} │ {}", registry_failure_summary(errors))
    }
}

fn registry_failure_summary(errors: &[RegistryError]) -> String {
    format!(
        "{} grammar(s) unavailable: {}",
        errors.len(),
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    )
}

fn fold_degradation_suffix(issue_count: usize, truncated: bool) -> String {
    match (issue_count, truncated) {
        (0, false) => String::new(),
        (0, true) => " · partial (fold limit reached)".to_owned(),
        (issues, false) => format!(" · degraded ({issues} syntax issue(s))"),
        (issues, true) => {
            format!(" · partial ({issues} syntax issue(s); fold limit reached)")
        }
    }
}

#[cfg(test)]
mod tests;
