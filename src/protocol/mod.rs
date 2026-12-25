// SPDX-License-Identifier: MPL-2.0

//! Private, versioned DTOs used only by bundled local clients.
//!
//! Workspace values deliberately do not implement serialization. Conversion
//! happens here so changing a core representation cannot silently change the
//! socket contract.

use std::fmt;

use serde::{Deserialize, Serialize};

mod frame;
mod input;
mod launch;
pub use launch::LaunchTarget;

pub use frame::{
    EditorDamageFrame, EditorSnapshot, ExternalFileStatus, FrameId, HostFrame, SnapshotRow,
    TerminalDamageFrame,
};
pub use input::{FrameGeometry, InputEvent, PointerEvent, Rect};

// Platform-local bytes: raw Unix paths or lossless Windows UTF-16LE units.
pub use crate::native_path::{decode_path, encode_path};

use crate::app::{
    CommandOutcome as CoreCommandOutcome, PromptKind as CorePromptKind,
    SearchMode as CoreSearchMode,
};
use crate::workspace::{
    BufferContents as CoreBufferContents, BufferId as CoreBufferId,
    BufferMetadata as CoreBufferMetadata, BufferRevision as CoreBufferRevision,
    SessionPreview as CoreSessionPreview, SessionPreviewPane as CoreSessionPreviewPane,
    SessionPreviewPaneKind as CoreSessionPreviewPaneKind, WaitStatus as CoreWaitStatus,
    WaitToken as CoreWaitToken,
};

/// Moves whenever the wire surface gains a case a peer of the previous version
/// cannot serve, so that bundled installations which have drifted apart fail at
/// the handshake instead of part-way through a command. Version 4 added the
/// `join-delimiter` prompt: a host still running the previous binary owns the
/// keymap, and would answer `Space p j` with an unbound-key error rather than
/// the prompt the newer client is waiting to render. Version 6 replaces the
/// two numeric-setting prompt cases with one registry-keyed value prompt.
/// Version 7 adds content alignment to a pane frame: a host still running the
/// previous binary sends no indent and no padding rows, and a newer client
/// would draw a centred page against the left edge of the pane. Version 8 adds
/// mixed-length jump-label roles, active-pane jump dimming, and the immediate
/// label colour to frames. Version 9 gives jump-dimmed text its own theme role.
/// Version 10 adds fuzzy-grep match roles and preserves semantic match spans in
/// picker previews. Version 11 adopts the UI vocabulary in frame geometry,
/// carries notification counts and row severities, interaction-line fields,
/// and semantic notification colours. Version 12 adds matched full-text picker
/// previews for commit search. Version 13 adds persistent host naming for the
/// bundled lifecycle-management client. Version 14 carries the directory chosen
/// by `:quit-here` on the exit response: the editor that chooses it runs in
/// the host, while the file a shell wrapper reads belongs to the client, so a
/// host still running the previous binary would exit without ever reporting
/// where the shell should go. Version 15 lets a client report a message for the
/// editor to show, which is how a client that could not reach a destination
/// workspace explains why it stayed on the one it was already attached to.
/// Version 16 carries the editor working directory with a workspace-switch
/// selector, so relative paths retain `:cd` semantics across the host/client
/// boundary without converting exact names or ID prefixes into paths. Version
/// 17 replaces active-buffer identity in the global status snapshot with the
/// editor working directory; older clients would otherwise continue to label
/// that value as a file.
/// Version 18 combines those additions with semantic overlay purpose, input,
/// action, layout, row-bound fields, and changed-line count roles from the
/// editor protocol.
/// Version 19 reports how many buffers hold unsaved work in the health
/// response. It is the host's own answer rather than a count a client derives
/// from the buffer list, so a listing cannot call a workspace clean that the
/// host would refuse to stop; a scratch buffer is excluded from both.
/// Version 20 gives a pane frame its terminal cells. The field is required
/// rather than optional on the wire, so a host still running the previous
/// binary sends a frame a newer client cannot deserialize at all — not a frame
/// it would draw wrongly. That is a case the handshake has to reject, which is
/// what this number is for. Version 21 makes terminal and wait-request counts
/// part of host health and adds an explicit force-shutdown request. Older
/// clients must not mistake a host with a live terminal for a clean one.
/// Version 22 adds revisioned terminal row damage and explicit full-frame
/// resynchronization after a stale base.
/// Version 23 adds the contextual catalog-rename prompt returned by the
/// persistent-session manager's action overlay.
/// Version 24 adds bounded repetition counts to pointer requests so attached
/// clients can coalesce wheel bursts without losing their semantic distance.
/// Version 25 adds terminal jump-label highlight roles. An older client cannot
/// deserialize those enum variants and must be rejected by the handshake.
/// Version 26 renames the persistent-session rename prompt on the wire so
/// bundled clients cannot present the superseded workspace terminology.
/// Version 27 adds the command-mode pane dimming flag and the fourth mode
/// cursor colour. An older client would draw undimmed panes and has no field
/// to put the Command caret colour in.
/// Version 28 separates live terminal Normal from review and makes directional
/// pane focus leave Terminal Insert in live Normal. The workspace host owns
/// key dispatch, so an older host would otherwise accept a newer client while
/// continuing to execute the superseded two-step motions.
/// Version 29 carries the workspace's session number in the status snapshot
/// and adds the session-number prompt. An older client cannot deserialize the
/// prompt. The snapshot field defaults on the wire, so the shape alone would
/// survive an older host, but the handshake still rejects one: a client
/// drawing `[S1]` beside a workspace whose host cannot report a number would
/// show every session as unnumbered rather than showing nothing, which is a
/// wrong answer rather than a missing one.
/// Version 30 carries contextual row availability in owned overlays so an
/// attached client dims unavailable key-hint namespaces just like standalone.
/// Version 31 carries per-row dimming beside that availability, so a stopped
/// session in an attached client's list reads as dormant rather than as one
/// more running row. An older client has no field to put it in and would
/// draw every session at full weight.
/// Version 32 makes every pane-focus route enter live Insert on a terminal
/// destination. The host owns this mode transition, so an older host would
/// otherwise retain the superseded directional-focus behavior.
/// Version 33 requests disambiguated Ctrl-key reporting from macOS terminals.
/// Physical terminal input is client-owned, so an older attached client would
/// otherwise retain the superseded two-step terminal pane motions even when
/// the workspace host was built with the correction.
/// Version 34 carries the maximized presentation in a pane title, so an
/// attached client marks `:zen` and `:fullscreen` the way standalone does. The
/// field is required rather than optional on the wire, so a host still running
/// the previous binary sends a title a newer client cannot deserialize at all.
/// Version 35 adds a bounded semantic session preview for the persistent-
/// session manager. A previous host cannot answer the new control request, so
/// the handshake rejects it before the manager waits for a response it will
/// never receive.
/// Version 36 preserves a terminal's captured review when pane focus returns
/// to it. The host owns focus and mode transitions, so an older host would
/// otherwise discard review requested through a newer attached client.
/// Version 37 carries the whitespace theme role and semantic whitespace runs.
/// An older attached client would otherwise render the markers as ordinary
/// syntax-coloured text or fail to deserialize the resolved theme.
/// Version 38 reports how many buffers a host holds open, beside the count of
/// those holding unsaved work. The session manager states the number as a fact
/// about the session, and a host still running the previous binary has no
/// answer to give: every such session would read `Buffers: 0`, which is a
/// wrong answer rather than a missing one. Version 39 adds Replace mode and
/// its resolved caret colour to frames; older peers cannot deserialize either
/// required enum or theme value. Version 40 carries semantic external-file
/// state in pane titles and the global status line; an older attached client
/// would otherwise omit `[STALE]` and hide a conflict retained by the host.
/// Version 41 carries a picker row's pinned trailing column so an older client
/// cannot silently clip the session manager's last-active value.
/// Version 42 carries non-selectable picker column labels so an older attached
/// client cannot silently omit the session manager's headings.
/// Version 43 splits the palette's command colour out of `accent` and carries
/// it as its own required theme value; an older peer has no field for it and
/// cannot deserialize the resolved theme at all.
/// Version 44 adds the `terminal-rename` prompt, which the terminal manager's
/// Rename action opens against a listed session rather than an attached one. A
/// host still running the previous binary owns key dispatch, so it would
/// answer that action by attaching the terminal to the active pane and opening
/// the command prompt instead, and it has no case for the new prompt on the
/// wire. Version 45 adds the `finder-path` prompt used to change the finder
/// scope. An older client has no case for that prompt, while an older host
/// cannot dispatch the action that opens it.
/// Version 46 publishes a completing prompt's path assistance as its own
/// overlay kind, anchored above the interaction line that owns the typed
/// value, and carries the placeholder a query line reads while it is empty.
/// An older client has no case for the kind and would fail to deserialize the
/// frame; an older host publishes the assistance as a centred command palette
/// whose query repeats the interaction line.
/// Version 47 adds the host's bounded completed-terminal-line activity scalar
/// to health. An older host cannot answer the session manager's Status column,
/// so accepting it would silently present unknown activity as current.
/// Version 48 adds the `markup.strikethrough` highlight scope. Theme colours
/// travel as a vector indexed by scope, so a peer built before the scope
/// existed reads every entry after it by one place and would paint namespaces,
/// numbers, and the rest in the colours of their neighbours.
/// Version 49 requires host-owned workspace LSP permission. An older host
/// can start project-aware servers without asking and cannot honor revocation.
/// Version 50 adds session navigation, authenticated parent-terminal requests,
/// and bounded destination inventories.
/// Version 51 adds semantic diagnostic scopes used by application projections.
/// Version 52 reports protected plugin jobs and activity leases, including
/// bounded lease ownership and cancellation state, in session health.
/// Version 53 binds context review input to the last frame actually rendered
/// by its physical frontend; prepared or dropped pages cannot authorize input.
// Version 56 carries typed workspace-switch targets, fixed native publication
// keys and the private two-phase native switch handoff. Version 57 adds the
// native frontend's drawn-frame readiness acknowledgment. Version 58 adds the
// parent-only nonfinal native commit acknowledgment and its original-frontend
// confirmation. Version 59 carries exact previous-publication history and a
// destination visit with prepared native switches, so a drifted frontend
// cannot commit a switch without visiting the selected resource. This private
// bundled frontend version is independent of the stable runyte-1 plugin API.
// Version 61 carries destination kind/state tints, middle-elision metadata,
// and five required destination theme colours for the unified lists. Older
// peers cannot deserialize the theme or render the same destination rows.
// Version 62 combines those destination rows with live terminal cell previews
// in picker overlays; version 61 peers cannot decode the new preview variant.
// Version 63 adds editor-row damage for persistent-session presentation.
// Version 64 adds a secondary-caret text role and theme colour to bundled
// frames, so older clients cannot safely decode or paint multi-selections.
// Version 65 carries the semantic directory-tree sidebar in editor frames.
// Version 66 adds the directory tree footer to bundled frames.
// Version 67 removes obsolete directory tree staging from frames and health.
// Version 68 adds the directory tree search prompt.
// Version 69 carries directory tree jump labels.
// Version 70 adds semantic commit-network hash, HEAD and lane roles.
// Version 71 adds the native merge review overlay kind and layout.
// Version 72 adds the theme ANSI palette and live terminal colour setting.
// Version 73 carries each pane's relative line-number origin.
// Version 74 adds native media attachment capabilities, pane metadata, media
// actions and requests, and cross-platform paint acknowledgements.
// Version 75 adds zoom-aware vertical PDF media actions.
// Version 76 adds native document preview captures.
// Version 77 adds generation-checked dismissal of those captures.
// Version 78 adds a correlated post-input snapshot for bundled window routing.
// Version 79 carries the live document-preview theme colour setting.
// Version 80 carries pane-drop previews and explicit pointer-capture cancellation.
// Version 81 adds the bounded terminal proposal review layout.
// Version 82 removes that layout with terminal proposals.
// Version 83 carries effective pane pointer gestures for native input routing.
// Version 84 carries effective native-window bindings with painted input frames.
// Version 85 carries effective preview navigation and source identity.
// Version 86 carries pane gesture masks for all three pointer buttons.
// Version 87 carries the full pointer action registry.
// Version 88 adds native media, preview and overflow-dismiss pointer action masks.
// Version 89 distinguishes acknowledged preview focus handoffs from generic forwarding.
// Version 90 adds the preview-zoom pointer action mask.
// Version 91 was reserved for the preview capture change (#78), which landed as 94.
// Version 92 distinguishes deliberate workspace opens from transport reconnects.
// Version 93 adds bounded, one-shot graphical launch targets on native attachments.
// Version 94 admits 1 MiB document captures and larger bounded host responses.
// Version 95 carries keyboard pane-layout previews.
// Version 97 carries compact pane chrome and separator ownership.
// Version 98 carries experimental focus fading settings.
// Version 99 carries the optional inactive-pane focus palette.
// Version 102 carries directional cursor-search prompt identity.
// Version 103 reports the interactive attachment in Health.
// Version 104 reports media view state, replacing the window's own back step.
// Version 105 sends an edit's changed rows, revision and titles as editor damage.
// Version 106 lets a terminal client show the primary caret with its own cursor.
// Version 107 carries the option keys the window guard keeps from window bindings.
// Version 108 adds the side-aligned Zen views to a pane title's maximized
// presentation. An older client cannot deserialize the new enum values, and an
// older host owns command dispatch and does not know `:zen-left` or `:zen-right`.
// Version 109 adds the kind and size of a change to a sidebar tree row, for the
// changes tree of an agent review, and lets a row have no path.
pub const VERSION: u32 = 109;
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_PATHS: usize = 32;
pub const MAX_PATH_BYTES: usize = 32 * 1024;
pub const MAX_COMMAND_BYTES: usize = 16 * 1024;
pub const MAX_NOTIFICATION_BYTES: usize = 16 * 1024;
pub const MAX_INPUT_TEXT_BYTES: usize = crate::input::MAX_TEXT_INPUT_BYTES;
pub const MAX_POINTER_REPETITIONS: u16 = 256;
pub const MAX_FEATURE_GROUPS: usize = 16;
pub const MAX_TRANSACTION_CHANGES: usize = 4096;
pub const MAX_TRANSACTION_TEXT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct BufferId(u64);

