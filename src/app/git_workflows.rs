// SPDX-License-Identifier: MPL-2.0

//! Editor coordination for Git status, history, branches, worktrees, and mutations.

#[cfg(windows)]
use super::{NativeWorktreeStage, NativeWorktreeTeardown, PendingNativeWorktreeReview};
#[cfg(unix)]
use super::{PendingWorktreeRemovalCheck, WorkspaceRow, WorktreeTeardown, WorktreeTeardownStage};

// Application-module dependencies:
use super::{
    App, AttachedSession, Axis, BindingTarget, BlameLine, BlameRequest, BlameSource, Branch,
    BranchCascade, BranchDeletionConfirmation, BranchDeletionPlan, BranchList, BranchStart,
    BranchSwitch, BranchSwitchConfirmation, Buffer, BufferKind, BufferRevisionGuard,
    COMMIT_INSTRUCTIONS, ColonCommand, CommitDetail, CommitSearchResult, CommitSummary,
    DeletionAuthorization, DiffScope, DiffSession, DiffSide, Duration, FailureClass,
    FileComparison, GeneralWorktreeRow, GeneratedViewIdentity, GitDiscardConfirmation, GitMutation,
    GitOperation, GitProvider, GitRequestId, GitResponse, GitServiceEvent, GitServiceHandle,
    GitServiceProgress, GitServiceState, GitStashConfirmation, GitTracker, HashMap, HashSet,
    Instant, LineChange, ListAction, ListPicker, LogCursor, LogPage, LogRequest, LogViewRequest,
    MAX_BLAME_INPUT_BYTES, MAX_BLAME_LINES, MAX_DIFF_BYTES, Mode, PartialStageSelection, PatchHunk,
    Path, PathBuf, PickerItem, PromptKind, PullRebaseConfirmation, RefreshSpec, Repository,
    RepositoryGeneration, RepositorySnapshot, Result, Selection, StashEntry, StashMutation,
    StashScope, StatusSide, WorkspaceSwitchRequest, Worktree, WorktreeCreate,
    WorktreeRemovalConfirmation, WorktreeRemovalPlan, buffer_language, commit_message_body,
    is_refreshed_projection, selection_is_deliberate,
};

const AUTOMATIC_GIT_INTERACTION_QUIET: Duration = Duration::from_millis(250);
const FILESYSTEM_RECONCILIATION_RETRY_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone)]
struct FilesystemReconciliation {
    repository: Repository,
    spec: RefreshSpec,
}

struct CommitMessageRequest {
    buffer: usize,
    revision: u64,
    pane: usize,
    binding: u64,
    /// The buffer that the message was opened over.
    origin: Option<usize>,
    submitted: super::git_merges::RequestOrigin,
}

/// The commit that a message which is still open was last made into.
struct CommittedMessage {
    text: String,
    /// What Git said of it, or else its subject.
    name: String,
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn completed_worktree_creation_queues_native_directory_handoff() {
        let mut app = App::new(crate::config::Config::default(), None).unwrap();
        app.enable_persistent_session();
        let destination = std::env::temp_dir().join("runyte-created-worktree-target");
        app.attach_created_worktree(destination.clone());
        let request = app.take_workspace_switch().unwrap();
        assert_eq!(
            request.target,
            super::super::WorkspaceSwitchTarget::UserSelector(destination)
        );
        assert!(!request.running_only);
        assert!(!app.should_quit);
    }
}

/// Git-service bookkeeping and semantic row identities owned by the editor's
/// Git integration.
///
/// `App` still coordinates buffers, panes, and prompts, while this component
/// owns the state that exists only to reconcile asynchronous Git work and to
/// keep generated Git views tied to typed repository objects.
pub(super) struct GitWorkflowState {
    /// Whether repository discovery has answered for the current project.
    /// Kept separate from `GitTracker::repository`: `None` means "not a
    /// repository" only after discovery finishes.
    pub(super) comparisons: super::git_comparison::ComparisonState,
    discovery_complete: bool,
    /// The typed discovery failure kept distinct from an authoritative
    /// non-repository result. Command discovery exposes this text so a failed
    /// Git worker cannot masquerade as ordinary capability absence.
    discovery_error: Option<crate::git::GitError>,
    /// What started the discovery in flight, which decides how its answer
    /// is applied.
    discovery_origin: DiscoveryOrigin,
    /// The Git monitor reported `.git` changing while a discovery was already
    /// in flight. That discovery may have looked before the change, so one
    /// more automatic attempt follows an answer of "not a repository".
    automatic_discovery_pending: bool,
    /// Automatic discoveries in a row that found no repository. At
    /// `MAX_AUTOMATIC_DISCOVERY_MISSES` the monitor stops asking until
    /// `:git-refresh`, a found repository, or a new Git service resets it.
    automatic_discovery_misses: u8,
    /// `:git-refresh` was asked from a revision comparison. The comparison
    /// names its repository, so it is re-run only once discovery confirms
    /// that repository is still the project's.
    comparison_after_discovery: bool,
    generation: RepositoryGeneration,
    head_oid: Option<String>,
    progress: HashMap<GitRequestId, GitServiceProgress>,
    action_origins: HashMap<GitRequestId, u64>,
    snapshot_stale: bool,
    /// Filesystem-plan reconciliation waiting for service capacity. Only one
    /// barrier is in flight; changes made after it was submitted accumulate
    /// here for a later barrier rather than being claimed by the older read.
    pending_filesystem_reconciliation: Option<FilesystemReconciliation>,
    filesystem_reconciliation_request: Option<(GitRequestId, FilesystemReconciliation)>,
    filesystem_reconciliation_retry_at: Option<Instant>,
    /// Async diff projections keyed by their durable buffer arena identity.
    diff_buffers: HashMap<usize, (PathBuf, DiffScope)>,
    index_buffer: Option<usize>,
    index_open_requests: HashSet<GitRequestId>,
    /// The newest request for a read-only page, and where it was asked for.
    pub(super) page_request: Option<(GitRequestId, super::git_merges::RequestOrigin)>,
    /// Refreshes that a command asked for, rather than the filesystem monitor
    /// or another answer.
    awaited_refreshes: HashSet<GitRequestId>,
    /// The newest refresh whose successful snapshot should open a commit
    /// message. Commit availability comes from the refreshed index, never the
    /// status cache that happened to exist when the command was entered.
    commit_open_request: Option<(GitRequestId, super::git_merges::RequestOrigin)>,
    /// The newest pull, which may end in a question, and where it was asked
    /// for. The place is gone once another client has attached.
    pull_request: Option<(GitRequestId, Option<super::git_merges::RequestOrigin>)>,
    /// Only this unchanged message may be retired by the matching commit.
    commit_messages: HashMap<GitRequestId, CommitMessageRequest>,
    /// Messages that are committed and still open, because someone was typing
    /// in them or over them.
    committed_messages: HashMap<usize, CommittedMessage>,
    /// Open messages whose last commit was cancelled while Git ran. It may
    /// have been made before a later hook was stopped.
    uncertain_messages: HashSet<usize>,
    /// The newest worktree asked for, and where. Its session opens once Git
    /// has created it.
    worktree_creation: Option<(GitRequestId, super::git_merges::RequestOrigin)>,
    /// Which file each row of the changed-file list stands for, indexed by
    /// document row. Replaced whenever the list's text is.
    status_entries: Vec<Option<crate::git::StatusEntry>>,
    /// Where each row of that list keeps its two line counts, indexed the same
    /// way. Replaced with the text, because a column measured against rows
    /// that have been rewritten would paint the wrong characters.
    status_counts: Vec<Option<crate::git::CountColumns>>,
    /// The projected branch list, indexed by document row: the branch each row
    /// acts on and the columns its Git annotations occupy. Replaced whenever
    /// the list's text is.
    branch_rows: Vec<crate::git::BranchRow>,
    pub(super) worktree_rows: Vec<GeneralWorktreeRow>,
    /// Commits on the page currently displayed, not the whole loaded history.
    log_rows: Vec<CommitSummary>,
    log_next: Option<LogCursor>,
    /// The cursor that produced each visited page, indexed by page number.
    /// Page zero is the tip of the branch and has no cursor, so going back is
    /// a re-request rather than a cache of every commit ever loaded.
    log_cursors: Vec<Option<LogCursor>>,
    /// Zero-based index of the displayed page within `log_cursors`.
    log_page: usize,
    log_requests: HashMap<GitRequestId, LogViewRequest>,
    pub(super) branch_deletion_request: Option<DeletionPreflight<String>>,
    pub(super) worktree_removal_request: Option<DeletionPreflight<PathBuf>>,
    /// A branch deletion reached through the checkout it has to remove first.
    /// Set while that checkout's removal is being prepared, and consumed by
    /// the branch preflight that follows it.
    pub(super) branch_cascade: Option<DeletionPreflight<BranchCascadeTarget>>,
    /// The reviewed removal of that checkout, held between the two preflights.
    pub(super) branch_cascade_worktree: Option<WorktreeRemovalPlan>,
    /// The one sentence a completed cascade leaves behind, held until the
    /// branch mutation it belongs to reports.
    pub(super) branch_cascade_summary: Option<String>,
    blame_rows: Vec<BlameLine>,
    stash_rows: Vec<StashEntry>,
    patch_hunks: HashMap<usize, Vec<PatchHunk>>,
    /// Actionable refusal retained for a visible diff whose patch shape is
    /// outside Runyte's conservative partial-stage surface.
    patch_errors: HashMap<usize, String>,
    partial_guards: HashMap<usize, Vec<BufferRevisionGuard>>,
}

impl Default for GitWorkflowState {
    fn default() -> Self {
        Self {
            comparisons: Default::default(),
            discovery_complete: false,
            discovery_error: None,
            discovery_origin: DiscoveryOrigin::Initial,
            automatic_discovery_pending: false,
            automatic_discovery_misses: 0,
            comparison_after_discovery: false,
            generation: RepositoryGeneration::default(),
            head_oid: None,
            progress: HashMap::new(),
            action_origins: HashMap::new(),
            snapshot_stale: false,
            pending_filesystem_reconciliation: None,
            filesystem_reconciliation_request: None,
            filesystem_reconciliation_retry_at: None,
            diff_buffers: HashMap::new(),
            index_buffer: None,
            index_open_requests: HashSet::new(),
            page_request: None,
            awaited_refreshes: HashSet::new(),
            commit_open_request: None,
            pull_request: None,
            commit_messages: HashMap::new(),
            committed_messages: HashMap::new(),
            uncertain_messages: HashSet::new(),
            worktree_creation: None,
            status_entries: Vec::new(),
            status_counts: Vec::new(),
            branch_rows: Vec::new(),
            worktree_rows: Vec::new(),
            log_rows: Vec::new(),
            log_next: None,
            log_cursors: vec![None],
            log_page: 0,
            log_requests: HashMap::new(),
            branch_deletion_request: None,
            worktree_removal_request: None,
            branch_cascade: None,
            branch_cascade_worktree: None,
            branch_cascade_summary: None,
            blame_rows: Vec::new(),
            stash_rows: Vec::new(),
            patch_hunks: HashMap::new(),
            patch_errors: HashMap::new(),
            partial_guards: HashMap::new(),
        }
    }
}

/// The exact view interaction which requested a destructive preflight.
///
/// Git reads finish asynchronously. A result is useful only while it is still
/// the newest request, the originating projection remains active, and no later
/// keyboard or text intent has happened. That prevents a delayed ordinary
/// Enter confirmation from consuming Enter in an unrelated view.
/// What a branch cascade's first preflight is about: the branch being deleted
/// and the checkout that has to go before it can be.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BranchCascadeTarget {
    pub(super) branch: String,
    pub(super) worktree: PathBuf,
}

#[derive(Clone, Debug)]
pub(super) struct DeletionPreflight<T> {
    pub(super) id: GitRequestId,
    pub(super) source_buffer: usize,
    pub(super) interaction_generation: u64,
    pub(super) target: T,
}

/// What started a repository discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DiscoveryOrigin {
    /// The one attempt made when a Git service is attached. Applied silently.
    Initial,
    /// `:git-refresh`. Its answer is reported in the status line.
    Explicit,
    /// The Git monitor saw `.git` appear in a project found outside Git.
    /// Applied silently: the branch appearing in the status line says enough.
    Automatic,
}

/// How many automatic discoveries in a row may find no repository before the
/// monitor stops asking. `git init` or a clone misses once or twice while
/// `HEAD` is still being written; a `.git` Git never accepts, with something
/// writing in it, would otherwise be probed after every quiet period for as
/// long as the writes go on.
pub(super) const MAX_AUTOMATIC_DISCOVERY_MISSES: u8 = 5;

#[derive(Clone, Debug, Default)]
pub(super) struct RequestedGitViews {
    index: bool,
    commit: Option<super::git_merges::RequestOrigin>,
    /// Where the page in this answer was asked for, unless a newer request has
    /// taken its place or nobody waits for it.
    pub(super) page: Option<super::git_merges::RequestOrigin>,
}

impl GitWorkflowState {
    pub(super) fn discovery_complete(&self) -> bool {
        self.discovery_complete
    }

    pub(super) fn discovery_error(&self) -> Option<&crate::git::GitError> {
        self.discovery_error.as_ref()
    }

    pub(super) fn discovery_failure_message(&self) -> Option<String> {
        self.discovery_error.as_ref().map(|error| {
            if self.discovery_complete {
                format!("Git repository discovery failed: {error}; use :git-refresh to retry")
            } else {
                format!("Git repository discovery retry is in progress; last failure: {error}")
            }
        })
    }

    pub(super) fn status_counts(&self) -> &[Option<crate::git::CountColumns>] {
        &self.status_counts
    }

    pub(super) fn branch_rows(&self) -> &[crate::git::BranchRow] {
        &self.branch_rows
    }

    #[cfg(test)]
    pub(super) fn set_discovery_complete(&mut self, complete: bool) {
        self.discovery_complete = complete;
    }

    #[cfg(test)]
    pub(super) fn progress(&self) -> &HashMap<GitRequestId, GitServiceProgress> {
        &self.progress
    }

    #[cfg(test)]
    pub(super) fn progress_mut(&mut self) -> &mut HashMap<GitRequestId, GitServiceProgress> {
        &mut self.progress
    }

    /// The action that sent this request, until its answer has been applied.
    pub(super) fn action_origin(&self, id: GitRequestId) -> Option<u64> {
        self.action_origins.get(&id).copied()
    }

    #[cfg(test)]
    pub(super) fn action_origins_mut(&mut self) -> &mut HashMap<GitRequestId, u64> {
        &mut self.action_origins
    }

    #[cfg(test)]
    pub(super) fn snapshot_stale(&self) -> bool {
        self.snapshot_stale
    }

    #[cfg(test)]
    pub(super) fn index_buffer(&self) -> Option<usize> {
        self.index_buffer
    }

    #[cfg(test)]
    pub(super) fn log_rows(&self) -> &[CommitSummary] {
        &self.log_rows
    }

    #[cfg(test)]
    pub(super) fn log_cursors(&self) -> &[Option<LogCursor>] {
        &self.log_cursors
    }

    #[cfg(test)]
    pub(super) fn log_page(&self) -> usize {
        self.log_page
    }

    #[cfg(test)]
    pub(super) fn log_requests_mut(&mut self) -> &mut HashMap<GitRequestId, LogViewRequest> {
        &mut self.log_requests
    }

    #[cfg(test)]
    pub(super) fn stash_rows(&self) -> &[StashEntry] {
        &self.stash_rows
    }

    #[cfg(test)]
    pub(super) fn partial_guards(&self) -> &HashMap<usize, Vec<BufferRevisionGuard>> {
        &self.partial_guards
    }

    #[cfg(test)]
    pub(super) fn partial_guards_mut(&mut self) -> &mut HashMap<usize, Vec<BufferRevisionGuard>> {
        &mut self.partial_guards
    }
}

impl App {
    pub(crate) fn git_presentation_revision(&self) -> u64 {
        self.git.revision()
    }

    /// Asks Git which repository the project sits in, and reads what it says
    /// about the files already open.
    ///
    /// Everything here is best-effort. A project outside Git, a Git that
    /// cannot be found, and a repository that refuses to answer all leave the
    /// editor working exactly as it did before, with no gutter and no branch
    /// in the status line.
    pub(super) fn attach_repository(&mut self) {
        let project_root = self.project_root.clone();
        let Some((tracker, provider)) = self.git_ports() else {
            self.git_state.discovery_complete = true;
            return;
        };
        let (repository, discovery_error) = match provider.discover(&project_root) {
            Ok(repository) => (repository, None),
            Err(error) => (None, Some(error)),
        };
        tracker.attach(repository);
        let _ = tracker.refresh_status(provider);
        self.git_state.discovery_error = discovery_error;
        self.git_state.discovery_complete = true;
        let paths = self
            .buffers
            .iter()
            .filter_map(|buffer| buffer.path.clone())
            .collect::<Vec<_>>();
        for path in paths {
            self.track_in_git(&path);
        }
    }

    /// Installs the production asynchronous Git service after the first
    /// standalone frame, then discovers the repository without blocking the
    /// editor thread.
    pub fn attach_git_service(&mut self, service: GitServiceHandle) {
        self.ports.git_service = Some(service);
        self.ports.git = None;
        self.git_state.discovery_complete = false;
        self.git_state.discovery_error = None;
        self.git_state.discovery_origin = DiscoveryOrigin::Initial;
        self.git_state.automatic_discovery_pending = false;
        self.git_state.automatic_discovery_misses = 0;
        self.request_git_discovery();
    }

    /// One explicit attempt, with no timer or retry loop. Keep the last
    /// diagnostic while the worker is answering; only an answer replaces it.
    fn request_git_discovery(&mut self) -> bool {
        if self
            .request_git(GitOperation::Discover {
                start: self.project_root.clone(),
            })
            .is_some()
        {
            self.git_state.discovery_complete = false;
            true
        } else {
            false
        }
    }

    pub(super) fn has_git(&self) -> bool {
        self.ports.git_service.is_some() || self.ports.git.is_some()
    }

    pub(super) fn request_git(&mut self, operation: GitOperation) -> Option<GitRequestId> {
        self.request_git_for_action(operation, self.active_action_id)
    }

    /// Reads the repository again for a command, which hears when that fails.
    /// Says whether the read was queued.
    fn request_awaited_refresh(&mut self, repository: Repository, spec: RefreshSpec) -> bool {
        let request = self.request_git(GitOperation::Refresh { repository, spec });
        if let Some(id) = request {
            self.git_state.awaited_refreshes.insert(id);
        }
        request.is_some()
    }

    pub(super) fn request_git_for_action(
        &mut self,
        operation: GitOperation,
        action: Option<u64>,
    ) -> Option<GitRequestId> {
        let service = self.ports.git_service.as_ref()?;
        let discovering = matches!(operation, GitOperation::Discover { .. });
        match service.try_submit(operation) {
            Ok(id) => {
                if let Some(action) = action {
                    self.git_state.action_origins.insert(id, action);
                }
                Some(id)
            }
            Err(error) => {
                if discovering && self.git_state.discovery_origin == DiscoveryOrigin::Automatic {
                    // Background activity must not turn a busy queue into a
                    // latched failure; the next change under `.git` asks again.
                    self.git_state.discovery_origin = DiscoveryOrigin::Initial;
                    crate::log_warn!(
                        "git",
                        "automatic Git repository discovery could not be queued: {}",
                        error.redacted()
                    );
                    return None;
                }
                // A look that never started says nothing about the attached
                // repository, which stays as it was, with no failure latched
                // over it: latching one would refuse every command on a
                // repository that is still attached and still refreshed.
                let rediscovering = discovering && self.git.repository().is_some();
                if discovering {
                    self.git_state.discovery_complete = true;
                }
                if discovering && !rediscovering {
                    // A full or disconnected queue must not leave discovery
                    // pending forever or erase the failure being retried.
                    self.git_state
                        .discovery_error
                        .get_or_insert_with(|| error.clone());
                }
                let message = if rediscovering {
                    format!(
                        "Git repository discovery could not be queued: {error}; the attached repository is unchanged"
                    )
                } else if discovering {
                    format!(
                        "Git repository discovery could not be queued: {error}; use :git-refresh to retry"
                    )
                } else {
                    error.to_string()
                };
                self.error_from("Git", "Git operation failed", message);
                None
            }
        }
    }

    fn workspace_contains_path(&self, path: &Path) -> bool {
        crate::path_safety::ensure_within_root(&self.project_root, path).is_ok()
    }

    fn has_live_file_buffer(&self, path: &Path) -> bool {
        self.buffers.iter().enumerate().any(|(index, buffer)| {
            !self.closed_buffers.contains(&index)
                && buffer.kind == BufferKind::File
                && buffer.path.as_deref() == Some(path)
        })
    }

