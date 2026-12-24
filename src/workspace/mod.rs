// SPDX-License-Identifier: MPL-2.0

//! In-process workspace ownership and shared service lifecycle values.
//!
//! Standalone and attached deployments use the same [`WorkspaceHost`]. The
//! former calls it directly; a later transport adapter will exchange bounded
//! DTOs without exposing `App` or service implementation types.

#[cfg(unix)]
mod accept;
mod buffers;
#[cfg(unix)]
mod catalog;
#[cfg(any(unix, windows))]
#[cfg_attr(windows, allow(dead_code))] // Native catalog callers follow host acceptance.
mod catalog_values;
pub mod context;
#[cfg(any(unix, windows))]
pub(crate) mod departure;
mod host;
mod identity;
#[cfg(unix)]
pub mod lifecycle;
#[cfg(any(unix, windows))]
pub mod parent;
#[cfg(any(unix, windows))]
#[cfg_attr(windows, allow(dead_code))] // Catalog wiring follows native history acceptance.
mod recent_history;
mod service;
#[cfg(any(unix, windows))]
mod session_name;
#[cfg(unix)]
pub mod transport;
// Shared bounded framing and native/Unix adapter support.
#[cfg(any(unix, windows))]
mod transport_shared;
#[cfg(windows)]
pub mod windows_catalog;
#[cfg(windows)]
pub mod windows_control;
#[cfg(windows)]
pub mod windows_endpoint;
#[cfg(windows)]
pub mod windows_lifecycle;
#[cfg(windows)]
pub mod windows_location;
#[cfg(windows)]
pub mod windows_parent_identity;
#[cfg(windows)]
pub mod windows_pipe;
#[cfg(windows)]
mod windows_process_exit;
#[cfg(windows)]
pub struct NativeHostExit(windows_process_exit::ProcessExitWatcher);

#[cfg(windows)]
impl NativeHostExit {
    pub fn new(
        peer: std::sync::Arc<windows_process_identity::PinnedProcess>,
    ) -> std::io::Result<Self> {
        windows_process_exit::ProcessExitWatcher::new(peer).map(Self)
    }

    pub async fn wait(&self) {
        self.0.wait().await;
    }
}
#[cfg(windows)]
pub mod windows_process_identity;
#[cfg(windows)]
pub mod windows_service;
#[cfg(windows)]
pub mod windows_startup;
#[cfg(windows)]
pub mod windows_transport;

pub use buffers::{
    BufferContents, BufferId, BufferMetadata, BufferRevision, WaitStatus, WaitToken,
};
#[cfg(unix)]
pub use catalog::{
    ABBREVIATED_WORKSPACE_ID, RecordedWorkspace, WorkspaceEvent, WorkspaceRow, WorkspaceService,
    WorkspaceServiceHandle, abbreviated_id_width, clear_stopped_sessions, ensure_recent_workspace,
    known_workspaces, known_workspaces_all_namespaces, known_workspaces_for_navigation,
    observed_workspaces, record_recent_workspace, record_workspace_activity,
    recorded_workspace_number, rename_known_workspace, resolve_known_workspace,
    resolve_known_workspace_from_directory,
};
#[cfg(any(unix, windows))]
pub use catalog_values::{
    DestinationInventory, PublicationKey, WorkspaceAttachment, WorkspaceSelection,
};
#[cfg(windows)]
pub use catalog_values::{WorkspaceEvent, WorkspaceRow};
pub use host::{
    BufferRequestError, FrameId, HostCommand, HostEvent, HostFrame, HostInputOutcome,
    HostServiceSubmitError, SessionPreview, SessionPreviewPane, SessionPreviewPaneKind,
    TERMINAL_OUTPUT_QUIET_INTERVAL, WorkspaceHost, WorkspaceServicesStarted,
};
pub use identity::{WORKSPACE_ID_LENGTH, WorkspaceIdentity, workspace_id};
#[cfg(any(unix, windows))]
pub use recent_history::MAX_WORKSPACE_NUMBER;
pub use service::{
    CancellationToken, ServiceKind, ServiceLane, ServiceLifecycle, ServiceOutcome, ServicePhase,
    ServiceProgress, ServiceRequestId, ServiceStateError, ServiceSubmitError, ServiceUpdate,
    ServiceWorker,
};
#[cfg(any(unix, windows))]
pub use session_name::normalize_session_name;
#[cfg(windows)]
pub use windows_service::WorkspaceServiceHandle;