impl BufferId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<CoreBufferId> for BufferId {
    fn from(value: CoreBufferId) -> Self {
        Self(value.get())
    }
}

impl From<BufferId> for CoreBufferId {
    fn from(value: BufferId) -> Self {
        Self::from_raw(value.0)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct BufferRevision(u64);

impl BufferRevision {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<CoreBufferRevision> for BufferRevision {
    fn from(value: CoreBufferRevision) -> Self {
        Self(value.get())
    }
}

impl From<BufferRevision> for CoreBufferRevision {
    fn from(value: BufferRevision) -> Self {
        Self::from_raw(value.0)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BufferMetadata {
    pub id: BufferId,
    pub revision: BufferRevision,
    #[serde(default, deserialize_with = "deserialize_optional_path")]
    pub path_bytes: Option<Vec<u8>>,
    pub name: String,
    pub dirty: bool,
    pub read_only: bool,
    pub closed: bool,
}

impl From<CoreBufferMetadata> for BufferMetadata {
    fn from(value: CoreBufferMetadata) -> Self {
        Self {
            id: value.id.into(),
            revision: value.revision.into(),
            path_bytes: value.path.map(|path| encode_path(&path)),
            name: value.name,
            dirty: value.dirty,
            read_only: value.read_only,
            closed: value.closed,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BufferContents {
    pub metadata: BufferMetadata,
    pub text: String,
    pub truncated: bool,
}

impl From<CoreBufferContents> for BufferContents {
    fn from(value: CoreBufferContents) -> Self {
        Self {
            metadata: value.metadata.into(),
            text: value.text,
            truncated: value.truncated,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionPreview {
    pub layout_panes: usize,
    pub panes: Vec<SessionPreviewPane>,
    pub omitted_panes: usize,
    pub other_resources: Vec<String>,
    pub omitted_resources: usize,
}

impl From<CoreSessionPreview> for SessionPreview {
    fn from(value: CoreSessionPreview) -> Self {
        Self {
            layout_panes: value.layout_panes,
            panes: value.panes.into_iter().map(Into::into).collect(),
            omitted_panes: value.omitted_panes,
            other_resources: value.other_resources,
            omitted_resources: value.omitted_resources,
        }
    }
}

impl From<SessionPreview> for CoreSessionPreview {
    fn from(value: SessionPreview) -> Self {
        Self {
            layout_panes: value.layout_panes,
            panes: value.panes.into_iter().map(Into::into).collect(),
            omitted_panes: value.omitted_panes,
            other_resources: value.other_resources,
            omitted_resources: value.omitted_resources,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionPreviewPane {
    pub active: bool,
    pub title: String,
    pub kind: SessionPreviewPaneKind,
    pub start_line: Option<usize>,
    pub lines: Vec<String>,
}

impl From<CoreSessionPreviewPane> for SessionPreviewPane {
    fn from(value: CoreSessionPreviewPane) -> Self {
        Self {
            active: value.active,
            title: value.title,
            kind: value.kind.into(),
            start_line: value.start_line,
            lines: value.lines,
        }
    }
}

impl From<SessionPreviewPane> for CoreSessionPreviewPane {
    fn from(value: SessionPreviewPane) -> Self {
        Self {
            active: value.active,
            title: value.title,
            kind: value.kind.into(),
            start_line: value.start_line,
            lines: value.lines,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SessionPreviewPaneKind {
    Buffer { dirty: bool, read_only: bool },
    Terminal { live: bool },
}

impl From<CoreSessionPreviewPaneKind> for SessionPreviewPaneKind {
    fn from(value: CoreSessionPreviewPaneKind) -> Self {
        match value {
            CoreSessionPreviewPaneKind::Buffer { dirty, read_only } => {
                Self::Buffer { dirty, read_only }
            }
            CoreSessionPreviewPaneKind::Terminal { live } => Self::Terminal { live },
        }
    }
}

impl From<SessionPreviewPaneKind> for CoreSessionPreviewPaneKind {
    fn from(value: SessionPreviewPaneKind) -> Self {
        match value {
            SessionPreviewPaneKind::Buffer { dirty, read_only } => {
                Self::Buffer { dirty, read_only }
            }
            SessionPreviewPaneKind::Terminal { live } => Self::Terminal { live },
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct WaitToken(u64);

impl WaitToken {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for WaitToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl From<CoreWaitToken> for WaitToken {
    fn from(value: CoreWaitToken) -> Self {
        Self(value.get())
    }
}

impl From<WaitToken> for CoreWaitToken {
    fn from(value: WaitToken) -> Self {
        Self::new(value.0)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum WaitStatus {
    Pending {
        buffers: Vec<BufferId>,
        remaining: Vec<BufferId>,
    },
    Completed,
    Cancelled {
        reason: String,
    },
}

impl From<CoreWaitStatus> for WaitStatus {
    fn from(value: CoreWaitStatus) -> Self {
        match value {
            CoreWaitStatus::Pending { buffers, remaining } => Self::Pending {
                buffers: buffers.into_iter().map(Into::into).collect(),
                remaining: remaining.into_iter().map(Into::into).collect(),
            },
            CoreWaitStatus::Completed => Self::Completed,
            CoreWaitStatus::Cancelled { reason } => Self::Cancelled { reason },
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[serde(deny_unknown_fields)]
pub enum ClientRequest {
    Hello {
        protocol: u32,
        features: Vec<FeatureGroup>,
        /// The workspace's project root. The wire key keeps its original
        /// spelling so a new client and an already-running host stay
        /// compatible; only the Rust name is corrected.
        #[serde(rename = "workspace_root_bytes")]
        project_root_bytes: Vec<u8>,
        client_kind: ClientKind,
        client_version: String,
        role: ClientRole,
        geometry: FrameGeometry,
        /// Whether this client can hand a chosen directory to its shell, which
        /// is what makes `:quit-here` meaningful. A host outlives its clients
        /// and each one is launched separately, so the capability travels with
        /// the client rather than being a property of the host.
        #[serde(default)]
        directory_handoff: bool,
        /// Whether the attached frontend can decode and display media panes.
        native_media: bool,
        /// A deliberate startup, attach or workspace switch. Transport-only
        /// reconnects leave this false and preserve the current action echo.
        workspace_open: bool,
    },
    MediaNavigate {
        pane: usize,
        path: Vec<u8>,
        delta: i32,
    },
    /// What the window shows in one media pane, as its zoom and selection
    /// stand once the host's view request `revision` has been applied.
    MediaView {
        pane: usize,
        path: Vec<u8>,
        page: usize,
        revision: u64,
        zoom: f32,
        actual_zoom: Option<f32>,
        selected: bool,
    },
    DismissDocumentPreview {
        pane: usize,
        generation: u64,
    },
    MediaPages {
        path: Vec<u8>,
        pages: usize,
    },
    Input {
        event: InputEvent,
        repeated: bool,
        /// Last frame successfully rendered by the physical frontend.
        presented_frame: Option<FrameId>,
    },
    /// Confirms that the bundled native frontend drew this complete
    /// frame. This establishes attachment readiness only; it is never physical
    /// input or approval for an editor action.
    FrameDrawn {
        frame: FrameId,
    },
    Invoke {
        command: CommandRequest,
    },
    /// A message the client needs the person to see. The attached client draws
    /// only host frames and owns no status line, so anything it discovers on its
    /// own — a destination workspace it could not reach, for instance — has to
    /// be reported through the editor that is on screen.
    Notify {
        message: String,
    },
    /// Finishes a `:cd` that crossed into this workspace from another session.
    SetWorkingDirectory {
        directory: Vec<u8>,
    },
    Health,
    SessionPreview,
    DestinationInventory,
    VisitDestination {
        incarnation: String,
        destination: OpenDestination,
    },
    ParentAttach {
        terminal: u64,
        capability: String,
        selector: Vec<u8>,
        directory: Vec<u8>,
    },
    ParentWait {
        terminal: u64,
        capability: String,
        paths: Vec<Vec<u8>>,
    },
    ParentHandoffResult {
        receipt: String,
        error: Option<String>,
    },
    ListBuffers,
    ReadBuffer {
        buffer: BufferId,
    },
    /// Initial file arguments from the active bundled graphical frontend.
    OpenLaunchTargets {
        targets: Vec<LaunchTarget>,
    },
    OpenBuffers {
        paths: Vec<Vec<u8>>,
        activate: bool,
    },
    ApplyTransaction {
        buffer: BufferId,
        expected: BufferRevision,
        changes: Vec<TransportChange>,
    },
    SaveBuffer {
        buffer: BufferId,
    },
    CloseBuffer {
        buffer: BufferId,
        discard: bool,
    },
    CreateWait {
        paths: Vec<Vec<u8>>,
    },
    AttachWait {
        token: WaitToken,
    },
    WaitStatus {
        token: WaitToken,
    },
    CompleteWaitBuffer {
        token: WaitToken,
        buffer: BufferId,
    },
    CancelWait {
        token: WaitToken,
    },
    RenameHost {
        name: String,
    },
    Pointer {
        event: PointerEvent,
        frame: FrameId,
        repetitions: u16,
    },
    /// Cancels a captured pointer gesture after frontend focus or capture loss.
    CancelPointer,
    Resize {
        geometry: FrameGeometry,
    },
    Resynchronize,
    /// Correlates a complete snapshot prepared after preceding physical input.
    InputBarrier {
        serial: u64,
    },
    /// Completes a source-host-owned native switch after the frontend has
    /// authenticated and rendered the prepared destination.
    NativeSwitchCommit {
        receipt: u64,
    },
    /// Confirms that the original source frontend observed the parent-only
    /// nonfinal commit acknowledgment while it still owns that connection.
    NativeParentSwitchCommitObserved {
        receipt: u64,
    },
    /// Releases a prepared destination while retaining this exact source
    /// attachment.
    NativeSwitchAbort {
        receipt: u64,
    },
    /// The native frontend's immediately preceding authenticated publication.
    /// It is recorded only on the active interactive connection after a
    /// successful source commit, so `:session-previous` selects that exact row.
    #[cfg(windows)]
    NativePreviousPublication {
        #[serde(deserialize_with = "deserialize_path")]
        project_root_bytes: Vec<u8>,
        publication_key: [u8; 32],
    },
    Detach,
    Shutdown,
    ForceShutdown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DestinationVisit {
    pub incarnation: String,
    pub destination: OpenDestination,
}

pub const MAX_DESTINATIONS: usize = 1024;
pub const MAX_DESTINATION_LABEL_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "kebab-case")]
pub enum OpenDestination {
    Buffer(u64),
    Terminal(u64),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenDestinationEntry {
    pub destination: OpenDestination,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest {
    pub name: String,
    pub argument: Option<String>,
    pub frame: FrameId,
    pub buffer: BufferId,
    pub revision: BufferRevision,
}

impl CommandRequest {
    pub fn at(
        name: impl Into<String>,
        frame: FrameId,
        buffer: BufferId,
        revision: BufferRevision,
    ) -> Self {
        Self {
            name: name.into(),
            argument: None,
            frame,
            buffer,
            revision,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", content = "value", rename_all = "kebab-case")]
pub enum CommandOutcome {
    Completed,
    Status(String),
    UserError(String),
    Unavailable(String),
    Confirmation(String),
    Prompt(PromptKind),
    AsynchronousRequest(Option<String>),
}

impl From<CoreCommandOutcome> for CommandOutcome {
    fn from(value: CoreCommandOutcome) -> Self {
        match value {
            CoreCommandOutcome::Completed => Self::Completed,
            CoreCommandOutcome::Status(message) => Self::Status(message),
            CoreCommandOutcome::UserError(message) => Self::UserError(message),
            CoreCommandOutcome::Unavailable(message) => Self::Unavailable(message),
            CoreCommandOutcome::Confirmation(message) => Self::Confirmation(message),
            CoreCommandOutcome::Prompt(kind) => Self::Prompt(kind.into()),
            CoreCommandOutcome::AsynchronousRequest(message) => Self::AsynchronousRequest(message),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum PromptKind {
    Command,
    Search(SearchMode),
    CursorSearch { backward: bool },
    TerminalSearch(SearchMode),
    GlobalSearch(SearchMode),
    FilterSelections { keep: bool },
    Rename,
    SessionRename,
    SessionNumber,
    TerminalRename,
    ExternalProgram,
    NewBranch,
    NewWorktreeBranch,
    WorktreeDestination,
    JoinDelimiter,
    SettingValue(String),
    FinderPath,
    DirectoryTreeAction(TreePromptAction),
    DirectoryTreeSearch,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TreePromptAction {
    New,
    Rename,
    Move,
}

impl From<CorePromptKind> for PromptKind {
    fn from(value: CorePromptKind) -> Self {
        match value {
            CorePromptKind::Command => Self::Command,
            CorePromptKind::Search(mode) => Self::Search(mode.into()),
            CorePromptKind::CursorSearch { backward } => Self::CursorSearch { backward },
            CorePromptKind::TerminalSearch(mode) => Self::TerminalSearch(mode.into()),
            CorePromptKind::GlobalSearch(mode) => Self::GlobalSearch(mode.into()),
            CorePromptKind::FilterSelections { keep } => Self::FilterSelections { keep },
            CorePromptKind::Rename => Self::Rename,
            CorePromptKind::SessionRename => Self::SessionRename,
            CorePromptKind::SessionNumber => Self::SessionNumber,
            CorePromptKind::SaveClosePath { .. } => {
                Self::SettingValue("save and close — path".into())
            }
            CorePromptKind::TerminalRename => Self::TerminalRename,
            CorePromptKind::ExternalProgram => Self::ExternalProgram,
            CorePromptKind::NewBranch => Self::NewBranch,
            CorePromptKind::NewWorktreeBranch => Self::NewWorktreeBranch,
            CorePromptKind::WorktreeDestination => Self::WorktreeDestination,
            CorePromptKind::JoinDelimiter => Self::JoinDelimiter,
            CorePromptKind::IndentationPattern(_) => Self::SettingValue("file pattern".into()),
            CorePromptKind::IndentationValue(setting) => {
                Self::SettingValue(format!("{} override", setting.descriptor().key))
            }
            CorePromptKind::SettingValue(setting) => {
                Self::SettingValue(setting.descriptor().key.to_owned())
            }
            CorePromptKind::FinderPath => Self::FinderPath,
            CorePromptKind::DirectoryTreeSearch => Self::DirectoryTreeSearch,
            CorePromptKind::DirectoryTreeAction(action) => {
                Self::DirectoryTreeAction(match action {
                    crate::app::TreePromptAction::New => TreePromptAction::New,
                    crate::app::TreePromptAction::Rename => TreePromptAction::Rename,
                    crate::app::TreePromptAction::Move => TreePromptAction::Move,
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchMode {
    Insensitive,
    Sensitive,
    Regex,
}

impl From<CoreSearchMode> for SearchMode {
    fn from(value: CoreSearchMode) -> Self {
        match value {
            CoreSearchMode::Insensitive => Self::Insensitive,
            CoreSearchMode::Sensitive => Self::Sensitive,
            CoreSearchMode::Regex => Self::Regex,
        }
    }
}

impl ClientRequest {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Hello {
                features,
                project_root_bytes,
                client_version,
                geometry,
                role,
                workspace_open,
                ..
            } => {
                require(
                    !features.is_empty() && features.len() <= MAX_FEATURE_GROUPS,
                    "invalid feature count",
                )?;
                require(
                    !project_root_bytes.is_empty() && project_root_bytes.len() <= MAX_PATH_BYTES,
                    "invalid workspace identity length",
                )?;
                validate_path_bytes(project_root_bytes)?;
                require(
                    !client_version.is_empty() && client_version.len() <= 128,
                    "invalid client version length",
                )?;
                require(
                    !workspace_open || *role == ClientRole::Interactive,
                    "workspace open requires an interactive client",
                )?;
                geometry.validate()
            }
            Self::MediaNavigate { path, delta, .. } => {
                validate_path_bytes(path)?;
                require(delta.unsigned_abs() <= 10_000, "media delta exceeds limit")
            }
            Self::MediaView {
                path,
                page,
                zoom,
                actual_zoom,
                selected,
                ..
            } => {
                validate_path_bytes(path)?;
                require((1..=10_000).contains(page), "invalid media page")?;
                let state = crate::media::ViewState {
                    zoom: *zoom,
                    actual_zoom: *actual_zoom,
                    selected: *selected,
                };
                require(state.reportable(), "media zoom is outside the limits")
            }
            Self::DismissDocumentPreview { .. } => Ok(()),
            Self::MediaPages { path, pages } => {
                validate_path_bytes(path)?;
                require((1..=10_000).contains(pages), "invalid media page count")
            }
            Self::Input { event, .. } => match event {
                InputEvent::Text(text) => require(
                    text.len() <= MAX_INPUT_TEXT_BYTES,
                    "text input exceeds the protocol limit",
                ),
                InputEvent::Key(key) => require(
                    key.modifiers & !0x3f == 0,
                    "key input contains unsupported modifier bits",
                ),
                InputEvent::ClipboardPaste => Ok(()),
                InputEvent::Pointer(pointer) => require(
                    pointer.modifiers & !0x3f == 0,
                    "pointer input contains unsupported modifier bits",
                ),
            },
            Self::Pointer {
                event, repetitions, ..
            } => {
                require(
                    event.modifiers & !0x3f == 0,
                    "pointer input contains unsupported modifier bits",
                )?;
                require(
                    (1..=MAX_POINTER_REPETITIONS).contains(repetitions),
                    "pointer repetition count is outside the protocol limit",
                )?;
                require(
                    *repetitions == 1
                        || matches!(
                            event.kind,
                            input::PointerEventKind::ScrollUp
                                | input::PointerEventKind::ScrollDown
                                | input::PointerEventKind::ScrollLeft
                                | input::PointerEventKind::ScrollRight
                        ),
                    "only wheel pointer input may be repeated",
                )
            }
            Self::Invoke { command } => {
                require(
                    !command.name.is_empty()
                        && command.name.len() <= 128
                        && !command.name.chars().any(char::is_whitespace),
                    "command identity is invalid",
                )?;
                require(
                    command
                        .argument
                        .as_ref()
                        .is_none_or(|argument| argument.len() <= MAX_COMMAND_BYTES),
                    "command argument exceeds the protocol limit",
                )
            }
            Self::Notify { message } => require(
                !message.is_empty() && message.len() <= MAX_NOTIFICATION_BYTES,
                "client notification exceeds the protocol limit",
            ),
            Self::SetWorkingDirectory { directory } => validate_path_bytes(directory),
            Self::OpenLaunchTargets { targets } => launch::validate_targets(targets),
            Self::OpenBuffers { paths, .. } | Self::CreateWait { paths } => {
                require(
                    !paths.is_empty() && paths.len() <= MAX_PATHS,
                    "path request must contain 1 to 32 paths",
                )?;
                require(
                    paths
                        .iter()
                        .all(|path| !path.is_empty() && path.len() <= MAX_PATH_BYTES),
                    "path identity exceeds the protocol limit",
                )?;
                paths.iter().try_for_each(|path| validate_path_bytes(path))
            }
            Self::ApplyTransaction { changes, .. } => {
                require(
                    !changes.is_empty() && changes.len() <= MAX_TRANSACTION_CHANGES,
                    "transaction must contain 1 to 4096 changes",
                )?;
                require(
                    changes.iter().all(|change| change.from <= change.to),
                    "transaction ranges must be forward and half-open",
                )?;
                require(
                    changes.windows(2).all(|pair| pair[0].to <= pair[1].from),
                    "transaction ranges must be ordered and non-overlapping",
                )?;
                let text_bytes = changes.iter().try_fold(0_usize, |total, change| {
                    total.checked_add(change.text.len())
                });
                require(
                    text_bytes.is_some_and(|bytes| bytes <= MAX_TRANSACTION_TEXT_BYTES),
                    "transaction text exceeds the protocol limit",
                )
            }
            Self::RenameHost { name } => require(
                !name.is_empty()
                    && name == name.trim()
                    && name.len() <= 64
                    && !name.chars().any(char::is_control),
                "host name is invalid",
            ),
            Self::ParentAttach {
                terminal,
                capability,
                selector,
                directory,
            } => {
                validate_parent_identity(*terminal, capability)?;
                require(
                    !selector.is_empty()
                        && selector.len() <= MAX_PATH_BYTES
                        && !directory.is_empty()
                        && directory.len() <= MAX_PATH_BYTES,
                    "parent attachment path exceeds the protocol limit",
                )?;
                validate_path_bytes(selector)?;
                validate_path_bytes(directory)
            }
            Self::ParentWait {
                terminal,
                capability,
                paths,
            } => {
                validate_parent_identity(*terminal, capability)?;
                require(
                    !paths.is_empty()
                        && paths.len() <= MAX_PATHS
                        && paths
                            .iter()
                            .all(|path| !path.is_empty() && path.len() <= MAX_PATH_BYTES),
                    "parent wait requires 1 to 32 bounded paths",
                )?;
                paths.iter().try_for_each(|path| validate_path_bytes(path))
            }
            Self::ParentHandoffResult { receipt, error } => require(
                receipt.len() == 64
                    && error
                        .as_ref()
                        .is_none_or(|error| error.len() <= MAX_NOTIFICATION_BYTES),
                "parent handoff result exceeds its protocol limit",
            ),
            Self::VisitDestination {
                incarnation,
                destination,
            } => require(
                incarnation.len() == 64
                    && match destination {
                        OpenDestination::Buffer(id) | OpenDestination::Terminal(id) => *id > 0,
                    },
                "destination identity is invalid",
            ),
            Self::Resize { geometry } => geometry.validate(),
            Self::NativeSwitchCommit { receipt }
            | Self::NativeParentSwitchCommitObserved { receipt }
            | Self::NativeSwitchAbort { receipt } => {
                require(*receipt != 0, "native switch receipt is invalid")
            }
            #[cfg(windows)]
            Self::NativePreviousPublication {
                project_root_bytes,
                publication_key,
            } => {
                require(
                    !project_root_bytes.is_empty()
                        && project_root_bytes.len() <= MAX_PATH_BYTES
                        && *publication_key != [0; 32],
                    "native previous publication identity is invalid",
                )?;
                validate_path_bytes(project_root_bytes)
            }
            _ => Ok(()),
        }
    }
}

fn validate_parent_identity(terminal: u64, capability: &str) -> Result<(), String> {
    require(
        terminal > 0
            && capability.len() == 64
            && capability.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "parent terminal identity is invalid",
    )
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeatureGroup {
    Snapshots,
    Input,
    Control,
    Buffers,
    Wait,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransportChange {
    pub from: usize,
    pub to: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClientKind {
    Tui,
    Control,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClientRole {
    Interactive,
    Control,
}

/// Which attachment a host holds, and whether its window has drawn it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentHealth {
    /// Equal only for the same attachment, and only while this host runs.
    pub id: u64,
    /// A graphical window rather than a terminal client.
    pub window: bool,
    /// Whether a window has confirmed one of this attachment's frames with
    /// [`ClientRequest::FrameDrawn`]. Absent for a terminal client.
    pub drawn: Option<bool>,
}

/// Bounded host-owned activity metadata; no countdown or plugin payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActivityLeaseHealth {
    pub owner: String,
    pub title: String,
    pub state: ActivityLeaseState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityLeaseState {
    Active,
    Cancelling,
}

impl From<crate::service_health::ActivityLeaseHealth> for ActivityLeaseHealth {
    fn from(value: crate::service_health::ActivityLeaseHealth) -> Self {
        Self {
            owner: value.owner,
            title: value.title,
            state: match value.state {
                crate::service_health::ActivityLeaseState::Active => ActivityLeaseState::Active,
                crate::service_health::ActivityLeaseState::Cancelling => {
                    ActivityLeaseState::Cancelling
                }
            },
        }
    }
}

impl From<ActivityLeaseHealth> for crate::service_health::ActivityLeaseHealth {
    fn from(value: ActivityLeaseHealth) -> Self {
        Self {
            owner: value.owner,
            title: value.title,
            state: match value.state {
                ActivityLeaseState::Active => crate::service_health::ActivityLeaseState::Active,
                ActivityLeaseState::Cancelling => {
                    crate::service_health::ActivityLeaseState::Cancelling
                }
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WorkspaceSwitchTarget {
    UserSelector {
        #[serde(deserialize_with = "deserialize_path")]
        selector_bytes: Vec<u8>,
    },
    Selected {
        #[serde(deserialize_with = "deserialize_path")]
        project_root_bytes: Vec<u8>,
        publication_key: Option<[u8; 32]>,
    },
    Previous,
}

/// Exact native endpoint data offered by the source host. This is a bounded
/// candidate only; the frontend must authenticate the actual pipe peer.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NativeSwitchCandidate {
    pub protocol: u32,
    pub id: String,
    pub name: Option<String>,
    #[serde(deserialize_with = "deserialize_path")]
    pub project_root_bytes: Vec<u8>,
    pub process_pid: u32,
    pub process_creation_time: u64,
    pub incarnation: String,
    pub address: String,
    pub publication_key: [u8; 32],
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum HostResponse {
    InputBarrier {
        serial: u64,
        frame: Box<HostFrame>,
    },
    MediaAction {
        /// First complete frame whose media target includes this action.
        frame: FrameId,
        pane: usize,
        path: Vec<u8>,
        page: usize,
        action: frame::MediaAction,
        revision: u64,
    },
    Welcome {
        protocol: u32,
        pid: u32,
        features: Vec<FeatureGroup>,
        host_version: String,
    },
    Refused {
        message: String,
    },
    Frame {
        frame: Box<HostFrame>,
    },
    TerminalDamage {
        damage: Box<TerminalDamageFrame>,
    },
    EditorDamage {
        damage: Box<EditorDamageFrame>,
    },
    Detached {
        /// Where `:quit-here` asked the invoking shell to go, when this response
        /// came from that command. The client owns the file a shell wrapper
        /// reads, so the host reports the directory rather than writing it.
        #[serde(default, deserialize_with = "deserialize_optional_path")]
        directory_bytes: Option<Vec<u8>>,
    },
    ShuttingDown,
    HostRenamed {
        name: String,
    },
    SwitchWorkspace {
        target: Box<WorkspaceSwitchTarget>,
        #[serde(deserialize_with = "deserialize_path")]
        working_directory_bytes: Vec<u8>,
        running_only: bool,
        visit: Option<DestinationVisit>,
        /// The client asks the destination to adopt `working_directory_bytes`.
        #[serde(default)]
        arrive_in_working_directory: bool,
    },
    /// A provisional native handoff. The source attachment remains reserved
    /// until its own connection receives a matching commit or abort.
    NativeSwitchPrepared {
        receipt: u64,
        candidate: Box<NativeSwitchCandidate>,
        #[serde(default)]
        visit: Option<DestinationVisit>,
    },
    NativeSwitchUnchanged,
    #[cfg(windows)]
    NativePreviousPublicationRecorded,
    /// The source host accepted a parent-owned commit but retains the source
    /// reservation and child until the original frontend confirms this reply.
    NativeParentSwitchCommitAccepted {
        receipt: u64,
    },
    NativeSwitchAborted {
        receipt: u64,
    },
    NativeSwitchCommitted {
        receipt: u64,
    },
    ParentSwitchWorkspace {
        #[serde(deserialize_with = "deserialize_path")]
        selector: Vec<u8>,
        #[serde(deserialize_with = "deserialize_path")]
        directory: Vec<u8>,
        receipt: String,
    },
    ParentAttached,
    DestinationInventory {
        incarnation: String,
        entries: Vec<OpenDestinationEntry>,
        truncated: bool,
    },
    DestinationVisitResult {
        error: Option<String>,
    },

    Error {
        message: String,
    },
    Health {
        plugin_jobs: usize,
        activity_leases: usize,
        activities: Box<[ActivityLeaseHealth]>,
        protocol: u32,
        pid: u32,
        interactive_attached: bool,
        /// Live buffers holding unsaved work, which is what makes this
        /// workspace refuse to stop. The scratch buffer is not one of them.
        unsaved_buffers: usize,
        /// Every buffer the host holds open, unsaved or not. Reported rather
        /// than derived from the buffer list so a listing and the host agree
        /// about what this session is holding without transferring it.
        open_buffers: usize,
        /// Pending editor-wait requests protected by the same lifecycle rule.
        pending_wait_requests: usize,
        /// Children that are still running. Exited retained screens are not
        /// live state and do not keep a clean host alive.
        live_terminals: usize,
        /// All retained terminal sessions, including exited screens.
        terminal_sessions: usize,
        /// Latest creation/completed-line baseline among live terminals, in
        /// whole Unix seconds. `None` means this host has no live terminal.
        terminal_line_activity_unix_seconds: Option<u64>,
        unread_terminals: usize,
        terminal_bell: bool,
        /// The interactive attachment, when there is one.
        #[serde(default)]
        attachment: Option<Box<AttachmentHealth>>,
    },
    SessionPreview {
        preview: SessionPreview,
    },
    CommandResult {
        outcome: CommandOutcome,
    },
    Buffers {
        buffers: Vec<BufferMetadata>,
    },
    Buffer {
        buffer: BufferContents,
    },
    Opened {
        buffers: Vec<BufferId>,
    },
    TransactionApplied {
        buffer: BufferId,
        revision: BufferRevision,
    },
    StaleRevision {
        buffer: BufferId,
        expected: BufferRevision,
        actual: BufferRevision,
    },
    Saved {
        buffer: BufferId,
        revision: BufferRevision,
    },
    Closed {
        buffer: BufferId,
    },
    WaitCreated {
        token: WaitToken,
        buffers: Vec<BufferId>,
        interactive_attached: bool,
    },
    WaitState {
        token: WaitToken,
        status: WaitStatus,
        interactive_attached: bool,
    },
}

pub fn validate_welcome(response: &HostResponse, interactive: bool) -> Result<(), String> {
    let HostResponse::Welcome {
        protocol,
        features,
        host_version,
        ..
    } = response
    else {
        return Err("workspace host did not send a welcome response".to_owned());
    };
    require(
        *protocol == VERSION,
        "workspace host welcome uses an incompatible protocol",
    )?;
    let expected: &[FeatureGroup] = if interactive {
        &[
            FeatureGroup::Snapshots,
            FeatureGroup::Input,
            FeatureGroup::Buffers,
            FeatureGroup::Wait,
        ]
    } else {
        &[
            FeatureGroup::Control,
            FeatureGroup::Buffers,
            FeatureGroup::Wait,
        ]
    };
    require(
        features.as_slice() == expected,
        "workspace host welcome has an incompatible feature set",
    )?;
    require(
        !host_version.is_empty() && host_version.len() <= 128,
        "workspace host welcome has an invalid version",
    )
}

fn validate_path_bytes(bytes: &[u8]) -> Result<(), String> {
    require(
        !bytes.is_empty() && bytes.len() <= MAX_PATH_BYTES,
        "path identity exceeds the protocol limit",
    )?;
    crate::native_path::validate_encoding(bytes).map_err(|error| error.to_string())
}

fn deserialize_path<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let bytes = Vec::<u8>::deserialize(deserializer)?;
    validate_path_bytes(&bytes).map_err(serde::de::Error::custom)?;
    Ok(bytes)
}

fn deserialize_optional_path<'de, D>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let bytes = Option::<Vec<u8>>::deserialize(deserializer)?;
    if let Some(path) = bytes.as_deref() {
        validate_path_bytes(path).map_err(serde::de::Error::custom)?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_interactive_hello_can_request_a_workspace_opening_echo() {
        let mut hello = ClientRequest::Hello {
            protocol: VERSION,
            features: vec![FeatureGroup::Snapshots],
            project_root_bytes: encode_path(std::path::Path::new("fixture")),
            client_kind: ClientKind::Tui,
            client_version: CLIENT_VERSION.to_owned(),
            role: ClientRole::Interactive,
            geometry: input::FrameGeometry::default(),
            directory_handoff: false,
            native_media: false,
            workspace_open: true,
        };
        assert!(hello.validate().is_ok());
        if let ClientRequest::Hello { role, .. } = &mut hello {
            *role = ClientRole::Control;
        }
        assert_eq!(
            hello.validate().unwrap_err(),
            "workspace open requires an interactive client"
        );
        if let ClientRequest::Hello { workspace_open, .. } = &mut hello {
            *workspace_open = false;
        }
        assert!(hello.validate().is_ok());
    }

    fn path_requests(bytes: Vec<u8>) -> Vec<ClientRequest> {
        let valid = encode_path(std::path::Path::new("valid"));
        vec![
            ClientRequest::Hello {
                workspace_open: false,
                protocol: VERSION,
                features: vec![FeatureGroup::Snapshots],
                project_root_bytes: bytes.clone(),
                client_kind: ClientKind::Tui,
                client_version: CLIENT_VERSION.to_owned(),
                role: ClientRole::Interactive,
                geometry: FrameGeometry::default(),
                native_media: false,
                directory_handoff: false,
            },
            ClientRequest::OpenBuffers {
                paths: vec![valid.clone(), bytes.clone()],
                activate: true,
            },
            ClientRequest::CreateWait {
                paths: vec![valid.clone(), bytes.clone()],
            },
            ClientRequest::ParentWait {
                terminal: 1,
                capability: "a".repeat(64),
                paths: vec![valid.clone(), bytes.clone()],
            },
            ClientRequest::ParentAttach {
                terminal: 1,
                capability: "a".repeat(64),
                selector: bytes.clone(),
                directory: valid.clone(),
            },
            ClientRequest::ParentAttach {
                terminal: 1,
                capability: "a".repeat(64),
                selector: valid,
                directory: bytes,
            },
        ]
    }

    fn path_responses(bytes: Vec<u8>) -> Vec<HostResponse> {
        let valid = encode_path(std::path::Path::new("valid"));
        let metadata = BufferMetadata {
            id: BufferId(1),
            revision: BufferRevision(1),
            path_bytes: Some(bytes.clone()),
            name: "file".to_owned(),
            dirty: false,
            read_only: false,
            closed: false,
        };
        vec![
            HostResponse::Detached {
                directory_bytes: Some(bytes.clone()),
            },
            HostResponse::SwitchWorkspace {
                target: Box::new(WorkspaceSwitchTarget::UserSelector {
                    selector_bytes: bytes.clone(),
                }),
                working_directory_bytes: valid.clone(),
                running_only: false,
                visit: None,
                arrive_in_working_directory: false,
            },
            HostResponse::SwitchWorkspace {
                target: Box::new(WorkspaceSwitchTarget::UserSelector {
                    selector_bytes: valid.clone(),
                }),
                working_directory_bytes: bytes.clone(),
                running_only: false,
                visit: None,
                arrive_in_working_directory: false,
            },
            HostResponse::ParentSwitchWorkspace {
                selector: bytes.clone(),
                directory: valid.clone(),
                receipt: "a".repeat(64),
            },
            HostResponse::ParentSwitchWorkspace {
                selector: valid,
                directory: bytes,
                receipt: "a".repeat(64),
            },
            HostResponse::NativeSwitchPrepared {
                receipt: 1,
                candidate: Box::new(NativeSwitchCandidate {
                    protocol: VERSION,
                    id: "a".repeat(64),
                    name: None,
                    project_root_bytes: metadata.path_bytes.clone().expect("test metadata path"),
                    process_pid: 1,
                    process_creation_time: 1,
                    incarnation: "b".repeat(64),
                    address: r"\\.\pipe\runyte-v1-c".to_owned() + &"c".repeat(63),
                    publication_key: [7; 32],
                }),
                visit: None,
            },
            HostResponse::Buffers {
                buffers: vec![metadata.clone()],
            },
            HostResponse::Buffer {
                buffer: BufferContents {
                    metadata,
                    text: String::new(),
                    truncated: false,
                },
            },
        ]
    }

    fn assert_path_admission(bytes: Vec<u8>, accepted: bool) {
        for request in path_requests(bytes.clone()) {
            let received: ClientRequest =
                serde_json::from_slice(&serde_json::to_vec(&request).unwrap()).unwrap();
            assert_eq!(received.validate().is_ok(), accepted, "{request:?}");
        }
        for response in path_responses(bytes) {
            let received =
                serde_json::from_slice::<HostResponse>(&serde_json::to_vec(&response).unwrap());
            assert_eq!(received.is_ok(), accepted, "{response:?}");
            if accepted {
                assert_eq!(received.unwrap(), response);
            }
        }
    }

    #[test]
    fn all_path_messages_enforce_native_encoding_and_existing_byte_bounds() {
        assert_path_admission(
            encode_path(std::path::Path::new("literal [file] caf\u{e9} \u{1f600}")),
            true,
        );
        assert_path_admission(vec![65; MAX_PATH_BYTES], true);
        assert_path_admission(Vec::new(), false);
        assert_path_admission(vec![65; MAX_PATH_BYTES + 2], false);
        #[cfg(windows)]
        {
            assert_path_admission(vec![65], false);
            // A complete unpaired surrogate is a native path unit, not malformed encoding.
            assert_path_admission(vec![0, 216], true);
        }
        #[cfg(unix)]
        assert_path_admission(vec![0xff, 0x80, b'a'], true);
    }

    #[test]
    fn optional_received_paths_keep_missing_and_null_semantics() {
        let detached = HostResponse::Detached {
            directory_bytes: None,
        };
        let mut value = serde_json::to_value(&detached).unwrap();
        assert_eq!(
            serde_json::from_value::<HostResponse>(value.clone()).unwrap(),
            detached
        );
        value.as_object_mut().unwrap().remove("directory_bytes");
        assert_eq!(
            serde_json::from_value::<HostResponse>(value).unwrap(),
            detached
        );
        let metadata = BufferMetadata {
            id: BufferId(1),
            revision: BufferRevision(1),
            path_bytes: None,
            name: "scratch".to_owned(),
            dirty: false,
            read_only: false,
            closed: false,
        };
        let mut value = serde_json::to_value(&metadata).unwrap();
        assert_eq!(
            serde_json::from_value::<BufferMetadata>(value.clone()).unwrap(),
            metadata
        );
        value.as_object_mut().unwrap().remove("path_bytes");
        assert_eq!(
            serde_json::from_value::<BufferMetadata>(value).unwrap(),
            metadata
        );
    }

    #[test]
    fn activity_health_round_trip_preserves_owner_and_cancellation_without_deadlines() {
        for state in [
            crate::service_health::ActivityLeaseState::Active,
            crate::service_health::ActivityLeaseState::Cancelling,
        ] {
            let core = crate::service_health::ActivityLeaseHealth {
                owner: "remote-watch".into(),
                title: "Observe remote changes".into(),
                state,
            };
            let wire = ActivityLeaseHealth::from(core.clone());
            let encoded = serde_json::to_value(&wire).unwrap();
            assert_eq!(encoded.as_object().unwrap().len(), 3);
            assert_eq!(encoded["owner"], "remote-watch");
            assert_eq!(encoded["state"], state.label());
            let decoded: ActivityLeaseHealth = serde_json::from_value(encoded).unwrap();
            assert_eq!(
                crate::service_health::ActivityLeaseHealth::from(decoded),
                core
            );
        }
    }

    #[test]
    fn protocol_version_and_request_bounds_are_explicit() {
        assert_eq!(VERSION, 109);
        let oversized_command = ClientRequest::Invoke {
            command: CommandRequest {
                name: "open".to_owned(),
                argument: Some("x".repeat(MAX_COMMAND_BYTES + 1)),
                frame: FrameId::from_raw(1),
                buffer: BufferId(1),
                revision: BufferRevision(1),
            },
        };
        assert!(oversized_command.validate().is_err());
        let too_many_paths = ClientRequest::CreateWait {
            paths: vec![encode_path(std::path::Path::new("file")); MAX_PATHS + 1],
        };
        assert!(too_many_paths.validate().is_err());
        let oversized_transaction = ClientRequest::ApplyTransaction {
            buffer: BufferId(1),
            expected: BufferRevision(1),
            changes: vec![TransportChange {
                from: 0,
                to: 0,
                text: "x".repeat(MAX_TRANSACTION_TEXT_BYTES + 1),
            }],
        };
        assert!(oversized_transaction.validate().is_err());
        assert!(
            ClientRequest::Notify {
                message: "x".repeat(MAX_NOTIFICATION_BYTES + 1),
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::Resize {
                geometry: FrameGeometry {
                    screen: Rect {
                        width: 4096,
                        height: 4096,
                        ..Rect::default()
                    },
                    ..FrameGeometry::default()
                },
            }
            .validate()
            .is_err()
        );
        let overflowing = Rect {
            x: u16::MAX,
            width: 1,
            ..Rect::default()
        };
        assert!(
            ClientRequest::Resize {
                geometry: FrameGeometry {
                    screen: overflowing,
                    editor: overflowing,
                    global_status_line: overflowing,
                    interaction_line: overflowing,
                },
            }
            .validate()
            .is_err()
        );
        let maximum = FrameGeometry {
            screen: Rect {
                width: 256,
                height: 128,
                ..Rect::default()
            },
            ..FrameGeometry::default()
        };
        assert_eq!(
            usize::from(256_u16) * usize::from(128_u16),
            input::FrameGeometry::MAX_CELLS
        );
        assert!(
            ClientRequest::Resize { geometry: maximum }
                .validate()
                .is_ok()
        );
        assert!(
            ClientRequest::Resize {
                geometry: FrameGeometry {
                    screen: Rect {
                        width: 257,
                        height: 128,
                        ..Rect::default()
                    },
                    ..FrameGeometry::default()
                },
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::Resize {
                geometry: FrameGeometry {
                    screen: Rect {
                        width: 80,
                        height: 24,
                        ..Rect::default()
                    },
                    editor: Rect {
                        x: 79,
                        width: 2,
                        ..Rect::default()
                    },
                    ..FrameGeometry::default()
                },
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::RenameHost {
                name: " x".to_owned(),
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::RenameHost {
                name: "x".repeat(65),
            }
            .validate()
            .is_err()
        );

        let wheel = input::PointerEvent {
            kind: input::PointerEventKind::ScrollDown,
            column: 4,
            row: 2,
            modifiers: 0,
        };
        assert!(
            ClientRequest::Pointer {
                event: wheel,
                frame: FrameId::from_raw(1),
                repetitions: MAX_POINTER_REPETITIONS,
            }
            .validate()
            .is_ok()
        );
        for repetitions in [0, MAX_POINTER_REPETITIONS + 1] {
            assert!(
                ClientRequest::Pointer {
                    event: wheel,
                    frame: FrameId::from_raw(1),
                    repetitions,
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            ClientRequest::Pointer {
                event: input::PointerEvent {
                    kind: input::PointerEventKind::Down(input::PointerButton::Left),
                    ..wheel
                },
                frame: FrameId::from_raw(1),
                repetitions: 2,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn workspace_switch_targets_round_trip_and_reject_malformed_keys() {
        let key = [7_u8; 32];
        let response = HostResponse::SwitchWorkspace {
            target: Box::new(WorkspaceSwitchTarget::Selected {
                project_root_bytes: encode_path(std::path::Path::new("project")),
                publication_key: Some(key),
            }),
            working_directory_bytes: encode_path(std::path::Path::new("working")),
            running_only: true,
            visit: None,
            arrive_in_working_directory: false,
        };
        let encoded = serde_json::to_value(&response).unwrap();
        assert_eq!(
            serde_json::from_value::<HostResponse>(encoded.clone()).unwrap(),
            response
        );

        let mut malformed = encoded;
        malformed["target"]["publication_key"] = serde_json::json!(vec![7_u8; 31]);
        assert!(serde_json::from_value::<HostResponse>(malformed).is_err());

        let mut misspelled = serde_json::to_value(&response).unwrap();
        let key = misspelled["target"]
            .as_object_mut()
            .unwrap()
            .remove("publication_key")
            .unwrap();
        misspelled["target"]["publication-keey"] = key;
        assert!(serde_json::from_value::<HostResponse>(misspelled).is_err());

        for target in [
            WorkspaceSwitchTarget::UserSelector {
                selector_bytes: encode_path(std::path::Path::new("named")),
            },
            WorkspaceSwitchTarget::Previous,
        ] {
            let encoded = serde_json::to_value(&target).unwrap();
            assert_eq!(
                serde_json::from_value::<WorkspaceSwitchTarget>(encoded).unwrap(),
                target
            );
        }
    }

    #[test]
    fn native_switch_receipts_and_candidate_fields_are_strict() {
        assert!(
            ClientRequest::NativeSwitchCommit { receipt: 0 }
                .validate()
                .is_err()
        );
        assert!(
            ClientRequest::NativeParentSwitchCommitObserved { receipt: 0 }
                .validate()
                .is_err()
        );
        assert!(
            ClientRequest::NativeSwitchAbort { receipt: 9 }
                .validate()
                .is_ok()
        );
        let response = HostResponse::NativeSwitchPrepared {
            receipt: 4,
            candidate: Box::new(NativeSwitchCandidate {
                protocol: VERSION,
                id: "a".repeat(64),
                name: Some("second".into()),
                project_root_bytes: encode_path(std::path::Path::new("project")),
                process_pid: 7,
                process_creation_time: 8,
                incarnation: "b".repeat(64),
                address: r"\\.\pipe\runyte-v1-c".to_owned() + &"c".repeat(63),
                publication_key: [9; 32],
            }),
            visit: None,
        };
        let encoded = serde_json::to_value(&response).unwrap();
        assert_eq!(
            serde_json::from_value::<HostResponse>(encoded.clone()).unwrap(),
            response
        );
        let mut malformed = encoded;
        malformed["candidate"]["project_root_bytes"] = serde_json::json!([]);
        assert!(serde_json::from_value::<HostResponse>(malformed).is_err());

        let mut unknown = serde_json::to_value(&response).unwrap();
        unknown["candidate"]["pid_hint"] = serde_json::json!(7);
        assert!(serde_json::from_value::<HostResponse>(unknown).is_err());
    }

    #[test]
    fn request_decoding_rejects_unknown_fields() {
        let top_level = r#"{"type":"resize","geometry":{"screen":{"x":0,"y":0,"width":80,"height":24},"editor":{"x":0,"y":0,"width":80,"height":22},"global_status_line":{"x":0,"y":22,"width":80,"height":1},"interaction_line":{"x":0,"y":23,"width":80,"height":1}},"force":true}"#;
        assert!(serde_json::from_str::<ClientRequest>(top_level).is_err());

        let nested = r#"{"type":"resize","geometry":{"screen":{"x":0,"y":0,"width":80,"height":24,"depth":8},"editor":{"x":0,"y":0,"width":80,"height":22},"global_status_line":{"x":0,"y":22,"width":80,"height":1},"interaction_line":{"x":0,"y":23,"width":80,"height":1}}}"#;
        assert!(serde_json::from_str::<ClientRequest>(nested).is_err());
    }

    #[test]
    fn maximum_terminal_geometry_fits_the_wire_frame_budget() {
        let cell = frame::TerminalCell {
            character: '\u{10ffff}',
            combining: vec!['\u{10ffff}'; crate::terminal::COMBINING_CAPACITY],
            width: 2,
            foreground: frame::TerminalColor::Rgb(255, 255, 255),
            background: frame::TerminalColor::Rgb(255, 255, 255),
            attributes: u16::MAX,
        };
        let columns = 256;
        let rows = input::FrameGeometry::MAX_CELLS / columns;
        let terminal = frame::TerminalView {
            revision: u64::MAX,
            columns,
            rows: vec![vec![cell; columns]; rows],
            line_ids: vec![Some(u64::MAX); rows],
            cursor: Some((rows - 1, columns - 1)),
            scrollback: usize::MAX,
            live: true,
            review: true,
            newer_output: true,
            highlights: Vec::new(),
        };
        let bytes = serde_json::to_vec(&terminal).unwrap();
        assert!(
            bytes.len() < 8 * 1024 * 1024 - 256 * 1024,
            "maximum terminal view encoded to {} bytes",
            bytes.len()
        );
    }

    #[test]
    fn long_running_action_snapshot_round_trips_over_the_wire() {
        let core = crate::snapshot::LongRunningActionSnapshot {
            label: "Indexing 👩‍💻".to_owned(),
            detail: "/workspace/界".to_owned(),
            elapsed_millis: 1_280,
            cancel_hint: Some(":stop-index".to_owned()),
        };
        let wire: frame::LongRunningActionSnapshot = core.clone().into();
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: frame::LongRunningActionSnapshot = serde_json::from_str(&encoded).unwrap();
        let round_trip: crate::snapshot::LongRunningActionSnapshot = decoded.into();
        assert_eq!(round_trip, core);
    }

    #[test]
    fn notification_frame_values_and_ui_vocabulary_round_trip_over_v11() {
        let counts = crate::notification::NotificationCounts {
            errors: 3,
            warnings: 2,
            infos: 1,
        };
        let wire_counts: frame::NotificationCounts = counts.into();
        let encoded = serde_json::to_string(&wire_counts).unwrap();
        let decoded: frame::NotificationCounts = serde_json::from_str(&encoded).unwrap();
        assert_eq!(
            crate::notification::NotificationCounts::from(decoded),
            counts
        );

        for severity in [
            crate::notification::NotificationSeverity::Error,
            crate::notification::NotificationSeverity::Warning,
            crate::notification::NotificationSeverity::Info,
        ] {
            let wire: frame::NotificationSeverity = severity.into();
            let encoded = serde_json::to_string(&wire).unwrap();
            let decoded: frame::NotificationSeverity = serde_json::from_str(&encoded).unwrap();
            assert_eq!(
                crate::notification::NotificationSeverity::from(decoded),
                severity
            );
        }

        let (_, theme) = crate::config::Config::default().startup_theme().unwrap();
        let wire_theme: frame::Theme = theme.clone().into();
        let encoded = serde_json::to_string(&wire_theme).unwrap();
        let decoded: frame::Theme = serde_json::from_str(&encoded).unwrap();
        let round_trip: crate::config::Theme = decoded.into();
        assert_eq!(round_trip, theme);

        let geometry = crate::app::FrameGeometry {
            screen: crate::layout::Rect {
                x: 0,
                y: 0,
                width: 80,
                height: 24,
            },
            editor: crate::layout::Rect {
                x: 0,
                y: 0,
                width: 80,
                height: 22,
            },
            status: crate::layout::Rect {
                x: 0,
                y: 22,
                width: 80,
                height: 1,
            },
            message: crate::layout::Rect {
                x: 0,
                y: 23,
                width: 80,
                height: 1,
            },
        };
        let wire_geometry: FrameGeometry = geometry.into();
        let encoded = serde_json::to_string(&wire_geometry).unwrap();
        assert!(encoded.contains("global_status_line"), "{encoded}");
        assert!(encoded.contains("interaction_line"), "{encoded}");
        let decoded: FrameGeometry = serde_json::from_str(&encoded).unwrap();
        assert_eq!(crate::app::FrameGeometry::from(decoded), geometry);
    }

    #[test]
    fn fuzzy_grep_snippet_round_trips_match_positions_over_the_wire() {
        let core = crate::snapshot::OverlayPreview::Snippet {
            lines: vec!["context".to_owned(), "direct needle".to_owned()],
            start_row: 4,
            focus_row: 5,
            emphasis: vec![7, 8, 9, 10, 11, 12],
        };
        let wire: frame::OverlayPreview = core.clone().into();
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: frame::OverlayPreview = serde_json::from_str(&encoded).unwrap();
        let round_trip: crate::snapshot::OverlayPreview = decoded.into();
        assert_eq!(round_trip, core);
    }

    #[test]
    fn matched_text_preview_round_trips_match_positions_over_the_wire() {
        let core = crate::snapshot::OverlayPreview::MatchedText {
            lines: vec![
                "Ada · 2026-08-16".to_owned(),
                String::new(),
                "Refresh workspace Git state".to_owned(),
            ],
            emphasis: vec![20, 21, 22, 23, 24, 25, 26, 27, 28],
        };
        let wire: frame::OverlayPreview = core.clone().into();
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: frame::OverlayPreview = serde_json::from_str(&encoded).unwrap();
        let round_trip: crate::snapshot::OverlayPreview = decoded.into();
        assert_eq!(round_trip, core);
    }

    #[test]
    fn workspace_values_convert_without_becoming_serializable() {
        let core = CoreWaitStatus::Pending {
            buffers: vec![CoreBufferId::from_raw(7)],
            remaining: vec![CoreBufferId::from_raw(7)],
        };
        assert_eq!(
            WaitStatus::from(core),
            WaitStatus::Pending {
                buffers: vec![BufferId(7)],
                remaining: vec![BufferId(7)],
            }
        );
    }

    #[test]
    fn semantic_session_preview_round_trips_over_the_wire() {
        let core = CoreSessionPreview {
            layout_panes: 2,
            panes: vec![CoreSessionPreviewPane {
                active: true,
                title: "[file] src/app.rs".to_owned(),
                kind: CoreSessionPreviewPaneKind::Buffer {
                    dirty: true,
                    read_only: false,
                },
                start_line: Some(42),
                lines: vec!["fn preview()".to_owned()],
            }],
            omitted_panes: 1,
            other_resources: vec!["[terminal] tests".to_owned()],
            omitted_resources: 3,
        };

        let wire: SessionPreview = core.clone().into();
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: SessionPreview = serde_json::from_str(&encoded).unwrap();
        let round_trip: CoreSessionPreview = decoded.into();

        assert_eq!(round_trip, core);
    }

    #[test]
    fn welcome_validation_rejects_feature_drift() {
        let response = HostResponse::Welcome {
            protocol: VERSION,
            pid: 1,
            features: vec![FeatureGroup::Control],
            host_version: CLIENT_VERSION.to_owned(),
        };
        assert!(validate_welcome(&response, false).is_err());
    }
    #[test]
    fn parent_requests_and_destination_visits_enforce_scalar_bounds() {
        let request = ClientRequest::ParentAttach {
            terminal: 1,
            capability: "a".repeat(64),
            selector: encode_path(std::path::Path::new("/tmp/next")),
            directory: encode_path(std::path::Path::new("/tmp")),
        };
        assert!(request.validate().is_ok());
        let ClientRequest::ParentAttach {
            terminal,
            capability,
            selector,
            directory,
        } = request
        else {
            unreachable!()
        };
        assert!(
            ClientRequest::ParentAttach {
                terminal: 0,
                capability: capability.clone(),
                selector: selector.clone(),
                directory: directory.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::ParentAttach {
                terminal,
                capability: "not-a-capability".to_owned(),
                selector,
                directory
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::ParentWait {
                terminal,
                capability: capability.clone(),
                paths: vec![encode_path(std::path::Path::new("a")); MAX_PATHS + 1]
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::ParentWait {
                terminal,
                capability,
                paths: vec![encode_path(std::path::Path::new("/tmp/prompt"))]
            }
            .validate()
            .is_ok()
        );
        assert!(
            ClientRequest::VisitDestination {
                incarnation: "a".repeat(64),
                destination: OpenDestination::Buffer(0)
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::SetWorkingDirectory {
                directory: Vec::new()
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::SetWorkingDirectory {
                directory: vec![b'a'; MAX_PATH_BYTES + 1]
            }
            .validate()
            .is_err()
        );
        assert!(
            ClientRequest::ParentHandoffResult {
                receipt: "a".repeat(64),
                error: Some("x".repeat(MAX_NOTIFICATION_BYTES + 1))
            }
            .validate()
            .is_err()
        );
    }
}