    pub(super) fn reconcile_git_after_filesystem(&mut self, staged_paths: Vec<PathBuf>) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        if self.ports.git_service.is_none() {
            for path in staged_paths {
                self.track_in_git(&path);
            }
            self.refresh_git_status();
            return;
        }
        let mut spec = self.git_refresh_spec(&repository);
        spec.staged_paths.extend(
            staged_paths
                .into_iter()
                .filter(|path| self.workspace_contains_path(path) && repository.contains(path)),
        );
        spec.staged_paths.sort();
        spec.staged_paths.dedup();
        self.queue_filesystem_git_reconciliation(repository, spec);
    }

    /// Paths were contained and canonicalized by the filesystem worker.
    pub(super) fn reconcile_plugin_filesystem_git(&mut self, paths: Vec<PathBuf>) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        if self.ports.git_service.is_none() {
            self.git_state.snapshot_stale = true;
            return;
        }
        let paths = paths
            .into_iter()
            .filter(|path| repository.contains(path))
            .collect::<HashSet<_>>();
        let mut spec = self.git_refresh_spec_with_paths(|path| paths.contains(path));
        spec.staged_paths.extend(paths);
        spec.staged_paths.sort();
        spec.staged_paths.dedup();
        self.queue_filesystem_git_reconciliation(repository, spec);
    }

    fn queue_filesystem_git_reconciliation(&mut self, repository: Repository, spec: RefreshSpec) {
        let reconciliation = FilesystemReconciliation { repository, spec };
        match self.git_state.pending_filesystem_reconciliation.as_mut() {
            Some(pending) if pending.repository == reconciliation.repository => {
                pending.spec.merge(&reconciliation.spec);
            }
            _ => self.git_state.pending_filesystem_reconciliation = Some(reconciliation),
        }
        self.git_state.snapshot_stale = true;
        let _ = self.retry_pending_git_reconciliation(Instant::now());
    }

    /// Reconciles a successful buffer write without turning an external file
    /// into a Git target merely because the workspace has a repository.
    pub(super) fn reconcile_git_after_file_write(&mut self, path: &Path) -> bool {
        let Some(repository) = self.git.repository() else {
            return false;
        };
        if !self.workspace_contains_path(path) || !repository.contains(path) {
            self.git.forget(path);
            return false;
        }
        self.reconcile_git_after_filesystem(vec![path.to_path_buf()]);
        true
    }

    /// Retries the one conflated post-filesystem barrier without blocking the
    /// editor when the bounded service queue is full.
    pub(crate) fn retry_pending_git_reconciliation(&mut self, now: Instant) -> bool {
        if self.git_state.filesystem_reconciliation_request.is_some() {
            self.git_state.snapshot_stale = true;
            return false;
        }
        if self
            .git_state
            .filesystem_reconciliation_retry_at
            .is_some_and(|retry_at| now < retry_at)
        {
            self.git_state.snapshot_stale = true;
            return false;
        }
        let Some(reconciliation) = self
            .git_state
            .pending_filesystem_reconciliation
            .as_ref()
            .cloned()
        else {
            return false;
        };
        self.git_state.snapshot_stale = true;
        let Some(service) = self.ports.git_service.as_ref() else {
            return false;
        };
        let Ok(id) = service.try_submit(GitOperation::Reconcile {
            repository: reconciliation.repository.clone(),
            spec: reconciliation.spec.clone(),
        }) else {
            return false;
        };
        self.git_state.pending_filesystem_reconciliation = None;
        self.git_state.filesystem_reconciliation_request = Some((id, reconciliation));
        self.git_state.filesystem_reconciliation_retry_at = None;
        true
    }

    pub(super) fn git_refresh_spec(&self, repository: &Repository) -> RefreshSpec {
        self.git_refresh_spec_with_paths(|path| {
            self.workspace_contains_path(path) && repository.contains(path)
        })
    }

    /// Reads ahead the staged text of every live file buffer inside
    /// `repository` that `spec` does not already read, as one best-effort
    /// request beside the refresh. Files opened while the project was outside
    /// Git never got a base, and one unreadable file must not fail the first
    /// snapshot of a repository just found.
    fn read_hidden_files(&mut self, spec: &RefreshSpec, repository: &Repository) {
        let mut paths = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(index, buffer)| {
                !self.closed_buffers.contains(index) && buffer.kind == BufferKind::File
            })
            .filter_map(|(_, buffer)| buffer.path.as_ref())
            .filter(|path| self.workspace_contains_path(path) && repository.contains(path))
            .filter(|path| !spec.staged_paths.contains(path))
            .cloned()
            .collect::<Vec<_>>();
        paths.sort();
        paths.dedup();
        if !paths.is_empty() {
            let _ = self.request_git(GitOperation::StagedContents {
                repository: repository.clone(),
                paths,
            });
        }
    }

    /// Installs one staged read, unless its buffer closed while it ran: the
    /// asynchronous read may finish after that, and an otherwise unreferenced
    /// base must not be resurrected.
    fn apply_staged_read(&mut self, path: PathBuf, content: crate::git::BaseContent) {
        if self.has_live_file_buffer(&path) {
            self.git.apply_staged_content(path, content);
        } else {
            self.git.forget(&path);
        }
    }

    fn git_refresh_spec_with_paths(&self, contained: impl Fn(&Path) -> bool) -> RefreshSpec {
        let visible_panes = self
            .visible_pane_ids()
            .into_iter()
            .filter(|pane| {
                self.panes
                    .get(pane)
                    .is_some_and(|pane| pane.terminal.is_none())
            })
            .collect::<Vec<_>>();
        let visible = visible_panes
            .iter()
            .filter_map(|pane| self.panes.get(pane).map(|pane| pane.buffer))
            .collect::<HashSet<_>>();
        let mut staged_paths = visible
            .iter()
            .filter_map(|index| {
                let buffer = &self.buffers[*index];
                (!self.closed_buffers.contains(index) && buffer.kind == BufferKind::File)
                    .then_some(buffer.path.as_ref())
                    .flatten()
                    .filter(|path| contained(path))
                    .cloned()
            })
            .collect::<Vec<_>>();
        staged_paths.sort();
        staged_paths.dedup();
        let mut file_diffs = self
            .git_state
            .diff_buffers
            .iter()
            .filter(|(index, _)| visible.contains(index) && !self.closed_buffers.contains(index))
            .map(|(_, value)| value.clone())
            .collect::<Vec<_>>();
        file_diffs.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| (left.1 == DiffScope::Staged).cmp(&(right.1 == DiffScope::Staged)))
        });
        file_diffs.dedup();
        let mut log_anchors = visible_panes
            .iter()
            .filter_map(|pane| self.panes.get(pane))
            .filter(|pane| self.buffers[pane.buffer].is_git_log())
            .filter_map(|pane| {
                let line = self.buffers[pane.buffer].offset_to_row(pane.head());
                Self::git_log_line_to_row(line)
                    .and_then(|row| self.git_state.log_rows.get(row))
                    .map(|commit| commit.oid.clone())
            })
            .collect::<Vec<_>>();
        log_anchors.sort();
        log_anchors.dedup();
        RefreshSpec {
            staged_paths,
            branches: visible.iter().any(|index| {
                !self.closed_buffers.contains(index) && self.buffers[*index].is_git_branches()
            }),
            stats: self
                .git_status_buffer()
                .is_some_and(|index| visible.contains(&index)),
            staged_diff: self.git_state.index_buffer.is_some_and(|index| {
                visible.contains(&index) && !self.closed_buffers.contains(&index)
            }),
            file_diffs,
            worktrees: self.panes.iter().any(|(pane, value)| {
                visible_panes.contains(pane) && self.buffers[value.buffer].is_git_worktrees()
            }),
            // Only the first page tracks the branch tip. Every later page sits
            // behind a commit cursor, so its history cannot change under the
            // person and re-reading it would just fight their paging.
            log: self.git_state.log_page == 0
                && self.panes.iter().any(|(pane, value)| {
                    visible_panes.contains(pane) && self.buffers[value.buffer].is_git_log()
                }),
            log_anchors,
            stashes: self.panes.iter().any(|(pane, value)| {
                visible_panes.contains(pane) && self.buffers[value.buffer].is_git_stash()
            }),
            // The changes of another worktree are a read of their own.
            changes: (self.reviewing() && self.reviewed_worktree().is_none())
                .then(|| self.review.changes.compared.to_read().clone()),
        }
    }

    pub(super) fn request_git_refresh(&mut self) -> bool {
        let Some(repository) = self.git.repository().cloned() else {
            return false;
        };
        let spec = self.git_refresh_spec(&repository);
        let requested = self
            .request_git(GitOperation::Refresh { repository, spec })
            .is_some();
        // A review of another worktree is read whenever the project is. A
        // refresh that could not be queued has said so, and once is enough.
        if requested {
            self.request_review_changes();
        }
        requested
    }

    pub(crate) fn automatic_git_refresh_interval_seconds(&self) -> usize {
        self.config.git.refresh_interval_seconds
    }

    /// The attached repository, which the persistent-session host compares
    /// with an operation's to tell a result the editor applied from one it
    /// dropped as describing a repository `:git-refresh` has since let go of.
    pub(crate) fn git_repository(&self) -> Option<&Repository> {
        self.git.repository()
    }

    pub fn git_monitor_repository(&self) -> Option<Repository> {
        (self.automatic_git_refresh_interval_seconds() != 0)
            .then(|| self.git.repository().cloned())
            .flatten()
    }

    /// What the Git monitor should watch: the attached repository, or, in a
    /// project found outside Git, the project root for `.git` appearing.
    ///
    /// The root is watched only once discovery has answered, so a project
    /// that is a repository never registers it on the way to its own watch.
    /// After that it stays the target while a repeat discovery is in flight.
    /// A target that vanished and came back would be registered afresh, and
    /// registration reports an existing `.git` at once, so a `.git` that Git
    /// does not accept as a repository would start discovery again after
    /// every answer.
    pub fn git_monitor_target(&self) -> Option<crate::git_monitor::GitMonitorTarget> {
        if self.automatic_git_refresh_interval_seconds() == 0 || !self.has_git() {
            return None;
        }
        if let Some(repository) = self.git.repository() {
            return Some(crate::git_monitor::GitMonitorTarget::Repository(
                repository.clone(),
            ));
        }
        let answered = self.git_state.discovery_complete
            || self.git_state.discovery_origin != DiscoveryOrigin::Initial;
        (answered && self.git_state.discovery_error.is_none()).then(|| {
            crate::git_monitor::GitMonitorTarget::UnattachedRoot(self.project_root.clone())
        })
    }

    /// Why commands that need a repository cannot run, or `None` when they
    /// can. The palette and the workflows' own refusals both read this, so a
    /// key binding, which reaches a workflow without the palette's check,
    /// gives the same reason and the same way back.
    pub(super) fn git_project_unavailable(&self) -> Option<String> {
        if !self.has_git() {
            Some("no `git` executable was found".to_owned())
        } else if let Some(message) = self.git_state.discovery_failure_message() {
            Some(message)
        } else if self.git.repository().is_some() {
            None
        } else if self.git_state.discovery_complete {
            Some(super::input::NOT_A_REPOSITORY_REASON.to_owned())
        } else {
            Some("Git repository discovery is still in progress".to_owned())
        }
    }

    /// Lets go of a repository that discovery no longer finds for the
    /// project, after the tracker has been pointed elsewhere.
    ///
    /// Reads still queued for it are dropped when they answer (see
    /// [`Self::apply_repository_snapshot`]), and its generation and `HEAD`
    /// stop being compared with the next repository's. Views that only
    /// describe it close. A commit message stays, because it holds what
    /// someone wrote; committing it acts on whatever repository is attached
    /// by then, or is refused. The changed-file list follows the tracker: it
    /// is rewritten for a replacement repository and closed when there is
    /// none, since `Space g g` would not open it then.
    fn forget_detached_repository(&mut self) {
        self.git_state.generation = RepositoryGeneration::default();
        self.git_state.head_oid = None;
        self.git_state.snapshot_stale = false;
        self.git_state.pending_filesystem_reconciliation = None;
        self.git_state.filesystem_reconciliation_request = None;
        self.git_state.filesystem_reconciliation_retry_at = None;
        self.forget_repository_merge();
        let attached = self.git.repository().is_some();
        let views = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(index, buffer)| {
                !self.closed_buffers.contains(index)
                    && (describes_repository(buffer) || (!attached && buffer.is_git_status()))
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        // A comparison opened as a temporary split is collapsed as `:diff-off`
        // would, so its extra pane goes and the survivor returns to what the
        // pair replaced, rather than leaving two panes behind once its sides
        // close.
        let comparisons = self
            .diffs
            .iter()
            .filter(|session| {
                session.pane_close_return().is_some()
                    && views.iter().any(|buffer| session.has_buffer(*buffer))
            })
            .map(|session| {
                let panes = session.panes();
                if panes.contains(&self.active_pane) {
                    self.active_pane
                } else {
                    panes[0]
                }
            })
            .collect::<Vec<_>>();
        // Collapsing focuses the survivor; a pane outside every collapsed
        // comparison keeps the focus it had.
        let focused = self.active_pane;
        for pane in comparisons {
            let _ = self.close_temporary_comparison(pane);
        }
        if self.active_pane != focused && self.panes.contains_key(&focused) {
            self.activate_pane(focused);
        }
        for buffer in views {
            self.close_buffer(buffer);
        }
        self.refresh_git_status_buffer();
    }

    /// The refusal for a command that found no repository attached.
    pub(super) fn git_project_refusal(&self) -> String {
        self.git_project_unavailable()
            .unwrap_or_else(|| super::input::NOT_A_REPOSITORY_REASON.to_owned())
    }

    /// Looks for a repository again because `.git` changed in a project
    /// found outside Git. Only a clean absence is re-checked this way: a
    /// failed discovery still waits for `:git-refresh`. A change seen while a
    /// discovery is in flight is remembered and asked about once that one
    /// answers, since it may have looked too early.
    pub(crate) fn request_automatic_git_discovery(&mut self) -> bool {
        if self.ports.git_service.is_none()
            || self.automatic_git_refresh_interval_seconds() == 0
            || self.git.repository().is_some()
            || self.git_state.discovery_error.is_some()
            || self.git_state.automatic_discovery_misses >= MAX_AUTOMATIC_DISCOVERY_MISSES
        {
            return false;
        }
        if !self.git_state.discovery_complete {
            // Only a repeat discovery can have looked too early: before the
            // first answer nothing is watched, and that answer is the one
            // every later change is measured against.
            if self.git_state.discovery_origin != DiscoveryOrigin::Initial {
                self.git_state.automatic_discovery_pending = true;
            }
            return false;
        }
        // Set before submitting, so a rejected submission is recognised as
        // background work rather than latched as a failure.
        self.git_state.discovery_origin = DiscoveryOrigin::Automatic;
        if self.request_git_discovery() {
            true
        } else {
            self.git_state.discovery_origin = DiscoveryOrigin::Initial;
            false
        }
    }

    /// Makes the one automatic attempt a change during the last discovery
    /// asked for, if that discovery found nothing.
    fn retry_pending_automatic_discovery(&mut self) {
        if std::mem::take(&mut self.git_state.automatic_discovery_pending)
            && self.git.repository().is_none()
        {
            let _ = self.request_automatic_git_discovery();
        }
    }

    pub(crate) fn mark_git_snapshot_stale(&mut self) {
        self.git_state.snapshot_stale = true;
    }

    pub(crate) fn visible_git_refresh_spec(&self) -> Option<RefreshSpec> {
        self.git
            .repository()
            .map(|repository| self.git_refresh_spec(repository))
    }

    pub(crate) fn has_visible_git_state(&self) -> bool {
        let visible_panes = self
            .visible_pane_ids()
            .into_iter()
            .filter(|pane| {
                self.panes
                    .get(pane)
                    .is_some_and(|pane| pane.terminal.is_none())
            })
            .collect::<Vec<_>>();
        self.reviewing()
            || visible_panes.iter().any(|pane| {
                let Some(pane) = self.panes.get(pane) else {
                    return false;
                };
                let buffer = &self.buffers[pane.buffer];
                is_refreshed_projection(buffer)
                    || (buffer.kind == BufferKind::File
                        && buffer.path.as_deref().is_some_and(|path| {
                            self.workspace_contains_path(path)
                                && self
                                    .git
                                    .repository()
                                    .is_some_and(|repository| repository.contains(path))
                        }))
            })
    }

    /// Whether replacing a Git projection right now would destroy work the
    /// person can currently see.
    ///
    /// A refresh rewrites the projection's text and rebuilds its selection
    /// from a single row identity, so an unfinished command line and every
    /// search match would vanish under the cursor. Deferring costs nothing:
    /// the timer does not record the skipped tick, so the refresh runs as
    /// soon as the interaction ends, and `:git-refresh` stays available.
    pub(super) fn interaction_defers_git_refresh(&self) -> bool {
        self.interaction_defers_git_refresh_at(Instant::now())
    }

    pub(super) fn interaction_defers_git_refresh_at(&self, now: Instant) -> bool {
        // Every prompt, including the `s` and `/` searches, opens in command mode.
        if self.mode == Mode::Command || self.has_input_overlay() {
            return true;
        }
        // A refresh rebuilds the projection and moves the cursor to the
        // nearest surviving row, which is disruptive to walk into while
        // reading or navigating. The filesystem monitor already debounces a
        // write burst; this shorter interaction quiet period avoids tying UI
        // responsiveness to the much longer fallback reconciliation cadence.
        if now.saturating_duration_since(self.last_interaction) < AUTOMATIC_GIT_INTERACTION_QUIET {
            return true;
        }
        // Only selections inside a projection are at risk. A selection in a
        // source file survives a refresh, which touches its gutter marks
        // rather than its text.
        self.arranged_panes().any(|(_, pane)| {
            let buffer = &self.buffers[pane.buffer];
            is_refreshed_projection(buffer) && selection_is_deliberate(buffer, &pane.selection)
        })
    }

    pub(crate) fn request_automatic_git_refresh(
        &mut self,
        spec: RefreshSpec,
    ) -> Option<GitRequestId> {
        if self
            .git_state
            .progress
            .values()
            .any(|progress| progress.mutation || progress.operation == "refresh repository")
            || self.interaction_defers_git_refresh()
        {
            return None;
        }
        let repository = self.git.repository().cloned()?;
        let request = self.request_git(GitOperation::Refresh { repository, spec });
        // The automatic refresh is what keeps the changes tree current. A
        // review of another worktree follows it with a read of its own.
        if request.is_some() {
            self.request_review_changes();
        }
        request
    }

    pub(crate) fn git_snapshot_generation(&self) -> RepositoryGeneration {
        self.git_state.generation
    }

    pub fn apply_git_service_event(&mut self, event: GitServiceEvent) {
        let action = match &event {
            GitServiceEvent::Completed { id, operation, .. }
                if self.git_request_answers_its_action(*id, operation) =>
            {
                self.git_state.action_origin(*id)
            }
            _ => None,
        };
        self.apply_late_answer(action, |app| app.apply_git_event(event));
    }

    /// Whether the action that sent this request is waiting to hear about it.
    /// Opening or saving a file also reads from Git, but a failure there says
    /// nothing about the file.
    fn git_request_answers_its_action(&self, id: GitRequestId, operation: &GitOperation) -> bool {
        match operation {
            GitOperation::Status { .. }
            | GitOperation::StagedContent { .. }
            | GitOperation::StagedContents { .. } => false,
            GitOperation::Discover { .. } => {
                self.git_state.discovery_origin == DiscoveryOrigin::Explicit
            }
            GitOperation::Refresh { .. } => {
                self.git_state
                    .commit_open_request
                    .as_ref()
                    .is_some_and(|(request, _)| *request == id)
                    || self.git_state.index_open_requests.contains(&id)
                    || self.git_state.awaited_refreshes.contains(&id)
            }
            // It follows a refresh, which no action waits for either.
            GitOperation::ReviewChanges { .. } => false,
            _ => true,
        }
    }

    fn apply_git_event(&mut self, event: GitServiceEvent) {
        match event {
            GitServiceEvent::Progress(progress) => {
                if progress.state == GitServiceState::Completed {
                    self.git_state.progress.remove(&progress.id);
                } else {
                    self.git_state.progress.insert(progress.id, progress);
                }
            }
            GitServiceEvent::Completed {
                id,
                operation,
                result,
                state,
                coalesced,
            } => {
                self.git_state.progress.remove(&id);
                let filesystem_reconciliation = self
                    .git_state
                    .filesystem_reconciliation_request
                    .take_if(|(request, _)| *request == id)
                    .map(|(_, reconciliation)| reconciliation);
                let filesystem_reconciliation_succeeded = filesystem_reconciliation.is_some()
                    && state == GitServiceState::Completed
                    && matches!(result.as_ref(), Ok(GitResponse::Snapshot(_)));
                if let Some(reconciliation) = filesystem_reconciliation
                    .as_ref()
                    .filter(|_| !filesystem_reconciliation_succeeded)
                    .cloned()
                {
                    match self.git_state.pending_filesystem_reconciliation.as_mut() {
                        Some(pending) if pending.repository == reconciliation.repository => {
                            pending.spec.merge(&reconciliation.spec);
                        }
                        _ => {
                            self.git_state.pending_filesystem_reconciliation = Some(reconciliation)
                        }
                    }
                    self.git_state.filesystem_reconciliation_retry_at =
                        Some(Instant::now() + FILESYSTEM_RECONCILIATION_RETRY_DELAY);
                    self.git_state.snapshot_stale = true;
                }
                let action = self.git_state.action_origins.remove(&id);
                self.git_state.awaited_refreshes.remove(&id);
                // A read of a repository `:git-refresh` has since let go of,
                // whatever its outcome, would reopen views just closed,
                // install another index's bases as gutter marks, offer rows
                // that act on the repository attached now, report a failure
                // of, and mark stale, a repository no longer shown, or ask
                // the repository attached now to open a commit on its
                // account. Only its bookkeeping is finished. A mutation
                // already happened, so its result is still reported.
                //
                // An agent review can read another worktree of the attached
                // repository. Its reads are for that worktree, and they are
                // taken while the review still reads it.
                let elsewhere = !operation.is_mutation()
                    && operation
                        .repository()
                        .is_some_and(|repository| self.git.repository() != Some(repository));
                let reviewed = elsewhere && self.review_reads(&operation);
                let detached = elsewhere && !reviewed;
                let mut requested_views = RequestedGitViews {
                    index: self.git_state.index_open_requests.remove(&id),
                    commit: self
                        .git_state
                        .commit_open_request
                        .take_if(|(request, _)| *request == id)
                        .map(|(_, origin)| origin),
                    page: self
                        .git_state
                        .page_request
                        .take_if(|(request, _)| *request == id)
                        .map(|(_, origin)| origin),
                };
                // The command joined a refresh which had already started, so
                // that snapshot is allowed to describe an index from before
                // the command was pressed. Treat its completion as the
                // freshness barrier and read once more before deciding
                // whether a commit can open.
                if coalesced
                    && let Some(origin) = requested_views.commit.take()
                    && !detached
                    && state == GitServiceState::Completed
                    && matches!(result.as_ref(), Ok(GitResponse::Snapshot(_)))
                {
                    let _ = self.request_commit_open_refresh(origin);
                }
                let log_view_request = self.git_state.log_requests.remove(&id);
                if !self.accept_deletion_preflight(
                    id,
                    &operation,
                    result.as_ref().as_ref().ok(),
                    state,
                ) {
                    return;
                }
                // A read of another worktree for the review says nothing
                // about the state of the project's own, which stays as it is.
                if !detached
                    && !reviewed
                    && matches!(
                        state,
                        GitServiceState::Cancelled | GitServiceState::CompletedWithUncertainState
                    )
                {
                    self.git_state.snapshot_stale = true;
                    let _ = self.request_git_refresh();
                }
                if state == GitServiceState::Cancelled
                    && matches!(
                        operation,
                        GitOperation::Network { .. }
                            | GitOperation::NetworkRoots { .. }
                            | GitOperation::CommitDetail { .. }
                    )
                {
                    self.network_request_failed(id);
                    return;
                }
                match *result {
                    _ if detached => {
                        self.git_state.commit_messages.remove(&id);
                        self.network_request_failed(id);
                        self.merge_request_failed(id);
                        if let GitOperation::PreparePartial { selection, .. } = &operation
                            && let (Some((buffer, _)), Some(guard)) =
                                (selection.buffer, selection.guard.as_ref())
                            && let Some(index) = buffer.index()
                        {
                            self.forget_partial_guard(index, guard.id(), true);
                        }
                    }
                    Ok(response) => {
                        self.apply_git_response(
                            operation,
                            response,
                            (Some(id), state),
                            requested_views,
                            log_view_request,
                            action,
                        );
                    }
                    Err(error) => {
                        self.git_state.commit_messages.remove(&id);
                        self.git_state.pull_request.take_if(|(pull, _)| *pull == id);
                        self.git_state
                            .worktree_creation
                            .take_if(|(creation, _)| *creation == id);
                        self.network_request_failed(id);
                        self.merge_request_failed(id);
                        // The one boundary that has the operation, the request
                        // identity, and the error. Everything below returned a
                        // typed result rather than reporting it.
                        //
                        // `redacted` rather than `Display`: the latter quotes
                        // the argument vector and Git's stderr, and a failing
                        // commit's argument vector holds the message that was
                        // just typed. The person still sees the full text in
                        // the notification below.
                        crate::log_warn!(
                            "git",
                            "Git operation failed: {}",
                            error.redacted();
                            "operation" => operation.label(),
                            "request" => id.get()
                        );
                        #[cfg(unix)]
                        if let GitOperation::Mutate {
                            mutation: GitMutation::RemoveWorktree { plan, .. },
                            ..
                        } = &operation
                            && self.awaits_worktree_removal(Some(id), &plan.path)
                        {
                            self.abandon_worktree_teardown();
                        }
                        #[cfg(windows)]
                        if let GitOperation::Mutate {
                            mutation: GitMutation::RemoveWorktree { plan, .. },
                            ..
                        } = &operation
                        {
                            self.native_worktree_git_completed(Some(id), &plan.path, false);
                        }
                        #[cfg(unix)]
                        let branch_cascade = match &operation {
                            GitOperation::Mutate {
                                mutation: GitMutation::DeleteBranch { plan, .. },
                                ..
                            } => self
                                .take_branch_deleting_teardown(Some(id), &plan.branch)
                                .map(|teardown| Self::unfinished_branch_cascade(&teardown)),
                            _ => None,
                        };
                        // A `.git` the monitor saw appear may still be half
                        // written, and Git refuses it until `HEAD` exists. That
                        // is not yet a repository rather than a failure: no
                        // diagnostic is latched, the watch stays, and the
                        // writes still to come ask again.
                        let discovering = matches!(&operation, GitOperation::Discover { .. });
                        if discovering {
                            self.git_state.comparison_after_discovery = false;
                        }
                        // `:git-cancel` on the look a refresh starts with says
                        // nothing about the attached repository, which stays,
                        // with no diagnostic latched, as a cancelled refresh
                        // always left it.
                        let cancelled_rediscovery = discovering
                            && state == GitServiceState::Cancelled
                            && self.git.repository().is_some();
                        let quiet_discovery = discovering
                            && self.git_state.discovery_origin == DiscoveryOrigin::Automatic;
                        if cancelled_rediscovery {
                            self.git_state.discovery_complete = true;
                            self.git_state.discovery_origin = DiscoveryOrigin::Initial;
                            self.git_state.automatic_discovery_pending = false;
                            self.status(
                                "Git repository discovery cancelled; the attached repository is unchanged",
                            );
                        } else if quiet_discovery {
                            self.git_state.discovery_complete = true;
                            self.git_state.discovery_origin = DiscoveryOrigin::Initial;
                            self.git_state.automatic_discovery_misses =
                                self.git_state.automatic_discovery_misses.saturating_add(1);
                            self.retry_pending_automatic_discovery();
                        } else if discovering {
                            self.git_state.discovery_complete = true;
                            self.git_state.discovery_origin = DiscoveryOrigin::Initial;
                            self.git_state.automatic_discovery_pending = false;
                            self.git_state.discovery_error = Some(error.clone());
                            // A failed look leaves the project where a failed
                            // first look would: no repository until
                            // `:git-refresh` succeeds. Keeping the old one
                            // attached would let commands act on a repository
                            // Git just refused to confirm.
                            if self.git.repository().is_some() {
                                self.git.attach(None);
                                self.forget_detached_repository();
                            }
                        }
                        if !quiet_discovery && !cancelled_rediscovery {
                            if let GitOperation::PreparePartial { selection, .. } = &operation
                                && let (Some((buffer, _)), Some(guard)) =
                                    (selection.buffer, selection.guard.as_ref())
                                && let Some(index) = buffer.index()
                            {
                                self.forget_partial_guard(index, guard.id(), true);
                            }
                            let message = if matches!(operation, GitOperation::Discover { .. }) {
                                self.git_state.discovery_failure_message().unwrap()
                            } else if operation.refreshes_ambient_snapshot() {
                                self.git_state.snapshot_stale = true;
                                format!("{error}; showing the last known Git state")
                            } else {
                                error.to_string()
                            };
                            #[cfg(unix)]
                            let message = branch_cascade
                                .map(|cascade| format!("{cascade}; {message}"))
                                .unwrap_or(message);
                            if matches!(operation, GitOperation::Mutate { .. }) {
                                self.mark_action_feedback_failed(action, &message);
                            }
                            // A snapshot that holds too much is refused
                            // before Git writes anything. Nothing failed.
                            let refused_snapshot = matches!(
                                (&operation, &error),
                                (
                                    GitOperation::ReviewSnapshot { .. },
                                    crate::git::GitError::Refused { .. }
                                )
                            );
                            if refused_snapshot {
                                self.action_failed(message);
                            } else {
                                self.error_from("Git", "Git operation failed", message);
                            }
                            #[cfg(windows)]
                            if let GitOperation::Mutate {
                                mutation: GitMutation::DeleteBranch { plan, .. },
                                ..
                            } = &operation
                            {
                                self.native_branch_git_completed(Some(id), &plan.branch, false);
                            }
                        }
                    }
                }
                if filesystem_reconciliation_succeeded {
                    let _ = self.retry_pending_git_reconciliation(Instant::now());
                }
            }
        }
    }

    /// Whether an answer that a deletion waits for may go on to its question.
    /// If other input came first it may not, and a message says so. A request
    /// that a newer one has replaced, or that was cancelled, ends in silence.
    fn accept_deletion_preflight(
        &mut self,
        id: GitRequestId,
        operation: &GitOperation,
        response: Option<&GitResponse>,
        state: GitServiceState,
    ) -> bool {
        let (branch, generation, source_buffer, same_row, answered) = match operation {
            GitOperation::PrepareBranchDeletion { branch, .. } => {
                let Some(pending) = self
                    .git_state
                    .branch_deletion_request
                    .take_if(|pending| pending.id == id)
                else {
                    return false;
                };
                (
                    true,
                    pending.interaction_generation,
                    pending.source_buffer,
                    self.active().buffer == pending.source_buffer
                        && self.selected_branch_name().as_deref() == Some(branch),
                    pending.target == *branch
                        && response.is_none_or(|response| {
                            matches!(response, GitResponse::PreparedBranchDeletion(plan) if plan.branch == *branch)
                        }),
                )
            }
            GitOperation::PrepareWorktreeRemoval { path, .. } => {
                let answers = response.is_none_or(|response| {
                    matches!(response, GitResponse::PreparedWorktreeRemoval(plan) if plan.path == *path)
                });
                // The same operation serves two views. A cascade's removal is
                // reviewed while a branch row is under the cursor, so it is
                // matched against the branch list rather than the worktree one.
                if let Some(pending) = self
                    .git_state
                    .branch_cascade
                    .as_ref()
                    .filter(|pending| pending.id == id)
                {
                    (
                        true,
                        pending.interaction_generation,
                        pending.source_buffer,
                        self.active().buffer == pending.source_buffer
                            && self.selected_branch_name().as_deref()
                                == Some(pending.target.branch.as_str()),
                        pending.target.worktree == *path && answers,
                    )
                } else {
                    let Some(pending) = self
                        .git_state
                        .worktree_removal_request
                        .take_if(|pending| pending.id == id)
                    else {
                        return false;
                    };
                    (
                        false,
                        pending.interaction_generation,
                        pending.source_buffer,
                        self.active().buffer == pending.source_buffer
                            && self.selected_worktree_path().as_deref() == Some(path),
                        pending.target == *path && answers,
                    )
                }
            }
            _ => return true,
        };
        let undisturbed = same_row && generation == self.next_action_id;
        if undisturbed && answered {
            return true;
        }
        self.git_state
            .branch_cascade
            .take_if(|pending| pending.id == id);
        if !undisturbed && state != GitServiceState::Cancelled {
            self.report_unopened_deletion(branch, source_buffer, same_row);
        }
        false
    }

    pub(super) fn apply_git_response(
        &mut self,
        operation: GitOperation,
        response: GitResponse,
        completion: (Option<GitRequestId>, GitServiceState),
        requested_views: RequestedGitViews,
        log_view_request: Option<LogViewRequest>,
        action: Option<u64>,
    ) {
        let (request, state) = completion;
        #[cfg(not(any(unix, windows)))]
        let _ = request;
        let page_origin = requested_views.page.clone();
        let page_origin = page_origin.as_ref();
        match response {
            GitResponse::Merged { applied, response } => {
                let origin = self
                    .merge_ui
                    .mutation_origin
                    .take()
                    .filter(|_| applied.outcome == crate::git::MergeApplied::Conflicted);
                let refusal = origin.as_ref().and_then(|origin| self.page_refusal(origin));
                let activate = origin.is_some() && refusal.is_none();
                // A merge in a repository `:git-refresh` has since let go of
                // is still reported, but its conflicts must not become the
                // merge state of the repository attached now.
                let attached = operation
                    .repository()
                    .is_none_or(|repository| self.git.repository() == Some(repository));
                self.apply_git_response(
                    operation,
                    *response,
                    completion,
                    requested_views,
                    log_view_request,
                    action,
                );
                let has_index_conflicts = !applied.inventory.entries.is_empty();
                if attached {
                    self.show_git_conflicts(applied.inventory, activate);
                }
                if let Some(diagnostic) = applied.diagnostic {
                    if applied.outcome == crate::git::MergeApplied::Conflicted
                        && has_index_conflicts
                    {
                        self.info_from(
                            "Git",
                            "Merge needs conflict resolution",
                            diagnostic.to_string(),
                        );
                    } else {
                        self.error_from("Git", "Merge needs recovery", diagnostic.to_string());
                    }
                }
                if attached && let (Some(origin), Some(refusal)) = (origin, refusal) {
                    self.report_unopened_conflicts(&origin, refusal);
                }
            }
            GitResponse::PreparedMerge(plan) => {
                self.receive_merge_plan(request, super::git_merges::ReviewPlan::Merge(plan))
            }
            GitResponse::PreparedResolution(plan) => {
                self.receive_merge_plan(request, super::git_merges::ReviewPlan::Resolution(plan))
            }
            GitResponse::PreparedMergeCompletion(plan) => {
                let intent = self
                    .merge_ui
                    .pending
                    .as_ref()
                    .map(|p| p.intent)
                    .unwrap_or(super::git_merges::ReviewIntent::Continue);
                self.receive_merge_plan(
                    request,
                    super::git_merges::ReviewPlan::Completion(plan, intent),
                );
            }
            GitResponse::Conflicts(inventory) => {
                self.receive_conflict_inventory(request, inventory)
            }
            GitResponse::ConflictSides { entry, sides } => {
                self.receive_conflict_sides(request, entry, sides)
            }
            GitResponse::RevisionComparison(comparison) => {
                if let GitOperation::CompareRevisions { repository, .. } = operation {
                    let identity = GeneratedViewIdentity::GitComparison {
                        repository: repository.workdir().to_path_buf(),
                        target: comparison.target.clone(),
                    };
                    let activate = self.page_may_open(page_origin, |buffer| {
                        buffer.generated_view_identity() == Some(&identity)
                    });
                    self.show_revision_comparison(repository, comparison, activate);
                }
            }
            GitResponse::ReviewBase(base) => self.receive_review_base(&operation, base),
            GitResponse::ReviewChoices(choices) => {
                // The choices of a worktree that the review has left would
                // name its branch as the current one.
                if operation.repository() == self.reviewed_repository()
                    && self.page_may_open(page_origin, |_| false)
                {
                    self.open_review_comparison_list(choices);
                }
            }
            GitResponse::ReviewSnapshot(snapshot) => {
                if let Some(repository) = operation.repository() {
                    self.receive_review_snapshot(repository.workdir(), snapshot);
                }
            }
            GitResponse::ReviewChanges(changes) => {
                if let GitOperation::ReviewChanges {
                    repository,
                    comparison,
                } = &operation
                {
                    self.receive_review_changes(repository, comparison, changes);
                }
            }
            GitResponse::RevisionFile(view) => {
                if self.receive_merge_detail(request, view.clone()) {
                    return;
                }
                if let GitOperation::RevisionFile {
                    repository,
                    comparison,
                    file,
                    ..
                } = operation
                    && self.page_may_open(page_origin, |_| false)
                {
                    self.show_revision_file(repository, &comparison, *file, view);
                }
            }
            GitResponse::Discovered(repository) => {
                let origin = std::mem::replace(
                    &mut self.git_state.discovery_origin,
                    DiscoveryOrigin::Initial,
                );
                self.git_state.discovery_complete = true;
                self.git_state.discovery_error = None;
                let previous = self.git.repository().cloned();
                let unchanged = previous == repository;
                let comparison = std::mem::take(&mut self.git_state.comparison_after_discovery);
                self.git.attach(repository.clone());
                if previous.is_some() && !unchanged {
                    self.forget_detached_repository();
                }
                if repository.is_some() {
                    self.git_state.automatic_discovery_misses = 0;
                } else if origin == DiscoveryOrigin::Automatic {
                    self.git_state.automatic_discovery_misses =
                        self.git_state.automatic_discovery_misses.saturating_add(1);
                }
                if origin == DiscoveryOrigin::Explicit {
                    match (&previous, &repository) {
                        // The request already said it was refreshing.
                        _ if unchanged && repository.is_some() => {}
                        (Some(_), None) => self.status(
                            "the Git repository is gone; this project is not in a Git repository",
                        ),
                        (Some(_), Some(_)) => self.status(
                            "the project is in a different Git repository now; refreshing Git in the background",
                        ),
                        (None, Some(_)) => self.status(
                            "Git repository discovered; refreshing Git in the background",
                        ),
                        (None, None) => self.status("this project is not in a Git repository"),
                    }
                }
                if let Some(repository) = repository {
                    let spec = self.git_refresh_spec(&repository);
                    self.git_state.automatic_discovery_pending = false;
                    let refreshed = if origin == DiscoveryOrigin::Explicit {
                        self.request_awaited_refresh(repository.clone(), spec.clone())
                    } else {
                        let refresh = GitOperation::Refresh {
                            repository: repository.clone(),
                            spec: spec.clone(),
                        };
                        self.request_git(refresh).is_some()
                    };
                    // `:git-refresh` reads a reviewed worktree at once too.
                    if refreshed {
                        self.request_review_changes();
                    }
                    if origin != DiscoveryOrigin::Initial && !unchanged {
                        // Files opened while the project was outside Git never
                        // got a staged base, and switching to one does not ask
                        // for it. Read them now rather than leaving hidden
                        // buffers without marks until the next fallback refresh.
                        self.read_hidden_files(&spec, &repository);
                    }
                    if comparison && unchanged {
                        let _ = self.refresh_revision_comparison();
                    }
                } else {
                    self.retry_pending_automatic_discovery();
                }
            }
            GitResponse::Status(status) => {
                self.git.apply_status(status);
                self.refresh_git_status_buffer();
            }
            GitResponse::StagedContent { path, content } => {
                self.apply_staged_read(path, content);
            }
            GitResponse::StagedContents(contents) => {
                for (path, content) in contents {
                    self.apply_staged_read(path, content);
                }
            }
            GitResponse::Diff { scope, path, text } => {
                let is_page = |buffer: &Buffer| shows_git_diff(buffer, path.as_deref(), scope);
                if self.page_may_open(page_origin, is_page) {
                    self.open_git_diff_result(scope, path, text);
                } else if let Some(path) = path {
                    self.refresh_git_diff_result(scope, path, text);
                }
            }
            GitResponse::FileComparison {
                scope,
                path,
                comparison,
            } => {
                if self.page_may_open(page_origin, |_| false) {
                    self.open_git_file_comparison_result(scope, path, comparison);
                }
            }
            GitResponse::Branches(branches) => {
                if self.page_may_open(page_origin, Buffer::is_git_branches) {
                    self.open_git_branches_result(branches);
                } else {
                    self.refresh_git_branches_from(branches, "");
                }
            }
            GitResponse::Worktrees(worktrees) => {
                // The same worktrees are listed to open one and to review one.
                if self.review_awaits_worktrees(request) {
                    if self.page_may_open(page_origin, |_| false) {
                        self.open_review_worktree_list(worktrees);
                    }
                    return;
                }
                let activate = self.page_may_open(page_origin, Buffer::is_git_worktrees)
                    && !self.active_buffer().is_git_worktrees();
                self.open_git_worktrees_result(worktrees, activate);
            }
            GitResponse::PreparedBranchDeletion(plan) => {
                self.open_branch_deletion_confirmation(plan);
            }
            GitResponse::PreparedWorktreeRemoval(plan) => {
                match self.git_state.branch_cascade.take() {
                    // The checkout is reviewed; now the branch above it is,
                    // and the two plans meet in one confirmation.
                    Some(pending) => self.request_cascaded_branch_deletion(pending, plan),
                    None => self.open_worktree_removal_confirmation(plan),
                }
            }
            GitResponse::NetworkRoots { scope, snapshot } => {
                self.apply_network_roots(request, scope, snapshot)
            }
            GitResponse::Network { page, .. } => {
                self.apply_network_response(request, page, requested_views.page)
            }
            GitResponse::Log { request, page } => {
                if request.cursor.is_some()
                    && log_view_request
                        .and_then(|request| request.buffer)
                        .is_none_or(|buffer| {
                            self.closed_buffers.contains(&buffer)
                                || !self.panes.values().any(|pane| pane.buffer == buffer)
                        })
                {
                    return;
                }
                let activate = request.cursor.is_none()
                    && self.page_may_open(page_origin, Buffer::is_git_log)
                    && !self.active_buffer().is_git_log();
                let target = log_view_request.map_or(0, |request| request.page);
                self.open_git_log_result(request, page, target, activate);
            }
            GitResponse::SearchCommits(result) => {
                // The same commits are listed to open one and to compare one.
                let compared = self.review_awaits_commits(request);
                // The commits of another worktree were asked for by a review
                // alone. One that no longer waits for them has gone on, and
                // they are not the commits that the project searches.
                if !compared && operation.repository() != self.git.repository() {
                    return;
                }
                if self.page_may_open(page_origin, |_| false) {
                    if compared {
                        self.open_review_commit_list(result);
                    } else {
                        self.open_git_commit_search_result(result);
                    }
                }
            }
            GitResponse::Stashes(entries) => {
                let activate = self.page_may_open(page_origin, Buffer::is_git_stash);
                self.open_git_stashes_result(entries, activate);
            }
            GitResponse::PreparedPartial(request) => {
                if request
                    .guard
                    .as_ref()
                    .is_some_and(|guard| !guard.is_valid())
                    || self.has_unsaved_changes(&request.path)
                    || request.buffer.is_some_and(|(buffer, revision)| {
                        buffer.index().is_none_or(|index| {
                            self.closed_buffers.contains(&index)
                                || self.buffers[index].revision() != revision.get()
                                || self.buffers[index].dirty
                                || self.buffers[index].path.as_deref()
                                    != Some(request.path.as_path())
                        })
                    })
                {
                    if let Some(index) = request.buffer.and_then(|(buffer, _)| buffer.index()) {
                        self.invalidate_partial_guards(index);
                    }
                    self.action_failed(
                        "stale partial-stage request; the originating buffer changed",
                    );
                    return;
                }
                let Some(repository) = self.git.repository().cloned() else {
                    return;
                };
                let refresh = self.git_refresh_spec(&repository);
                let tracked_guard = request
                    .buffer
                    .zip(request.guard.as_ref().map(BufferRevisionGuard::id))
                    .and_then(|((buffer, _), guard)| buffer.index().map(|index| (index, guard)));
                if self
                    .request_git_for_action(
                        GitOperation::Mutate {
                            repository,
                            mutation: GitMutation::PartialStage(request),
                            refresh,
                        },
                        action,
                    )
                    .is_none()
                    && let Some((buffer, guard)) = tracked_guard
                {
                    self.forget_partial_guard(buffer, guard, true);
                }
            }
            GitResponse::CommitDetail(detail) => {
                let is_page = |buffer: &Buffer| buffer.is_git_commit_oid(&detail.summary.oid);
                if self.page_may_open(page_origin, is_page) {
                    self.open_git_commit_detail_result(detail);
                }
            }
            GitResponse::Blame { source, lines } => {
                // The blame of one line is a message, and a stale one says so.
                if !source.full_file
                    || !self.blame_is_current(&source)
                    || self.page_may_open(page_origin, |_| false)
                {
                    self.open_git_blame_result(source, lines);
                }
            }
            GitResponse::Snapshot(snapshot) => {
                // Applying the snapshot can rewrite the list that the commit
                // was asked for from, so look at the view first.
                let commit = requested_views.commit.map(|origin| {
                    let refusal = self.commit_message_refusal(&origin);
                    (origin, refusal)
                });
                let open_index =
                    requested_views.index && self.page_may_open(page_origin, shows_git_index);
                self.apply_repository_snapshot(*snapshot, true, open_index);
                match commit {
                    // With nothing staged, that is what to say instead.
                    Some((origin, Some(refusal))) if self.has_staged_files() => {
                        self.report_unopened_commit(&origin, refusal);
                    }
                    Some(_) => self.open_commit_message_from_current_status(),
                    None => {}
                }
            }
            GitResponse::Mutation {
                mutation,
                applied_paths,
                summary,
                failure,
                snapshot,
            } => {
                if let Ok(snapshot) = *snapshot {
                    self.apply_repository_snapshot(snapshot, false, false);
                } else {
                    self.git_state.snapshot_stale = true;
                    // The mutation may already have changed the repository.
                    // A failed bundled snapshot must not leave every
                    // projection waiting for the periodic timer before it
                    // gets another chance to converge.
                    let _ = self.request_git_refresh();
                }
                self.apply_git_mutation_result_for_request(
                    mutation,
                    applied_paths,
                    summary,
                    failure,
                    (request, state),
                    action,
                );
            }
        }
        let _ = operation;
    }

    pub(super) fn apply_repository_snapshot(
        &mut self,
        snapshot: RepositorySnapshot,
        reload_external_head: bool,
        open_index: bool,
    ) {
        // A read queued before the project changed repositories describes
        // one that is no longer attached, and applying it would attach it
        // again. Generations are counted per repository, so they cannot be
        // compared across one either.
        if self.git.repository() != Some(&snapshot.repository)
            || snapshot.generation < self.git_state.generation
        {
            return;
        }
        let head_changed =
            self.git_state.head_oid.is_some() && self.git_state.head_oid != snapshot.head_oid;
        self.git_state.generation = snapshot.generation;
        self.git_state.head_oid = snapshot.head_oid;
        let staged = snapshot
            .staged
            .into_iter()
            .filter(|(path, _)| self.has_live_file_buffer(path))
            .collect();
        self.git.apply_snapshot(
            snapshot.repository,
            snapshot.status,
            snapshot.stats,
            staged,
            snapshot.requested.stats,
        );
        self.git_state.snapshot_stale = self.git_state.pending_filesystem_reconciliation.is_some()
            || self.git_state.filesystem_reconciliation_request.is_some();
        if head_changed && reload_external_head {
            self.reload_clean_repository_buffers();
        }
        self.refresh_git_status_buffer();
        self.check_network_roots();
        // Changes of the project's worktree that were asked for before the
        // review went on to another worktree are none of that one.
        if let (Some(changes), Some(comparison)) = (snapshot.changes, &snapshot.requested.changes)
            && self.reviewed_worktree().is_none()
        {
            self.receive_changes(comparison, changes);
        }
        if let Some(branches) = snapshot.branches {
            self.refresh_git_branches_from(branches, "");
        }
        if let Some(diff) = snapshot.staged_diff {
            self.update_git_index_result(diff, open_index);
        }
        for (path, scope, diff) in snapshot.file_diffs {
            self.refresh_git_diff_result(scope, path, diff);
        }
        if let Some(worktrees) = snapshot.worktrees {
            self.open_git_worktrees_result(worktrees, false);
        }
        // A log in the parked arrangement wasn't part of the request either.
        let current_log_anchors = self
            .arranged_panes()
            .filter(|(_, pane)| self.buffers[pane.buffer].is_git_log())
            .filter_map(|(_, pane)| {
                let line = self.buffers[pane.buffer].offset_to_row(pane.head());
                Self::git_log_line_to_row(line)
                    .and_then(|row| self.git_state.log_rows.get(row))
                    .map(|commit| commit.oid.clone())
            })
            .collect::<Vec<_>>();
        let log_projection_is_current = current_log_anchors
            .iter()
            .all(|oid| snapshot.requested_log_anchors.contains(oid));
        if let Some(log) = snapshot.log
            && log_projection_is_current
            && self.panes.values().any(|pane| {
                !self.closed_buffers.contains(&pane.buffer)
                    && self.buffers[pane.buffer].is_git_log()
            })
        {
            self.open_git_log_result(LogRequest::default(), log, 0, false);
        }
        if let Some(stashes) = snapshot.stashes
            && self.panes.values().any(|pane| {
                !self.closed_buffers.contains(&pane.buffer)
                    && self.buffers[pane.buffer].is_git_stash()
            })
        {
            self.open_git_stashes_result(stashes, false);
        }
        self.refresh_conflict_inventory();
    }

    #[cfg(test)]
    pub(super) fn apply_git_mutation_result(
        &mut self,
        mutation: GitMutation,
        applied_paths: Vec<PathBuf>,
        summary: Option<String>,
        failure: Option<crate::git::GitError>,
        state: GitServiceState,
        action: Option<u64>,
    ) {
        self.apply_git_mutation_result_for_request(
            mutation,
            applied_paths,
            summary,
            failure,
            (None, state),
            action,
        );
    }

    pub(super) fn apply_git_mutation_result_for_request(
        &mut self,
        mutation: GitMutation,
        applied_paths: Vec<PathBuf>,
        summary: Option<String>,
        failure: Option<crate::git::GitError>,
        completion: (Option<GitRequestId>, GitServiceState),
        action: Option<u64>,
    ) {
        let (request, state) = completion;
        let commit_message = request.and_then(|id| self.git_state.commit_messages.remove(&id));
        let pull = self
            .git_state
            .pull_request
            .take_if(|(id, _)| Some(*id) == request)
            .map(|(_, origin)| origin);
        let created_worktree = match &mutation {
            GitMutation::CreateWorktree(request) => Some(request.destination.clone()),
            _ => None,
        };
        let creation = self
            .git_state
            .worktree_creation
            .take_if(|(id, _)| Some(*id) == request)
            .map(|(_, origin)| origin);
        // Captured before the message match consumes `mutation`, so a cascade
        // waiting on this removal can be answered by either outcome below.
        #[cfg(any(unix, windows))]
        let removed_worktree = match &mutation {
            GitMutation::RemoveWorktree { plan, .. } => Some(plan.path.clone()),
            _ => None,
        };
        #[cfg(any(unix, windows))]
        let deleted_branch = match &mutation {
            GitMutation::DeleteBranch { plan, .. } => Some(plan.branch.clone()),
            _ => None,
        };
        if let GitMutation::PartialStage(request) = &mutation
            && let (Some((buffer, _)), Some(guard)) = (request.buffer, request.guard.as_ref())
            && let Some(index) = buffer.index()
        {
            self.forget_partial_guard(index, guard.id(), false);
        }
        if matches!(
            mutation,
            GitMutation::Checkout { .. }
                | GitMutation::CreateBranch { .. }
                | GitMutation::CreateTrackingBranch { .. }
                | GitMutation::Pull
                | GitMutation::RebaseOntoUpstream
                | GitMutation::Merge(_)
                | GitMutation::AbortMerge(_)
        ) {
            self.reload_clean_repository_buffers();
        }
        if matches!(&mutation, GitMutation::ResolveConflict(plan) if !matches!(plan.choice, crate::git::ResolutionChoice::SavedFile { .. }))
        {
            self.reload_clean_repository_buffers();
        }
        if matches!(
            mutation,
            GitMutation::ResolveConflict(_)
                | GitMutation::AbortMerge(_)
                | GitMutation::CommitMerge { .. }
        ) {
            self.refresh_conflict_inventory();
        }
        if matches!(mutation, GitMutation::CommitMerge { .. }) {
            self.merge_ui.commit_request = None;
        }
        let completed_guard = match &mutation {
            GitMutation::Merge(p) => Some(p.guard.id()),
            GitMutation::ResolveConflict(p) => Some(p.guard.id()),
            GitMutation::AbortMerge(p) | GitMutation::CommitMerge { plan: p, .. } => {
                Some(p.guard.id())
            }
            _ => None,
        };
        if let Some(id) = completed_guard
            && !(failure.is_some() && matches!(mutation, GitMutation::CommitMerge { .. }))
        {
            self.merge_ui.guards.retain(|g| g.id() != id);
        }
        if matches!(
            mutation,
            GitMutation::Stash(StashMutation::Create { .. } | StashMutation::Apply { .. })
        ) {
            self.reload_clean_repository_buffers();
        }
        if matches!(mutation, GitMutation::Discard(_)) {
            self.reload_git_paths(&applied_paths);
        }
        let newer_message_edits = failure.is_none()
            && commit_message.as_ref().is_some_and(|message| {
                !self.closed_buffers.contains(&message.buffer)
                    && self.buffers[message.buffer].revision() != message.revision
            });
        let mut kept_message =
            newer_message_edits.then_some("newer edits were kept in the commit-message buffer");
        if let Some(message) = commit_message.as_ref().filter(|_| newer_message_edits) {
            self.note_committed_message(message.buffer, &mutation, summary.as_deref());
        }
        if let Some(message) = &commit_message
            && failure.is_some()
            && state == GitServiceState::CompletedWithUncertainState
            && !self.closed_buffers.contains(&message.buffer)
        {
            self.git_state.uncertain_messages.insert(message.buffer);
        }
        if matches!(mutation, GitMutation::CommitMerge { .. }) && failure.is_none() {
            self.merge_ui.commit = None;
            self.merge_ui.commit_buffer = None;
        }
        if matches!(
            mutation,
            GitMutation::Commit { .. } | GitMutation::CommitMerge { .. }
        ) && failure.is_none()
            && let Some(message) = commit_message
            && !self.closed_buffers.contains(&message.buffer)
            && self.buffers[message.buffer].revision() == message.revision
        {
            if self.commit_message_stays(&message) {
                self.buffers[message.buffer].mark_saved();
                self.note_committed_message(message.buffer, &mutation, summary.as_deref());
                kept_message =
                    Some("the message stayed open while keys went elsewhere; close it with :c");
            } else {
                // Someone who has left the message, and perhaps come back,
                // is not taken to where it was started.
                let return_to_origin = self.active_pane == message.pane
                    && self.active().buffer == message.buffer
                    && self.active().binding_generation == message.binding;
                let _ = self.buffers[message.buffer].discard_changes_to("");
                self.close_buffer(message.buffer);
                if return_to_origin {
                    self.commit_origin = message.origin;
                    self.return_from_commit();
                }
            }
        }
        let uncertain = state == GitServiceState::CompletedWithUncertainState;
        // A pull that found commits on both sides is an offer rather than a
        // failure, and it is only one here because the provider has no way to
        // ask. The snapshot alongside it has already landed, so the branch list
        // shows the drift the offer is about.
        if let Some(error) = &failure
            && matches!(mutation, GitMutation::Pull)
            && !uncertain
            && matches!(error, crate::git::GitError::Diverged { .. })
        {
            let refusal = match &pull {
                Some(Some(origin)) => self.rebase_question_refusal(origin),
                Some(None) => Some("because a client has attached since"),
                // The newer pull speaks for itself. In the same repository it
                // started after this one ended, since the service refuses a
                // second one while the first runs, and it finds the same. In
                // another repository, nothing is said of this one.
                None if self.git_state.pull_request.is_some() => return,
                // Such a refused pull took this one's place here.
                None => Some("because of other input"),
            };
            self.report_pull_failure(error, refusal, action);
            return;
        }
        #[cfg(unix)]
        if uncertain
            && let Some(teardown) = deleted_branch
                .as_deref()
                .and_then(|branch| self.take_branch_deleting_teardown(request, branch))
        {
            let branch = teardown
                .branch
                .as_ref()
                .expect("branch-deleting teardown has a branch");
            let detail = failure
                .as_ref()
                .map(|error| format!(": {error}"))
                .unwrap_or_default();
            let message = format!(
                "{}; branch {} deletion outcome is uncertain{detail}; repository reconciliation was scheduled",
                Self::completed_worktree_teardown(&teardown),
                branch.branch
            );
            self.mark_action_feedback_failed(action, &message);
            self.error_from("Git", "Git mutation outcome is uncertain", message);
            return;
        }
        if let Some(error) = failure {
            let prefix = if applied_paths.is_empty() {
                String::new()
            } else {
                format!("{} path(s) changed before failure; ", applied_paths.len())
            };
            let message = format!(
                "{prefix}{error}{}",
                if uncertain {
                    "; outcome may be partial; repository reconciliation was scheduled"
                } else {
                    ""
                }
            );
            #[cfg(unix)]
            let message = deleted_branch
                .as_deref()
                .and_then(|branch| self.take_branch_deleting_teardown(request, branch))
                .map(|teardown| {
                    format!("{}; {message}", Self::unfinished_branch_cascade(&teardown))
                })
                .unwrap_or(message);
            self.mark_action_feedback_failed(action, &message);
            // A refused or failed removal ends its cascade here. The directory
            // is still there, so the record behind it is still true and the
            // branch above it is still checked out.
            #[cfg(unix)]
            if removed_worktree
                .as_deref()
                .is_some_and(|path| self.awaits_worktree_removal(request, path))
            {
                self.abandon_worktree_teardown();
            }
            #[cfg(windows)]
            if let Some(path) = removed_worktree.as_deref() {
                self.native_worktree_git_completed(request, path, false);
            }
            self.error_from("Git", "Git mutation failed", message);
            #[cfg(windows)]
            if let Some(branch) = deleted_branch.as_deref() {
                self.native_branch_git_completed(request, branch, false);
            }
            return;
        }
        #[cfg(unix)]
        if state != GitServiceState::Completed
            && let Some(teardown) = deleted_branch
                .as_deref()
                .and_then(|branch| self.take_branch_deleting_teardown(request, branch))
        {
            let message = format!(
                "{}; the branch deletion did not complete",
                Self::unfinished_branch_cascade(&teardown)
            );
            self.mark_action_feedback_failed(action, &message);
            self.error_from("Git", "Git mutation outcome is uncertain", message);
            return;
        }
        #[cfg(unix)]
        let branch_cascade_summary = deleted_branch.as_deref().and_then(|branch| {
            self.take_branch_deleting_teardown(request, branch)
                .map(|teardown| {
                    self.git_state
                        .branch_cascade_summary
                        .take()
                        .unwrap_or_else(|| Self::completed_branch_cascade(&teardown))
                })
        });
        #[cfg(not(unix))]
        let branch_cascade_summary: Option<String> = None;
        let producer_summary = summary
            .map(|summary| summary.trim().to_owned())
            .filter(|summary| !summary.is_empty());
        let mut message = branch_cascade_summary
            .or_else(|| {
                producer_summary
                    .as_deref()
                    .and_then(|summary| summary.lines().next().map(str::trim))
                    .filter(|summary| !summary.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| match mutation {
                GitMutation::Merge(plan) => match plan.outcome {
                    crate::git::MergePreviewOutcome::AlreadyContained => "already up to date".into(),
                    crate::git::MergePreviewOutcome::FastForward => "fast-forward completed; no merge commit was created".into(),
                    _ => "merge applied; resolve conflicts if present, then explicitly continue and commit".into(),
                },
                GitMutation::ResolveConflict(plan) => format!("staged reviewed resolution of {}", crate::git::display_path(&plan.entry.path)),
                GitMutation::CommitMerge { .. } => "merge committed".into(),
                GitMutation::AbortMerge(_) => "active merge aborted".into(),
                GitMutation::Stage(_) => format!("staged {} path(s)", applied_paths.len()),
                GitMutation::Unstage(_) => format!("unstaged {} path(s)", applied_paths.len()),
                GitMutation::Discard(_) => {
                    format!("discarded changes to {} path(s)", applied_paths.len())
                }
                GitMutation::Checkout { branch } => format!("checked out {branch}"),
                GitMutation::CreateBranch { branch, start } => {
                    format!("created {branch} from {start}")
                }
                GitMutation::CreateTrackingBranch { branch, upstream } => {
                    let upstream = upstream.strip_prefix("refs/remotes/").unwrap_or(&upstream);
                    format!("created {branch} tracking {upstream}")
                }
                GitMutation::DeleteBranch { plan, .. } => {
                    format!("deleted branch {}", plan.branch)
                }
                GitMutation::Commit { .. } => "committed".to_owned(),
                GitMutation::FetchBranch(_) => "fetched selected branch".to_owned(),
                GitMutation::Pull => "pull completed".to_owned(),
                GitMutation::RebaseOntoUpstream => "replayed onto the upstream".to_owned(),
                GitMutation::Push { branch } => format!("pushed {branch}"),
                GitMutation::CreateWorktree(request) => {
                    format!("created worktree at {}", request.destination.display())
                }
                GitMutation::RemoveWorktree { plan, .. } => {
                    format!(
                        "removed worktree {}; no branch was deleted",
                        crate::git::display_path(&plan.path)
                    )
                }
                GitMutation::Stash(StashMutation::Create { .. }) => "stash created".to_owned(),
                GitMutation::Stash(StashMutation::Apply { .. }) => {
                    "stash applied; it remains available until separately dropped".to_owned()
                }
                GitMutation::Stash(StashMutation::Drop { .. }) => "stash dropped".to_owned(),
                GitMutation::PartialStage(request) if request.scope == DiffScope::Staged => {
                    "hunk unstaged".to_owned()
                }
                GitMutation::PartialStage(_) => "hunk staged".to_owned(),
            });
        if let Some(kept) = kept_message {
            message.push_str("; ");
            message.push_str(kept);
        }
        // An echo that names no command only tells how far a confirmed change
        // was. Git's own words still go to the notifications then.
        let updated_echo = self.update_action_feedback(action, &message)
            && self
                .action_feedback
                .as_ref()
                .is_some_and(|feedback| !feedback.spelling.is_empty());
        if let Some(summary) = producer_summary
            && (!updated_echo || summary.lines().count() > 1)
        {
            self.info_from("Git", "Git operation completed", summary);
        }
        if kept_message.is_some() && !updated_echo {
            self.show_result_over_echo(action, &message);
        }
        self.status(message);
        if state == GitServiceState::Completed
            && let Some(destination) = created_worktree
        {
            self.enter_created_worktree(destination, creation, action);
        }
        // Only a plainly completed removal takes the cascade further. An
        // uncertain outcome has not established that the directory is gone,
        // and forgetting its record on that basis would strand the number the
        // record still holds.
        #[cfg(unix)]
        if state == GitServiceState::Completed
            && removed_worktree
                .as_deref()
                .is_some_and(|path| self.awaits_worktree_removal(request, path))
        {
            self.finish_worktree_removal_step();
        }
        #[cfg(unix)]
        if state != GitServiceState::Completed
            && removed_worktree
                .as_deref()
                .is_some_and(|path| self.awaits_worktree_removal(request, path))
        {
            self.abandon_worktree_teardown();
        }
        #[cfg(windows)]
        if let Some(path) = removed_worktree.as_deref() {
            self.native_worktree_git_completed(request, path, state == GitServiceState::Completed);
        }
        #[cfg(windows)]
        if let Some(branch) = deleted_branch.as_deref() {
            self.native_branch_git_completed(request, branch, state == GitServiceState::Completed);
        }
    }

    /// Whether the cascade in flight is waiting on this exact removal.
    #[cfg(unix)]
    fn awaits_worktree_removal(&self, request: Option<GitRequestId>, path: &Path) -> bool {
        self.worktree_teardown
            .as_ref()
            .is_some_and(|teardown| teardown.awaits_removal(request, path))
    }

    #[cfg(unix)]
    fn take_branch_deleting_teardown(
        &mut self,
        request: Option<GitRequestId>,
        branch: &str,
    ) -> Option<WorktreeTeardown> {
        if !self
            .worktree_teardown
            .as_ref()
            .is_some_and(|teardown| teardown.awaits_branch_deletion(request, branch))
        {
            return None;
        }
        self.git_state.branch_cascade_summary = None;
        self.worktree_teardown.take()
    }

    #[cfg(unix)]
    fn completed_branch_cascade(teardown: &WorktreeTeardown) -> String {
        let branch = teardown
            .branch
            .as_ref()
            .expect("branch-deleting teardown has a branch");
        format!(
            "deleted branch {}, {}",
            branch.branch,
            Self::completed_worktree_teardown(teardown)
        )
    }

    #[cfg(unix)]
    fn unfinished_branch_cascade(teardown: &WorktreeTeardown) -> String {
        let branch = teardown
            .branch
            .as_ref()
            .expect("branch-deleting teardown has a branch");
        format!(
            "{}; branch {} was not deleted",
            Self::completed_worktree_teardown(teardown),
            branch.branch
        )
    }

    #[cfg(unix)]
    fn completed_worktree_teardown(teardown: &WorktreeTeardown) -> String {
        let path = crate::git::display_path(&teardown.plan.path);
        let stopped = teardown
            .session
            .as_ref()
            .map(|session| format!(" and stopped {}", session.describe()))
            .unwrap_or_default();
        format!("removed worktree {path}{stopped}")
    }

    fn reload_clean_repository_buffers(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        let buffers = self
            .buffers
            .iter()
            .enumerate()
            .filter_map(|(index, buffer)| {
                (!self.closed_buffers.contains(&index)
                    && buffer.kind == BufferKind::File
                    && buffer
                        .path
                        .as_deref()
                        .is_some_and(|path| repository.contains(path) && path.exists()))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        for buffer in buffers {
            let path = self.buffers[buffer]
                .path
                .as_ref()
                .expect("a repository file buffer has a path")
                .clone();
            if self.buffers[buffer].dirty {
                self.failure_from(
                    FailureClass::Protective,
                    "Runyte",
                    "Action failed",
                    format!(
                        "Git changed {} on disk, but its unsaved buffer was kept; reload or save it explicitly",
                        path.display()
                    ),
                );
                continue;
            }
            let language = buffer_language(&self.buffers[buffer], &self.registry);
            if let Err(error) = self.buffers[buffer].reload() {
                self.error_from("Git", "Git operation failed", error.to_string());
            } else {
                self.resync_replaced_buffer(buffer, language);
            }
        }
    }

    fn reload_git_paths(&mut self, paths: &[PathBuf]) {
        for path in paths {
            let Some(buffer) = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
                (!self.closed_buffers.contains(&index)
                    && !buffer.is_directory()
                    && buffer.path.as_deref() == Some(path.as_path()))
                .then_some(index)
            }) else {
                continue;
            };
            if self.buffers[buffer].dirty {
                self.failure_from(
                    FailureClass::Protective,
                    "Runyte",
                    "Action failed",
                    format!(
                        "Git changed {} on disk, but its unsaved buffer was kept; reload or save it explicitly",
                        path.display()
                    ),
                );
                continue;
            }
            if !path.exists() {
                // Discarding a staged addition, or the destination side of a
                // rename, legitimately removes the file. A clean buffer for
                // content the reader explicitly discarded must not remain as
                // a stale file owner that can recreate it on the next save.
                let _ = self.buffers[buffer].discard_changes_to("");
                self.close_buffer(buffer);
                continue;
            }
            let language = buffer_language(&self.buffers[buffer], &self.registry);
            if let Err(error) = self.buffers[buffer].reload() {
                self.error_from("Git", "Git operation failed", error.to_string());
            } else {
                self.resync_replaced_buffer(buffer, language);
            }
        }
    }

    /// The tracker and the provider together, as separate borrows.
    ///
    /// Every Git call needs both, and they live in different fields; going
    /// through one accessor keeps that split in one place rather than at each
    /// call site.
    fn git_ports(&mut self) -> Option<(&mut GitTracker, &dyn GitProvider)> {
        let provider = self.ports.git.as_deref()?;
        Some((&mut self.git, provider))
    }

    /// Reads the staged text of one workspace path so its buffer can show
    /// marks.
    ///
    /// Runyte may open an absolute path outside its workspace. That file is
    /// still an ordinary editable buffer, but it must not turn into a Git
    /// target merely because the workspace itself belongs to a repository.
    /// The canonical containment check also keeps an in-workspace symlink to
    /// an external file on the external side of that boundary.
    pub(super) fn track_in_git(&mut self, path: &Path) -> bool {
        let Some(repository) = self.git.repository().cloned() else {
            return false;
        };
        if !self.workspace_contains_path(path) || !repository.contains(path) {
            self.git.forget(path);
            return false;
        }
        if self.ports.git_service.is_some() {
            let _ = self.request_git(GitOperation::StagedContent {
                repository,
                path: path.to_path_buf(),
            });
            return true;
        }
        if let Some((tracker, provider)) = self.git_ports() {
            let _ = tracker.track(provider, path);
        }
        true
    }

    /// Re-reads which files Git considers changed.
    ///
    /// Called after a write, because saving is the one thing the editor does
    /// that changes the answer without changing any buffer.
    pub(super) fn refresh_git_status(&mut self) {
        if self.ports.git_service.is_some() {
            // A bare status carries no line counts, so while the changed-file
            // list is open the whole snapshot is asked for instead: reading
            // the status alone would answer with a list that had just lost its
            // numbers.
            if self.git_status_buffer().is_some() {
                let _ = self.request_git_refresh();
                return;
            }
            let Some(repository) = self.git.repository().cloned() else {
                return;
            };
            let _ = self.request_git(GitOperation::Status { repository });
            return;
        }
        if let Some((tracker, provider)) = self.git_ports() {
            let _ = tracker.refresh_status(provider);
        }
    }

    /// The branch and outstanding-change summary for the status line.
    pub fn git_summary(&self) -> Option<String> {
        if self.has_git()
            && !self.git_state.discovery_complete
            && (self.git.repository().is_none() || self.git_state.discovery_error.is_some())
        {
            return Some(if self.git_state.discovery_error.is_some() {
                "git · retrying discovery".to_owned()
            } else {
                "git · discovering repository".to_owned()
            });
        }
        if self.git_state.discovery_error.is_some() {
            return Some("git · discovery failed · :git-refresh".to_owned());
        }
        let mut summary = match self.git.summary() {
            Some(summary) => summary,
            None if !self.git_state.progress.is_empty() => "git".to_owned(),
            None => return None,
        };
        if self.git_state.snapshot_stale {
            summary.push_str(" · stale");
        }
        if let Some(progress) = self.git_state.progress.values().max_by_key(|progress| {
            (
                progress.state == GitServiceState::Running,
                progress.mutation,
                progress.id,
            )
        }) {
            let elapsed = progress
                .started_at
                .map(|started| format!(" · {}s", started.elapsed().as_secs()))
                .unwrap_or_default();
            summary.push_str(&format!(
                " · {} {} ({}){}{}",
                match progress.state {
                    GitServiceState::Queued => "queued",
                    _ => "running",
                },
                progress.operation,
                progress.repository.display(),
                elapsed,
                if progress.cancellable {
                    " · :git-cancel"
                } else {
                    ""
                }
            ));
        }
        Some(summary)
    }

    fn active_git_mutation(&self) -> Option<&GitServiceProgress> {
        self.git_state
            .progress
            .values()
            .filter(|progress| progress.mutation)
            .max_by_key(|progress| (progress.state == GitServiceState::Running, progress.id))
    }

    /// Whether a frontend should advance its long-running-action animation.
    ///
    /// This is deliberately phrased in UI terms rather than service terms.
    /// Git mutations and workspace searches share one presentation contract,
    /// so the event loops and renderer need no producer-specific animation.
    pub fn has_long_running_action(&self) -> bool {
        self.active_git_mutation().is_some() || self.pending_workspace_search.is_some()
    }

    pub(crate) fn long_running_action_snapshot(
        &self,
    ) -> Option<crate::snapshot::LongRunningActionSnapshot> {
        if let Some(progress) = self.active_git_mutation() {
            let elapsed_millis = progress
                .started_at
                .map_or(0, |started| started.elapsed().as_millis())
                .min(u128::from(u64::MAX)) as u64;
            return Some(crate::snapshot::LongRunningActionSnapshot {
                label: format!(
                    "Git · {} {}",
                    match progress.state {
                        GitServiceState::Queued => "queued",
                        _ => "running",
                    },
                    progress.operation
                ),
                detail: progress.repository.display().to_string(),
                elapsed_millis,
                cancel_hint: progress.cancellable.then(|| ":git-cancel".to_owned()),
            });
        }
        let pending = self.pending_workspace_search.as_ref()?;
        let elapsed_millis = pending
            .started_at
            .elapsed()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        Some(crate::snapshot::LongRunningActionSnapshot {
            label: "Searching workspace".to_owned(),
            detail: pending.pattern.clone(),
            elapsed_millis,
            cancel_hint: None,
        })
    }

    pub(super) fn cancel_git(&mut self) {
        let Some(progress) = self.git_state.progress.values().max_by_key(|progress| {
            (
                progress.state == GitServiceState::Running,
                progress.mutation,
                progress.id,
            )
        }) else {
            self.status("no Git operation is queued or running");
            return;
        };
        let id = progress.id;
        let operation = progress.operation;
        let mutation = progress.mutation;
        if self
            .ports
            .git_service
            .as_ref()
            .is_some_and(|service| service.cancel(id))
        {
            self.status(if mutation {
                format!(
                    "stopping {operation}; repository state may already have changed and will be refreshed"
                )
            } else {
                format!("stopping {operation}; its result will be discarded")
            });
        } else {
            self.status("the Git operation already finished");
        }
    }

    /// The change mark for one row of one buffer, if it has one.
    pub fn git_change(&self, buffer: usize, row: usize) -> Option<LineChange> {
        self.git
            .change_at(self.buffers[buffer].path.as_deref()?, row)
    }

    /// Brings one buffer's marks up to date with its text.
    ///
    /// Called before every frame. Large comparisons use the shared diff
    /// worker; the frame only clones the rope snapshot it needs.
    pub(super) fn update_git_marks(&mut self, buffer_id: usize) {
        let Some(path) = self.buffers[buffer_id].path.clone() else {
            return;
        };
        let revision = self.buffers[buffer_id].revision();
        let Some(base_len) = self.git.base_len(&path) else {
            return;
        };
        if base_len.max(self.buffers[buffer_id].len_bytes())
            <= super::diff_work::ASYNC_DIFF_THRESHOLD
        {
            let Self { git, buffers, .. } = self;
            git.update(&path, revision, || buffers[buffer_id].to_string());
        } else if let Some((base_id, base)) = self.git.request_update(&path, revision) {
            self.diff_worker.submit(super::diff_work::Request::Git {
                path,
                base_id,
                revision,
                base,
                text: self.buffers[buffer_id].text().clone(),
            });
        }
    }

    /// Whether a buffer has a staged text behind it, and so a gutter column.
    pub(crate) fn git_tracks(&self, buffer: usize) -> bool {
        self.buffers[buffer]
            .path
            .as_deref()
            .is_some_and(|path| self.git.tracks(path))
    }

    /// The repository and the active buffer's file, or a reported reason why
    /// this command cannot act.
    ///
    /// Every Git command that works on a file needs the same three facts and
    /// fails the same three ways, so the message a person reads comes from one
    /// place rather than four.
    fn git_target(&mut self) -> Option<(Repository, PathBuf)> {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return None;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return None;
        };
        let Some(path) = self.buffers[self.active().buffer].path.clone() else {
            self.action_failed("this buffer has no file behind it");
            return None;
        };
        if !repository.contains(&path) {
            self.action_failed(format!(
                "{} is outside {}",
                path.display(),
                repository.workdir().display()
            ));
            return None;
        }
        Some((repository, path))
    }

    /// Opens the active file's unstaged diff in a read-only buffer.
    ///
    /// This is Git's patch of what is on disk, which is deliberately not the
    /// same view as the gutter: the gutter follows the buffer as it is typed
    /// into, and a diff of a buffer that has not been written would describe
    /// changes no other tool can see. When they disagree the header says so
    /// rather than leaving the reader to work it out.
    pub(super) fn open_git_diff(&mut self) {
        if self.open_revision_file(false) {
            return;
        }
        let Some((repository, path, scope)) = self.git_diff_target() else {
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::Diff {
                repository,
                scope,
                path: Some(path),
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let diff = match provider.diff(&repository, scope, Some(&path)) {
            Ok(diff) => diff,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };
        self.open_git_diff_result(scope, Some(path), diff);
    }

    pub(super) fn open_git_file_comparison(&mut self) {
        if self.open_revision_file(true) {
            return;
        }
        let Some((repository, path, scope)) = self.git_diff_target() else {
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::FileComparison {
                repository,
                scope,
                path,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let comparison = match provider.file_comparison(&repository, scope, &path) {
            Ok(comparison) => comparison,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };
        self.open_git_file_comparison_result(scope, path, comparison);
    }

    fn open_git_file_comparison_result(
        &mut self,
        scope: DiffScope,
        path: PathBuf,
        comparison: FileComparison,
    ) {
        let Some(repository) = self.git.repository() else {
            return;
        };
        let relative = repository
            .relative(&path)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = |content: crate::git::BaseContent| match content {
            crate::git::BaseContent::Absent => Ok(String::new()),
            crate::git::BaseContent::Text(text) => Ok(text),
            crate::git::BaseContent::Binary => Err(()),
        };
        let (Ok(previous), Ok(current)) = (text(comparison.previous), text(comparison.current))
        else {
            self.action_failed(format!(
                "{relative} is binary and cannot be compared as text"
            ));
            return;
        };
        if previous.len() > MAX_DIFF_BYTES || current.len() > MAX_DIFF_BYTES {
            self.action_failed(format!("{relative} is too large to compare"));
            return;
        }

        let (previous_name, current_name) = match scope {
            DiffScope::Staged => (format!("[HEAD {relative}]"), format!("[index {relative}]")),
            DiffScope::Unstaged => (
                format!("[index {relative}]"),
                format!("[worktree {relative}]"),
            ),
        };
        let return_buffer = self.active().buffer;
        let previous_buffer =
            self.ensure_git_comparison_buffer(&path, scope, true, previous_name, &previous);
        let current_buffer =
            self.ensure_git_comparison_buffer(&path, scope, false, current_name, &current);

        let left_pane = self.active_pane;
        self.push_jump();
        if self.split(Axis::Horizontal, None).is_err() {
            self.action_failed("comparing needs room for two panes");
            return;
        }
        let right_pane = self.active_pane;
        for (pane_id, buffer) in [(left_pane, previous_buffer), (right_pane, current_buffer)] {
            let pane = self.panes.get_mut(&pane_id).expect("split pane exists");
            pane.retarget(buffer);
            pane.replace_selection(Selection::point(0));
            pane.scroll_row = 0;
            pane.scroll_wrap = 0;
            pane.scroll_col = 0;
            pane.folds.clear();
            pane.preserve_scroll = false;
        }
        self.diffs.retain(|session| {
            !session.has_buffer(previous_buffer) && !session.has_buffer(current_buffer)
        });
        self.diffs.push(
            DiffSession::new(
                DiffSide {
                    pane: left_pane,
                    buffer: previous_buffer,
                },
                DiffSide {
                    pane: right_pane,
                    buffer: current_buffer,
                },
                &previous,
                &current,
            )
            .with_revisions((
                self.buffers[previous_buffer].revision(),
                self.buffers[current_buffer].revision(),
            ))
            .returning_on_pane_close(return_buffer),
        );
        self.status(format!("comparing Git versions of {relative}"));
    }

    fn ensure_git_comparison_buffer(
        &mut self,
        path: &Path,
        scope: DiffScope,
        previous: bool,
        name: String,
        text: &str,
    ) -> usize {
        let identity = GeneratedViewIdentity::GitDiffSide {
            path: path.to_path_buf(),
            scope: format!("{scope:?}"),
            previous,
        };
        if let Some(index) = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index)
                && buffer.generated_view_identity() == Some(&identity))
            .then_some(index)
        }) {
            self.buffers[index].replace_virtual_text(text);
            return index;
        }
        self.buffers
            .push(Buffer::virtual_text_identified(identity, name, text));
        self.syntax.push(None);
        self.buffers.len() - 1
    }

    pub(super) fn open_git_diff_result(
        &mut self,
        scope: DiffScope,
        path: Option<PathBuf>,
        diff: String,
    ) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        let Some(path) = path else {
            self.open_git_index_result(diff);
            return;
        };
        let (relative, text) = self.git_diff_text(&repository, scope, &path, &diff);
        let identity = GeneratedViewIdentity::GitDiff {
            path: path.clone(),
            scope: format!("{scope:?}"),
        };
        let buffer = self.open_virtual_diff(identity, format!("[git diff {relative}]"), &text);
        self.git_state.diff_buffers.insert(buffer, (path, scope));
        self.remember_git_patch_shape(buffer, &diff);
    }

    fn refresh_git_diff_result(&mut self, scope: DiffScope, path: PathBuf, diff: String) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        let Some(buffer) = self
            .git_state
            .diff_buffers
            .iter()
            .find_map(|(buffer, value)| {
                (*value == (path.clone(), scope) && !self.closed_buffers.contains(buffer))
                    .then_some(*buffer)
            })
        else {
            return;
        };
        let (_, text) = self.git_diff_text(&repository, scope, &path, &diff);
        self.replace_virtual_preserving_row(buffer, &text);
        self.remember_git_patch_shape(buffer, &diff);
    }

    fn remember_git_patch_shape(&mut self, buffer: usize, diff: &str) {
        match crate::git::parse_hunks(diff.as_bytes()) {
            Ok(hunks) => {
                self.git_state.patch_hunks.insert(buffer, hunks);
                self.git_state.patch_errors.remove(&buffer);
            }
            Err(error) => {
                self.git_state.patch_hunks.remove(&buffer);
                self.git_state
                    .patch_errors
                    .insert(buffer, error.to_string());
            }
        }
    }

    fn git_diff_text(
        &self,
        repository: &Repository,
        scope: DiffScope,
        path: &Path,
        diff: &str,
    ) -> (String, String) {
        let relative = repository
            .relative(path)
            .unwrap_or(path)
            .display()
            .to_string();
        let side = if scope == DiffScope::Staged {
            "staged"
        } else {
            "not staged"
        };
        let mut text = format!("# {side} · {relative}\n");
        if scope == DiffScope::Unstaged && self.has_unsaved_changes(path) {
            text.push_str("# the buffer has unsaved changes; this is the file on disk\n");
        }
        text.push('\n');
        if diff.trim().is_empty() {
            text.push_str(&format!("no {side} changes in {relative}\n"));
        } else {
            text.push_str(diff);
        }
        (relative, text)
    }

    pub(super) fn request_partial_hunk(&mut self, expected_scope: DiffScope, selected_lines: bool) {
        if self.ports.git_service.is_none() {
            self.action_failed("partial staging requires the asynchronous Git service");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let buffer = self.active().buffer;
        let selection = if selected_lines {
            let Some(path) = self.buffers[buffer].path.clone() else {
                self.action_failed("selected-line staging requires a saved file buffer");
                return;
            };
            if self.buffers[buffer].dirty {
                self.action_failed("selected-line staging refuses unsaved buffers; save first");
                return;
            }
            if self.active().selection.len() != 1 {
                self.action_failed(
                    "selected-line staging currently accepts one contiguous selection",
                );
                return;
            }
            let range = self.active().selection.primary();
            let first = self.buffers[buffer].offset_to_row(range.from()) + 1;
            let last = self.buffers[buffer]
                .offset_to_row(range.to().min(self.buffers[buffer].len_chars()))
                + 1;
            let guard = BufferRevisionGuard::new();
            self.git_state
                .partial_guards
                .entry(buffer)
                .or_default()
                .push(guard.clone());
            PartialStageSelection {
                path,
                scope: expected_scope,
                buffer: Some((
                    crate::workspace::BufferId::from_index(buffer),
                    crate::workspace::BufferRevision::from_raw(self.buffers[buffer].revision()),
                )),
                guard: Some(guard),
                hunk: None,
                lines: Some((first, last)),
            }
        } else {
            let Some((path, scope)) = self.git_state.diff_buffers.get(&buffer).cloned() else {
                self.action_failed("hunk staging is available in a per-file Git diff view");
                return;
            };
            if scope != expected_scope {
                self.action_failed(if expected_scope == DiffScope::Staged {
                    "this is not a staged diff; use git-stage-hunk"
                } else {
                    "this is a staged diff; use git-unstage-hunk"
                });
                return;
            }
            if self.has_unsaved_changes(&path) {
                self.action_failed(
                    "hunk staging refuses unsaved buffers for this path; save first",
                );
                return;
            }
            if let Some(error) = self.git_state.patch_errors.get(&buffer).cloned() {
                self.error_from("Git", "Git operation failed", error);
                return;
            }
            let live = self
                .buffers
                .iter()
                .enumerate()
                .find(|(index, candidate)| {
                    !self.closed_buffers.contains(index)
                        && candidate.kind == BufferKind::File
                        && candidate.path.as_deref() == Some(path.as_path())
                })
                .map(|(index, candidate)| (index, candidate.revision()));
            let cursor_row = self.buffers[buffer].offset_to_row(self.active().head());
            let mut hunk_index = None;
            for row in 0..=cursor_row {
                if self.buffers[buffer].line_string(row).starts_with("@@ ") {
                    hunk_index = Some(hunk_index.map_or(0, |index| index + 1));
                }
            }
            let Some(hunk) = hunk_index
                .and_then(|index| self.git_state.patch_hunks.get(&buffer)?.get(index))
                .map(|hunk| hunk.identity.clone())
            else {
                self.action_failed("place the cursor in a text hunk to stage it");
                return;
            };
            let (source, guard) = live.map_or((None, None), |(index, revision)| {
                let guard = BufferRevisionGuard::new();
                self.git_state
                    .partial_guards
                    .entry(index)
                    .or_default()
                    .push(guard.clone());
                (
                    Some((
                        crate::workspace::BufferId::from_index(index),
                        crate::workspace::BufferRevision::from_raw(revision),
                    )),
                    Some(guard),
                )
            });
            PartialStageSelection {
                path,
                scope,
                buffer: source,
                guard,
                hunk: Some(hunk),
                lines: None,
            }
        };
        let tracked_guard = selection
            .buffer
            .zip(selection.guard.as_ref().map(BufferRevisionGuard::id))
            .and_then(|((buffer, _), guard)| buffer.index().map(|index| (index, guard)));
        if self
            .request_git(GitOperation::PreparePartial {
                repository,
                selection: Box::new(selection),
            })
            .is_none()
            && let Some((buffer, guard)) = tracked_guard
        {
            self.forget_partial_guard(buffer, guard, true);
        }
    }

    pub(super) fn invalidate_partial_guards(&mut self, buffer: usize) {
        if let Some(guards) = self.git_state.partial_guards.remove(&buffer) {
            for guard in guards {
                guard.invalidate();
            }
        }
    }

    pub(super) fn invalidate_all_partial_guards(&mut self) {
        for guards in self.git_state.partial_guards.values() {
            for guard in guards {
                guard.invalidate();
            }
        }
        self.git_state.partial_guards.clear();
    }

    fn forget_partial_guard(&mut self, buffer: usize, id: u64, invalidate: bool) {
        let mut empty = false;
        if let Some(guards) = self.git_state.partial_guards.get_mut(&buffer) {
            guards.retain(|guard| {
                if guard.id() == id {
                    if invalidate {
                        guard.invalidate();
                    }
                    false
                } else {
                    true
                }
            });
            empty = guards.is_empty();
        }
        if empty {
            self.git_state.partial_guards.remove(&buffer);
        }
    }

    /// Which file `:git-diff` shows, and which comparison of it.
    ///
    /// In the changed-file list a row already says which side of the index it
    /// stands on, and that side is the change the reader is pointing at: on a
    /// staged row it is what a commit would take, on an unstaged row what it
    /// would not. Anywhere else there is only the file the buffer is showing,
    /// and only one comparison worth offering for it.
    fn git_diff_target(&mut self) -> Option<(Repository, PathBuf, DiffScope)> {
        if !self.active_buffer().is_git_status() {
            let (repository, path) = self.git_target()?;
            return Some((repository, path, DiffScope::Unstaged));
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return None;
        };
        let Some(entry) = self.changed_entry_at_cursor() else {
            self.action_failed("this row is not a file");
            return None;
        };
        let scope = match entry.side {
            crate::git::StatusSide::Staged => DiffScope::Staged,
            crate::git::StatusSide::Unstaged => DiffScope::Unstaged,
        };
        let path = repository.workdir().join(&entry.path);
        Some((repository, path, scope))
    }

    /// Whether any open buffer holds unwritten changes to a path.
    fn has_unsaved_changes(&self, path: &Path) -> bool {
        self.buffers.iter().enumerate().any(|(index, buffer)| {
            !self.closed_buffers.contains(&index)
                && buffer.dirty
                && buffer.path.as_deref() == Some(path)
        })
    }

    /// Opens everything staged for the next commit in a read-only buffer.
    ///
    /// The file list and the patch are one surface on purpose: the question
    /// being asked before a commit is "is this what I meant to record", and
    /// that is answered by seeing which files and what in them at once.
    pub(super) fn open_git_index(&mut self) {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let mut spec = self.git_refresh_spec(&repository);
            spec.staged_diff = true;
            if let Some(id) = self.request_git_page(GitOperation::Refresh { repository, spec }) {
                self.git_state.index_open_requests.insert(id);
            }
            return;
        }
        self.refresh_git_status();
        let staged = self.git.status().map_or_else(Vec::new, |status| {
            status
                .files
                .iter()
                .filter(|file| file.is_staged())
                .map(|file| {
                    let name = file.original_path.as_ref().map_or_else(
                        || file.path.display().to_string(),
                        |from| format!("{} → {}", from.display(), file.path.display()),
                    );
                    format!("  {} {name}", file.index.marker())
                })
                .collect()
        });
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let diff = match provider.diff(&repository, DiffScope::Staged, None) {
            Ok(diff) => diff,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };

        let mut text = String::new();
        if staged.is_empty() {
            text.push_str("# nothing is staged for commit\n");
        } else {
            text.push_str(&format!(
                "# staged for commit · {} file{}\n\n",
                staged.len(),
                if staged.len() == 1 { "" } else { "s" }
            ));
            for line in &staged {
                text.push_str(line);
                text.push('\n');
            }
        }
        if !diff.trim().is_empty() {
            text.push('\n');
            text.push_str(&diff);
        }
        self.open_virtual_diff(
            GeneratedViewIdentity::GitIndex,
            "[git index]".to_owned(),
            &text,
        );
    }

    pub(super) fn open_git_index_result(&mut self, diff: String) {
        self.update_git_index_result(diff, true);
    }

    /// Brings the page up to date, and with `show` also opens it in the active
    /// pane. A refresh that nobody asked for leaves a hidden page hidden.
    pub(super) fn update_git_index_result(&mut self, diff: String, show: bool) {
        let staged = self.git.status().map_or_else(Vec::new, |status| {
            status
                .files
                .iter()
                .filter(|file| file.is_staged())
                .map(|file| {
                    let name = file.original_path.as_ref().map_or_else(
                        || file.path.display().to_string(),
                        |from| format!("{} → {}", from.display(), file.path.display()),
                    );
                    format!("  {} {name}", file.index.marker())
                })
                .collect::<Vec<_>>()
        });
        let mut text = String::new();
        if staged.is_empty() {
            text.push_str("# nothing is staged for commit\n");
        } else {
            text.push_str(&format!(
                "# staged for commit · {} file{}\n\n",
                staged.len(),
                if staged.len() == 1 { "" } else { "s" }
            ));
            for line in staged {
                text.push_str(&line);
                text.push('\n');
            }
        }
        if !diff.trim().is_empty() {
            text.push('\n');
            text.push_str(&diff);
        }
        if let Some(buffer) = self
            .git_state
            .index_buffer
            .filter(|buffer| !self.closed_buffers.contains(buffer))
        {
            // Every pane that shows the page keeps its row.
            self.replace_virtual_preserving_row(buffer, &text);
            let in_front = self.active_terminal().is_none() && self.active().buffer == buffer;
            if !show || in_front {
                return;
            }
        }
        if show {
            let buffer = self.open_virtual_diff(
                GeneratedViewIdentity::GitIndex,
                "[git index]".to_owned(),
                &text,
            );
            self.git_state.index_buffer = Some(buffer);
        }
    }

    /// Opens the changed-file list, or brings it up to date if it is open.
    ///
    /// The list is where staging stops being one file at a time: rows are
    /// files, and a selection over several of them is a selection of files.
    pub(super) fn open_git_status(&mut self) {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        if self.git.repository().is_none() {
            self.action_failed(self.git_project_refusal());
            return;
        }
        if let Some(repository) = self.git.repository().cloned() {
            if self.ports.git_service.is_some() {
                // Asked for by hand rather than left to the spec: the list
                // being opened is what makes its line counts worth reading,
                // and the first time it is opened there is no buffer yet for
                // the spec to notice.
                let mut spec = self.git_refresh_spec(&repository);
                spec.stats = true;
                self.request_awaited_refresh(repository, spec);
            } else {
                self.refresh_git_status();
            }
        }
        let text = self.rebuild_git_status_rows();
        let existing = self.git_status_buffer();
        let buffer = match existing {
            Some(existing) => {
                self.buffers[existing].replace_virtual_text(&text);
                existing
            }
            None => {
                self.buffers.push(Buffer::git_status(&text));
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        };
        self.push_jump();
        // On the first file rather than on the heading: the list is opened to
        // act on something, and a caret parked on a title means the first key
        // pressed does nothing.
        let first_file = self
            .git_state
            .status_entries
            .iter()
            .position(Option::is_some)
            .unwrap_or_default();
        let offset = self.buffers[buffer].line_to_offset(first_file);
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(offset));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        self.set_editing_role(Mode::Normal);
    }

    /// Opens the local and cached remote branch list, reusing its one buffer.
    pub(super) fn open_git_branches(&mut self) {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::Branches { repository });
            return;
        }
        let branches = match self
            .ports
            .git
            .as_deref()
            .expect("checked above")
            .branch_list(&repository)
        {
            Ok(branches) => branches,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };
        let text = self.rebuild_git_branch_rows(branches);
        let selected = self
            .git_state
            .branch_rows
            .iter()
            .position(|row| row.branch.as_ref().is_some_and(|branch| branch.current))
            .or_else(|| {
                self.git_state
                    .branch_rows
                    .iter()
                    .position(|row| row.branch.is_some() || row.remote.is_some())
            })
            .unwrap_or_default();
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_branches()).then_some(index)
        });
        let buffer = match existing {
            Some(existing) => {
                self.buffers[existing].replace_virtual_text(&text);
                existing
            }
            None => {
                self.buffers.push(Buffer::git_branches(&text));
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        };
        self.push_jump();
        let offset = self.buffers[buffer].line_to_offset(selected);
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(offset));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        self.set_editing_role(Mode::Normal);
    }

    fn open_git_branches_result(&mut self, branches: BranchList) {
        let text = self.rebuild_git_branch_rows(branches);
        let selected = self
            .git_state
            .branch_rows
            .iter()
            .position(|row| row.branch.as_ref().is_some_and(|branch| branch.current))
            .or_else(|| {
                self.git_state
                    .branch_rows
                    .iter()
                    .position(|row| row.branch.is_some() || row.remote.is_some())
            })
            .unwrap_or_default();
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_branches()).then_some(index)
        });
        let buffer = existing.unwrap_or_else(|| {
            self.buffers.push(Buffer::git_branches(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        });
        self.buffers[buffer].replace_virtual_text(&text);
        self.push_jump();
        let offset = self.buffers[buffer].line_to_offset(selected);
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(offset));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        self.set_editing_role(Mode::Normal);
    }

    pub(super) fn open_git_worktrees(&mut self) {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::Worktrees { repository });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        match provider.worktrees(&repository) {
            Ok(worktrees) => self.open_git_worktrees_result(worktrees, true),
            Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
        }
    }

    pub(super) fn open_git_worktrees_result(&mut self, worktrees: Vec<Worktree>, activate: bool) {
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_worktrees()).then_some(index)
        });
        if existing.is_none() && !activate {
            return;
        }
        let previous = self.selected_worktree_path();
        self.git_state.worktree_rows = worktrees
            .into_iter()
            .map(|worktree| GeneralWorktreeRow { worktree })
            .collect();
        let mut text = String::new();
        for row in &self.git_state.worktree_rows {
            let worktree = &row.worktree;
            let current = worktree.path == self.project_root;
            text.push(if current { '*' } else { ' ' });
            text.push(' ');
            text.push_str(&crate::git::display_path(&worktree.path));
            text.push_str(" · ");
            if worktree.bare {
                text.push_str("bare");
            } else if let Some(branch) = &worktree.branch {
                text.push_str(branch.strip_prefix("refs/heads/").unwrap_or(branch));
            } else if worktree.detached {
                text.push_str("detached");
            } else {
                text.push_str("unknown head");
            }
            if worktree.missing {
                text.push_str(" · missing");
            }
            if worktree.locked.is_some() {
                text.push_str(" · locked");
            }
            if worktree.prunable.is_some() {
                text.push_str(" · prunable");
            }
            text.push('\n');
        }
        let selected = previous
            .as_ref()
            .and_then(|path| {
                self.git_state
                    .worktree_rows
                    .iter()
                    .position(|row| &row.worktree.path == path)
            })
            .or_else(|| {
                self.git_state
                    .worktree_rows
                    .iter()
                    .position(|row| row.worktree.path == self.project_root)
            })
            .unwrap_or_default();
        let buffer = existing.unwrap_or_else(|| {
            self.buffers.push(Buffer::git_worktrees(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        });
        self.buffers[buffer].replace_virtual_text(&text);
        if activate || existing.is_some_and(|index| index == self.active().buffer) {
            if activate {
                self.push_jump();
                self.active_mut().retarget(buffer);
            }
            let offset = self.buffers[buffer].line_to_offset(selected);
            let pane = self.active_mut();
            pane.replace_selection(Selection::point(offset));
            pane.scroll_row = 0;
            pane.scroll_wrap = 0;
            pane.scroll_col = 0;
        }
        if activate {
            self.set_editing_role(Mode::Normal);
        }
    }

    pub(super) fn selected_worktree_path(&self) -> Option<PathBuf> {
        if !self.active_buffer().is_git_worktrees() {
            return None;
        }
        let row = self.active_buffer().offset_to_row(self.active().head());
        self.git_state
            .worktree_rows
            .get(row)
            .map(|row| row.worktree.path.clone())
    }

    fn selected_branch_name(&self) -> Option<String> {
        if !self.active_buffer().is_git_branches() {
            return None;
        }
        let row = self.active_buffer().offset_to_row(self.active().head());
        self.git_state
            .branch_rows
            .get(row)
            .and_then(|row| row.branch.as_ref())
            .map(|branch| branch.name.clone())
    }

    pub(super) fn selected_worktree(&mut self) -> Option<GeneralWorktreeRow> {
        if !self.active_buffer().is_git_worktrees() {
            self.action_failed("worktree actions are only available in the worktree list");
            return None;
        }
        let row = self.active_buffer().offset_to_row(self.active().head());
        let worktree = self.git_state.worktree_rows.get(row).cloned();
        if worktree.is_none() {
            self.action_failed("this row is not a worktree");
        }
        worktree
    }

    pub(super) fn open_selected_worktree(&mut self) {
        let Some(row) = self.selected_worktree() else {
            return;
        };
        if row.worktree.path == self.project_root {
            self.status("this worktree is already open");
            return;
        }
        if row.worktree.bare || row.worktree.missing || row.worktree.prunable.is_some() {
            self.action_failed("this worktree has no usable project directory");
            return;
        }
        if self.request_workspace_switch_for_platform(row.worktree.path, cfg!(any(unix, windows))) {
            #[cfg(unix)]
            {
                self.should_quit = true;
            }
        }
    }

    /// Asks whether to remove the ordinary worktree on the active row.
    ///
    /// Ownership and structural refusals happen before confirmation. Dirty
    /// state is deliberately left to Git's last-moment check, and removal is
    /// never forced.
    pub(super) fn remove_selected_worktree(&mut self) {
        let Some(row) = self.selected_worktree() else {
            return;
        };
        #[cfg(unix)]
        if self.refuse_concurrent_worktree_teardown() {
            return;
        }
        #[cfg(windows)]
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        let worktree = row.worktree;
        if worktree.path == self.project_root {
            self.action_failed("cannot remove the worktree this Runyte workspace is using");
            return;
        }
        if worktree.bare {
            self.action_failed("cannot remove a bare worktree from this list");
            return;
        }
        if let Some(reason) = worktree.locked.as_deref() {
            let detail = if reason.is_empty() {
                String::new()
            } else {
                format!(": {reason}")
            };
            self.action_failed(format!("cannot remove a locked worktree{detail}"));
            return;
        }
        if worktree.missing || worktree.prunable.is_some() {
            self.action_failed(
                "this worktree directory is unavailable; repair or prune it with Git before removing it here",
            );
            return;
        }
        if self.git.repository().is_none() {
            self.action_failed(self.git_project_refusal());
            return;
        }
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        if self.ports.git_service.is_some() {
            let source_buffer = self.active().buffer;
            let target = worktree.path.clone();
            if let Some(id) = self.request_git(GitOperation::PrepareWorktreeRemoval {
                repository,
                path: worktree.path,
            }) {
                self.replace_pending_deletions();
                self.git_state.worktree_removal_request = Some(DeletionPreflight {
                    id,
                    source_buffer,
                    interaction_generation: self.next_action_id,
                    target,
                });
            }
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        match provider.prepare_worktree_removal(&repository, &worktree.path) {
            Ok(plan) => self.open_worktree_removal_confirmation(plan),
            Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
        }
    }

    fn open_worktree_removal_confirmation(&mut self, plan: WorktreeRemovalPlan) {
        #[cfg(unix)]
        if self.request_worktree_session_check(plan.clone(), None, None) {
            return;
        }
        #[cfg(windows)]
        {
            self.request_native_worktree_review(plan, None);
        }
        #[cfg(not(windows))]
        self.show_worktree_removal_confirmation(plan, None);
    }

    fn show_worktree_removal_confirmation(
        &mut self,
        plan: WorktreeRemovalPlan,
        session: Option<AttachedSession>,
        #[cfg(windows)] reviewed_live: Option<crate::workspace::WorkspaceSelection>,
    ) {
        let confirmation = WorktreeRemovalConfirmation {
            plan,
            session,
            #[cfg(windows)]
            reviewed_live,
            input: String::new(),
            cursor: 0,
        };
        self.set_git_worktree_removal(confirmation);
        self.status_confirmation();
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
    }

    pub(super) fn apply_worktree_removal(
        &mut self,
        plan: WorktreeRemovalPlan,
        authorization: DeletionAuthorization,
        #[cfg(windows)] reviewed_live: Option<crate::workspace::WorkspaceSelection>,
    ) {
        #[cfg(unix)]
        if self.refuse_concurrent_worktree_teardown() {
            return;
        }
        #[cfg(unix)]
        if self.request_worktree_session_check(plan.clone(), Some(authorization), None) {
            return;
        }
        #[cfg(windows)]
        {
            self.begin_native_worktree_teardown(plan, authorization, None, reviewed_live);
        }
        #[cfg(not(windows))]
        let _ = self.apply_guarded_worktree_removal(plan, authorization);
    }

    #[cfg(windows)]
    fn refuse_concurrent_native_worktree_teardown(&mut self) -> bool {
        if self.native_worktree_teardown.is_none() && self.pending_native_worktree_review.is_none()
        {
            return false;
        }
        self.action_failed("another worktree removal is still in progress");
        true
    }

    #[cfg(windows)]
    fn request_native_worktree_review(
        &mut self,
        plan: WorktreeRemovalPlan,
        branch: Option<BranchDeletionPlan>,
    ) {
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("native session service is unavailable for worktree removal");
            return;
        };
        self.native_worktree_removal_generation = self
            .native_worktree_removal_generation
            .wrapping_add(1)
            .max(1);
        let generation = self.native_worktree_removal_generation;
        match service.try_inspect_worktree_teardown(generation, &plan.path) {
            Ok(()) => {
                self.worktree_removal_action = self.active_action_id;
                self.pending_native_worktree_review = Some(PendingNativeWorktreeReview {
                    plan,
                    branch,
                    generation,
                    source_buffer: self.active().buffer,
                    interaction_generation: self.next_action_id,
                });
                self.status("checking the worktree session for unsaved buffers…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn finish_native_worktree_review(
        &mut self,
        generation: u64,
        path: PathBuf,
        result: std::result::Result<Option<crate::workspace::WorkspaceRow>, String>,
    ) {
        let Some(pending) = self.pending_native_worktree_review.as_ref() else {
            return;
        };
        if pending.generation != generation || pending.plan.path != path {
            return;
        }
        let pending = self
            .pending_native_worktree_review
            .take()
            .expect("matched review");
        let still_selected = pending.branch.as_ref().map_or_else(
            || self.selected_worktree_path().as_deref() == Some(path.as_path()),
            |branch| self.selected_branch_name().as_deref() == Some(branch.branch.as_str()),
        );
        let same_row = still_selected && pending.source_buffer == self.active().buffer;
        if !same_row || pending.interaction_generation != self.next_action_id {
            self.report_unopened_deletion(
                pending.branch.is_some(),
                pending.source_buffer,
                same_row,
            );
            return;
        }
        let row = match result {
            Ok(row) => row,
            Err(error) => {
                self.action_failed(format!("cannot review worktree session: {error}"));
                return;
            }
        };
        if row.as_ref().is_some_and(|row| {
            !row.running || row.publication_key.is_none() || row.project_root != path
        }) {
            self.action_failed("native worktree review returned a changed session");
            return;
        }
        let reviewed_live = row.as_ref().map(|row| row.selection());
        let session = row.map(|row| AttachedSession {
            name: row.display_name(),
            number: row.number,
            root: row.project_root,
        });
        match pending.branch {
            Some(branch) => self.show_branch_deletion_confirmation(
                branch,
                Some(BranchCascade {
                    worktree: pending.plan,
                    session,
                    reviewed_live,
                }),
            ),
            None => self.show_worktree_removal_confirmation(pending.plan, session, reviewed_live),
        }
    }

    #[cfg(windows)]
    fn begin_native_worktree_teardown(
        &mut self,
        plan: WorktreeRemovalPlan,
        authorization: DeletionAuthorization,
        branch: Option<BranchDeletionPlan>,
        reviewed_live: Option<crate::workspace::WorkspaceSelection>,
    ) {
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("native session service is unavailable for worktree removal");
            return;
        };
        if self.ports.git_service.is_none() {
            self.action_failed("Git service is unavailable for worktree removal");
            return;
        }
        self.native_worktree_removal_generation = self
            .native_worktree_removal_generation
            .wrapping_add(1)
            .max(1);
        let generation = self.native_worktree_removal_generation;
        match service.try_prepare_worktree_teardown(generation, &plan.path, reviewed_live) {
            Ok(()) => {
                self.worktree_removal_action = self.active_action_id;
                self.native_worktree_teardown = Some(NativeWorktreeTeardown {
                    plan,
                    authorization,
                    generation,
                    git_request: None,
                    lease: None,
                    stopped_session: None,
                    branch,
                    stage: NativeWorktreeStage::Preparing,
                });
                self.status("checking and stopping the worktree session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn finish_native_worktree_prepared(
        &mut self,
        generation: u64,
        path: PathBuf,
        result: std::result::Result<
            crate::workspace::windows_service::PreparedWorktreeTeardown,
            String,
        >,
    ) {
        let Some(teardown) = self.native_worktree_teardown.as_ref() else {
            return;
        };
        if teardown.generation != generation
            || teardown.stage != NativeWorktreeStage::Preparing
            || teardown.plan.path != path
        {
            return;
        }
        let prepared = match result {
            Ok(prepared) => prepared,
            Err(error) => {
                self.native_worktree_teardown = None;
                self.action_failed(format!("cannot prepare worktree removal: {error}"));
                return;
            }
        };
        let stopped_session = prepared.stopped_session().map(|row| AttachedSession {
            name: row.display_name(),
            number: row.number,
            root: row.project_root.clone(),
        });
        let lease = prepared.into_lease();
        if lease.project_root() != path {
            self.native_worktree_teardown = None;
            self.action_failed("worktree removal lease does not cover the selected directory");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.native_worktree_teardown = None;
            self.action_failed("Git repository changed during worktree removal");
            return;
        };
        let authorization = teardown.authorization;
        let plan = teardown.plan.clone();
        // An agent review that reads this worktree goes back to the
        // project's own before Git is asked to remove the directory, and
        // lets go of the file that its diff follows there.
        let left_review =
            self.ports.git_service.is_some() && self.stop_reviewing_removed_worktree(&path);
        let Some(service) = self.ports.git_service.as_ref() else {
            self.native_worktree_teardown = None;
            self.action_failed("Git service stopped during worktree removal");
            return;
        };
        let mut refresh = self.git_refresh_spec(&repository);
        refresh.worktrees = true;
        refresh.branches = true;
        let operation = GitOperation::Mutate {
            repository,
            mutation: GitMutation::RemoveWorktree {
                plan: Box::new(plan),
                authorization,
            },
            refresh,
        };
        match service.try_submit_worktree_removal(operation, lease.clone()) {
            Ok(id) => {
                if let Some(action) = self.active_action_id {
                    self.git_state.action_origins.insert(id, action);
                }
                if let Some(teardown) = self.native_worktree_teardown.as_mut() {
                    teardown.git_request = Some(id);
                    teardown.lease = Some(lease);
                    teardown.stopped_session = stopped_session;
                    teardown.stage = NativeWorktreeStage::Removing;
                }
                self.status(if left_review {
                    "removing worktree…; the review reads this project's worktree again"
                } else {
                    "removing worktree…"
                });
            }
            Err(error) => {
                self.native_worktree_teardown = None;
                self.error_from("Git", "Git operation failed", error.to_string());
            }
        }
    }

    #[cfg(windows)]
    fn native_worktree_git_completed(
        &mut self,
        request: Option<GitRequestId>,
        path: &Path,
        succeeded: bool,
    ) {
        let Some(teardown) = self.native_worktree_teardown.as_ref() else {
            return;
        };
        if teardown.stage != NativeWorktreeStage::Removing
            || teardown.git_request != request
            || teardown.plan.path != path
        {
            return;
        }
        if !succeeded {
            self.native_worktree_teardown = None;
            return;
        }
        let generation = teardown.generation;
        let Some(lease) = teardown.lease.as_ref().cloned() else {
            self.native_worktree_teardown = None;
            self.action_failed("worktree removal lost its project lease");
            return;
        };
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.native_worktree_teardown = None;
            self.action_failed(
                "removed worktree, but native session history service is unavailable",
            );
            return;
        };
        match service.try_finish_worktree_teardown(generation, path, lease) {
            Ok(()) => {
                if let Some(teardown) = self.native_worktree_teardown.as_mut() {
                    teardown.git_request = None;
                    teardown.stage = NativeWorktreeStage::Forgetting;
                }
                self.status("cleaning the removed worktree's session history…");
            }
            Err(error) => {
                self.native_worktree_teardown = None;
                self.action_failed(format!(
                    "removed worktree, but its session history could not be queued for cleanup: {error}"
                ));
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn finish_native_worktree_finalized(
        &mut self,
        generation: u64,
        path: PathBuf,
        result: std::result::Result<bool, String>,
    ) {
        let Some(teardown) = self.native_worktree_teardown.as_ref() else {
            return;
        };
        if teardown.generation != generation
            || teardown.stage != NativeWorktreeStage::Forgetting
            || teardown.plan.path != path
        {
            return;
        }
        let teardown = self
            .native_worktree_teardown
            .take()
            .expect("matched teardown");
        match result {
            Ok(_) => {
                if let Some(branch) = teardown.branch.clone() {
                    let authorization = teardown.authorization;
                    let request = self.queue_branch_deletion(branch.clone(), authorization);
                    if let Some(request) = request {
                        let mut teardown = teardown;
                        teardown.git_request = Some(request);
                        teardown.lease = None;
                        teardown.stage = NativeWorktreeStage::BranchDeleting;
                        self.native_worktree_teardown = Some(teardown);
                        self.status(format!(
                            "removed worktree {}; deleting branch {}…",
                            crate::git::display_path(&path),
                            branch.branch
                        ));
                    } else {
                        self.action_failed(format!(
                            "removed worktree {}; branch {} could not be queued for deletion",
                            crate::git::display_path(&path),
                            branch.branch
                        ));
                    }
                    return;
                }
                let stopped = teardown
                    .stopped_session
                    .as_ref()
                    .map(|session| format!(" and stopped {}", session.describe()))
                    .unwrap_or_default();
                self.status(format!(
                    "removed worktree {}{stopped}; no branch was deleted",
                    crate::git::display_path(&path)
                ));
            }
            Err(error) => self.action_failed(format!(
                "removed worktree {}, but its session record could not be forgotten: {error}",
                crate::git::display_path(&path)
            )),
        }
    }

    #[cfg(windows)]
    pub(super) fn native_branch_git_completed(
        &mut self,
        request: Option<GitRequestId>,
        branch: &str,
        succeeded: bool,
    ) {
        let Some(teardown) = self.native_worktree_teardown.as_ref() else {
            return;
        };
        if teardown.stage != NativeWorktreeStage::BranchDeleting
            || teardown.git_request != request
            || !teardown
                .branch
                .as_ref()
                .is_some_and(|plan| plan.branch == branch)
        {
            return;
        }
        let teardown = self
            .native_worktree_teardown
            .take()
            .expect("matched teardown");
        let path = crate::git::display_path(&teardown.plan.path);
        let stopped = teardown
            .stopped_session
            .as_ref()
            .map(|session| format!(" and stopped {}", session.describe()))
            .unwrap_or_default();
        if succeeded {
            self.status(format!(
                "deleted branch {branch}, removed worktree {path}{stopped}"
            ));
        } else {
            let detail = self.status.clone();
            self.action_failed(format!(
                "removed worktree {path}{stopped}; branch {branch} was not confirmed deleted: {detail}"
            ));
        }
    }

    #[cfg(not(windows))]
    fn apply_guarded_worktree_removal(
        &mut self,
        plan: WorktreeRemovalPlan,
        authorization: DeletionAuthorization,
    ) -> Option<GitRequestId> {
        let repository = self.git.repository().cloned()?;
        // An agent review that reads this worktree goes back to the
        // project's own before Git is asked to remove the directory, and
        // lets go of the file that its diff follows there.
        self.stop_reviewing_removed_worktree(&plan.path);
        if self.ports.git_service.is_some() {
            let mut refresh = self.git_refresh_spec(&repository);
            // Removal changes both the worktree registry and every branch's
            // checkout annotations, even when one of those buffers is hidden.
            refresh.worktrees = true;
            refresh.branches = true;
            return self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::RemoveWorktree {
                    plan: Box::new(plan),
                    authorization,
                },
                refresh,
            });
        }
        let provider = self.ports.git.as_deref()?;
        if let Err(error) = provider.remove_worktree_guarded(&repository, &plan, authorization) {
            self.error_from("Git", "Git operation failed", error.to_string());
            return None;
        }
        let branches = provider.branch_list(&repository);
        let worktrees = provider.worktrees(&repository);
        if let Ok(branches) = branches {
            self.refresh_git_branches_from(branches, "");
        }
        if let Ok(worktrees) = worktrees {
            self.open_git_worktrees_result(worktrees, false);
        }
        self.status(format!(
            "removed worktree {}; no branch was deleted",
            crate::git::display_path(&plan.path)
        ));
        None
    }

    /// Keeps destructive worktree cascades single-file. The editor stays
    /// interactive while services work, but a second confirmation must not
    /// replace the state that correlates the first operation's replies.
    #[cfg(unix)]
    fn refuse_concurrent_worktree_teardown(&mut self) -> bool {
        if self.pending_worktree_removal.is_none() && self.worktree_teardown.is_none() {
            return false;
        }
        self.action_failed("another worktree removal is still in progress");
        true
    }

    #[cfg(unix)]
    pub(super) fn request_worktree_session_check(
        &mut self,
        plan: WorktreeRemovalPlan,
        authorization: Option<DeletionAuthorization>,
        branch: Option<BranchDeletionPlan>,
    ) -> bool {
        if self.refuse_concurrent_worktree_teardown() {
            return true;
        }
        let Some(service) = self.ports.workspace_service.as_ref() else {
            return false;
        };
        self.worktree_removal_generation = self.worktree_removal_generation.wrapping_add(1).max(1);
        let generation = self.worktree_removal_generation;
        match service.try_inspect(generation, plan.path.clone()) {
            Ok(()) => {
                let origin = authorization
                    .is_none()
                    .then_some((self.active().buffer, self.next_action_id));
                self.worktree_removal_action = self.active_action_id;
                self.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
                    plan,
                    authorization,
                    origin,
                    branch,
                });
                self.status("checking the worktree session for unsaved buffers…");
            }
            Err(error) => self.error_from("Git", "Git operation failed", error),
        }
        true
    }

    #[cfg(unix)]
    pub(super) fn finish_worktree_session_check(
        &mut self,
        generation: u64,
        path: PathBuf,
        result: std::result::Result<Option<WorkspaceRow>, String>,
    ) {
        if generation != self.worktree_removal_generation {
            return;
        }
        let Some(PendingWorktreeRemovalCheck {
            plan,
            authorization,
            origin,
            branch,
        }) = self.pending_worktree_removal.take()
        else {
            return;
        };
        if plan.path != path {
            return;
        }
        if let Some((source_buffer, interaction_generation)) = origin {
            // The row still under the cursor is a branch when the removal was
            // reached from the branch list, and a worktree when it was not.
            let still_selected = match &branch {
                Some(branch) => {
                    self.selected_branch_name().as_deref() == Some(branch.branch.as_str())
                }
                None => self.selected_worktree_path().as_deref() == Some(plan.path.as_path()),
            };
            let same_row = still_selected && self.active().buffer == source_buffer;
            if !same_row || self.next_action_id != interaction_generation {
                self.report_unopened_deletion(branch.is_some(), source_buffer, same_row);
                return;
            }
        }
        match result {
            Err(error) => {
                self.action_failed(format!(
                    "cannot verify whether the worktree session has unsaved buffers: {error}"
                ));
            }
            Ok(Some(row)) if row.running && row.unsaved_buffers.is_none() => {
                self.action_failed(
                    "cannot remove this worktree because its running session's unsaved state is unavailable",
                );
            }
            Ok(Some(row)) if row.unsaved_buffers.is_some_and(|count| count > 0) => {
                let count = row.unsaved_buffers.unwrap_or_default();
                self.action_failed(format!(
                    "cannot remove this worktree because its persistent session has {count} unsaved file buffer{}",
                    if count == 1 { "" } else { "s" }
                ));
            }
            Ok(row) => {
                let session = row.and_then(|row| {
                    row.running.then(|| AttachedSession {
                        name: row.display_name(),
                        number: row.number,
                        // Resolved now, while the directory is still there: a
                        // path cannot be canonicalized once Git has removed it,
                        // and the catalog record has to stay reachable.
                        root: row
                            .project_root
                            .canonicalize()
                            .unwrap_or(row.project_root.clone()),
                    })
                });
                match (authorization, branch) {
                    (Some(authorization), branch) => {
                        self.begin_worktree_teardown(plan, authorization, session, branch)
                    }
                    (None, Some(branch)) => self.show_branch_deletion_confirmation(
                        branch,
                        Some(BranchCascade {
                            worktree: plan,
                            session,
                        }),
                    ),
                    (None, None) => self.show_worktree_removal_confirmation(plan, session),
                }
            }
        }
    }

    /// Takes a confirmed worktree down, session first.
    ///
    /// The order is not a preference. The host owns the worktree directory and
    /// the runtime state under it, so `git worktree remove` would be asked to
    /// delete a tree a live process is still writing into. Every stage waits
    /// for the previous one to report, and a failure stops the cascade where it
    /// happened rather than continuing into the level below.
    #[cfg(unix)]
    pub(super) fn begin_worktree_teardown(
        &mut self,
        plan: WorktreeRemovalPlan,
        authorization: DeletionAuthorization,
        session: Option<AttachedSession>,
        branch: Option<BranchDeletionPlan>,
    ) {
        if self.worktree_teardown.is_some() {
            self.action_failed("another worktree removal is still in progress");
            return;
        }
        self.worktree_removal_action = self.active_action_id;
        let root = session.as_ref().map_or_else(
            || {
                plan.path
                    .canonicalize()
                    .unwrap_or_else(|_| plan.path.clone())
            },
            |session| session.root.clone(),
        );
        let teardown = WorktreeTeardown {
            plan: plan.clone(),
            authorization,
            session: session.clone(),
            root,
            branch,
            workspace_request_generation: None,
            git_request: None,
            stage: WorktreeTeardownStage::Stopping,
        };
        match session {
            Some(session) => {
                self.worktree_teardown = Some(teardown);
                let generation = self.request_session_stop(session.root, false);
                // A stop that could not even be sent has no event coming, so
                // the cascade is abandoned here rather than left waiting on a
                // reply while the reader believes it is under way.
                if let Some(generation) = generation {
                    if let Some(teardown) = self.worktree_teardown.as_mut() {
                        teardown.workspace_request_generation = Some(generation);
                    }
                } else {
                    self.worktree_teardown = None;
                }
            }
            // Nothing is running, so the directory can go immediately. Its
            // history record still follows: a worktree opened as a workspace
            // holds a number whether or not a host is up in it now, and
            // leaving that record behind is what stranded the number in the
            // first place.
            None => {
                self.worktree_teardown = Some(WorktreeTeardown {
                    stage: WorktreeTeardownStage::Removing,
                    ..teardown
                });
                self.continue_worktree_teardown_after_stop();
            }
        }
    }

    /// Removes the directory and asks for its record to be forgotten.
    ///
    /// A refused or failed removal ends the cascade here: the directory is
    /// still there, so its record is still true and must not be dropped.
    #[cfg(unix)]
    pub(super) fn continue_worktree_teardown_after_stop(&mut self) {
        let Some(teardown) = self.worktree_teardown.clone() else {
            return;
        };
        // With the Git service attached the removal is queued, not performed:
        // its guarded re-check runs later and can still refuse. Nothing below
        // this level may happen until that result says the directory is
        // actually gone, so the cascade waits for the mutation rather than
        // treating a successful hand-off as a successful removal.
        let queued = self.ports.git_service.is_some();
        let request = self.apply_guarded_worktree_removal(teardown.plan, teardown.authorization);
        if self.status_error {
            self.worktree_teardown = None;
            return;
        }
        if queued {
            let Some(request) = request else {
                if !self.status_error {
                    self.action_failed("Git worktree removal could not be queued");
                }
                self.worktree_teardown = None;
                return;
            };
            if let Some(teardown) = self.worktree_teardown.as_mut() {
                teardown.git_request = Some(request);
            }
            return;
        }
        self.finish_worktree_removal_step();
    }

    /// Takes the cascade past a removal that has actually happened.
    #[cfg(unix)]
    pub(super) fn finish_worktree_removal_step(&mut self) {
        let Some(teardown) = self.worktree_teardown.clone() else {
            return;
        };
        self.advance_worktree_teardown(WorktreeTeardownStage::Forgetting);
        // Without a session service there is no record to forget and no event
        // to wait for, so the cascade finishes here rather than stalling on a
        // reply that will never come.
        if self.ports.workspace_service.is_none() {
            self.finish_worktree_teardown();
            return;
        }
        let generation = self.forget_workspace(teardown.root);
        if let Some(generation) = generation {
            if let Some(teardown) = self.worktree_teardown.as_mut() {
                teardown.workspace_request_generation = Some(generation);
            }
        } else {
            // The directory is gone either way, so the cascade still reports
            // what it did; only the record it could not reach is left behind.
            let refusal = self.status.clone();
            self.fail_worktree_teardown_after_removal(refusal);
        }
    }

    /// Abandons a cascade whose worktree removal was refused or failed.
    ///
    /// The directory is still there, so its history record is still true and
    /// the branch above it is still checked out; neither may be touched.
    #[cfg(unix)]
    pub(super) fn abandon_worktree_teardown(&mut self) {
        self.worktree_teardown = None;
        self.git_state.branch_cascade_summary = None;
    }

    /// Reports a cascade that removed its worktree but could not forget the
    /// catalog record. The branch is deliberately left intact: failure at one
    /// level stops every destructive level above it.
    #[cfg(unix)]
    pub(super) fn fail_worktree_teardown_after_removal(&mut self, reason: impl AsRef<str>) {
        let Some(teardown) = self.worktree_teardown.take() else {
            return;
        };
        self.git_state.branch_cascade_summary = None;
        let path = crate::git::display_path(&teardown.plan.path);
        let stopped = teardown
            .session
            .as_ref()
            .map(|session| format!(" and stopped {}", session.describe()))
            .unwrap_or_default();
        let branch = teardown.branch.map_or_else(
            || "no branch was deleted".to_owned(),
            |branch| format!("branch {} was not deleted", branch.branch),
        );
        self.failure_from(
            FailureClass::Fault,
            "Runyte",
            "Action failed",
            format!(
                "removed worktree {path}{stopped}; its session record could not be forgotten: {}; {branch}",
                reason.as_ref()
            ),
        );
    }

    /// The one message a completed cascade leaves behind, naming every level
    /// it touched. The intermediate steps' own status lines are on the way to
    /// this one, not the answer.
    #[cfg(unix)]
    pub(super) fn finish_worktree_teardown(&mut self) {
        let Some(teardown) = self.worktree_teardown.as_ref() else {
            return;
        };
        let path = crate::git::display_path(&teardown.plan.path);
        let stopped = teardown
            .session
            .as_ref()
            .map(|session| format!(" and stopped {}", session.describe()))
            .unwrap_or_default();
        let Some(branch) = teardown.branch.clone() else {
            self.worktree_teardown = None;
            self.status(format!(
                "removed worktree {path}{stopped}; no branch was deleted"
            ));
            return;
        };
        // The branch is the last level, and its own report is the one worth
        // leaving behind, so the cascade hands it the whole sentence rather
        // than saying half of it here and being overwritten.
        self.git_state.branch_cascade_summary = Some(format!(
            "deleted branch {}, removed worktree {path}{stopped}",
            branch.branch
        ));
        let authorization = teardown.authorization;
        if let Some(teardown) = self.worktree_teardown.as_mut() {
            teardown.stage = WorktreeTeardownStage::BranchDeleting;
            teardown.workspace_request_generation = None;
            teardown.git_request = None;
        }
        let queued = self.ports.git_service.is_some();
        let request = self.queue_branch_deletion(branch, authorization);
        if queued {
            if let Some(request) = request {
                if let Some(teardown) = self.worktree_teardown.as_mut() {
                    teardown.git_request = Some(request);
                }
            } else if let Some(teardown) = self.worktree_teardown.take() {
                self.git_state.branch_cascade_summary = None;
                let reason = self.status.clone();
                self.action_failed(format!(
                    "{}; {reason}",
                    Self::unfinished_branch_cascade(&teardown)
                ));
            }
        } else {
            let teardown = self.worktree_teardown.take();
            self.git_state.branch_cascade_summary = None;
            if self.status_error
                && let Some(teardown) = teardown
            {
                let reason = self.status.clone();
                self.action_failed(format!(
                    "{}; {reason}",
                    Self::unfinished_branch_cascade(&teardown)
                ));
            }
        }
    }

    pub(super) fn create_worktree_prompt(&mut self, new_branch: bool) {
        let Some(row) = self.selected_worktree() else {
            return;
        };
        let start = row
            .worktree
            .branch
            .as_deref()
            .map(|branch| {
                branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned()
            })
            .or(row.worktree.head);
        let Some(start) = start else {
            self.action_failed("this worktree has no branch or commit to start from");
            return;
        };
        self.git_worktree_start = Some(start);
        self.git_worktree_new_branch = None;
        self.git_worktree_upstream = None;
        self.open_prompt(if new_branch {
            PromptKind::NewWorktreeBranch
        } else {
            PromptKind::WorktreeDestination
        });
    }

    /// Starts a worktree from the branch-list row. Branch identity belongs in
    /// this view; the worktree list is for checkout instances that already
    /// exist and therefore cannot ordinarily be checked out a second time.
    pub(super) fn create_branch_worktree_prompt(&mut self) {
        let Some(row) = self.selected_branch_row() else {
            return;
        };
        if let Some(branch) = row.branch {
            self.create_branch_worktree(branch);
        } else if let Some(remote) = row.remote {
            match remote.tracked_by.as_slice() {
                [branch] => self.create_branch_worktree_for_local(branch),
                [] => self.create_untracked_remote_worktree(remote),
                branches => {
                    self.list_actions = branches
                        .iter()
                        .cloned()
                        .map(ListAction::WorktreeGitBranch)
                        .collect();
                    let items = branches
                        .iter()
                        .enumerate()
                        .map(|(index, branch)| PickerItem::new(branch, "local branch", index))
                        .collect();
                    self.list = Some(
                        ListPicker::new(format!("Local branches tracking {}", remote.name), items)
                            .with_primary_action("create worktree"),
                    );
                }
            }
        }
    }

    pub(super) fn create_branch_worktree_for_local(&mut self, name: &str) {
        let branch = self.git_state.branch_rows.iter().find_map(|row| {
            row.branch
                .as_ref()
                .filter(|branch| branch.name == name)
                .cloned()
        });
        match branch {
            Some(branch) => self.create_branch_worktree(branch),
            None => self.action_failed(format!("local branch {name} is no longer available")),
        }
    }

    fn create_branch_worktree(&mut self, branch: Branch) {
        if let Some(path) = branch.checkouts.first() {
            self.action_failed(format!(
                "{} is already checked out at {}; use {} to attach there",
                branch.name,
                crate::git::display_path(path),
                self.key_text(crate::key_spelling::actionable::WORKTREE_MANAGER)
            ));
            return;
        }
        self.git_worktree_start = Some(branch.name);
        self.git_worktree_new_branch = None;
        self.git_worktree_upstream = None;
        self.open_prompt(PromptKind::WorktreeDestination);
    }

    fn create_untracked_remote_worktree(&mut self, remote: crate::git::RemoteBranch) {
        let Some(branch) = Self::suggested_tracking_branch(&remote) else {
            self.action_failed(format!(
                "{} has no local branch name after its remote",
                remote.name
            ));
            return;
        };
        self.git_worktree_start = Some(remote.reference.clone());
        self.git_worktree_upstream = Some(remote.reference);
        if self.local_branch_exists(&branch) {
            self.git_worktree_new_branch = None;
            self.open_prompt_with_value(PromptKind::NewWorktreeBranch, branch);
        } else {
            self.git_worktree_new_branch = Some(branch);
            self.open_prompt(PromptKind::WorktreeDestination);
        }
    }

    pub(super) fn create_worktree(
        &mut self,
        destination: String,
        start: String,
        new_branch: Option<String>,
        upstream: Option<String>,
    ) {
        let destination = destination.trim();
        if destination.is_empty() {
            self.action_failed("a worktree needs an explicit destination");
            return;
        }
        let destination = PathBuf::from(destination);
        let destination = if destination.is_absolute() {
            destination
        } else {
            self.working_directory.join(destination)
        };
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let request = WorktreeCreate {
            destination,
            start,
            new_branch,
            upstream,
        };
        if self.ports.git_service.is_some() {
            let mut refresh = self.git_refresh_spec(&repository);
            refresh.worktrees = true;
            if let Some(id) = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::CreateWorktree(request),
                refresh,
            }) {
                self.git_state.worktree_creation = Some((id, self.request_origin()));
            }
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        match provider.create_worktree(&repository, &request) {
            Ok(()) => {
                let destination = request.destination.clone();
                self.open_git_worktrees();
                self.status(format!("created worktree at {}", destination.display()));
                self.attach_created_worktree(destination);
            }
            Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
        }
    }

    /// Opens the session of a worktree that Git took its time to create, or
    /// says how to open it if that would move someone who is doing something
    /// else. Without an origin nobody waits for this one: a newer worktree was
    /// asked for, or another client has attached.
    fn enter_created_worktree(
        &mut self,
        destination: PathBuf,
        origin: Option<super::git_merges::RequestOrigin>,
        action: Option<u64>,
    ) {
        if !self.persistent_session {
            return;
        }
        let refusal = origin.as_ref().map(|origin| self.page_refusal(origin));
        let created = format!("created worktree at {}", destination.display());
        let message = match refusal {
            Some(None) => return self.attach_created_worktree(destination),
            Some(Some(reason)) => {
                format!("{created}; its session did not open {reason}; open it from :git-worktrees")
            }
            None => format!("{created}; open its session from :git-worktrees"),
        };
        self.info_from("Git", "Worktree created", message.clone());
        self.show_result_over_echo(action, &message);
        self.status(message);
    }

    /// Moves a persistent client into a worktree only after Git has
    /// definitively created it. Standalone mode keeps creation as a Git-only
    /// operation and stays in the current workspace.
    fn attach_created_worktree(&mut self, destination: PathBuf) {
        if self.persistent_session
            && self.request_workspace_switch_for_platform(destination, cfg!(any(unix, windows)))
        {
            #[cfg(unix)]
            {
                self.should_quit = true;
            }
        }
    }

    pub(super) fn open_git_log(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let refresh = self.git_refresh_spec(&repository);
        if refresh.log && self.ports.git_service.is_some() {
            self.request_awaited_refresh(repository, refresh);
            return;
        }
        let request = LogRequest::default();
        if self.ports.git_service.is_some() {
            if let Some(id) = self.request_git_page(GitOperation::Log {
                repository,
                request,
            }) {
                self.git_state.log_requests.insert(
                    id,
                    LogViewRequest {
                        buffer: None,
                        page: 0,
                    },
                );
            }
        } else if let Some(provider) = self.ports.git.as_deref() {
            match provider.log_page(&repository, &request) {
                Ok(page) => self.open_git_log_result(request, page, 0, !refresh.log),
                Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
            }
        }
    }

    pub(super) fn open_git_commit_search(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::SearchCommits { repository });
        } else if let Some(provider) = self.ports.git.as_deref() {
            match provider.search_commits(&repository) {
                Ok(result) => self.open_git_commit_search_result(result),
                Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
            }
        }
    }

    pub(super) fn open_git_commit_search_result(&mut self, result: CommitSearchResult) {
        let title = if result.limited {
            format!(
                "Git commits · newest {} (limit reached)",
                result.commits.len()
            )
        } else {
            "Git commits".to_owned()
        };
        self.list_actions = result
            .commits
            .iter()
            .map(|commit| ListAction::GitCommit(commit.summary.oid.clone()))
            .collect();
        let items = result
            .commits
            .into_iter()
            .enumerate()
            .map(|(index, commit)| {
                let search = commit.haystack();
                let preview = format!(
                    "{} · {}\n\n{}",
                    commit.summary.author, commit.summary.author_date, commit.message
                );
                PickerItem::searchable(
                    format!("{} {}", commit.summary.abbreviated, commit.summary.subject),
                    "",
                    search,
                    index,
                )
                .with_preview(preview)
            })
            .collect();
        self.list = Some(
            ListPicker::fuzzy(title, items)
                .with_preview("Commit")
                .with_primary_action("open commit"),
        );
    }

    pub(super) fn open_git_stashes(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let refresh = self.git_refresh_spec(&repository);
        if self.ports.git_service.is_some() {
            if refresh.stashes {
                self.request_awaited_refresh(repository, refresh);
            } else {
                let _ = self.request_git_page(GitOperation::Stashes { repository });
            }
        } else if let Some(provider) = self.ports.git.as_deref() {
            match provider.stashes(&repository) {
                Ok(entries) => self.open_git_stashes_result(entries, !refresh.stashes),
                Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
            }
        }
    }

    pub(super) fn open_git_stashes_result(&mut self, entries: Vec<StashEntry>, activate: bool) {
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_stash()).then_some(index)
        });
        if existing.is_none() && !activate {
            return;
        }
        let previous = existing.map_or_else(Vec::new, |buffer| {
            self.panes
                .iter()
                .filter(|(_, pane)| pane.buffer == buffer)
                .map(|(pane_id, pane)| {
                    let row = self.buffers[buffer].offset_to_row(pane.head());
                    (
                        *pane_id,
                        row,
                        self.git_state
                            .stash_rows
                            .get(row)
                            .map(|entry| entry.oid.clone()),
                    )
                })
                .collect::<Vec<_>>()
        });
        self.git_state.stash_rows = entries;
        let text = self
            .git_state
            .stash_rows
            .iter()
            .map(|entry| {
                format!(
                    "{}  {}  {}",
                    &entry.oid[..12],
                    entry.selector,
                    entry.subject
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let buffer = existing.unwrap_or_else(|| {
            self.buffers.push(Buffer::git_stash(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        });
        self.buffers[buffer].replace_virtual_text(&text);
        if activate {
            self.push_jump();
            self.active_mut().retarget(buffer);
        }
        for (pane_id, old_row, oid) in previous {
            let row = oid
                .and_then(|oid| {
                    self.git_state
                        .stash_rows
                        .iter()
                        .position(|entry| entry.oid == oid)
                })
                .unwrap_or_else(|| old_row.min(self.git_state.stash_rows.len().saturating_sub(1)));
            let offset = self.buffers[buffer].line_to_offset(row);
            if let Some(pane) = self.panes.get_mut(&pane_id) {
                pane.replace_selection(Selection::point(offset));
            }
        }
        if activate && existing.is_none() {
            self.active_mut().replace_selection(Selection::point(0));
        }
        if activate {
            self.set_editing_role(Mode::Normal);
        }
    }

    /// The stash under the cursor, or a refusal naming the way to a cursor
    /// that has one.
    ///
    /// `:git-stash-apply` and `:git-stash-drop` are reachable from the command
    /// palette everywhere, so the buffer they need is the one thing someone
    /// invoking them from the wrong place does not have. Saying only that they
    /// belong to the stash list leaves them to find it; the keys come from the
    /// registry so this cannot outlive the binding it names.
    pub(super) fn selected_stash(&mut self) -> Option<StashEntry> {
        if !self.active_buffer().is_git_stash() {
            let opening = self
                .keymap()
                .global_sequence_for(Mode::Normal, BindingTarget::Colon(ColonCommand::GitStashes))
                .map(|sequence| format!("`:git-stashes` or {sequence}"))
                .unwrap_or_else(|| "`:git-stashes`".to_owned());
            self.action_failed(format!(
                "stash actions are only available in the stash list; open it with {opening}"
            ));
            return None;
        }
        let row = self.active_buffer().offset_to_row(self.active().head());
        let entry = self.git_state.stash_rows.get(row).cloned();
        if entry.is_none() {
            self.action_failed("this row is not a stash");
        }
        entry
    }

    pub(super) fn request_stash_create(&mut self, scope: StashScope, name: Option<String>) {
        let Some(name) = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
        else {
            self.action_failed("a named stash needs a non-empty name");
            return;
        };
        if name.chars().any(char::is_control) {
            self.action_failed("stash names cannot contain control characters");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if !self.repository_buffers_clean(&repository, "create a stash") {
            return;
        }
        let contents = match scope {
            StashScope::TrackedWorktree => {
                "the tracked worktree snapshot (including the index snapshot); staged changes stay applied and untracked files stay"
            }
            StashScope::TrackedWorktreeAndIndex => {
                "tracked worktree and index changes; untracked files stay"
            }
            StashScope::TrackedAndUntracked => "tracked worktree, index, and untracked files",
        };
        let message = format!("Create stash `{name}` containing {contents}?");
        self.set_git_stash_confirmation(GitStashConfirmation {
            repository: repository.clone(),
            mutation: StashMutation::Create { name, scope },
            message: message.clone(),
        });
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        self.status_confirmation();
    }

    pub(super) fn request_selected_stash(&mut self, drop: bool) {
        let Some(entry) = self.selected_stash() else {
            return;
        };
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        if !drop && !self.repository_buffers_clean(&repository, "apply a stash") {
            return;
        }
        let message = if drop {
            format!("Drop {} `{}`?", entry.selector, entry.subject)
        } else {
            format!("Apply {} without dropping it?", entry.selector)
        };
        self.set_git_stash_confirmation(GitStashConfirmation {
            repository: repository.clone(),
            mutation: if drop {
                StashMutation::Drop { oid: entry.oid }
            } else {
                StashMutation::Apply { oid: entry.oid }
            },
            message: message.clone(),
        });
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        self.status_confirmation();
    }

    pub(super) fn next_git_log_page(&mut self) {
        let Some(cursor) = self.git_state.log_next.clone() else {
            self.status("this is the last page of the history");
            return;
        };
        self.request_git_log_page(self.git_state.log_page.saturating_add(1), Some(cursor));
    }

    pub(super) fn previous_git_log_page(&mut self) {
        let Some(page) = self.git_state.log_page.checked_sub(1) else {
            self.status("this is the first page of the history");
            return;
        };
        // Page zero has no cursor; every later page kept the one that
        // produced it, so going back re-requests rather than caching commits.
        let cursor = self.git_state.log_cursors.get(page).cloned().flatten();
        self.request_git_log_page(page, cursor);
    }

    fn request_git_log_page(&mut self, page: usize, cursor: Option<LogCursor>) {
        if !self.active_buffer().is_git_log() {
            self.action_failed("log paging is only available in the Git log");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let request = LogRequest {
            cursor,
            ..LogRequest::default()
        };
        if let Some(id) = self.request_git(GitOperation::Log {
            repository,
            request,
        }) {
            self.git_state.log_requests.insert(
                id,
                LogViewRequest {
                    buffer: Some(self.active().buffer),
                    page,
                },
            );
        }
    }

    /// Applies one page of history to the log view.
    ///
    /// A page replaces what the view shows rather than accumulating, so the
    /// page number means the same thing whether it was reached with
    /// `Ctrl-n`, `Ctrl-p`, or a refresh of the page already on screen.
    pub(super) fn open_git_log_result(
        &mut self,
        request: LogRequest,
        page: LogPage,
        target_page: usize,
        activate: bool,
    ) {
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_log()).then_some(index)
        });
        if existing.is_none() && !activate {
            return;
        }
        let pane_selections = existing.map_or_else(Vec::new, |buffer| {
            self.panes
                .iter()
                .filter(|(_, pane)| pane.buffer == buffer)
                .filter_map(|(pane_id, pane)| {
                    let line = self.buffers[buffer].offset_to_row(pane.head());
                    let row = Self::git_log_line_to_row(line)?;
                    self.git_state
                        .log_rows
                        .get(row)
                        .map(|commit| (*pane_id, commit.oid.clone(), line))
                })
                .collect::<Vec<_>>()
        });
        let LogPage {
            commits,
            next,
            total_pages,
        } = page;
        self.git_state.log_rows = commits;
        self.git_state.log_next = next;
        self.git_state.log_page = target_page;
        // Remember the cursor that produced this page so `Ctrl-p` can ask for
        // it again. Pages are only ever reached one step at a time, so the
        // vector stays dense.
        if self.git_state.log_cursors.len() <= target_page {
            self.git_state.log_cursors.resize(target_page + 1, None);
        }
        self.git_state.log_cursors[target_page] = request.cursor.clone();
        self.git_state.log_cursors.truncate(target_page + 1);

        let heading = Self::git_log_page_heading(
            target_page,
            total_pages.max(target_page.saturating_add(1)),
            &self.git_state.log_rows,
        );
        let mut text = heading;
        let mut hints = Vec::new();
        for (row, commit) in self.git_state.log_rows.iter().enumerate() {
            text.push('\n');
            text.push_str(&format!(
                "{}  {}  {}  {}",
                commit.abbreviated, commit.author_datetime, commit.author, commit.subject
            ));
            if !commit.decorations.is_empty() {
                hints.push((
                    Self::git_log_row_to_line(row),
                    format!("({})", commit.decorations.join(", ")),
                ));
            }
        }
        let buffer = existing.unwrap_or_else(|| {
            self.buffers.push(Buffer::git_log(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        });
        self.buffers[buffer].replace_git_log_text(&text, hints);
        for (pane_id, oid, previous_row) in pane_selections {
            let selected = self
                .git_state
                .log_rows
                .iter()
                .position(|row| row.oid == oid)
                .map_or_else(
                    || previous_row.min(self.buffers[buffer].len_lines().saturating_sub(1)),
                    Self::git_log_row_to_line,
                );
            let offset = self.buffers[buffer].line_to_offset(selected);
            if let Some(pane) = self.panes.get_mut(&pane_id) {
                pane.replace_selection(Selection::point(offset));
            }
        }
        if activate {
            self.push_jump();
            self.active_mut().retarget(buffer);
            let first_commit = self.buffers[buffer].line_to_offset(1);
            self.active_mut()
                .replace_selection(Selection::point(first_commit));
        }
        if activate {
            self.set_editing_role(Mode::Normal);
        }
    }

    /// The buffer line showing a given commit row, past the page heading.
    const fn git_log_row_to_line(row: usize) -> usize {
        row + 1
    }

    /// The compact first line of a Git log page.
    ///
    /// Author dates do not necessarily follow topological order, so the span
    /// is calculated over the whole page instead of taking the first and last
    /// rows. The final separator is buffer text; the navigation keys after it
    /// are a read-only row hint supplied by [`Buffer::row_hints`]. Keeping both
    /// parts ASCII-only makes bytes and terminal columns equivalent.
    fn git_log_page_heading(page: usize, total_pages: usize, commits: &[CommitSummary]) -> String {
        let dates = commits.iter().map(|commit| commit.author_date.as_str());
        let oldest = dates.clone().min();
        let newest = dates.max();
        let span = match (oldest, newest) {
            (Some(oldest), Some(newest)) => format!("{oldest} - {newest}"),
            _ => "no commits".to_owned(),
        };
        format!(
            "# page {}/{} | {span} |",
            page.saturating_add(1),
            total_pages.max(1)
        )
    }

    /// The commit row a buffer line shows, or `None` for the page heading.
    pub(super) const fn git_log_line_to_row(line: usize) -> Option<usize> {
        line.checked_sub(1)
    }

    pub(super) fn selected_git_commit_oid(&self) -> Option<String> {
        let row = self.active_buffer().offset_to_row(self.active().head());
        if self.active_buffer().is_git_log() {
            Self::git_log_line_to_row(row)
                .and_then(|row| self.git_state.log_rows.get(row))
                .map(|commit| commit.oid.clone())
        } else if self.active_buffer().is_git_network() {
            self.selected_network_oid()
        } else if self.active_buffer().is_git_blame() {
            self.git_state
                .blame_rows
                .get(row)
                .and_then(|line| line.oid.clone())
        } else {
            None
        }
    }

    pub(super) fn open_selected_git_commit(&mut self) {
        if !self.active_buffer().is_git_log()
            && !self.active_buffer().is_git_blame()
            && !self.active_buffer().is_git_network()
        {
            self.action_failed(
                "commit navigation is only available in log, network and blame views",
            );
            return;
        }
        let Some(oid) = self.selected_git_commit_oid() else {
            self.action_failed(if self.active_buffer().is_git_network() {
                "select a commit row to open its detail"
            } else {
                "this row is uncommitted"
            });
            return;
        };
        if self.active_buffer().is_git_network() {
            let buffer = self.active().buffer;
            let position = super::view_position::ViewPosition::capture(self.active());
            self.active_mut()
                .saved_view_positions
                .insert(buffer, position);
        }
        self.open_git_commit_oid(oid);
    }

    pub(super) fn open_git_commit_oid(&mut self, oid: String) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::CommitDetail { repository, oid });
        } else if let Some(provider) = self.ports.git.as_deref() {
            match provider.commit_detail(&repository, &oid) {
                Ok(detail) => self.open_git_commit_detail_result(detail),
                Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
            }
        }
    }

    pub(super) fn open_git_commit_detail_result(&mut self, detail: CommitDetail) {
        let network_origin = self.network_return_origin();
        let oid = detail.summary.oid.clone();
        let name = format!("[git commit {}]", detail.summary.abbreviated);
        let parents = if detail.summary.parents.is_empty() {
            "-".to_owned()
        } else {
            detail.summary.parents.join(" ")
        };
        let mut text = format!(
            "commit {}\nAuthor: {}\nAuthor-time: {}\nParents: {}\n\n{}\n",
            detail.summary.oid,
            detail.summary.author,
            detail.summary.author_datetime,
            parents,
            detail.body.trim_end()
        );
        let diff_start = text.chars().count();
        text.push_str(&detail.patch);
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_commit_oid(&oid))
                .then_some(index)
        });
        let buffer = if let Some(existing) = existing {
            self.replace_virtual_preserving_row(existing, &text);
            existing
        } else {
            self.buffers
                .push(Buffer::git_commit(oid, name, &text, diff_start));
            self.syntax.push(None);
            self.buffers.len() - 1
        };
        let already_active = self.active().buffer == buffer;
        self.push_jump();
        self.active_mut().retarget(buffer);
        if !already_active {
            self.active_mut().replace_selection(Selection::point(0));
        }
        self.active_mut().preserve_scroll = false;
        self.set_editing_role(Mode::Normal);
        if let Some(origin) = network_origin {
            self.remember_network_return(buffer, origin);
        }
    }

    pub(super) fn request_git_blame(&mut self, full_file: bool) {
        let buffer = self.active().buffer;
        let Some(path) = self.buffers[buffer].path.clone() else {
            self.action_failed("Git blame needs a file buffer");
            return;
        };
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if !repository.contains(&path) {
            self.action_failed("this file is outside the current Git working tree");
            return;
        }
        if self.buffers[buffer].len_bytes() > MAX_BLAME_INPUT_BYTES {
            self.action_failed(format!(
                "Git blame accepts buffers up to {MAX_BLAME_INPUT_BYTES} bytes"
            ));
            return;
        }
        if full_file && self.buffers[buffer].len_lines() > MAX_BLAME_LINES {
            self.action_failed(format!(
                "full-file Git blame accepts up to {MAX_BLAME_LINES} lines; use current-line blame"
            ));
            return;
        }
        if self.buffers[buffer]
            .text()
            .rope()
            .chars()
            .any(|character| character == '\0')
        {
            self.action_failed("binary buffers cannot be blamed");
            return;
        }
        let content = self.buffers[buffer].to_string();
        let lines = (!full_file).then(|| {
            let line = self.cursor_position().row + 1;
            (line, line)
        });
        let request = BlameRequest {
            path,
            content,
            lines,
        };
        let source = BlameSource {
            buffer: crate::workspace::BufferId::from_index(buffer),
            revision: crate::workspace::BufferRevision::from_raw(self.buffers[buffer].revision()),
            repository: repository.common_dir().to_path_buf(),
            path: request.path.clone(),
            full_file,
        };
        if self.ports.git_service.is_some() {
            let operation = GitOperation::Blame {
                repository,
                request,
                source,
            };
            let _ = if full_file {
                self.request_git_page(operation)
            } else {
                self.request_git(operation)
            };
        } else if let Some(provider) = self.ports.git.as_deref() {
            match provider.blame(&repository, &request) {
                Ok(lines) => self.open_git_blame_result(source, lines),
                Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
            }
        }
    }

    /// Whether the blamed text is still what its buffer holds.
    fn blame_is_current(&self, source: &BlameSource) -> bool {
        source.buffer.index().is_some_and(|buffer| {
            !self.closed_buffers.contains(&buffer)
                && self.buffers.get(buffer).is_some_and(|candidate| {
                    candidate.revision() == source.revision.get()
                        && candidate.path.as_deref() == Some(source.path.as_path())
                        && self.git.repository().is_some_and(|repository| {
                            repository.common_dir() == source.repository.as_path()
                        })
                })
        })
    }

    pub(super) fn open_git_blame_result(&mut self, source: BlameSource, lines: Vec<BlameLine>) {
        if source.buffer.index().is_none() {
            self.status("discarded stale Git blame for an unknown buffer");
            return;
        }
        if !self.blame_is_current(&source) {
            self.status("discarded stale Git blame after the buffer changed");
            return;
        }
        if !source.full_file {
            let Some(line) = lines.first() else {
                self.action_failed("Git returned no attribution for this line");
                return;
            };
            let identity = line
                .oid
                .as_deref()
                .map(|oid| &oid[..oid.len().min(12)])
                .unwrap_or("uncommitted");
            self.status(format!("{identity} · {} · {}", line.author, line.summary));
            return;
        }
        self.git_state.blame_rows = lines;
        let text = self
            .git_state
            .blame_rows
            .iter()
            .map(|line| {
                let identity = line
                    .oid
                    .as_deref()
                    .map(|oid| &oid[..oid.len().min(12)])
                    .unwrap_or("uncommitted");
                let date = line.author_date.as_deref().unwrap_or("");
                format!(
                    "{:>6}  {:<12}  {:<10}  {}  {}",
                    line.source_line, identity, date, line.author, line.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_blame()).then_some(index)
        });
        let buffer = existing.unwrap_or_else(|| {
            self.buffers.push(Buffer::git_blame(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        });
        self.buffers[buffer].replace_virtual_text(&text);
        self.push_jump();
        self.active_mut().retarget(buffer);
        self.active_mut().replace_selection(Selection::point(0));
        self.set_editing_role(Mode::Normal);
    }

    pub fn take_workspace_switch(&mut self) -> Option<WorkspaceSwitchRequest> {
        let switch = self.workspace_switch.take();
        if switch.is_some() {
            self.should_quit = false;
        }
        switch
    }

    /// Checks out the branch named by the active branch-list row.
    pub(super) fn checkout_selected_branch(&mut self) {
        let Some(row) = self.selected_branch_row() else {
            return;
        };
        if let Some(branch) = row.branch {
            self.checkout_local_branch(branch);
        } else if let Some(remote) = row.remote {
            self.checkout_remote_branch(remote);
        }
    }

    fn checkout_local_branch(&mut self, branch: Branch) {
        if branch.current {
            self.status(format!("already on {}", branch.name));
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        self.request_branch_switch(
            repository,
            BranchSwitch::Checkout {
                branch: branch.name,
            },
        );
    }

    pub(super) fn checkout_local_branch_named(&mut self, branch: &str) {
        let name = branch.to_owned();
        let branch = self.git_state.branch_rows.iter().find_map(|row| {
            row.branch
                .as_ref()
                .filter(|candidate| candidate.name == name)
                .cloned()
        });
        match branch {
            Some(branch) => self.checkout_local_branch(branch),
            None => self.action_failed(format!("local branch {name} is no longer available")),
        }
    }

    fn checkout_remote_branch(&mut self, remote: crate::git::RemoteBranch) {
        match remote.tracked_by.as_slice() {
            [branch] => self.checkout_local_branch_named(branch),
            [] => {
                let Some(branch) = Self::suggested_tracking_branch(&remote) else {
                    self.action_failed(format!(
                        "{} has no local branch name after its remote",
                        remote.name
                    ));
                    return;
                };
                if self.local_branch_exists(&branch) {
                    self.git_branch_start = Some(BranchStart::Remote(remote));
                    self.open_prompt_with_value(PromptKind::NewBranch, branch);
                    return;
                }
                let Some(repository) = self.git.repository().cloned() else {
                    self.action_failed(self.git_project_refusal());
                    return;
                };
                self.request_branch_switch(
                    repository,
                    BranchSwitch::Track {
                        branch,
                        upstream: remote,
                    },
                );
            }
            branches => {
                self.list_actions = branches
                    .iter()
                    .cloned()
                    .map(ListAction::CheckoutGitBranch)
                    .collect();
                let items = branches
                    .iter()
                    .enumerate()
                    .map(|(index, branch)| PickerItem::new(branch, "local branch", index))
                    .collect();
                self.list = Some(
                    ListPicker::new(format!("Local branches tracking {}", remote.name), items)
                        .with_primary_action("check out"),
                );
            }
        }
    }

    fn suggested_tracking_branch(remote: &crate::git::RemoteBranch) -> Option<String> {
        (!remote.branch.is_empty()).then(|| remote.branch.clone())
    }

    fn local_branch_exists(&self, name: &str) -> bool {
        self.git_state.branch_rows.iter().any(|row| {
            row.branch
                .as_ref()
                .is_some_and(|branch| branch.name == name)
        })
    }

    pub(super) fn selected_branch_row(&mut self) -> Option<crate::git::BranchRow> {
        let row = self.active_buffer().offset_to_row(self.active().head());
        let branch = self.git_state.branch_rows.get(row).cloned();
        if branch
            .as_ref()
            .is_none_or(|row| row.branch.is_none() && row.remote.is_none())
        {
            self.action_failed("this row is not a branch");
            return None;
        }
        branch
    }

    /// The branch the active branch-list row acts on.
    pub(super) fn selected_branch(&mut self) -> Option<Branch> {
        let row = self.active_buffer().offset_to_row(self.active().head());
        let branch = self
            .git_state
            .branch_rows
            .get(row)
            .and_then(|row| row.branch.clone());
        if branch.is_none() {
            self.action_failed("this row is not a local branch");
        }
        branch
    }

    /// Whether the editor's own state permits leaving the current branch.
    ///
    /// Git revalidates the index and working tree itself; what only the editor
    /// can see is a buffer holding edits that were never written, which a
    /// checkout would then reload out from under.
    fn branch_switch_allowed(&mut self, repository: &Repository) -> bool {
        self.repository_buffers_clean(repository, "switch branches")
    }

    fn request_branch_switch(&mut self, repository: Repository, action: BranchSwitch) {
        if !self.branch_switch_allowed(&repository) {
            return;
        }
        if self.terminals.any_live() {
            let confirmation = BranchSwitchConfirmation {
                repository,
                action,
                input: String::new(),
                cursor: 0,
            };
            self.set_git_branch_switch(confirmation);
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.status_confirmation();
            return;
        }
        self.apply_branch_switch(repository, action);
    }

    pub(super) fn apply_branch_switch(&mut self, repository: Repository, action: BranchSwitch) {
        if !self.branch_switch_allowed(&repository) {
            return;
        }
        let (mutation, branch, outcome) = match action {
            BranchSwitch::Checkout { branch } => {
                let outcome = format!("checked out {branch}");
                (
                    GitMutation::Checkout {
                        branch: branch.clone(),
                    },
                    branch,
                    outcome,
                )
            }
            BranchSwitch::Create { branch, start } => {
                let outcome = format!("created {branch} from {start}");
                (
                    GitMutation::CreateBranch {
                        branch: branch.clone(),
                        start,
                    },
                    branch,
                    outcome,
                )
            }
            BranchSwitch::Track { branch, upstream } => {
                let outcome = format!("created {branch} tracking {}", upstream.name);
                (
                    GitMutation::CreateTrackingBranch {
                        branch: branch.clone(),
                        upstream: upstream.reference,
                    },
                    branch,
                    outcome,
                )
            }
        };
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation,
                refresh,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        let result = match mutation {
            GitMutation::Checkout { .. } => provider.checkout_branch(&repository, &branch),
            GitMutation::CreateBranch { start, .. } => {
                provider.create_branch(&repository, &branch, &start)
            }
            GitMutation::CreateTrackingBranch { upstream, .. } => {
                provider.create_tracking_branch(&repository, &branch, &upstream)
            }
            _ => unreachable!("branch switches use only checkout or create mutations"),
        };
        if let Err(error) = result {
            self.error_from("Git", "Git operation failed", error.to_string());
            return;
        }
        self.finish_branch_switch(&repository, &branch, outcome);
    }

    fn has_unsaved_buffers(&self, repository: &Repository) -> bool {
        self.buffers.iter().enumerate().any(|(index, buffer)| {
            !self.closed_buffers.contains(&index)
                && buffer.dirty
                && buffer
                    .path
                    .as_deref()
                    .is_some_and(|path| repository.contains(path))
        })
    }

    pub(super) fn repository_buffers_clean(
        &mut self,
        repository: &Repository,
        action: &str,
    ) -> bool {
        if self.has_unsaved_buffers(repository) {
            self.action_failed(format!("cannot {action} with unsaved file-buffer changes"));
            return false;
        }
        true
    }

    /// Brings the editor back in step after Git moved the working tree.
    ///
    /// A checkout, a new branch, and a fast-forward all change what is on disk
    /// under open buffers and what the gutter measures against, so all three end
    /// here. `outcome` is the whole success message, because "checked out",
    /// "created", and what a pull did are different sentences rather than one
    /// with a word swapped.
    fn finish_branch_switch(&mut self, repository: &Repository, branch: &str, outcome: String) {
        let mut reload_error = None;
        let buffers = self
            .buffers
            .iter()
            .enumerate()
            .filter_map(|(index, buffer)| {
                (!self.closed_buffers.contains(&index)
                    && buffer.kind == BufferKind::File
                    && buffer
                        .path
                        .as_deref()
                        .is_some_and(|path| repository.contains(path) && path.exists()))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        for buffer in buffers {
            let language_before = buffer_language(&self.buffers[buffer], &self.registry);
            if let Err(error) = self.buffers[buffer].reload() {
                reload_error.get_or_insert_with(|| error.to_string());
                continue;
            }
            self.resync_replaced_buffer(buffer, language_before);
        }

        if let Some((tracker, provider)) = self.git_ports()
            && let Err(error) = tracker.refresh(provider)
        {
            self.error_from("Git", "Git operation failed", error.to_string());
            return;
        }
        self.refresh_git_status_buffer();
        self.refresh_git_branches_buffer(branch);
        if let Some(error) = reload_error {
            self.failure_from(
                FailureClass::Fault,
                "Runyte",
                "Action failed",
                format!("{outcome}, but an open buffer could not be reloaded: {error}"),
            );
        } else {
            self.status(outcome);
        }
    }

    /// Asks for the name of a branch to start at the active row's branch.
    ///
    /// The preconditions are checked before the prompt rather than after it:
    /// being told the tree is dirty is worth more before a name has been typed
    /// than after.
    pub(super) fn create_branch_prompt(&mut self) {
        let Some(row) = self.selected_branch_row() else {
            return;
        };
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        if !self.branch_switch_allowed(&repository) {
            return;
        }
        let (start, suggested) = match (row.branch, row.remote) {
            (Some(branch), _) => (BranchStart::Local(branch.name), None),
            (_, Some(remote)) => (
                BranchStart::Remote(remote.clone()),
                Self::suggested_tracking_branch(&remote),
            ),
            _ => unreachable!("selected branch rows carry one target"),
        };
        self.git_branch_start = Some(start);
        match suggested {
            Some(suggested) => self.open_prompt_with_value(PromptKind::NewBranch, suggested),
            None => self.open_prompt(PromptKind::NewBranch),
        }
    }

    /// Creates the named branch at the row it was started from, and switches.
    pub(super) fn create_branch(&mut self, name: String, start_point: BranchStart) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.action_failed("a new branch needs a name");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let action = match start_point {
            BranchStart::Local(start) => BranchSwitch::Create {
                branch: name,
                start,
            },
            BranchStart::Remote(upstream) => BranchSwitch::Track {
                branch: name,
                upstream,
            },
        };
        self.request_branch_switch(repository, action);
    }

    /// Fast-forwards the current branch onto what it tracks.
    ///
    /// Only the current branch: a pull merges into the working tree, and there
    /// is no working tree for the other rows. In the changed-file list, which
    /// has no branch rows at all, there is nothing else it could mean.
    ///
    /// Production reaches the network on the Git service until the remote
    /// answers or the provider's deadline passes, without holding a frame.
    pub(super) fn pull_current_branch(&mut self) {
        if self.active_buffer().is_git_branches() {
            let Some(branch) = self.selected_branch() else {
                return;
            };
            if !branch.current {
                self.action_failed(format!(
                    "only the current branch can be pulled; check {} out first",
                    branch.name
                ));
                return;
            }
        }
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        // A pull rewrites files under open buffers, and the resync below
        // reloads them, so unwritten edits would be lost rather than merged.
        if !self.repository_buffers_clean(&repository, "pull") {
            return;
        }
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            if let Some(id) = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::Pull,
                refresh,
            }) {
                self.git_state.pull_request = Some((id, Some(self.request_origin())));
            }
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        let summary = match provider.pull(&repository) {
            Ok(summary) => summary,
            Err(error) => {
                self.report_pull_failure(&error, None, None);
                return;
            }
        };
        let branch = self
            .git
            .status()
            .map_or_else(String::new, |status| status.head.label());
        // Git's own first line, which says whether anything arrived at all,
        // rather than a sentence Runyte writes over the top of it.
        let outcome = summary
            .lines()
            .find(|line| !line.trim().is_empty())
            .map_or_else(|| format!("pulled {branch}"), |line| line.trim().to_owned());
        self.finish_branch_switch(&repository, &branch, outcome);
    }

    /// Whoever attaches now has not asked for what Git is still doing, so its
    /// end must not take their keys or move them.
    pub(super) fn forget_waiting_client(&mut self) {
        if let Some((_, origin)) = self.git_state.pull_request.as_mut() {
            *origin = None;
        }
        self.git_state.worktree_creation = None;
    }

    /// Turns a refused pull into either an offer or an error.
    ///
    /// Divergence is the one refusal with a next step, so it opens the
    /// confirmation that carries it out, unless `refusal` says why it must not
    /// open. Everything else is reported the way every other Git failure is.
    fn report_pull_failure(
        &mut self,
        error: &crate::git::GitError,
        refusal: Option<&str>,
        action: Option<u64>,
    ) {
        if let crate::git::GitError::Diverged {
            branch,
            upstream,
            ahead,
            behind,
        } = error
        {
            if let Some(reason) = refusal {
                self.report_unopened_rebase(action, branch, upstream, reason);
                return;
            }
            let confirmation = PullRebaseConfirmation {
                branch: branch.clone(),
                upstream: upstream.clone(),
                ahead: *ahead,
                behind: *behind,
            };
            self.set_git_pull_rebase(confirmation);
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.status_confirmation();
            return;
        }
        self.error_from("Git", "Git operation failed", error.to_string());
    }

    /// Replays the current branch's unpushed commits onto its upstream, after
    /// a refused pull reported the drift and the reader accepted the offer.
    ///
    /// This rewrites files under open buffers exactly as a pull does. The pull
    /// that led here refused unsaved changes before it started, but a buffer
    /// can have changed while it ran or while the question was open, so they
    /// are refused again.
    pub(super) fn rebase_onto_upstream(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.has_unsaved_buffers(&repository) {
            self.action_failed(
                "cannot rebase with unsaved file-buffer changes; save them and pull again",
            );
            return;
        }
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::RebaseOntoUpstream,
                refresh,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        let summary = match provider.rebase_onto_upstream(&repository) {
            Ok(summary) => summary,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };
        let branch = self
            .git
            .status()
            .map_or_else(String::new, |status| status.head.label());
        let outcome = summary
            .lines()
            .find(|line| !line.trim().is_empty())
            .map_or_else(
                || format!("replayed {branch}"),
                |line| line.trim().to_owned(),
            );
        self.finish_branch_switch(&repository, &branch, outcome);
    }

    /// Publishes one branch to what it tracks.
    ///
    /// The row's branch in the branch list, the current one in the changed-file
    /// list. Pushing a branch that is not checked out is a real thing to want —
    /// it touches no working tree — so it is not restricted the way pulling is.
    ///
    /// Reaches the network on the same terms as [`App::pull_current_branch`].
    pub(super) fn push_selected_branch(&mut self) {
        let branch = if self.active_buffer().is_git_branches() {
            match self.selected_branch() {
                Some(branch) => branch.name,
                None => return,
            }
        } else {
            match self.git.status().map(|status| &status.head) {
                Some(crate::git::Head::Branch(name)) => name.clone(),
                Some(crate::git::Head::Unborn(_)) => {
                    self.action_failed("this branch has no commits to push yet");
                    return;
                }
                _ => {
                    self.action_failed("HEAD is detached, so there is no branch to push");
                    return;
                }
            }
        };
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::Push { branch },
                refresh,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        let summary = match provider.push(&repository, &branch) {
            Ok(summary) => summary,
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };
        // Nothing on disk changed, so only what the list says about the branch
        // has to catch up.
        self.refresh_git();
        self.refresh_git_status_buffer();
        self.refresh_git_branches_buffer(&branch);
        if summary.contains("Everything up-to-date") {
            self.status(format!("{branch} was already published"));
        } else {
            self.status(format!("pushed {branch}"));
        }
    }

    /// Forgets every deletion that still waits for an answer of Git, of either
    /// list, because a newer one has been accepted. Their answers then find no
    /// request and end in silence, and nothing half-built is left for the newer
    /// one to pick up as its own. The second request of a cascade belongs to the
    /// same deletion and must not come through here.
    fn replace_pending_deletions(&mut self) {
        self.git_state.branch_deletion_request = None;
        self.git_state.worktree_removal_request = None;
        self.git_state.branch_cascade = None;
        self.git_state.branch_cascade_worktree = None;
    }

    /// Asks whether to delete the branch the active branch-list row names.
    pub(super) fn delete_selected_branch(&mut self) {
        let Some(branch) = self.selected_branch() else {
            return;
        };
        #[cfg(unix)]
        if self.refuse_concurrent_worktree_teardown() {
            return;
        }
        #[cfg(windows)]
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        if branch.current {
            self.action_failed(
                "cannot delete the branch this working tree is on; check out another branch first",
            );
            return;
        }
        // Git allows a branch to be checked out in one worktree at a time, so
        // a cascade has exactly one level below it. A repository that somehow
        // reports more is refused rather than half-dismantled: the reader can
        // still take the extra checkouts down themselves.
        if branch.checkouts.len() > 1 {
            let paths = branch
                .checkouts
                .iter()
                .map(|path| crate::git::display_path(path))
                .collect::<Vec<_>>()
                .join(", ");
            self.action_failed(format!(
                "cannot delete {} because it is checked out at {paths}; remove those worktrees from :git-worktrees first",
                branch.name
            ));
            return;
        }
        if let Some(checkout) = branch.checkouts.first()
            && *checkout == self.project_root
        {
            self.action_failed(
                "cannot remove the worktree this Runyte workspace is using; check out another branch first",
            );
            return;
        }
        if self.git.repository().is_none() {
            self.action_failed(self.git_project_refusal());
            return;
        }
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        self.git_state.branch_cascade_summary = None;
        let checkout = branch.checkouts.first().cloned();
        if self.ports.git_service.is_some() {
            let source_buffer = self.active().buffer;
            // The checkout is reviewed first, because it is the level that
            // decides whether the branch can be reached at all: a dirty or
            // locked worktree refuses here, before anything is put to the
            // reader as a choice.
            if let Some(worktree) = checkout {
                if let Some(id) = self.request_git(GitOperation::PrepareWorktreeRemoval {
                    repository,
                    path: worktree.clone(),
                }) {
                    self.replace_pending_deletions();
                    self.git_state.branch_cascade = Some(DeletionPreflight {
                        id,
                        source_buffer,
                        interaction_generation: self.next_action_id,
                        target: BranchCascadeTarget {
                            branch: branch.name,
                            worktree,
                        },
                    });
                }
                return;
            }
            let target = branch.name.clone();
            if let Some(id) = self.request_git(GitOperation::PrepareBranchDeletion {
                repository,
                branch: branch.name,
                cascade_checkout: None,
            }) {
                self.replace_pending_deletions();
                self.git_state.branch_deletion_request = Some(DeletionPreflight {
                    id,
                    source_buffer,
                    interaction_generation: self.next_action_id,
                    target,
                });
            }
            return;
        }
        self.replace_pending_deletions();
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let review = match checkout {
            Some(worktree) => match provider.prepare_worktree_removal(&repository, &worktree) {
                Ok(plan) => {
                    // Reviewed while the branch is still checked out there, so
                    // the branch review is told about that one checkout.
                    let review = provider.prepare_branch_deletion_through(
                        &repository,
                        &branch.name,
                        &plan.path,
                    );
                    self.git_state.branch_cascade_worktree = Some(plan);
                    review
                }
                Err(error) => {
                    self.error_from("Git", "Git operation failed", error.to_string());
                    return;
                }
            },
            None => provider.prepare_branch_deletion(&repository, &branch.name),
        };
        match review {
            Ok(plan) => self.open_branch_deletion_confirmation(plan),
            Err(error) => {
                self.git_state.branch_cascade_worktree = None;
                self.error_from("Git", "Git operation failed", error.to_string());
            }
        }
    }

    /// Reviews a prepared branch deletion, taking the levels below it first.
    ///
    /// A branch checked out somewhere is reached through that checkout, so its
    /// removal is prepared and its session inspected before anything is put to
    /// the reader. The confirmation then names every level at once instead of
    /// revealing them one refusal at a time.
    fn open_branch_deletion_confirmation(&mut self, plan: BranchDeletionPlan) {
        let Some(worktree) = self.git_state.branch_cascade_worktree.take() else {
            self.show_branch_deletion_confirmation(plan, None);
            return;
        };
        #[cfg(unix)]
        if self.request_worktree_session_check(worktree.clone(), None, Some(plan.clone())) {
            return;
        }
        #[cfg(windows)]
        {
            self.request_native_worktree_review(worktree, Some(plan));
        }
        #[cfg(not(windows))]
        self.show_branch_deletion_confirmation(
            plan,
            Some(BranchCascade {
                worktree,
                session: None,
            }),
        );
    }

    /// Prepares the branch above a reviewed checkout.
    ///
    /// The worktree plan is held rather than passed along, because the branch
    /// preflight is an ordinary asynchronous request whose response carries
    /// only the branch.
    fn request_cascaded_branch_deletion(
        &mut self,
        pending: DeletionPreflight<BranchCascadeTarget>,
        worktree: WorktreeRemovalPlan,
    ) {
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        let branch = pending.target.branch;
        // The branch is still checked out at this point — the removal reviewed
        // alongside it has not run yet — so the review is told which checkout
        // it may see. Any other is still a reason to refuse.
        let cascade_checkout = Some(worktree.path.clone());
        self.git_state.branch_cascade_worktree = Some(worktree);
        if let Some(id) = self.request_git(GitOperation::PrepareBranchDeletion {
            repository,
            branch: branch.clone(),
            cascade_checkout,
        }) {
            self.git_state.branch_deletion_request = Some(DeletionPreflight {
                id,
                source_buffer: pending.source_buffer,
                interaction_generation: pending.interaction_generation,
                target: branch,
            });
        } else {
            self.git_state.branch_cascade_worktree = None;
        }
    }

    fn show_branch_deletion_confirmation(
        &mut self,
        plan: BranchDeletionPlan,
        cascade: Option<BranchCascade>,
    ) {
        let confirmation = BranchDeletionConfirmation {
            plan,
            cascade,
            input: String::new(),
            cursor: 0,
        };
        self.set_git_branch_deletion(confirmation);
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        self.status_confirmation();
    }

    /// Runs a confirmed branch cascade from the bottom up.
    ///
    /// The session goes first because it owns the worktree directory, the
    /// worktree next because Git refuses to delete a branch that is checked
    /// out, and the branch last. Each level's state is rechecked as it is
    /// reached — the guarded removal and deletion both re-prepare their plans —
    /// so a repository that moved during the confirmation is refused rather
    /// than acted on with stale review.
    pub(super) fn apply_branch_cascade(
        &mut self,
        plan: BranchDeletionPlan,
        cascade: BranchCascade,
        authorization: DeletionAuthorization,
    ) {
        #[cfg(unix)]
        if self.refuse_concurrent_worktree_teardown() {
            return;
        }
        #[cfg(windows)]
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        #[cfg(unix)]
        if self.request_worktree_session_check(
            cascade.worktree.clone(),
            Some(authorization),
            Some(plan.clone()),
        ) {
            return;
        }
        #[cfg(unix)]
        self.begin_worktree_teardown(cascade.worktree, authorization, None, Some(plan));
        #[cfg(windows)]
        self.begin_native_worktree_teardown(
            cascade.worktree,
            authorization,
            Some(plan),
            cascade.reviewed_live,
        );
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (plan, cascade, authorization);
            self.action_failed("Removing a worktree and its branch together is not supported on this platform; remove the worktree with :git-worktrees first, then delete the branch");
        }
    }

    /// Removes the confirmed branch and re-reads the list.
    pub(super) fn apply_branch_deletion(
        &mut self,
        plan: BranchDeletionPlan,
        authorization: DeletionAuthorization,
    ) {
        #[cfg(unix)]
        if self.refuse_concurrent_worktree_teardown() {
            return;
        }
        #[cfg(windows)]
        if self.refuse_concurrent_native_worktree_teardown() {
            return;
        }
        let _ = self.queue_branch_deletion(plan, authorization);
    }

    fn queue_branch_deletion(
        &mut self,
        plan: BranchDeletionPlan,
        authorization: DeletionAuthorization,
    ) -> Option<GitRequestId> {
        let repository = self.git.repository().cloned()?;
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            return self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::DeleteBranch {
                    plan: Box::new(plan),
                    authorization,
                },
                refresh,
            });
        }
        let provider = self.ports.git.as_deref()?;
        if let Err(error) = provider.delete_branch_guarded(&repository, &plan, authorization) {
            self.error_from("Git", "Git operation failed", error.to_string());
            return None;
        }
        // The deleted branch is gone from the list, so the caret is asked to
        // follow a name that is not there; the refresh keeps it where it was.
        self.refresh_git_branches_buffer(&plan.branch);
        let message = self
            .git_state
            .branch_cascade_summary
            .take()
            .unwrap_or_else(|| format!("deleted {}", plan.branch));
        self.status(message);
        None
    }

    /// Reprojects the branch list, returning its text.
    ///
    /// The row-to-branch mapping is replaced at the same moment as the text it
    /// describes, for the same reason the changed-file list replaces its own:
    /// a mapping that outlived its rows would delete a branch the reader was
    /// not pointing at.
    fn rebuild_git_branch_rows(&mut self, branches: BranchList) -> String {
        let rows = crate::git::branch_rows(&branches);
        let text = rows
            .iter()
            .map(|row| row.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        self.git_state.branch_rows = rows;
        text
    }

    /// Re-reads the open branch list and keeps the caret on `selected`.
    ///
    /// A branch that is no longer there — the one a delete just removed — leaves
    /// the caret on the row that took its place rather than jumping to the top,
    /// so a second delete is aimed where the reader is looking.
    pub(super) fn refresh_git_branches_buffer(&mut self, selected: &str) {
        let Some(_buffer) = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_branches()).then_some(index)
        }) else {
            return;
        };
        let Some(repository) = self.git.repository().cloned() else {
            return;
        };
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let Ok(branches) = provider.branch_list(&repository) else {
            return;
        };
        self.refresh_git_branches_from(branches, selected);
    }

    fn refresh_git_branches_from(&mut self, branches: BranchList, selected: &str) {
        let Some(buffer) = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_branches()).then_some(index)
        }) else {
            return;
        };
        let followed = self
            .panes
            .iter()
            .filter(|(_, pane)| pane.buffer == buffer)
            .map(|(pane_id, pane)| {
                let row = self.buffers[buffer].offset_to_row(pane.head());
                let target = self.git_state.branch_rows.get(row).and_then(|row| {
                    row.branch
                        .as_ref()
                        .map(|branch| (true, branch.name.clone()))
                        .or_else(|| {
                            row.remote
                                .as_ref()
                                .map(|branch| (false, branch.reference.clone()))
                        })
                });
                (*pane_id, row, target)
            })
            .collect::<Vec<_>>();
        let text = self.rebuild_git_branch_rows(branches);
        self.buffers[buffer].replace_virtual_text(&text);
        for (pane_id, previous, target) in followed {
            let wanted = if selected.is_empty() {
                target
            } else {
                Some((true, selected.to_owned()))
            };
            let row = wanted
                .and_then(|(local, wanted)| {
                    self.git_state.branch_rows.iter().position(|row| {
                        if local {
                            row.branch
                                .as_ref()
                                .is_some_and(|branch| branch.name == wanted)
                        } else {
                            row.remote
                                .as_ref()
                                .is_some_and(|branch| branch.reference == wanted)
                        }
                    })
                })
                .unwrap_or_else(|| {
                    previous.min(self.git_state.branch_rows.len().saturating_sub(1))
                });
            let offset = self.buffers[buffer].line_to_offset(row);
            if let Some(pane) = self.panes.get_mut(&pane_id) {
                pane.replace_selection(Selection::point(offset));
            }
        }
    }

    /// Reprojects the list from the current status, returning its text.
    ///
    /// The row-to-file mapping is replaced at the same moment as the text it
    /// describes, because a mapping that outlived its rows would stage a file
    /// the reader was not pointing at.
    fn rebuild_git_status_rows(&mut self) -> String {
        let rows = self.git.status().map_or_else(Vec::new, |status| {
            crate::git::status_rows(status, self.git.stats())
        });
        let text = rows
            .iter()
            .map(|row| row.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        self.git_state.status_counts = rows.iter().map(|row| row.counts.clone()).collect();
        self.git_state.status_entries = rows.into_iter().map(|row| row.entry).collect();
        text
    }

    /// The one open changed-file list, whether or not a pane is showing it.
    fn git_status_buffer(&self) -> Option<usize> {
        self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_git_status()).then_some(index)
        })
    }

    /// Rewrites an open changed-file list in place, keeping the reader where
    /// they were.
    ///
    /// Staging from the list changes what the list says, and re-opening it
    /// would throw away the row someone had just moved to.
    pub(super) fn refresh_git_status_buffer(&mut self) {
        let Some(buffer) = self.git_status_buffer() else {
            return;
        };
        // The caret follows the file, not the row number. Staging moves a file
        // into another section, and a caret that stayed where it was would end
        // up on whichever file closed the gap — so the next keypress would act
        // on something nobody chose.
        let followed = self
            .panes
            .iter()
            .filter(|(_, pane)| pane.buffer == buffer)
            .map(|(id, pane)| {
                let row = self.buffers[buffer].offset_to_row(pane.head());
                let path = self
                    .git_state
                    .status_entries
                    .get(row)
                    .and_then(|entry| entry.as_ref())
                    .map(|entry| entry.path.clone());
                (*id, row, path)
            })
            .collect::<Vec<_>>();

        let text = self.rebuild_git_status_rows();
        // What was asked for from this list keeps its place in the same one.
        if self.buffers[buffer].to_string() == text {
            return;
        }
        self.buffers[buffer].replace_virtual_text(&text);

        let rows = self.buffers[buffer].len_lines();
        for (pane_id, previous_row, path) in followed {
            let row = path
                .and_then(|path| {
                    self.git_state
                        .status_entries
                        .iter()
                        .position(|entry| entry.as_ref().is_some_and(|entry| entry.path == path))
                })
                // The file left the list entirely, so its row number is all
                // there is left to keep, and the list may have shrunk under it.
                .unwrap_or_else(|| previous_row.min(rows.saturating_sub(1)));
            let offset = self.buffers[buffer].line_to_offset(row);
            if let Some(pane) = self.panes.get_mut(&pane_id) {
                pane.replace_selection(Selection::point(offset));
            }
        }
    }

    /// The distinct files the selection covers in the changed-file list.
    ///
    /// A file that is both staged and edited again has a row on each side, so
    /// a selection over both must not act on it twice.
    fn selected_changed_files(&self) -> Vec<PathBuf> {
        let pane = self.active();
        let buffer = &self.buffers[pane.buffer];
        let mut paths: Vec<PathBuf> = Vec::new();
        for range in pane.selection.ranges() {
            let first = buffer.offset_to_row(range.from());
            let last = buffer.offset_to_row(range.to().min(buffer.len_chars()));
            for row in first..=last {
                let Some(Some(entry)) = self.git_state.status_entries.get(row) else {
                    continue;
                };
                for path in entry.mutation_paths() {
                    if !paths.contains(path) {
                        paths.push(path.clone());
                    }
                }
            }
        }
        paths
    }

    /// Why a Git command has no target in the active view, read from rows
    /// and caches this module already projected.
    ///
    /// Each answer is the first refusal the matching workflow gives, so
    /// command discovery offers a Git action exactly where it would act.
    /// Nothing here asks Git: a repository that the service has yet to
    /// describe is the capability's question, answered before this one.
    pub(super) fn git_target_context(
        &self,
        context: crate::command::CommandContext,
    ) -> Result<(), String> {
        use crate::command::CommandContext as Context;
        let buffer = self.active_buffer();
        let row = || buffer.offset_to_row(self.active().head());
        match context {
            Context::GitFile => self.git_file_context(),
            Context::GitDiffTarget => match self.revision_file_row_selected() {
                Some(true) => Ok(()),
                Some(false) => Err("this row is not a file".to_owned()),
                None if buffer.is_git_status() => {
                    if self.changed_entry_at_cursor().is_some() {
                        Ok(())
                    } else {
                        Err("this row is not a file".to_owned())
                    }
                }
                None => self.git_file_context(),
            },
            Context::GitFileChange if buffer.is_git_status() => {
                if !self.any_changed_file_selected() {
                    Err("no files are selected".to_owned())
                } else {
                    Ok(())
                }
            }
            Context::GitFileChange => self.git_file_context(),
            Context::GitUnstagedHunk | Context::GitStagedHunk => {
                if self.ports.git_service.is_none() {
                    return Err("partial staging requires the asynchronous Git service".to_owned());
                }
                let Some((_, scope)) = self.git_state.diff_buffers.get(&self.active().buffer)
                else {
                    return Err("hunk staging is available in a per-file Git diff view".to_owned());
                };
                match (context, scope) {
                    (Context::GitUnstagedHunk, DiffScope::Staged) => {
                        Err("this is a staged diff; use git-unstage-hunk".to_owned())
                    }
                    (Context::GitStagedHunk, DiffScope::Unstaged) => {
                        Err("this is not a staged diff; use git-stage-hunk".to_owned())
                    }
                    _ => Ok(()),
                }
            }
            Context::GitSelectedLines => {
                if self.ports.git_service.is_none() {
                    Err("partial staging requires the asynchronous Git service".to_owned())
                } else if buffer.kind != BufferKind::File || buffer.path.is_none() {
                    Err("selected-line staging requires a saved file buffer".to_owned())
                } else if self.active().selection.len() != 1 {
                    Err(
                        "selected-line staging currently accepts one contiguous selection"
                            .to_owned(),
                    )
                } else {
                    Ok(())
                }
            }
            Context::GitComparisonRow if buffer.is_git_branches() => self.branch_row_context(row()),
            Context::GitComparisonRow if buffer.is_git_worktrees() => {
                if self.git_state.worktree_rows.get(row()).is_some() {
                    Ok(())
                } else {
                    Err("this row is not a worktree".to_owned())
                }
            }
            Context::GitComparisonRow => Err("select a branch or worktree to compare".to_owned()),
            Context::GitBranchRow if buffer.is_git_branches() => self.branch_row_context(row()),
            Context::GitBranchRow => Err("select a branch in the branch list to merge".to_owned()),
            Context::GitStashRow if !buffer.is_git_stash() => {
                Err("stash actions are only available in the stash list".to_owned())
            }
            Context::GitStashRow => {
                if self.git_state.stash_rows.get(row()).is_some() {
                    Ok(())
                } else {
                    Err("this row is not a stash".to_owned())
                }
            }
            Context::GitWork => {
                if self.git_state.progress.is_empty() {
                    Err("no Git operation is queued or running".to_owned())
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        }
    }

    /// Whether the selection covers a changed-file row, which is when
    /// [`Self::selected_changed_files`] is non-empty, answered at the first
    /// such row rather than by collecting every path.
    fn any_changed_file_selected(&self) -> bool {
        let pane = self.active();
        let buffer = &self.buffers[pane.buffer];
        pane.selection.ranges().iter().any(|range| {
            let first = buffer.offset_to_row(range.from());
            let last = buffer.offset_to_row(range.to().min(buffer.len_chars()));
            (first..=last)
                .any(|row| matches!(self.git_state.status_entries.get(row), Some(Some(_))))
        })
    }

    /// The file rule shared by blame, diff, staging and discard outside the
    /// changed-file list: a file buffer inside the current working tree.
    fn git_file_context(&self) -> Result<(), String> {
        let Some(repository) = self.git.repository() else {
            return Err(self.git_project_refusal());
        };
        let Some(path) = self.active_buffer().path.as_deref() else {
            return Err("this buffer has no file behind it".to_owned());
        };
        if repository.contains(path) {
            Ok(())
        } else {
            Err(format!(
                "{} is outside {}",
                path.display(),
                repository.workdir().display()
            ))
        }
    }

    fn branch_row_context(&self, row: usize) -> Result<(), String> {
        if self
            .git_state
            .branch_rows
            .get(row)
            .is_some_and(|row| row.branch.is_some() || row.remote.is_some())
        {
            Ok(())
        } else {
            Err("this row is not a branch".to_owned())
        }
    }

    /// The row the caret is on in the changed-file list, when it names a file.
    fn changed_entry_at_cursor(&self) -> Option<crate::git::StatusEntry> {
        let pane = self.active();
        let buffer = &self.buffers[pane.buffer];
        let row = buffer.offset_to_row(pane.head());
        self.git_state.status_entries.get(row)?.clone()
    }

    /// Opens the file the caret is on in the changed-file list.
    pub(super) fn open_changed_file(&mut self) -> Result<()> {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return Ok(());
        };
        let Some(entry) = self.changed_entry_at_cursor() else {
            self.action_failed("this row is not a file");
            return Ok(());
        };
        self.open_document(repository.workdir().join(entry.path))
    }

    /// Stages or unstages every file the selection covers.
    fn stage_selected_files(&mut self, stage: bool) {
        let paths = self.selected_changed_files();
        if paths.is_empty() {
            self.action_failed("no files are selected");
            return;
        }
        self.stage_changed_files(paths, stage);
    }

    /// Stages every row that represents an index-to-worktree change.
    pub(super) fn stage_all_changed_files(&mut self) {
        let mut paths = Vec::new();
        for entry in self.git_state.status_entries.iter().flatten() {
            if entry.side == StatusSide::Unstaged {
                for path in entry.mutation_paths() {
                    if !paths.contains(path) {
                        paths.push(path.clone());
                    }
                }
            }
        }
        if paths.is_empty() {
            self.status("all changed files are already staged");
            return;
        }
        self.stage_changed_files(paths, true);
    }

    fn stage_changed_files(&mut self, paths: Vec<PathBuf>, stage: bool) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self.ports.git_service.is_some() {
            let paths = paths
                .iter()
                .map(|path| repository.workdir().join(path))
                .collect::<Vec<_>>();
            let refresh = self.git_refresh_spec(&repository);
            let mutation = if stage {
                GitMutation::Stage(paths)
            } else {
                GitMutation::Unstage(paths)
            };
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation,
                refresh,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        let mut staged = 0;
        for path in &paths {
            let absolute = repository.workdir().join(path);
            let outcome = if stage {
                provider.stage(&repository, &absolute)
            } else {
                provider.unstage(&repository, &absolute)
            };
            match outcome {
                Ok(()) => staged += 1,
                Err(error) => {
                    self.error_from("Git", "Git operation failed", error.to_string());
                    break;
                }
            }
        }
        if staged == 0 {
            return;
        }
        // Each staged file's base moved, and so did the list describing them.
        let tracked = paths
            .iter()
            .take(staged)
            .map(|path| repository.workdir().join(path))
            .collect::<Vec<_>>();
        for path in tracked {
            self.track_in_git(&path);
        }
        self.refresh_git_status();
        self.refresh_git_status_buffer();
        let verb = if stage { "staged" } else { "unstaged" };
        if staged == 1 {
            self.status(format!("{verb} {}", paths[0].display()));
        } else {
            self.status(format!("{verb} {staged} paths"));
        }
    }

    /// Asks before throwing a file's uncommitted changes away.
    ///
    /// Everything else in this namespace can be undone by doing the opposite:
    /// unstage what you staged, reset what you committed. Discarded content
    /// was never an object, so nothing in Git will ever produce it again —
    /// which is why this is the one Git command here that asks first.
    pub(super) fn discard_git_changes(&mut self) {
        let Some((repository, paths)) = self.git_discard_targets() else {
            return;
        };
        // Untracked files have no committed version to restore, so discarding
        // one could only mean deleting it. Git keeps that behind `clean` for
        // the same reason, and Runyte keeps it in the explorer, where deleting
        // goes through a confirmed plan and lands in the trash.
        let untracked = self.git.status().map_or_else(Vec::new, |status| {
            status
                .files
                .iter()
                .filter(|file| file.is_untracked())
                .map(|file| file.path.clone())
                .collect()
        });
        let (skipped, tracked): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|path| untracked.contains(path));
        if tracked.is_empty() {
            self.action_failed(if skipped.is_empty() {
                "nothing here has changes to discard".to_owned()
            } else {
                "untracked files have no committed version to go back to; delete them in the \
                 explorer instead"
                    .to_owned()
            });
            return;
        }

        let unsaved = tracked
            .iter()
            .any(|path| self.has_unsaved_changes(&repository.workdir().join(path)));
        if unsaved {
            self.action_failed(
                "cannot discard while a selected file buffer has unsaved changes; save or discard the buffer first",
            );
            return;
        }
        let confirmation = GitDiscardConfirmation {
            paths: tracked,
            skipped_untracked: skipped.len(),
        };
        self.set_git_discard_confirmation(confirmation);
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        self.status_confirmation();
    }

    /// The repository-relative paths a discard would act on.
    ///
    /// The selection in the changed-file list, or the file the buffer is
    /// showing — the same rule staging follows, because the reader is pointing
    /// at the same thing either way.
    fn git_discard_targets(&mut self) -> Option<(Repository, Vec<PathBuf>)> {
        if self.active_buffer().is_git_status() {
            let Some(repository) = self.git.repository().cloned() else {
                self.action_failed(self.git_project_refusal());
                return None;
            };
            let paths = self.selected_changed_files();
            if paths.is_empty() {
                self.action_failed("no files are selected");
                return None;
            }
            return Some((repository, paths));
        }
        let (repository, path) = self.git_target()?;
        let paths = self.active_file_discard_paths(&repository, &path);
        Some((repository, paths))
    }

    /// Restores each path to what `HEAD` holds and reopens what was showing it.
    pub(super) fn apply_git_discard(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        let Some(repository) = self.git.repository().cloned() else {
            return Ok(());
        };
        if self.ports.git_service.is_some() {
            let paths = paths
                .into_iter()
                .map(|path| repository.workdir().join(path))
                .collect::<Vec<_>>();
            let refresh = self.git_refresh_spec(&repository);
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::Discard(paths),
                refresh,
            });
            return Ok(());
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return Ok(());
        };
        let mut discarded = Vec::new();
        for path in &paths {
            let absolute = repository.workdir().join(path);
            match provider.discard(&repository, &absolute) {
                Ok(()) => discarded.push(absolute),
                Err(error) => {
                    self.error_from("Git", "Git operation failed", error.to_string());
                    break;
                }
            }
        }
        if discarded.is_empty() {
            return Ok(());
        }

        // A restored tracked path must be reloaded so its disk guard follows
        // the replacement. A staged addition is removed instead, and then its
        // clean buffer must close rather than remain able to recreate it.
        self.reload_git_paths(&discarded);
        for absolute in &discarded {
            if absolute.exists() {
                self.track_in_git(absolute);
            }
        }
        self.refresh_git_status();
        self.refresh_git_status_buffer();

        self.status(match discarded.as_slice() {
            [only] => format!(
                "discarded changes to {}",
                repository
                    .relative(only)
                    .unwrap_or(only.as_path())
                    .display()
            ),
            many => format!("discarded changes to {} paths", many.len()),
        });
        Ok(())
    }

    /// Opens a commit message for whatever is staged.
    ///
    /// The template is the one Git hands an external editor: an empty first
    /// line, then commented instructions and the list of files that will be
    /// recorded. Putting them in the buffer rather than in the documentation
    /// means the answer to "what am I about to commit, and how do I finish"
    /// is in front of the person writing the message.
    pub(super) fn open_commit_message(&mut self) {
        if !self.has_git() {
            self.action_failed("no `git` executable was found");
            return;
        }
        if self.git.repository().is_none() {
            self.action_failed(self.git_project_refusal());
            return;
        }
        if self
            .merge_ui
            .inventory
            .as_ref()
            .is_some_and(|i| matches!(i.operation, crate::git::RepositoryOperation::Merge { .. }))
        {
            self.request_merge_completion(super::git_merges::ReviewIntent::Continue);
            return;
        }
        if self.ports.git_service.is_some() {
            self.request_commit_operation_preflight();
            return;
        }
        self.refresh_git_status();
        self.open_commit_message_from_current_status();
    }

    pub(super) fn forget_commit_open_request(&mut self) {
        self.git_state.commit_open_request = None;
    }

    fn has_staged_files(&self) -> bool {
        self.git
            .status()
            .is_some_and(|status| status.files.iter().any(|file| file.is_staged()))
    }

    pub(super) fn request_commit_open_refresh(
        &mut self,
        origin: super::git_merges::RequestOrigin,
    ) -> bool {
        let Some(repository) = self.git.repository().cloned() else {
            return false;
        };
        let spec = self.git_refresh_spec(&repository);
        let Some(id) = self.request_git(GitOperation::Refresh { repository, spec }) else {
            return false;
        };
        self.git_state.commit_open_request = Some((id, origin));
        self.status("checking what is staged for commit…");
        true
    }

    fn open_commit_message_from_current_status(&mut self) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        let staged = self.git.status().map_or_else(Vec::new, |status| {
            status
                .files
                .iter()
                .filter(|file| file.is_staged())
                .map(|file| {
                    let name = file.original_path.as_ref().map_or_else(
                        || file.path.display().to_string(),
                        |from| format!("{} → {}", from.display(), file.path.display()),
                    );
                    format!("#   {} {name}", file.index.marker())
                })
                .collect()
        });
        if staged.is_empty() {
            self.action_failed("nothing is staged for commit");
            return;
        }
        let head = self.git.status().map_or_else(
            || repository.workdir().display().to_string(),
            |status| status.head.label(),
        );

        let mut text = String::from("\n");
        text.push_str(&format!(
            "{COMMIT_INSTRUCTIONS}#\n# On {head}\n# Changes to be committed:\n"
        ));
        for line in staged {
            text.push_str(&line);
            text.push('\n');
        }

        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_commit_message()).then_some(index)
        });
        let buffer = match existing {
            // An abandoned message is replaced rather than resumed: it was
            // written about a different set of staged files.
            Some(existing) => {
                self.git_state.committed_messages.remove(&existing);
                self.git_state.uncertain_messages.remove(&existing);
                // A commit still running is not of this text.
                self.git_state
                    .commit_messages
                    .retain(|_, message| message.buffer != existing);
                if let Err(error) = self.buffers[existing].discard_changes_to(&text) {
                    self.error_from("Git", "Git operation failed", error.to_string());
                    return;
                }
                existing
            }
            None => {
                self.buffers.push(Buffer::commit_message(&text));
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        };
        self.push_jump();
        // From inside a message that stayed open, keep where it was started.
        if self.active().buffer != buffer {
            self.commit_origin = Some(self.active().buffer);
        }
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(0));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        // The first line is where the message goes, and it is empty.
        self.set_editing_role(Mode::Insert);
    }

    /// Commits what is staged, using the message in the buffer.
    ///
    /// Reached by writing the message buffer, because writing is already how
    /// this editor says "make this real", and a commit message is the one
    /// piece of text whose write is not to a file.
    pub(super) fn commit_staged(&mut self, buffer_id: usize) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed(self.git_project_refusal());
            return;
        };
        if self
            .merge_ui
            .commit_buffer
            .is_some_and(|buffer| buffer != buffer_id)
            || (self.merge_ui.commit_buffer != Some(buffer_id)
                && self.merge_ui.inventory.as_ref().is_some_and(|i| {
                    matches!(i.operation, crate::git::RepositoryOperation::Merge { .. })
                }))
        {
            self.action_failed(
                "an active merge must be committed from its own reviewed merge-message buffer",
            );
            return;
        }
        let message = commit_message_body(&self.buffers[buffer_id].to_string());
        if message.is_empty() {
            self.action_failed("a commit needs a message; write one above the comments");
            return;
        }
        if let Some(committed) = self.git_state.committed_messages.get(&buffer_id)
            && committed.text == message
        {
            let name = committed.name.clone();
            // The text is in the commit, so closing it loses nothing.
            self.buffers[buffer_id].mark_saved();
            self.action_failed(format!(
                "already committed: {name}; close it with :c, then :git-commit starts another"
            ));
            return;
        }
        if self.commit_reviewed_merge(buffer_id, message.clone()) {
            return;
        }
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            if let Some(id) = self.request_git(GitOperation::Mutate {
                repository,
                mutation: GitMutation::Commit { message },
                refresh,
            }) {
                self.note_commit_message_request(id, buffer_id);
            }
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        // This fallback exists only for isolated synchronous tests. Production
        // hooks run inside the Git service and never hold the editor frame.
        let summary = match provider.commit(&repository, &message) {
            Ok(summary) => summary,
            // The message stays in the buffer on failure. A rejected hook or
            // an unset identity is something to fix and retry, not a reason to
            // lose what was written.
            Err(error) => {
                self.error_from("Git", "Git operation failed", error.to_string());
                return;
            }
        };

        self.refresh_git();
        self.refresh_git_status_buffer();
        // Cleared before closing: a buffer refuses to close while it holds
        // unsaved text, and this text has just been committed.
        let _ = self.buffers[buffer_id].discard_changes_to("");
        self.close_buffer(buffer_id);
        // Back where the detour started — usually the changed-file list, which
        // has just been rewritten to show that the commit took everything.
        self.return_from_commit();
        self.status(
            summary
                .lines()
                .next()
                .unwrap_or("committed")
                .trim()
                .to_owned(),
        );
    }

    pub(super) fn note_commit_message_request(&mut self, id: GitRequestId, buffer: usize) {
        self.git_state.commit_messages.insert(
            id,
            CommitMessageRequest {
                buffer,
                revision: self.buffers[buffer].revision(),
                pane: self.active_pane,
                binding: self.active().binding_generation,
                origin: self.commit_origin,
                submitted: self.request_origin(),
            },
        );
    }

    /// Whether a committed message stays open, because it is in front and
    /// closing it would move whoever is typing in it or over it. It does not
    /// matter in which pane, or whether they had left it in between.
    fn commit_message_stays(&self, message: &CommitMessageRequest) -> bool {
        self.active_terminal().is_none()
            && self.active().buffer == message.buffer
            && self.answer_would_take_keys(&message.submitted)
    }

    fn note_committed_message(
        &mut self,
        buffer: usize,
        mutation: &GitMutation,
        summary: Option<&str>,
    ) {
        let (GitMutation::Commit { message } | GitMutation::CommitMerge { message, .. }) = mutation
        else {
            return;
        };
        let first_line = |text: &str| {
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(str::to_owned)
        };
        let name = summary
            .and_then(first_line)
            .or_else(|| first_line(message))
            .unwrap_or_default();
        self.git_state.uncertain_messages.remove(&buffer);
        self.git_state.committed_messages.insert(
            buffer,
            CommittedMessage {
                text: message.clone(),
                name,
            },
        );
    }

    /// What closing this commit message now means for its commit.
    pub(super) fn commit_message_outcome(&self, buffer: usize) -> String {
        let state = &self.git_state;
        if state
            .commit_messages
            .values()
            .any(|message| message.buffer == buffer)
        {
            return "closed the commit message; its commit is still running".into();
        }
        let uncertain = state.uncertain_messages.contains(&buffer);
        let Some(committed) = state.committed_messages.get(&buffer) else {
            return if uncertain {
                "closed the commit message; its commit was cancelled but may have been made; see :git-log"
            } else {
                "commit cancelled; nothing was committed and the index is unchanged"
            }
            .into();
        };
        let edited = commit_message_body(&self.buffers[buffer].to_string()) != committed.text;
        format!(
            "closed the commit message; already committed: {}{}",
            committed.name,
            if uncertain {
                "; a later commit was cancelled but may have been made; see :git-log"
            } else if edited {
                "; later edits were not committed"
            } else {
                ""
            }
        )
    }

    pub(super) fn report_closed_commit_message(&mut self, buffer: usize, outcome: String) {
        self.git_state.committed_messages.remove(&buffer);
        self.git_state.uncertain_messages.remove(&buffer);
        self.status(outcome);
    }

    /// Abandons a commit message without committing anything.
    ///
    /// Nothing about the index changes: what was staged stays staged, which is
    /// what makes this safe to reach for. Only the text is lost.
    pub(super) fn abandon_commit_message(&mut self, buffer_id: usize) {
        if self.merge_ui.commit_buffer == Some(buffer_id) {
            if self.merge_ui.commit_request.is_some() {
                self.action_failed("the reviewed merge commit is running; wait for its result before abandoning the message");
                return;
            }
            if let Some(plan) = self.merge_ui.commit.take() {
                plan.invalidate();
            }
            self.merge_ui.commit_buffer = None;
        }
        let outcome = self.commit_message_outcome(buffer_id);
        let _ = self.buffers[buffer_id].discard_changes_to("");
        self.close_buffer(buffer_id);
        self.return_from_commit();
        self.report_closed_commit_message(buffer_id, outcome);
    }

    /// Returns the pane to the buffer a commit message was opened over.
    pub(super) fn return_from_commit(&mut self) {
        let Some(origin) = self
            .commit_origin
            .take()
            .filter(|origin| !self.closed_buffers.contains(origin))
        else {
            return;
        };
        self.refresh_background_buffer(origin);
        // The list is rebuilt around what the commit took, so its caret goes
        // to the first remaining file rather than to a heading. Any other
        // buffer keeps its own caret, clamped in case it moved.
        let offset = if self.buffers[origin].is_git_status() {
            let row = self
                .git_state
                .status_entries
                .iter()
                .position(Option::is_some)
                .unwrap_or_default();
            self.buffers[origin].line_to_offset(row)
        } else {
            self.panes[&self.active_pane]
                .head()
                .min(self.buffers[origin].len_chars())
        };
        let pane = self.active_mut();
        pane.retarget(origin);
        pane.replace_selection(Selection::point(offset));
    }

    /// Records the active file's disk contents in the index, or takes them
    /// back out again.
    ///
    /// Staging is a file-level operation here: it records what is on disk. A
    /// buffer with unsaved changes is staged anyway rather than refused,
    /// because the alternative is a command that fails for a reason people
    /// have to remember — but the message says which text was recorded, so
    /// nobody has to guess afterwards.
    /// Stages or unstages whatever the reader is pointing at.
    ///
    /// One command rather than two: in the changed-file list that is the
    /// selection, and anywhere else it is the file the buffer is showing. The
    /// key is the same in both places because the intent is.
    pub(super) fn stage_files(&mut self, stage: bool) {
        if self.active_buffer().is_git_status() {
            self.stage_selected_files(stage);
        } else {
            self.stage_active_file(stage);
        }
    }

    fn stage_active_file(&mut self, stage: bool) {
        let Some((repository, path)) = self.git_target() else {
            return;
        };
        let paths = self.active_file_mutation_paths(&repository, &path, stage);
        if self.ports.git_service.is_some() {
            let refresh = self.git_refresh_spec(&repository);
            let mutation = if stage {
                GitMutation::Stage(paths)
            } else {
                GitMutation::Unstage(paths)
            };
            let _ = self.request_git(GitOperation::Mutate {
                repository,
                mutation,
                refresh,
            });
            return;
        }
        let Some(provider) = self.ports.git.as_deref() else {
            return;
        };
        let mut applied = Vec::new();
        let mut failure = None;
        for target in &paths {
            let outcome = if stage {
                provider.stage(&repository, target)
            } else {
                provider.unstage(&repository, target)
            };
            if let Err(error) = outcome {
                failure = Some(error);
                break;
            }
            applied.push(target.clone());
        }
        // The index moved, so both the base every mark is measured against and
        // the counts in the status line are now stale.
        for target in &applied {
            self.track_in_git(target);
        }
        self.refresh_git_status();
        if let Some(error) = failure {
            self.error_from("Git", "Git operation failed", error.to_string());
            return;
        }

        let relative = repository
            .relative(&path)
            .unwrap_or(&path)
            .display()
            .to_string();
        let verb = if stage { "staged" } else { "unstaged" };
        if stage && self.buffers[self.active().buffer].dirty {
            self.status(format!(
                "{verb} {relative} as written on disk; the buffer has unsaved changes"
            ));
        } else {
            self.status(format!("{verb} {relative}"));
        }
    }

    /// Absolute index endpoints for an active-file stage or unstage.
    ///
    /// A rename row names its destination, but its source index entry is the
    /// other half of the same move. Copy sources are deliberately excluded:
    /// they remain independent files and must never be changed as a side
    /// effect of acting on the copy.
    fn active_file_mutation_paths(
        &self,
        repository: &Repository,
        path: &Path,
        stage: bool,
    ) -> Vec<PathBuf> {
        let relative = repository.relative(path);
        let source = relative.and_then(|relative| {
            self.git.status()?.files.iter().find_map(|file| {
                let state = if stage { file.worktree } else { file.index };
                (file.path == relative && state == crate::git::FileState::Renamed)
                    .then_some(file.original_path.as_ref())
                    .flatten()
            })
        });
        source
            .into_iter()
            .map(|source| repository.workdir().join(source))
            .chain(std::iter::once(path.to_path_buf()))
            .collect()
    }

    /// Repository-relative endpoints needed to discard the active file.
    ///
    /// Discard restores both sides of the index, so either an index rename or
    /// a worktree rename owns its source endpoint. Copy sources stay outside
    /// the action for the same reason as staging: a copy did not move them.
    fn active_file_discard_paths(&self, repository: &Repository, path: &Path) -> Vec<PathBuf> {
        let Some(relative) = repository.relative(path) else {
            return Vec::new();
        };
        let source = self.git.status().and_then(|status| {
            status.files.iter().find_map(|file| {
                (file.path == relative
                    && (file.index == crate::git::FileState::Renamed
                        || file.worktree == crate::git::FileState::Renamed))
                    .then_some(file.original_path.as_ref())
                    .flatten()
            })
        });
        source
            .into_iter()
            .cloned()
            .chain(std::iter::once(relative.to_path_buf()))
            .collect()
    }

    /// Brings every mark and count back in line with Git.
    ///
    /// This is what an explicit refresh is for: committing, staging, or
    /// switching branches outside the editor moves the text every mark is
    /// measured against, and no buffer changes when it happens.
    pub(super) fn refresh_git(&mut self) {
        if self.active_buffer().is_git_network() {
            self.open_git_network(self.network.scope.clone());
        }
        if self.ports.git_service.is_none() && self.refresh_revision_comparison() {
            return;
        }
        if self.ports.git_service.is_some() {
            if !self.git_state.discovery_complete
                && self.git_state.discovery_origin == DiscoveryOrigin::Automatic
            {
                // The monitor already asked; adopt its answer as this
                // request's, so the person who asked hears what was found.
                self.git_state.discovery_origin = DiscoveryOrigin::Explicit;
                self.git_state.automatic_discovery_misses = 0;
                self.status("looking for a Git repository in the background");
            } else if !self.git_state.discovery_complete {
                self.action_failed("Git repository discovery is still in progress");
            } else {
                // The project may have changed repositories since discovery
                // last answered: `git init` or a clone into a project found
                // outside Git, a deleted `.git`, or a nested `git init` that
                // now owns the root instead of a parent repository. Asking
                // again is the only way a long-lived persistent session learns
                // that, so every explicit refresh looks first. An unchanged
                // answer refreshes the attached repository as before.
                let retrying = self.git_state.discovery_error.is_some();
                let attached = self.git.repository().is_some();
                if self.request_git_discovery() {
                    self.git_state.discovery_origin = DiscoveryOrigin::Explicit;
                    self.git_state.automatic_discovery_misses = 0;
                    self.git_state.comparison_after_discovery = self.shows_revision_comparison();
                    self.status(if retrying {
                        "retrying Git repository discovery in the background"
                    } else if attached {
                        "refreshing Git in the background"
                    } else {
                        "looking for a Git repository in the background"
                    });
                }
            }
            return;
        }
        // Synchronous providers are injected by the test facade only.
        let previous = self.git.repository().cloned();
        self.attach_repository();
        if previous.is_some() && self.git.repository() != previous.as_ref() {
            self.forget_detached_repository();
        }
        if let Some(message) = self.git_state.discovery_failure_message() {
            self.error_from("Git", "Git operation failed", message);
            return;
        }
        let Some((tracker, provider)) = self.git_ports() else {
            self.action_failed("no `git` executable was found");
            return;
        };
        if tracker.repository().is_none() {
            self.action_failed(self.git_project_refusal());
            return;
        }
        match tracker.refresh(provider) {
            Ok(()) => {
                // The changed-file list is a projection of what was just
                // re-read, so leaving it as it was would be reporting the
                // refresh and then showing the state before it.
                self.refresh_git_status_buffer();
                let summary = self.git.summary().unwrap_or_default();
                self.status(format!("git: {summary}"));
            }
            Err(error) => self.error_from("Git", "Git operation failed", error.to_string()),
        }
    }
}

fn shows_git_diff(buffer: &Buffer, path: Option<&Path>, scope: DiffScope) -> bool {
    matches!(
        buffer.generated_view_identity(),
        Some(GeneratedViewIdentity::GitDiff { path: shown, scope: side })
            if Some(shown.as_path()) == path && *side == format!("{scope:?}")
    )
}

fn shows_git_index(buffer: &Buffer) -> bool {
    buffer.generated_view_identity() == Some(&GeneratedViewIdentity::GitIndex)
}

/// Whether `buffer` only describes the attached repository: what it lists
/// or shows was read from that repository and means nothing once another
/// one, or none, is attached. The changed-file list and commit messages are
/// decided separately.
fn describes_repository(buffer: &Buffer) -> bool {
    matches!(
        buffer.kind,
        BufferKind::GitBranches
            | BufferKind::GitConflicts
            | BufferKind::GitWorktrees
            | BufferKind::GitLog
            | BufferKind::GitNetwork
            | BufferKind::GitBlame
            | BufferKind::GitStash
            | BufferKind::GitCommit { .. }
    ) || matches!(
        buffer.generated_view_identity(),
        Some(
            GeneratedViewIdentity::GitIndex
                | GeneratedViewIdentity::GitComparison { .. }
                | GeneratedViewIdentity::GitRevisionFile { .. }
                | GeneratedViewIdentity::GitDiff { .. }
                | GeneratedViewIdentity::GitDiffSide { .. }
        )
    )
}
