// SPDX-License-Identifier: MPL-2.0

//! Bounded asynchronous scheduling for editor-facing Git work.
//!
//! The scheduler serializes all work for one repository (reads included, so a
//! read cannot pass an earlier mutation), while independent repositories use
//! up to four workers. Workers return owned events and never touch editor
//! state. Duplicate queued or running reads share one subprocess result.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, channel, sync_channel},
    },
    time::Instant,
};

use tokio::sync::mpsc;

use super::{
    BaseContent, BlameLine, BlameRequest, BranchDeletionPlan, BranchList, CommitDetail,
    CommitSearchResult, DeletionAuthorization, DiffScope, FileComparison, GitCliProvider, GitError,
    GitProvider, LogPage, LogRequest, PartialStageRequest, PartialStageSelection, Repository,
    RepositoryStatus, Result, StashEntry, StashMutation, StatusStats, Worktree, WorktreeCreate,
    WorktreeRemovalPlan,
};
#[cfg(windows)]
use crate::workspace::windows_endpoint::ProjectLease;
use crate::workspace::{BufferId, BufferRevision};

/// What the progress of [`GitOperation::ReviewSnapshot`] is called.
pub const SNAPSHOT_LABEL: &str = "take snapshot of working tree";

const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 128;
const MAX_WORKERS: usize = 4;
/// How often the scheduler re-checks its two channels while Git work is in
/// flight. An idle scheduler blocks instead of polling, so this never runs
/// longer than the Git operations themselves.
const ACTIVE_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct GitRequestId(u64);

impl GitRequestId {
    #[cfg(test)]
    pub(crate) const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RepositoryGeneration(u64);

impl RepositoryGeneration {
    #[cfg(test)]
    pub(crate) const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RefreshSpec {
    pub staged_paths: Vec<PathBuf>,
    pub branches: bool,
    /// Whether the changed-file list is open, and so whether the line counts
    /// beside its rows are worth another read of both trees.
    pub stats: bool,
    pub staged_diff: bool,
    pub file_diffs: Vec<(PathBuf, DiffScope)>,
    pub worktrees: bool,
    pub log: bool,
    /// Selected log identities that must survive a refresh while reachable.
    pub log_anchors: Vec<String>,
    pub stashes: bool,
    /// What the changes tree compares, if it is shown and needs the files
    /// that differ. The commits it means are looked up by each refresh.
    pub changes: Option<super::ChangesComparison>,
}

impl RefreshSpec {
    pub(crate) fn covers(&self, required: &Self) -> bool {
        required
            .staged_paths
            .iter()
            .all(|path| self.staged_paths.contains(path))
            && (!required.branches || self.branches)
            && (!required.stats || self.stats)
            && (!required.staged_diff || self.staged_diff)
            && required
                .file_diffs
                .iter()
                .all(|diff| self.file_diffs.contains(diff))
            && (!required.worktrees || self.worktrees)
            && (!required.log || self.log)
            && required
                .log_anchors
                .iter()
                .all(|oid| self.log_anchors.contains(oid))
            && (!required.stashes || self.stashes)
            && (required.changes.is_none() || self.changes == required.changes)
    }

    pub(crate) fn merge(&mut self, other: &Self) {
        self.staged_paths.extend(other.staged_paths.iter().cloned());
        self.staged_paths.sort();
        self.staged_paths.dedup();
        self.branches |= other.branches;
        self.stats |= other.stats;
        self.staged_diff |= other.staged_diff;
        self.file_diffs.extend(other.file_diffs.iter().cloned());
        self.file_diffs.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| (left.1 == DiffScope::Staged).cmp(&(right.1 == DiffScope::Staged)))
        });
        self.file_diffs.dedup();
        self.worktrees |= other.worktrees;
        self.log |= other.log;
        self.log_anchors.extend(other.log_anchors.iter().cloned());
        self.log_anchors.sort();
        self.log_anchors.dedup();
        self.stashes |= other.stashes;
        // One refresh reads one comparison. The newer request says which.
        if other.changes.is_some() {
            self.changes.clone_from(&other.changes);
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct BlameSource {
    pub buffer: BufferId,
    pub revision: BufferRevision,
    pub repository: PathBuf,
    pub path: PathBuf,
    pub full_file: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum GitMutation {
    Merge(Box<super::MergePlan>),
    ResolveConflict(Box<super::ResolutionPlan>),
    CommitMerge {
        plan: Box<super::MergeCompletionPlan>,
        message: String,
    },
    AbortMerge(Box<super::MergeCompletionPlan>),
    Stage(Vec<PathBuf>),
    Unstage(Vec<PathBuf>),
    Discard(Vec<PathBuf>),
    Checkout {
        branch: String,
    },
    CreateBranch {
        branch: String,
        start: String,
    },
    CreateTrackingBranch {
        branch: String,
        upstream: String,
    },
    DeleteBranch {
        plan: Box<BranchDeletionPlan>,
        authorization: DeletionAuthorization,
    },
    Commit {
        message: String,
    },
    FetchBranch(super::FetchBranchTarget),
    Pull,
    /// Replays the current branch's unpushed commits onto its upstream, which
    /// is what a reader confirms after [`GitMutation::Pull`] reports drift in
    /// both directions.
    RebaseOntoUpstream,
    Push {
        branch: String,
    },
    CreateWorktree(WorktreeCreate),
    RemoveWorktree {
        plan: Box<WorktreeRemovalPlan>,
        authorization: DeletionAuthorization,
    },
    Stash(StashMutation),
    PartialStage(Box<PartialStageRequest>),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum MutationIdentity {
    Stage(Vec<PathBuf>),
    Unstage(Vec<PathBuf>),
    Discard(Vec<PathBuf>),
    Checkout(String),
    CreateBranch(String, String),
    CreateTrackingBranch(String, String),
    DeleteBranch(String),
    Commit(String),
    FetchBranch(super::FetchBranchTarget),
    Pull,
    RebaseOntoUpstream,
    Push(String),
    CreateWorktree(WorktreeCreate),
    RemoveWorktree(PathBuf),
    Stash(StashMutation),
}

impl GitMutation {
    fn duplicate_identity(&self) -> Option<MutationIdentity> {
        Some(match self {
            Self::Stage(paths) => MutationIdentity::Stage(paths.clone()),
            Self::Unstage(paths) => MutationIdentity::Unstage(paths.clone()),
            Self::Discard(paths) => MutationIdentity::Discard(paths.clone()),
            Self::Checkout { branch } => MutationIdentity::Checkout(branch.clone()),
            Self::CreateBranch { branch, start } => {
                MutationIdentity::CreateBranch(branch.clone(), start.clone())
            }
            Self::CreateTrackingBranch { branch, upstream } => {
                MutationIdentity::CreateTrackingBranch(branch.clone(), upstream.clone())
            }
            Self::DeleteBranch { plan, .. } => MutationIdentity::DeleteBranch(plan.branch.clone()),
            Self::Commit { message } => MutationIdentity::Commit(message.clone()),
            Self::FetchBranch(target) => MutationIdentity::FetchBranch(target.clone()),
            Self::Pull => MutationIdentity::Pull,
            Self::RebaseOntoUpstream => MutationIdentity::RebaseOntoUpstream,
            Self::Push { branch } => MutationIdentity::Push(branch.clone()),
            Self::CreateWorktree(request) => MutationIdentity::CreateWorktree(request.clone()),
            Self::RemoveWorktree { plan, .. } => {
                MutationIdentity::RemoveWorktree(plan.path.clone())
            }
            Self::Stash(mutation) => MutationIdentity::Stash(mutation.clone()),
            // Repeating an exact partial request after the first succeeds must
            // run and fail its fingerprint check, not be mistaken for a
            // harmless duplicate while queued behind it.
            Self::PartialStage(_)
            | Self::Merge(_)
            | Self::ResolveConflict(_)
            | Self::CommitMerge { .. }
            | Self::AbortMerge(_) => return None,
        })
    }
}

impl GitMutation {
    fn label(&self) -> &'static str {
        match self {
            Self::Merge(_) => "apply reviewed merge",
            Self::ResolveConflict(_) => "resolve reviewed conflict",
            Self::CommitMerge { .. } => "commit reviewed merge",
            Self::AbortMerge(_) => "abort reviewed merge",
            Self::Stage(_) => "stage",
            Self::Unstage(_) => "unstage",
            Self::Discard(_) => "discard",
            Self::Checkout { .. } => "checkout",
            Self::CreateBranch { .. } => "create branch",
            Self::CreateTrackingBranch { .. } => "create tracking branch",
            Self::DeleteBranch { .. } => "delete branch",
            Self::Commit { .. } => "commit",
            Self::FetchBranch(_) => "fetch branch",
            Self::Pull => "pull",
            Self::RebaseOntoUpstream => "rebase onto upstream",
            Self::Push { .. } => "push",
            Self::CreateWorktree(_) => "create worktree",
            Self::RemoveWorktree { .. } => "remove worktree",
            Self::Stash(StashMutation::Create { .. }) => "create stash",
            Self::Stash(StashMutation::Apply { .. }) => "apply stash",
            Self::Stash(StashMutation::Drop { .. }) => "drop stash",
            Self::PartialStage(request) if request.scope == DiffScope::Staged => "unstage hunk",
            Self::PartialStage(_) => "stage hunk",
        }
    }
}

#[derive(Clone, Debug)]
pub enum GitOperation {
    ConflictSides {
        repository: Repository,
        entry: Box<super::ConflictEntry>,
    },
    PrepareMerge {
        repository: Repository,
        source: String,
        guard: super::BufferRevisionGuard,
    },
    Conflicts {
        repository: Repository,
    },
    PrepareResolution {
        repository: Repository,
        path: PathBuf,
        choice: super::ResolutionChoice,
        guard: super::BufferRevisionGuard,
    },
    PrepareMergeCompletion {
        repository: Repository,
        guard: super::BufferRevisionGuard,
    },
    CompareRevisions {
        repository: Repository,
        target: super::ComparisonTarget,
    },
    /// The text of one side of a file in an agent review.
    ReviewBase {
        repository: Repository,
        path: PathBuf,
        source: super::ReviewBaseSource,
        /// Whether the text is compared with the file on disk.
        against_file: bool,
        limit: usize,
    },
    /// The branches that an agent review can list changes since.
    ReviewChoices {
        repository: Repository,
    },
    /// Writes the working tree as a tree object for an agent review to
    /// compare with later.
    ///
    /// This writes to the repository: objects in its object database, which
    /// no reference names. It changes nothing that a read reports, neither
    /// the index nor the working tree, a reference or the stash. So it is no
    /// [`Self::Mutate`]: the generation of the repository stays, and no
    /// refresh follows. It is never shared with another request, and one
    /// that is cancelled can leave objects behind, which Git's garbage
    /// collection removes like the others.
    ReviewSnapshot {
        repository: Repository,
    },
    /// The files that differ in a worktree that an agent review reads in
    /// place of the one that the project is in.
    ///
    /// A refresh reads the changes of the project's own worktree with the
    /// rest of its state. This reads those of another worktree and nothing
    /// else, so its answer is never state of the project. The commits that
    /// the comparison means are looked up here, as a refresh does.
    ReviewChanges {
        repository: Repository,
        comparison: super::ChangesComparison,
    },
    RevisionFile {
        repository: Repository,
        comparison: Box<super::RevisionComparison>,
        file: Box<super::RevisionFile>,
        split: bool,
    },
    Discover {
        start: PathBuf,
    },
    Status {
        repository: Repository,
    },
    StagedContent {
        repository: Repository,
        path: PathBuf,
    },
    /// Staged text for files nobody is looking at, read ahead so they have
    /// marks when shown. Best effort: a file that cannot be read is left out
    /// of the answer instead of failing it.
    StagedContents {
        repository: Repository,
        paths: Vec<PathBuf>,
    },
    Diff {
        repository: Repository,
        scope: DiffScope,
        path: Option<PathBuf>,
    },
    FileComparison {
        repository: Repository,
        scope: DiffScope,
        path: PathBuf,
    },
    Branches {
        repository: Repository,
    },
    Worktrees {
        repository: Repository,
    },
    PrepareBranchDeletion {
        repository: Repository,
        branch: String,
        /// The one checkout a cascade is removing on the way to this branch,
        /// which the review tolerates for that reason. `None` is the ordinary
        /// review, which refuses any checkout at all.
        cascade_checkout: Option<PathBuf>,
    },
    PrepareWorktreeRemoval {
        repository: Repository,
        path: PathBuf,
    },
    NetworkRoots {
        repository: Repository,
        scope: super::NetworkScope,
    },
    Network {
        repository: Repository,
        request: super::NetworkRequest,
    },
    Log {
        repository: Repository,
        request: LogRequest,
    },
    SearchCommits {
        repository: Repository,
    },
    Stashes {
        repository: Repository,
    },
    PreparePartial {
        repository: Repository,
        selection: Box<PartialStageSelection>,
    },
    CommitDetail {
        repository: Repository,
        oid: String,
    },
    Blame {
        repository: Repository,
        request: BlameRequest,
        source: BlameSource,
    },
    Refresh {
        repository: Repository,
        spec: RefreshSpec,
    },
    /// A snapshot ordered after an editor-owned filesystem change. Unlike an
    /// ordinary refresh, this must never join a read that may have started
    /// before that change.
    Reconcile {
        repository: Repository,
        spec: RefreshSpec,
    },
    Mutate {
        repository: Repository,
        mutation: GitMutation,
        refresh: RefreshSpec,
    },
}

impl GitOperation {
    fn repository_key(&self) -> PathBuf {
        match self {
            Self::Discover { start } => start.clone(),
            _ => self.repository().map_or_else(PathBuf::new, |repository| {
                repository.common_dir().to_path_buf()
            }),
        }
    }

    /// The repository this operation reads or changes; `None` for
    /// discovery, which is what finds one.
    pub fn repository(&self) -> Option<&Repository> {
        match self {
            Self::Discover { .. } => None,
            Self::ConflictSides { repository, .. }
            | Self::PrepareMerge { repository, .. }
            | Self::Conflicts { repository }
            | Self::PrepareResolution { repository, .. }
            | Self::PrepareMergeCompletion { repository, .. }
            | Self::Status { repository }
            | Self::StagedContent { repository, .. }
            | Self::StagedContents { repository, .. }
            | Self::Diff { repository, .. }
            | Self::CompareRevisions { repository, .. }
            | Self::RevisionFile { repository, .. }
            | Self::ReviewBase { repository, .. }
            | Self::ReviewChoices { repository }
            | Self::ReviewSnapshot { repository }
            | Self::ReviewChanges { repository, .. }
            | Self::FileComparison { repository, .. }
            | Self::Branches { repository }
            | Self::Worktrees { repository }
            | Self::PrepareBranchDeletion { repository, .. }
            | Self::PrepareWorktreeRemoval { repository, .. }
            | Self::NetworkRoots { repository, .. }
            | Self::Network { repository, .. }
            | Self::Log { repository, .. }
            | Self::SearchCommits { repository }
            | Self::Stashes { repository }
            | Self::PreparePartial { repository, .. }
            | Self::CommitDetail { repository, .. }
            | Self::Blame { repository, .. }
            | Self::Refresh { repository, .. }
            | Self::Reconcile { repository, .. }
            | Self::Mutate { repository, .. } => Some(repository),
        }
    }

    /// Whether the operation can change what a read of the repository
    /// reports: the index, the working tree, references or the stash.
    ///
    /// [`Self::ReviewSnapshot`] is not one, although it writes: its objects
    /// are named by nothing, so no read is stale after it.
    pub fn is_mutation(&self) -> bool {
        matches!(self, Self::Mutate { .. })
    }

    /// Whether a failure of this operation leaves a previously successful
    /// answer still on screen.
    ///
    /// [`RepositorySnapshot`] is where the status line, gutter marks, and
    /// branch/worktree/log/stash panels get their data, and a failed refresh
    /// of any of those fields simply does not overwrite it, so the panel
    /// keeps showing what it last successfully read. `CommitDetail`, `Blame`,
    /// `SearchCommits`, and `PreparePartial` answer a one-shot foreground
    /// request instead: nothing is shown until the request succeeds, so a
    /// failure has no prior view to fall back to.
    pub fn refreshes_ambient_snapshot(&self) -> bool {
        !matches!(
            self,
            Self::ConflictSides { .. }
                | Self::PrepareMerge { .. }
                | Self::Conflicts { .. }
                | Self::PrepareResolution { .. }
                | Self::PrepareMergeCompletion { .. }
                | Self::CommitDetail { .. }
                | Self::NetworkRoots { .. }
                | Self::Network { .. }
                | Self::Blame { .. }
                | Self::CompareRevisions { .. }
                | Self::RevisionFile { .. }
                | Self::ReviewBase { .. }
                | Self::ReviewChoices { .. }
                | Self::ReviewSnapshot { .. }
                | Self::ReviewChanges { .. }
                | Self::FileComparison { .. }
                | Self::SearchCommits { .. }
                | Self::PreparePartial { .. }
                | Self::PrepareBranchDeletion { .. }
                | Self::PrepareWorktreeRemoval { .. }
        )
    }

    pub fn operation_label(&self) -> &'static str {
        self.label()
    }

    pub fn target(&self) -> PathBuf {
        self.repository_key()
    }

    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::ConflictSides { .. } => "read conflict sides",
            Self::PrepareMerge { .. } => "review merge",
            Self::Conflicts { .. } => "read conflicts",
            Self::PrepareResolution { .. } => "review conflict resolution",
            Self::PrepareMergeCompletion { .. } => "review merge completion",
            Self::Discover { .. } => "discover repository",
            Self::Status { .. } => "refresh status",
            Self::StagedContent { .. } => "read staged base",
            Self::StagedContents { .. } => "read staged bases",
            Self::Diff { .. } => "read diff",
            Self::FileComparison { .. } => "read file comparison",
            Self::CompareRevisions { .. } => "compare committed tips",
            Self::RevisionFile { .. } => "read committed diff",
            Self::ReviewBase { .. } => "read reviewed file",
            Self::ReviewChoices { .. } => "list branches to compare with",
            Self::ReviewSnapshot { .. } => SNAPSHOT_LABEL,
            Self::ReviewChanges { .. } => "read changes of reviewed worktree",
            Self::Branches { .. } => "list branches",
            Self::Worktrees { .. } => "list worktrees",
            Self::PrepareBranchDeletion { .. } => "review branch deletion",
            Self::PrepareWorktreeRemoval { .. } => "review worktree removal",
            Self::NetworkRoots { .. } => "check commit network roots",
            Self::Network { .. } => "read commit network",
            Self::Log { .. } => "read log",
            Self::SearchCommits { .. } => "search commits",
            Self::Stashes { .. } => "list stashes",
            Self::PreparePartial { .. } => "prepare partial patch",
            Self::CommitDetail { .. } => "read commit",
            Self::Blame { .. } => "blame live buffer",
            Self::Refresh { .. } => "refresh repository",
            Self::Reconcile { .. } => "refresh repository",
            Self::Mutate { mutation, .. } => mutation.label(),
        }
    }

    fn read_key(&self) -> Option<ReadKey> {
        match self {
            Self::ConflictSides { .. } => None,
            Self::PrepareMerge { .. }
            | Self::Conflicts { .. }
            | Self::PrepareResolution { .. }
            | Self::PrepareMergeCompletion { .. }
            | Self::CompareRevisions { .. }
            | Self::RevisionFile { .. }
            | Self::ReviewBase { .. }
            | Self::ReviewChoices { .. } => None,
            // It writes, so each request does its own work.
            Self::ReviewSnapshot { .. } => None,
            Self::ReviewChanges {
                repository,
                comparison,
            } => Some(ReadKey::ReviewChanges(
                repository.workdir().to_path_buf(),
                comparison.clone(),
            )),
            Self::Discover { start } => Some(ReadKey::Discover(start.clone())),
            Self::Status { repository } => {
                Some(ReadKey::Status(repository.workdir().to_path_buf()))
            }
            Self::StagedContent { repository, path } => Some(ReadKey::Staged(
                repository.workdir().to_path_buf(),
                path.clone(),
            )),
            Self::StagedContents { .. } => None,
            Self::Diff {
                repository,
                scope,
                path,
            } => Some(ReadKey::Diff(
                repository.workdir().to_path_buf(),
                *scope,
                path.clone(),
            )),
            Self::FileComparison {
                repository,
                scope,
                path,
            } => Some(ReadKey::FileComparison(
                repository.workdir().to_path_buf(),
                *scope,
                path.clone(),
            )),
            Self::Branches { repository } => {
                Some(ReadKey::Branches(repository.workdir().to_path_buf()))
            }
            Self::Worktrees { repository } => {
                Some(ReadKey::Worktrees(repository.workdir().to_path_buf()))
            }
            Self::PrepareBranchDeletion { .. } | Self::PrepareWorktreeRemoval { .. } => None,
            Self::NetworkRoots { repository, scope } => Some(ReadKey::NetworkRoots(
                repository.workdir().to_path_buf(),
                scope.clone(),
            )),
            Self::Network {
                repository,
                request,
            } => Some(ReadKey::Network(
                repository.workdir().to_path_buf(),
                request.clone(),
            )),
            Self::Log {
                repository,
                request,
            } => Some(ReadKey::Log(
                repository.workdir().to_path_buf(),
                request.clone(),
            )),
            Self::SearchCommits { repository } => {
                Some(ReadKey::SearchCommits(repository.workdir().to_path_buf()))
            }
            Self::Stashes { repository } => {
                Some(ReadKey::Stashes(repository.workdir().to_path_buf()))
            }
            // A live-buffer guard belongs to exactly one request and cannot be
            // shared by read coalescing, even when every text coordinate is
            // otherwise equal.
            Self::PreparePartial { .. } => None,
            Self::CommitDetail { repository, oid } => Some(ReadKey::CommitDetail(
                repository.workdir().to_path_buf(),
                oid.clone(),
            )),
            Self::Blame {
                repository,
                request,
                source,
            } => Some(ReadKey::Blame(
                repository.workdir().to_path_buf(),
                request.clone(),
                source.clone(),
            )),
            Self::Refresh { repository, spec } => Some(ReadKey::Refresh(
                repository.workdir().to_path_buf(),
                refresh_key(spec),
            )),
            Self::Reconcile { .. } | Self::Mutate { .. } => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RepositorySnapshot {
    pub repository: Repository,
    pub generation: RepositoryGeneration,
    /// Safe freshness barrier captured before the service reads any field.
    pub started_at: Instant,
    /// The subset of ambient state this snapshot authoritatively refreshed.
    pub requested: RefreshSpec,
    pub status: RepositoryStatus,
    /// The line counts for that status, empty where none were asked for.
    pub stats: StatusStats,
    pub head_oid: Option<String>,
    pub staged: Vec<(PathBuf, BaseContent)>,
    pub branches: Option<BranchList>,
    pub staged_diff: Option<String>,
    pub file_diffs: Vec<(PathBuf, DiffScope, String)>,
    pub worktrees: Option<Vec<Worktree>>,
    pub log: Option<LogPage>,
    pub requested_log_anchors: Vec<String>,
    pub reachable_log_anchors: Vec<String>,
    pub stashes: Option<Vec<StashEntry>>,
    /// Its own result: a change set that can't be read, such as one past the
    /// output limit, must not take the rest of the snapshot with it.
    pub changes: Option<Result<super::ChangeSet>>,
}

#[derive(Clone, Debug)]
pub enum GitResponse {
    Merged {
        applied: super::MergeApplyResult,
        response: Box<GitResponse>,
    },
    ConflictSides {
        entry: super::ConflictEntry,
        sides: [BaseContent; 3],
    },
    PreparedMerge(Box<super::MergePlan>),
    Conflicts(super::ConflictInventory),
    PreparedResolution(Box<super::ResolutionPlan>),
    PreparedMergeCompletion(Box<super::MergeCompletionPlan>),
    RevisionComparison(super::RevisionComparison),
    RevisionFile(super::RevisionFileView),
    ReviewBase(super::ReviewBase),
    ReviewChoices(super::ComparisonChoices),
    ReviewSnapshot(super::WorkingTreeSnapshot),
    /// Its own result inside the answer: why the changes can't be read is
    /// something to show in place of them.
    ReviewChanges(Result<super::ChangeSet>),
    Discovered(Option<Repository>),
    Status(RepositoryStatus),
    StagedContent {
        path: PathBuf,
        content: BaseContent,
    },
    StagedContents(Vec<(PathBuf, BaseContent)>),
    Diff {
        scope: DiffScope,
        path: Option<PathBuf>,
        text: String,
    },
    FileComparison {
        scope: DiffScope,
        path: PathBuf,
        comparison: FileComparison,
    },
    Branches(BranchList),
    Worktrees(Vec<Worktree>),
    PreparedBranchDeletion(BranchDeletionPlan),
    PreparedWorktreeRemoval(WorktreeRemovalPlan),
    NetworkRoots {
        scope: super::NetworkScope,
        snapshot: super::NetworkRoots,
    },
    Network {
        request: super::NetworkRequest,
        page: super::NetworkPage,
    },
    Log {
        request: LogRequest,
        page: LogPage,
    },
    SearchCommits(CommitSearchResult),
    Stashes(Vec<StashEntry>),
    PreparedPartial(Box<PartialStageRequest>),
    CommitDetail(CommitDetail),
    Blame {
        source: BlameSource,
        lines: Vec<BlameLine>,
    },
    Snapshot(Box<RepositorySnapshot>),
    Mutation {
        mutation: GitMutation,
        applied_paths: Vec<PathBuf>,
        summary: Option<String>,
        failure: Option<GitError>,
        snapshot: Box<Result<RepositorySnapshot>>,
    },
}

impl GitResponse {
    pub fn underlying_response(&self) -> &Self {
        match self {
            Self::Merged { response, .. } => response.underlying_response(),
            response => response,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitServiceState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
    CompletedWithUncertainState,
}

#[derive(Clone, Debug)]
pub struct GitServiceProgress {
    pub id: GitRequestId,
    pub operation: &'static str,
    pub repository: PathBuf,
    pub state: GitServiceState,
    pub started_at: Option<Instant>,
    pub cancellable: bool,
    pub mutation: bool,
}

#[derive(Clone, Debug)]
// A completed operation carries its request back, with the refresh that
// follows it. The bounded queue owns the events inline, and one is handled at
// a time, so the size of the larger variant costs no allocation.
#[allow(clippy::large_enum_variant)]
pub enum GitServiceEvent {
    Progress(GitServiceProgress),
    Completed {
        id: GitRequestId,
        operation: GitOperation,
        result: Box<Result<GitResponse>>,
        state: GitServiceState,
        coalesced: bool,
    },
}

#[derive(Clone)]
pub struct GitServiceHandle {
    requests: SyncSender<Request>,
    next_id: Arc<AtomicU64>,
    cancellations: Arc<Mutex<HashMap<GitRequestId, Arc<AtomicBool>>>>,
    ordered_with_worktrees: bool,
    #[cfg(test)]
    recorded: Option<std::sync::mpsc::Sender<GitOperation>>,
}

#[cfg(test)]
pub(crate) struct PausedGitService {
    requests: Receiver<Request>,
}

#[cfg(test)]
impl PausedGitService {
    pub(crate) fn next_operation(&self) -> GitOperation {
        self.requests
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("paused Git service received a request")
            .operation
    }
}

impl GitServiceHandle {
    #[cfg(test)]
    pub(crate) fn recording_for_test() -> (Self, Receiver<GitOperation>) {
        let (requests, _) = sync_channel::<Request>(REQUEST_CAPACITY);
        let (operations, recorded) = channel();
        // Record at submission: forwarding through a worker makes try_recv
        // race accepted requests and lets stale background reads appear later.
        (
            Self {
                requests,
                next_id: Arc::new(AtomicU64::new(1)),
                cancellations: Arc::new(Mutex::new(HashMap::new())),
                ordered_with_worktrees: false,
                recorded: Some(operations),
            },
            recorded,
        )
    }

    #[cfg(test)]
    pub(crate) fn saturated_for_test() -> (Self, PausedGitService) {
        let (requests, receiver) = sync_channel::<Request>(REQUEST_CAPACITY);
        let handle = Self {
            requests,
            next_id: Arc::new(AtomicU64::new(1)),
            cancellations: Arc::new(Mutex::new(HashMap::new())),
            ordered_with_worktrees: false,
            recorded: None,
        };
        for index in 0..REQUEST_CAPACITY {
            handle
                .try_submit(GitOperation::Discover {
                    start: PathBuf::from(format!("/saturated/{index}")),
                })
                .unwrap();
        }
        (handle, PausedGitService { requests: receiver })
    }

    pub fn try_submit(&self, operation: GitOperation) -> Result<GitRequestId> {
        #[cfg(windows)]
        if matches!(
            &operation,
            GitOperation::Mutate {
                mutation: GitMutation::RemoveWorktree { .. },
                ..
            }
        ) {
            return Err(GitError::Unavailable {
                detail: "worktree removal requires a project lease".to_owned(),
            });
        }
        self.try_submit_inner(
            operation,
            #[cfg(windows)]
            None,
        )
    }

    /// The caller retains a clone through native host teardown and history
    /// cleanup. This copy stays in the Git worker until guarded removal and
    /// its subprocess cleanup have returned.
    // The native App teardown coordinator will call this after host cleanup.
    #[cfg(windows)]
    #[allow(dead_code)]
    pub(crate) fn try_submit_worktree_removal(
        &self,
        operation: GitOperation,
        lease: ProjectLease,
    ) -> Result<GitRequestId> {
        let GitOperation::Mutate {
            mutation: GitMutation::RemoveWorktree { plan, .. },
            ..
        } = &operation
        else {
            return Err(GitError::Unavailable {
                detail: "a project lease only authorizes worktree removal".to_owned(),
            });
        };
        if plan.path != lease.project_root() || lease.verify_live_identity().is_err() {
            return Err(GitError::Unavailable {
                detail: "worktree removal lease does not cover the reviewed project".to_owned(),
            });
        }
        self.try_submit_inner(operation, Some(lease))
    }

    fn try_submit_inner(
        &self,
        operation: GitOperation,
        #[cfg(windows)] removal_lease: Option<ProjectLease>,
    ) -> Result<GitRequestId> {
        let id = GitRequestId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancellations
            .lock()
            .map_err(|_| GitError::Unavailable {
                detail: "Git service cancellation table is poisoned".to_owned(),
            })?
            .insert(id, Arc::clone(&cancelled));
        #[cfg(test)]
        if let Some(recorded) = &self.recorded {
            if recorded.send(operation).is_err() {
                if let Ok(mut cancellations) = self.cancellations.lock() {
                    cancellations.remove(&id);
                }
                return Err(GitError::Unavailable {
                    detail: "Git service has stopped".to_owned(),
                });
            }
            return Ok(id);
        }
        let reservation = (self.ordered_with_worktrees
            && !matches!(operation, GitOperation::Discover { .. }))
        .then(|| super::repository_lock::reserve(&operation.repository_key()));
        let request = Request {
            id,
            operation,
            cancelled,
            reservation,
            #[cfg(windows)]
            removal_lease,
        };
        self.requests.try_send(request).map_err(|error| {
            if let Ok(mut cancellations) = self.cancellations.lock() {
                cancellations.remove(&id);
            }
            match error {
                TrySendError::Full(_) => GitError::Failed {
                    command: "Git service".to_owned(),
                    code: None,
                    signal: None,
                    stderr: "request queue is full; retry after current Git work advances"
                        .to_owned(),
                },
                TrySendError::Disconnected(_) => GitError::Unavailable {
                    detail: "Git service has stopped".to_owned(),
                },
            }
        })?;
        Ok(id)
    }

    pub fn cancel(&self, id: GitRequestId) -> bool {
        self.cancellations
            .lock()
            .ok()
            .and_then(|entries| entries.get(&id).cloned())
            .is_some_and(|cancelled| {
                cancelled.store(true, Ordering::Release);
                true
            })
    }
}

pub struct GitService;

impl GitService {
    pub fn spawn(provider: GitCliProvider) -> (GitServiceHandle, mpsc::Receiver<GitServiceEvent>) {
        Self::spawn_worker(provider)
    }

    fn spawn_worker<W: GitServiceWorker>(
        worker: W,
    ) -> (GitServiceHandle, mpsc::Receiver<GitServiceEvent>) {
        let (request_tx, request_rx) = sync_channel(REQUEST_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CAPACITY);
        let cancellations = Arc::new(Mutex::new(HashMap::new()));
        let handle = GitServiceHandle {
            requests: request_tx,
            next_id: Arc::new(AtomicU64::new(1)),
            cancellations: Arc::clone(&cancellations),
            ordered_with_worktrees: worker.uses_repository_process_lock(),
            #[cfg(test)]
            recorded: None,
        };
        std::thread::spawn(move || schedule(worker, request_rx, event_tx, cancellations));
        (handle, event_rx)
    }
}

trait GitServiceWorker: Clone + Send + 'static {
    fn execute(
        &self,
        operation: &GitOperation,
        generation: RepositoryGeneration,
        cancellation: Arc<AtomicBool>,
        #[cfg(windows)] removal_lease: Option<&ProjectLease>,
    ) -> Result<GitResponse>;

    fn uses_repository_process_lock(&self) -> bool {
        false
    }
}

impl GitServiceWorker for GitCliProvider {
    fn execute(
        &self,
        operation: &GitOperation,
        generation: RepositoryGeneration,
        cancellation: Arc<AtomicBool>,
        #[cfg(windows)] removal_lease: Option<&ProjectLease>,
    ) -> Result<GitResponse> {
        execute(
            &self.clone().with_cancellation(cancellation),
            operation,
            generation,
            #[cfg(windows)]
            removal_lease,
        )
    }

    fn uses_repository_process_lock(&self) -> bool {
        true
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum ReadKey {
    Discover(PathBuf),
    Status(PathBuf),
    Staged(PathBuf, PathBuf),
    Diff(PathBuf, DiffScope, Option<PathBuf>),
    FileComparison(PathBuf, DiffScope, PathBuf),
    Branches(PathBuf),
    Worktrees(PathBuf),
    NetworkRoots(PathBuf, super::NetworkScope),
    Network(PathBuf, super::NetworkRequest),
    Log(PathBuf, LogRequest),
    SearchCommits(PathBuf),
    Stashes(PathBuf),
    CommitDetail(PathBuf, String),
    Blame(PathBuf, BlameRequest, BlameSource),
    Refresh(PathBuf, String),
    ReviewChanges(PathBuf, super::ChangesComparison),
}

fn refresh_key(spec: &RefreshSpec) -> String {
    format!(
        "{:?}|{}|{}|{}|{:?}|{}|{}|{:?}|{}|{:?}",
        spec.staged_paths,
        spec.branches,
        spec.stats,
        spec.staged_diff,
        spec.file_diffs,
        spec.worktrees,
        spec.log,
        spec.log_anchors,
        spec.stashes,
        spec.changes
    )
}

struct Request {
    id: GitRequestId,
    operation: GitOperation,
    cancelled: Arc<AtomicBool>,
    reservation: Option<super::repository_lock::RepositoryReservation>,
    #[cfg(windows)]
    removal_lease: Option<ProjectLease>,
}

type Waiter = (GitRequestId, Arc<AtomicBool>);
type Waiters = Arc<Mutex<Vec<Waiter>>>;

struct Job {
    operation: GitOperation,
    repository: PathBuf,
    waiters: Waiters,
    /// Set once every waiter has cancelled, which abandons the subprocess.
    /// Written and read only under `waiters`, so a request joining an
    /// in-flight read can never attach to an execution that is already being
    /// abandoned. Cloned into the worker, which reads it without the lock.
    execution_cancelled: Arc<AtomicBool>,
    read_key: Option<ReadKey>,
    mutation_key: Option<(PathBuf, MutationIdentity)>,
    reservation: Option<super::repository_lock::RepositoryReservation>,
    #[cfg(windows)]
    removal_lease: Option<ProjectLease>,
}

struct Completion {
    repository: PathBuf,
    operation: GitOperation,
    waiters: Waiters,
    read_key: Option<ReadKey>,
    result: Result<GitResponse>,
    mutation: bool,
    mutation_key: Option<(PathBuf, MutationIdentity)>,
    executed: bool,
}

fn schedule<W: GitServiceWorker>(
    worker: W,
    requests: Receiver<Request>,
    events: mpsc::Sender<GitServiceEvent>,
    cancellations: Arc<Mutex<HashMap<GitRequestId, Arc<AtomicBool>>>>,
) {
    let (completion_tx, completion_rx) = channel::<Completion>();
    let mut queues = HashMap::<PathBuf, VecDeque<Job>>::new();
    let mut active_repositories = HashSet::new();
    let mut active_reads = HashMap::<ReadKey, (Waiters, Arc<AtomicBool>)>::new();
    let mut active_mutations = HashSet::<(PathBuf, MutationIdentity)>::new();
    let mut generations = HashMap::<PathBuf, RepositoryGeneration>::new();
    let mut active = 0usize;
    let mut disconnected = false;
    let mut backlog = VecDeque::<Completion>::new();
    loop {
        while let Some(completion) = backlog
            .pop_front()
            .or_else(|| completion_rx.try_recv().ok())
        {
            active = active.saturating_sub(1);
            active_repositories.remove(&completion.repository);
            if let Some(key) = &completion.read_key {
                active_reads.remove(key);
            }
            if let Some(key) = &completion.mutation_key {
                active_mutations.remove(key);
            }
            let waiters = completion
                .waiters
                .lock()
                .map(|waiters| waiters.clone())
                .unwrap_or_default();
            for (position, (id, cancelled)) in waiters.into_iter().enumerate() {
                let cancelled = cancelled.load(Ordering::Acquire);
                let state = if cancelled && completion.mutation && completion.executed {
                    GitServiceState::CompletedWithUncertainState
                } else if cancelled {
                    GitServiceState::Cancelled
                } else if completion.result.is_err()
                    || matches!(
                        completion
                            .result
                            .as_ref()
                            .map(GitResponse::underlying_response),
                        Ok(GitResponse::Mutation {
                            failure: Some(_),
                            ..
                        })
                    )
                {
                    GitServiceState::Failed
                } else {
                    GitServiceState::Completed
                };
                let result = if cancelled && (!completion.mutation || !completion.executed) {
                    Err(GitError::Failed {
                        command: completion.operation.label().to_owned(),
                        code: None,
                        signal: None,
                        stderr: "cancelled; the read result was discarded".to_owned(),
                    })
                } else {
                    completion.result.clone()
                };
                let _ = events.blocking_send(GitServiceEvent::Completed {
                    id,
                    operation: completion.operation.clone(),
                    result: Box::new(result),
                    state,
                    coalesced: position > 0,
                });
                if let Ok(mut entries) = cancellations.lock() {
                    entries.remove(&id);
                }
            }
        }

        while active < MAX_WORKERS {
            let Some(repository) = queues
                .iter()
                .find(|(repository, queue)| {
                    !queue.is_empty() && !active_repositories.contains(*repository)
                })
                .map(|(repository, _)| repository.clone())
            else {
                break;
            };
            let job = queues
                .get_mut(&repository)
                .and_then(VecDeque::pop_front)
                .unwrap();
            let waiters = job
                .waiters
                .lock()
                .map(|waiters| waiters.clone())
                .unwrap_or_default();
            if !waiters.is_empty()
                && waiters
                    .iter()
                    .all(|(_, cancelled)| cancelled.load(Ordering::Acquire))
            {
                for (position, (id, _)) in waiters.into_iter().enumerate() {
                    let _ = events.blocking_send(GitServiceEvent::Completed {
                        id,
                        operation: job.operation.clone(),
                        result: Box::new(Err(GitError::Failed {
                            command: job.operation.label().to_owned(),
                            code: None,
                            signal: None,
                            stderr: "cancelled before the Git operation started".to_owned(),
                        })),
                        state: GitServiceState::Cancelled,
                        coalesced: position > 0,
                    });
                    if let Ok(mut entries) = cancellations.lock() {
                        entries.remove(&id);
                    }
                }
                continue;
            }
            active_repositories.insert(repository.clone());
            active += 1;
            if let Some(key) = &job.read_key {
                active_reads.insert(
                    key.clone(),
                    (
                        Arc::clone(&job.waiters),
                        Arc::clone(&job.execution_cancelled),
                    ),
                );
            }
            let ids = job
                .waiters
                .lock()
                .map(|waiters| waiters.clone())
                .unwrap_or_default();
            for (id, _) in ids {
                let _ = events.blocking_send(GitServiceEvent::Progress(GitServiceProgress {
                    id,
                    operation: job.operation.label(),
                    repository: repository.clone(),
                    state: GitServiceState::Running,
                    started_at: Some(Instant::now()),
                    cancellable: true,
                    mutation: job.operation.is_mutation(),
                }));
            }
            if let Some(key) = &job.mutation_key {
                active_mutations.insert(key.clone());
            }
            let worker = worker.clone();
            let completion_tx = completion_tx.clone();
            let generation = *generations.entry(repository.clone()).or_default();
            if matches!(job.operation, GitOperation::Mutate { .. }) {
                let next = RepositoryGeneration(generation.0.saturating_add(1));
                generations.insert(repository.clone(), next);
            }
            let generation = generations[&repository];
            std::thread::spawn(move || {
                let mutation = matches!(job.operation, GitOperation::Mutate { .. });
                let execution_cancelled = Arc::clone(&job.execution_cancelled);
                let monitor_cancelled = Arc::clone(&job.execution_cancelled);
                let monitor_waiters = Arc::clone(&job.waiters);
                let monitor_done = Arc::new(AtomicBool::new(false));
                let done = Arc::clone(&monitor_done);
                let monitor = std::thread::spawn(move || {
                    while !done.load(Ordering::Acquire) {
                        // Publishing the decision under the waiters lock makes
                        // it mutually exclusive with a request joining this
                        // read, so a newly attached waiter is either seen here
                        // (and keeps the work alive) or sees the cancellation
                        // and starts its own job instead.
                        let waiters = monitor_waiters
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        let all_cancelled = !waiters.is_empty()
                            && waiters.iter().all(|(_, flag)| flag.load(Ordering::Acquire));
                        if all_cancelled {
                            monitor_cancelled.store(true, Ordering::Release);
                        }
                        drop(waiters);
                        if all_cancelled {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                });
                let (result, executed) = if let Some(reservation) = job.reservation {
                    match reservation.acquire(Some(&execution_cancelled)) {
                        Some(_guard) => (
                            worker.execute(
                                &job.operation,
                                generation,
                                execution_cancelled,
                                #[cfg(windows)]
                                job.removal_lease.as_ref(),
                            ),
                            true,
                        ),
                        None => (
                            Err(GitError::Cancelled {
                                command: job.operation.label().to_owned(),
                            }),
                            false,
                        ),
                    }
                } else {
                    (
                        worker.execute(
                            &job.operation,
                            generation,
                            execution_cancelled,
                            #[cfg(windows)]
                            job.removal_lease.as_ref(),
                        ),
                        true,
                    )
                };
                monitor_done.store(true, Ordering::Release);
                let _ = monitor.join();
                let _ = completion_tx.send(Completion {
                    repository: job.repository,
                    operation: job.operation,
                    waiters: job.waiters,
                    read_key: job.read_key,
                    result,
                    mutation,
                    mutation_key: job.mutation_key,
                    executed,
                });
            });
        }

        // Wait for the next thing to do without spinning. Each state has
        // exactly one channel worth blocking on: no worker can report a
        // completion while none is active, and no request can arrive once
        // every handle has been dropped. Only the overlap needs a poll, and
        // that lasts no longer than the Git work itself.
        let next = if disconnected {
            if active == 0 {
                break;
            }
            // The request channel is closed, so `recv_timeout` on it would
            // return `Disconnected` immediately and spin a core until the
            // in-flight work finished. Wait on completions instead.
            backlog.extend(completion_rx.recv_timeout(ACTIVE_POLL_INTERVAL).ok());
            None
        } else if active == 0 {
            // The start pass above leaves every queue empty whenever nothing
            // is active, so a request is the only event that can arrive.
            match requests.recv() {
                Ok(request) => Some(request),
                Err(_) => {
                    disconnected = true;
                    None
                }
            }
        } else {
            match requests.recv_timeout(ACTIVE_POLL_INTERVAL) {
                Ok(request) => Some(request),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    None
                }
            }
        };
        if let Some(request) = next {
            let repository = request.operation.repository_key();
            let _ = events.blocking_send(GitServiceEvent::Progress(GitServiceProgress {
                id: request.id,
                operation: request.operation.label(),
                repository: repository.clone(),
                state: GitServiceState::Queued,
                // This clock also drives the generic indeterminate status
                // animation while a mutation waits behind earlier work.
                started_at: Some(Instant::now()),
                cancellable: true,
                mutation: request.operation.is_mutation(),
            }));
            let read_key = request.operation.read_key();
            let mutation_key = match &request.operation {
                GitOperation::Mutate {
                    repository,
                    mutation,
                    ..
                } => mutation
                    .duplicate_identity()
                    .map(|identity| (repository.common_dir().to_path_buf(), identity)),
                _ => None,
            };
            if mutation_key.as_ref().is_some_and(|key| {
                active_mutations.contains(key)
                    || queues
                        .values()
                        .flat_map(|queue| queue.iter())
                        .any(|job| job.mutation_key.as_ref() == Some(key))
            }) {
                let error = GitError::Failed {
                    command: request.operation.label().to_owned(),
                    code: None,
                    signal: None,
                    stderr: "an equivalent mutation is already queued or running".to_owned(),
                };
                let _ = events.blocking_send(GitServiceEvent::Completed {
                    id: request.id,
                    operation: request.operation,
                    result: Box::new(Err(error)),
                    state: GitServiceState::Failed,
                    coalesced: true,
                });
                if let Ok(mut entries) = cancellations.lock() {
                    entries.remove(&request.id);
                }
                continue;
            }
            if let Some(key) = &read_key
                    // A queued mutation or reconciliation separates the
                    // active read from this request's repository state.
                    && queues.get(&repository).is_none_or(|queue| {
                        queue.iter().all(|job| job.read_key.is_some())
                    })
                    && let Some((waiters, execution_cancelled)) = active_reads.get(key)
                    && let Ok(mut waiters) = waiters.lock()
                    // Reading the flag under the same lock the monitor takes
                    // to set it keeps this from attaching to an execution that
                    // is already being abandoned, which would report someone
                    // else's cancellation as this request's failure.
                    && !execution_cancelled.load(Ordering::Acquire)
            {
                waiters.push((request.id, request.cancelled));
                continue;
            }
            if let Some(key) = &read_key
                && let Some(waiters) = queues.get(&repository).and_then(|queue| {
                    // Equivalent reads share work only within the final
                    // read-only segment, after the most recent barrier.
                    queue
                        .iter()
                        .rev()
                        .take_while(|job| job.read_key.is_some())
                        .find_map(|job| {
                            (job.read_key.as_ref() == Some(key)).then(|| Arc::clone(&job.waiters))
                        })
                })
            {
                if let Ok(mut waiters) = waiters.lock() {
                    waiters.push((request.id, request.cancelled));
                }
                continue;
            }
            queues
                .entry(repository.clone())
                .or_default()
                .push_back(Job {
                    operation: request.operation,
                    repository,
                    waiters: Arc::new(Mutex::new(vec![(request.id, request.cancelled)])),
                    execution_cancelled: Arc::new(AtomicBool::new(false)),
                    read_key,
                    mutation_key,
                    reservation: request.reservation,
                    #[cfg(windows)]
                    removal_lease: request.removal_lease,
                });
        }
    }
}

fn execute(
    provider: &dyn GitProvider,
    operation: &GitOperation,
    generation: RepositoryGeneration,
    #[cfg(windows)] removal_lease: Option<&ProjectLease>,
) -> Result<GitResponse> {
    #[cfg(windows)]
    if let GitOperation::Mutate {
        mutation: GitMutation::RemoveWorktree { plan, .. },
        ..
    } = operation
    {
        let Some(lease) = removal_lease else {
            return Err(GitError::Unavailable {
                detail: "worktree removal requires a project lease".to_owned(),
            });
        };
        if plan.path != lease.project_root() || lease.verify_live_identity().is_err() {
            return Err(GitError::Unavailable {
                detail: "worktree removal lease lost its project identity".to_owned(),
            });
        }
    }
    match operation {
        GitOperation::ConflictSides { repository, entry } => provider
            .conflict_sides(repository, entry)
            .map(|sides| GitResponse::ConflictSides {
                entry: entry.as_ref().clone(),
                sides,
            }),
        GitOperation::PrepareMerge {
            repository,
            source,
            guard,
        } => provider
            .prepare_merge(repository, source, guard.clone())
            .map(Box::new)
            .map(GitResponse::PreparedMerge),
        GitOperation::Conflicts { repository } => {
            provider.conflicts(repository).map(GitResponse::Conflicts)
        }
        GitOperation::PrepareResolution {
            repository,
            path,
            choice,
            guard,
        } => provider
            .prepare_resolution(repository, path, *choice, guard.clone())
            .map(Box::new)
            .map(GitResponse::PreparedResolution),
        GitOperation::PrepareMergeCompletion { repository, guard } => provider
            .prepare_merge_completion(repository, guard.clone())
            .map(Box::new)
            .map(GitResponse::PreparedMergeCompletion),
        GitOperation::CompareRevisions { repository, target } => provider
            .compare_revisions(repository, target)
            .map(GitResponse::RevisionComparison),
        GitOperation::RevisionFile {
            repository,
            comparison,
            file,
            split,
        } => provider
            .revision_file(repository, comparison, file, *split)
            .map(GitResponse::RevisionFile),
        // A failure is something to show in place of the diff.
        GitOperation::ReviewBase {
            repository,
            path,
            source,
            against_file,
            limit,
        } => Ok(GitResponse::ReviewBase(
            provider
                .review_base(repository, path, source, *against_file, *limit)
                .unwrap_or_else(|error| super::ReviewBase::Unreadable(error.to_string())),
        )),
        GitOperation::ReviewChoices { repository } => provider
            .comparison_choices(repository)
            .map(GitResponse::ReviewChoices),
        GitOperation::ReviewSnapshot { repository } => provider
            .snapshot_working_tree(repository)
            .map(GitResponse::ReviewSnapshot),
        // A worktree that is gone or can't be read is a reason to show.
        GitOperation::ReviewChanges {
            repository,
            comparison,
        } => Ok(GitResponse::ReviewChanges(review_changes(
            provider, repository, comparison,
        ))),
        GitOperation::Discover { start } => provider.discover(start).map(GitResponse::Discovered),
        GitOperation::Status { repository } => provider.status(repository).map(GitResponse::Status),
        GitOperation::StagedContent { repository, path } => provider
            .staged_content(repository, path)
            .map(|content| GitResponse::StagedContent {
                path: path.clone(),
                content,
            }),
        GitOperation::StagedContents { repository, paths } => Ok(GitResponse::StagedContents(
            paths
                .iter()
                .filter_map(|path| {
                    provider
                        .staged_content(repository, path)
                        .ok()
                        .map(|content| (path.clone(), content))
                })
                .collect(),
        )),
        GitOperation::Diff {
            repository,
            scope,
            path,
        } => provider
            .diff(repository, *scope, path.as_deref())
            .map(|text| GitResponse::Diff {
                scope: *scope,
                path: path.clone(),
                text,
            }),
        GitOperation::FileComparison {
            repository,
            scope,
            path,
        } => provider
            .file_comparison(repository, *scope, path)
            .map(|comparison| GitResponse::FileComparison {
                scope: *scope,
                path: path.clone(),
                comparison,
            }),
        GitOperation::Branches { repository } => {
            provider.branch_list(repository).map(GitResponse::Branches)
        }
        GitOperation::Worktrees { repository } => {
            provider.worktrees(repository).map(GitResponse::Worktrees)
        }
        GitOperation::PrepareBranchDeletion {
            repository,
            branch,
            cascade_checkout,
        } => match cascade_checkout {
            Some(checkout) => {
                provider.prepare_branch_deletion_through(repository, branch, checkout)
            }
            None => provider.prepare_branch_deletion(repository, branch),
        }
        .map(GitResponse::PreparedBranchDeletion),
        GitOperation::PrepareWorktreeRemoval { repository, path } => provider
            .prepare_worktree_removal(repository, path)
            .map(GitResponse::PreparedWorktreeRemoval),
        GitOperation::NetworkRoots { repository, scope } => provider
            .network_roots(repository, scope)
            .map(|snapshot| GitResponse::NetworkRoots {
                scope: scope.clone(),
                snapshot,
            }),
        GitOperation::Network {
            repository,
            request,
        } => provider
            .network_page(repository, request)
            .map(|page| GitResponse::Network {
                request: request.clone(),
                page,
            }),
        GitOperation::Log {
            repository,
            request,
        } => provider
            .log_page(repository, request)
            .map(|page| GitResponse::Log {
                request: request.clone(),
                page,
            }),
        GitOperation::SearchCommits { repository } => provider
            .search_commits(repository)
            .map(GitResponse::SearchCommits),
        GitOperation::Stashes { repository } => {
            provider.stashes(repository).map(GitResponse::Stashes)
        }
        GitOperation::PreparePartial {
            repository,
            selection,
        } => provider
            .prepare_partial(repository, selection)
            .map(|request| GitResponse::PreparedPartial(Box::new(request))),
        GitOperation::CommitDetail { repository, oid } => provider
            .commit_detail(repository, oid)
            .map(GitResponse::CommitDetail),
        GitOperation::Blame {
            repository,
            request,
            source,
        } => provider
            .blame(repository, request)
            .map(|lines| GitResponse::Blame {
                source: source.clone(),
                lines,
            }),
        GitOperation::Refresh { repository, spec }
        | GitOperation::Reconcile { repository, spec } => {
            refresh(provider, repository, spec, generation)
                .map(Box::new)
                .map(GitResponse::Snapshot)
        }
        GitOperation::Mutate {
            repository,
            mutation,
            refresh: spec,
        } => {
            let mut applied_paths = Vec::new();
            let outcome: Result<Option<String>> = match mutation {
                GitMutation::Merge(plan) => match provider.apply_merge(repository, plan) {
                    Ok(applied) => {
                        let summary = Some(
                            match applied.outcome {
                                super::MergeApplied::AlreadyContained => "Already up to date",
                                super::MergeApplied::FastForward => "Fast-forward complete",
                                super::MergeApplied::PendingCommit => "Merge ready to commit",
                                super::MergeApplied::Conflicted => {
                                    "Merge needs conflict resolution"
                                }
                            }
                            .into(),
                        );
                        let response = mutation_response(
                            provider,
                            repository,
                            mutation,
                            spec,
                            generation,
                            MutationResultParts {
                                applied_paths,
                                summary,
                                failure: None,
                            },
                        );
                        return Ok(GitResponse::Merged {
                            applied,
                            response: Box::new(response),
                        });
                    }
                    Err(error) => Err(error),
                },
                GitMutation::ResolveConflict(plan) => {
                    provider.resolve_conflict(repository, plan).map(|_| None)
                }
                GitMutation::CommitMerge { plan, message } => {
                    provider.commit_merge(repository, plan, message).map(Some)
                }
                GitMutation::AbortMerge(plan) => provider.abort_merge(repository, plan).map(Some),
                GitMutation::Stage(paths) => {
                    mutate_paths(provider, repository, paths, true, &mut applied_paths)
                }
                GitMutation::Unstage(paths) => {
                    mutate_paths(provider, repository, paths, false, &mut applied_paths)
                }
                GitMutation::Discard(paths) => {
                    for path in paths {
                        match provider.discard(repository, path) {
                            Ok(()) => applied_paths.push(path.clone()),
                            Err(error) => {
                                return Ok(mutation_response(
                                    provider,
                                    repository,
                                    mutation,
                                    spec,
                                    generation,
                                    MutationResultParts {
                                        applied_paths,
                                        summary: None,
                                        failure: Some(error),
                                    },
                                ));
                            }
                        }
                    }
                    Ok(None)
                }
                GitMutation::Checkout { branch } => {
                    provider.checkout_branch(repository, branch).map(|()| None)
                }
                GitMutation::CreateBranch { branch, start } => provider
                    .create_branch(repository, branch, start)
                    .map(|()| None),
                GitMutation::CreateTrackingBranch { branch, upstream } => provider
                    .create_tracking_branch(repository, branch, upstream)
                    .map(|()| None),
                GitMutation::DeleteBranch {
                    plan,
                    authorization,
                } => provider
                    .delete_branch_guarded(repository, plan, *authorization)
                    .map(|()| None),
                GitMutation::Commit { message } => provider.commit(repository, message).map(Some),
                GitMutation::FetchBranch(target) => {
                    provider.fetch_branch(repository, target).map(Some)
                }
                GitMutation::Pull => provider.pull(repository).map(Some),
                GitMutation::RebaseOntoUpstream => {
                    provider.rebase_onto_upstream(repository).map(Some)
                }
                GitMutation::Push { branch } => provider.push(repository, branch).map(Some),
                GitMutation::CreateWorktree(request) => {
                    provider.create_worktree(repository, request).map(|()| None)
                }
                GitMutation::RemoveWorktree {
                    plan,
                    authorization,
                } => provider
                    .remove_worktree_guarded(repository, plan, *authorization)
                    .map(|()| None),
                GitMutation::Stash(request) => provider.mutate_stash(repository, request).map(Some),
                GitMutation::PartialStage(request) => {
                    provider.apply_partial(repository, request).map(|()| {
                        applied_paths.push(request.path.clone());
                        None
                    })
                }
            };
            let (summary, failure) = match outcome {
                Ok(summary) => (summary, None),
                Err(error) => (None, Some(error)),
            };
            Ok(mutation_response(
                provider,
                repository,
                mutation,
                spec,
                generation,
                MutationResultParts {
                    applied_paths,
                    summary,
                    failure,
                },
            ))
        }
    }
}

fn mutate_paths(
    provider: &dyn GitProvider,
    repository: &Repository,
    paths: &[PathBuf],
    stage: bool,
    applied: &mut Vec<PathBuf>,
) -> Result<Option<String>> {
    for path in paths {
        let result = if stage {
            provider.stage(repository, path)
        } else {
            provider.unstage(repository, path)
        };
        result?;
        applied.push(path.clone());
    }
    Ok(None)
}

struct MutationResultParts {
    applied_paths: Vec<PathBuf>,
    summary: Option<String>,
    failure: Option<GitError>,
}

fn mutation_response(
    provider: &dyn GitProvider,
    repository: &Repository,
    mutation: &GitMutation,
    spec: &RefreshSpec,
    generation: RepositoryGeneration,
    result: MutationResultParts,
) -> GitResponse {
    GitResponse::Mutation {
        mutation: mutation.clone(),
        applied_paths: result.applied_paths,
        summary: result.summary,
        failure: result.failure,
        snapshot: Box::new(refresh(provider, repository, spec, generation)),
    }
}

/// The files that differ in one worktree, from one status of it and the
/// commits that the comparison means now.
fn review_changes(
    provider: &dyn GitProvider,
    repository: &Repository,
    comparison: &super::ChangesComparison,
) -> Result<super::ChangeSet> {
    let status = provider.status(repository)?;
    let head = if matches!(status.head, super::Head::Unborn(_)) {
        None
    } else {
        provider.head_oid(repository)?
    };
    let sides = provider.resolve_comparison(repository, comparison, head.as_deref())?;
    provider.change_set(repository, &status, &sides)
}

fn refresh(
    provider: &dyn GitProvider,
    repository: &Repository,
    spec: &RefreshSpec,
    generation: RepositoryGeneration,
) -> Result<RepositorySnapshot> {
    let started_at = Instant::now();
    let status = provider.status(repository)?;
    let stats = if spec.stats {
        // Counts decorate an otherwise complete status. A provider that
        // cannot produce them must not make the repository snapshot itself
        // fail, or opening the changed-file list would also stop branch,
        // gutter, and diff reconciliation.
        provider
            .status_stats(repository, &status)
            .unwrap_or_default()
    } else {
        StatusStats::default()
    };
    let head_oid = if matches!(status.head, super::Head::Unborn(_)) {
        None
    } else {
        provider.head_oid(repository)?
    };
    let staged = spec
        .staged_paths
        .iter()
        .map(|path| {
            provider
                .staged_content(repository, path)
                .map(|content| (path.clone(), content))
        })
        .collect::<Result<Vec<_>>>()?;
    let branches = spec
        .branches
        .then(|| provider.branch_list(repository))
        .transpose()?;
    let staged_diff = spec
        .staged_diff
        .then(|| provider.diff(repository, DiffScope::Staged, None))
        .transpose()?;
    let file_diffs = spec
        .file_diffs
        .iter()
        .map(|(path, scope)| {
            provider
                .diff(repository, *scope, Some(path))
                .map(|text| (path.clone(), *scope, text))
        })
        .collect::<Result<Vec<_>>>()?;
    let worktrees = spec
        .worktrees
        .then(|| provider.worktrees(repository))
        .transpose()?;
    let log = spec
        .log
        .then(|| provider.log_page(repository, &LogRequest::default()))
        .transpose()?;
    let reachable_log_anchors = if spec.log {
        spec.log_anchors
            .iter()
            .map(|oid| {
                provider
                    .history_contains(repository, oid)
                    .map(|present| (oid, present))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, present)| *present)
            .map(|(oid, _)| oid.clone())
            .collect()
    } else {
        Vec::new()
    };
    let stashes = spec
        .stashes
        .then(|| provider.stashes(repository))
        .transpose()?;
    // The commits are looked up here and not by whoever asked, because a
    // branch can move between two refreshes.
    let changes = spec.changes.as_ref().map(|comparison| {
        let sides = provider.resolve_comparison(repository, comparison, head_oid.as_deref())?;
        provider.change_set(repository, &status, &sides)
    });
    Ok(RepositorySnapshot {
        repository: repository.clone(),
        generation,
        started_at,
        requested: spec.clone(),
        status,
        stats,
        head_oid,
        staged,
        branches,
        staged_diff,
        file_diffs,
        worktrees,
        log,
        requested_log_anchors: spec.log_anchors.clone(),
        reachable_log_anchors,
        stashes,
        changes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{Divergence, Head, MemoryGitProvider};
    use std::{
        sync::mpsc::{self as std_mpsc, RecvTimeoutError},
        time::Duration,
    };

    #[derive(Clone)]
    struct ControlledWorker {
        started: std_mpsc::Sender<&'static str>,
        release: Arc<AtomicBool>,
        calls: Arc<AtomicU64>,
        mutation_failure: bool,
        ordered_with_worktrees: bool,
        /// Keeps a cancelled job running so tests can observe the window
        /// between the monitor abandoning the work and the scheduler
        /// retiring it.
        ignore_cancellation: bool,
    }

    impl GitServiceWorker for ControlledWorker {
        fn execute(
            &self,
            operation: &GitOperation,
            generation: RepositoryGeneration,
            cancellation: Arc<AtomicBool>,
            #[cfg(windows)] _removal_lease: Option<&ProjectLease>,
        ) -> Result<GitResponse> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.started.send(operation.label()).unwrap();
            while !self.release.load(Ordering::Acquire)
                && (self.ignore_cancellation || !cancellation.load(Ordering::Acquire))
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            if !self.ignore_cancellation && cancellation.load(Ordering::Acquire) {
                return Err(GitError::Cancelled {
                    command: operation.label().to_owned(),
                });
            }
            let status = RepositoryStatus {
                head: Head::Branch("main".to_owned()),
                upstream: None,
                divergence: Divergence::default(),
                files: Vec::new(),
            };
            Ok(match operation {
                GitOperation::Status { .. } => GitResponse::Status(status),
                GitOperation::Log { request, .. } => GitResponse::Log {
                    request: request.clone(),
                    page: LogPage {
                        commits: Vec::new(),
                        next: None,
                        total_pages: 1,
                    },
                },
                GitOperation::Refresh { repository, spec }
                | GitOperation::Reconcile { repository, spec } => {
                    GitResponse::Snapshot(Box::new(RepositorySnapshot {
                        repository: repository.clone(),
                        generation,
                        started_at: Instant::now(),
                        requested: spec.clone(),
                        status,
                        stats: StatusStats::default(),
                        head_oid: Some("head".to_owned()),
                        staged: Vec::new(),
                        branches: None,
                        staged_diff: None,
                        file_diffs: Vec::new(),
                        worktrees: None,
                        log: None,
                        requested_log_anchors: Vec::new(),
                        reachable_log_anchors: Vec::new(),
                        stashes: None,
                        changes: None,
                    }))
                }
                GitOperation::Mutate {
                    repository,
                    mutation,
                    refresh,
                } => GitResponse::Mutation {
                    mutation: mutation.clone(),
                    applied_paths: Vec::new(),
                    summary: None,
                    failure: self.mutation_failure.then(|| GitError::Failed {
                        command: mutation.label().to_owned(),
                        code: Some(1),
                        signal: None,
                        stderr: "mutation refused".to_owned(),
                    }),
                    snapshot: Box::new(Ok(RepositorySnapshot {
                        repository: repository.clone(),
                        generation,
                        started_at: Instant::now(),
                        requested: refresh.clone(),
                        status,
                        stats: StatusStats::default(),
                        head_oid: Some("head".to_owned()),
                        staged: Vec::new(),
                        branches: None,
                        staged_diff: None,
                        file_diffs: Vec::new(),
                        worktrees: None,
                        log: None,
                        requested_log_anchors: Vec::new(),
                        reachable_log_anchors: Vec::new(),
                        stashes: None,
                        changes: None,
                    })),
                },
                _ => panic!("unexpected operation in controlled worker"),
            })
        }

        fn uses_repository_process_lock(&self) -> bool {
            self.ordered_with_worktrees
        }
    }

    fn worker() -> (
        ControlledWorker,
        std_mpsc::Receiver<&'static str>,
        Arc<AtomicBool>,
        Arc<AtomicU64>,
    ) {
        let (started, receiver) = std_mpsc::channel();
        let release = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(AtomicU64::new(0));
        (
            ControlledWorker {
                started,
                release: Arc::clone(&release),
                calls: Arc::clone(&calls),
                mutation_failure: false,
                ordered_with_worktrees: false,
                ignore_cancellation: false,
            },
            receiver,
            release,
            calls,
        )
    }

    #[cfg(windows)]
    fn worktree_removal(path: PathBuf) -> GitOperation {
        GitOperation::Mutate {
            repository: Repository::new(path.clone()),
            mutation: GitMutation::RemoveWorktree {
                plan: Box::new(WorktreeRemovalPlan {
                    path,
                    head: None,
                    branch: None,
                    upstream: None,
                    detached_retained: true,
                    required_authorization: DeletionAuthorization::Enter,
                }),
                authorization: DeletionAuthorization::Enter,
            },
            refresh: RefreshSpec::default(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn worktree_removal_lease_stays_with_worker_through_cancellation() {
        let root = crate::test_support::TestRuntimeRoot::new("git-worker-lease").unwrap();
        let project = root.path().join("project");
        let inventory = root.create_private_dir("inventory").unwrap();
        std::fs::create_dir(&project).unwrap();
        let lease = ProjectLease::acquire(&project, &inventory).unwrap();
        let project = lease.project_root().to_owned();
        let (worker, started, _release, _) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);

        assert!(
            handle
                .try_submit(worktree_removal(project.clone()))
                .is_err()
        );
        assert!(
            handle
                .try_submit_worktree_removal(
                    GitOperation::Status {
                        repository: Repository::new(&project),
                    },
                    lease.clone(),
                )
                .is_err()
        );
        assert!(
            handle
                .try_submit_worktree_removal(
                    worktree_removal(root.path().join("other")),
                    lease.clone()
                )
                .is_err()
        );

        let id = handle
            .try_submit_worktree_removal(worktree_removal(project.clone()), lease.clone())
            .unwrap();
        drop(lease);
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(ProjectLease::acquire(&project, &inventory).is_err());
        assert!(handle.cancel(id));
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                id: completed_id,
                state: GitServiceState::CompletedWithUncertainState,
                ..
            } if completed_id == id
        ));
        let deadline = Instant::now() + Duration::from_secs(1);
        while ProjectLease::acquire(&project, &inventory).is_err() {
            assert!(
                Instant::now() < deadline,
                "worker kept the project lease after completion"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn mutation(repository: &Repository, path: &str) -> GitOperation {
        GitOperation::Mutate {
            repository: repository.clone(),
            mutation: GitMutation::Stage(vec![repository.workdir().join(path)]),
            refresh: RefreshSpec::default(),
        }
    }

    fn completed(receiver: &mut mpsc::Receiver<GitServiceEvent>) -> GitServiceEvent {
        loop {
            let event = receiver.blocking_recv().expect("service stopped early");
            if matches!(event, GitServiceEvent::Completed { .. }) {
                return event;
            }
        }
    }

    /// Read-ahead for files nobody is looking at is best effort: a file that
    /// cannot be read is left out of the answer rather than failing it.
    #[test]
    fn a_batch_staged_read_leaves_out_what_it_cannot_read() {
        let repository = Repository::new("/repository");
        let provider = MemoryGitProvider::new(repository.clone()).with_staged("a.txt", "base\n");
        let readable = PathBuf::from("/repository/a.txt");
        let response = execute(
            &provider,
            &GitOperation::StagedContents {
                repository,
                paths: vec![readable.clone(), PathBuf::from("/elsewhere/b.txt")],
            },
            RepositoryGeneration::default(),
            #[cfg(windows)]
            None,
        )
        .unwrap();
        let GitResponse::StagedContents(contents) = response else {
            panic!("unexpected response: {response:?}");
        };
        assert_eq!(
            contents
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<_>>(),
            [readable]
        );
    }

    #[test]
    fn unavailable_line_counts_do_not_fail_a_repository_snapshot() {
        let repository = Repository::new("/repository");
        let provider = MemoryGitProvider::new(repository.clone()).refusing_stats();

        let snapshot = refresh(
            &provider,
            &repository,
            &RefreshSpec {
                stats: true,
                ..RefreshSpec::default()
            },
            RepositoryGeneration::default(),
        )
        .unwrap();

        assert!(snapshot.stats.is_empty());
        assert_eq!(snapshot.status.head, Head::Branch("main".to_owned()));
    }

    fn comparing(comparison: crate::git::ChangesComparison) -> RefreshSpec {
        RefreshSpec {
            changes: Some(comparison),
            ..RefreshSpec::default()
        }
    }

    #[test]
    fn a_refresh_for_one_comparison_does_not_stand_for_another() {
        let nothing = RefreshSpec::default();
        let uncommitted = comparing(crate::git::ChangesComparison::Uncommitted);
        let staged = comparing(crate::git::ChangesComparison::Staged);
        assert!(uncommitted.covers(&nothing));
        assert!(uncommitted.covers(&uncommitted));
        assert!(!uncommitted.covers(&staged));
        assert!(!nothing.covers(&staged));
        assert_ne!(refresh_key(&uncommitted), refresh_key(&staged));

        // Of two requests that are read as one, the newer choice is read.
        let mut merged = uncommitted;
        merged.merge(&staged);
        assert_eq!(merged, staged);
        merged.merge(&nothing);
        assert_eq!(merged, staged);
    }

    #[test]
    fn a_comparison_that_cannot_be_made_does_not_fail_the_refresh() {
        let repository = Repository::new("/repository");
        let provider = MemoryGitProvider::new(repository.clone());
        let branch = "refs/heads/main".to_owned();
        let spec = comparing(crate::git::ChangesComparison::SinceBranch(branch));

        let generation = RepositoryGeneration::default();
        let snapshot = refresh(&provider, &repository, &spec, generation).unwrap();

        assert!(matches!(
            snapshot.changes,
            Some(Err(GitError::Unavailable { .. }))
        ));
        assert_eq!(snapshot.requested, spec);
        assert_eq!(snapshot.status.head, Head::Branch("main".to_owned()));
    }

    #[test]
    fn a_snapshot_of_the_working_tree_is_a_write_that_no_read_sees() {
        let repository = Repository::new("/repository");
        let operation = GitOperation::ReviewSnapshot {
            repository: repository.clone(),
        };
        // It changes nothing that a read reports, so no refresh follows and
        // the generation stays. It writes, so it is never joined with
        // another request.
        assert!(!operation.is_mutation());
        assert_eq!(operation.read_key(), None);
        assert!(!operation.refreshes_ambient_snapshot());
        assert_eq!(operation.label(), SNAPSHOT_LABEL);
        assert_eq!(operation.repository(), Some(&repository));

        let taken = crate::git::WorkingTreeSnapshot {
            tree: "1".repeat(40),
            head: None,
            omitted: crate::git::SnapshotOmissions::default(),
        };
        let provider = MemoryGitProvider::new(repository).with_snapshot(Ok(taken.clone()));
        let generation = RepositoryGeneration::default();
        let execute = |provider: &MemoryGitProvider| {
            execute(
                provider,
                &operation,
                generation,
                #[cfg(windows)]
                None,
            )
        };
        assert!(matches!(
            execute(&provider),
            Ok(GitResponse::ReviewSnapshot(answer)) if answer == taken
        ));
        // The provider had one answer.
        assert!(execute(&provider).is_err());
    }

    #[test]
    fn the_changes_of_a_reviewed_worktree_are_a_read_of_their_own() {
        let worktree = Repository::with_common_dir("/elsewhere/feature", "/repository/.git");
        let comparison = crate::git::ChangesComparison::SinceBranch("refs/heads/main".into());
        let operation = GitOperation::ReviewChanges {
            repository: worktree.clone(),
            comparison: comparison.clone(),
        };
        // It reads one worktree and is no state of the project, so a failure
        // leaves no snapshot stale and nothing follows it.
        assert!(!operation.is_mutation());
        assert!(!operation.refreshes_ambient_snapshot());
        assert_ne!(operation.label(), "refresh repository");
        assert_eq!(operation.repository(), Some(&worktree));
        // It waits in the queue of its repository, with the other worktrees.
        assert_eq!(operation.target(), PathBuf::from("/repository/.git"));
        // Two requests for the same worktree and comparison share one read.
        assert_eq!(operation.read_key(), operation.clone().read_key());
        let other = GitOperation::ReviewChanges {
            repository: Repository::with_common_dir("/elsewhere/other", "/repository/.git"),
            comparison,
        };
        assert_ne!(operation.read_key(), other.read_key());
        let uncommitted = GitOperation::ReviewChanges {
            repository: worktree.clone(),
            comparison: crate::git::ChangesComparison::Uncommitted,
        };
        assert_ne!(operation.read_key(), uncommitted.read_key());

        // Why the changes can't be read is the answer, not a failed request.
        let provider = MemoryGitProvider::new(Repository::new("/repository"));
        let answer = execute(
            &provider,
            &uncommitted,
            RepositoryGeneration::default(),
            #[cfg(windows)]
            None,
        );
        assert!(matches!(answer, Ok(GitResponse::ReviewChanges(Err(_)))));
    }

    #[test]
    fn recording_fixture_publishes_requests_before_submission_returns() {
        let (handle, recorded) = GitServiceHandle::recording_for_test();
        for index in 0..128 {
            let start = PathBuf::from(format!("/recorded/{index}"));
            let id = handle
                .try_submit(GitOperation::Discover {
                    start: start.clone(),
                })
                .unwrap();
            assert_eq!(id.get(), index + 1);
            assert!(
                matches!(recorded.try_recv().unwrap(), GitOperation::Discover { start: actual } if actual == start)
            );
            assert!(recorded.try_recv().is_err());
        }
        drop(recorded);
        assert!(
            handle
                .try_submit(GitOperation::Discover {
                    start: "/closed".into()
                })
                .is_err()
        );
        assert_eq!(handle.cancellations.lock().unwrap().len(), 128);
    }

    #[test]
    fn request_identities_are_monotonic_and_queue_is_bounded() {
        let (requests, _receiver) = sync_channel(1);
        let handle = GitServiceHandle {
            requests,
            next_id: Arc::new(AtomicU64::new(1)),
            cancellations: Arc::new(Mutex::new(HashMap::new())),
            ordered_with_worktrees: false,
            recorded: None,
        };
        let first = handle
            .try_submit(GitOperation::Discover {
                start: "/one".into(),
            })
            .unwrap();
        assert!(
            handle
                .try_submit(GitOperation::Discover {
                    start: "/two".into()
                })
                .is_err()
        );
        assert_eq!(first.get(), 1);
    }

    #[test]
    fn a_request_never_coalesces_onto_an_abandoned_read() {
        // The only waiter on an in-flight read cancels, which abandons the
        // subprocess. A request arriving afterwards must get its own run
        // rather than inheriting someone else's cancellation as a failure.
        // The worker ignores cancellation so the read is still registered as
        // active when the second request arrives, which is the racing window.
        let (mut worker, started, release, calls) = worker();
        worker.ignore_cancellation = true;
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::with_common_dir("/one", "/shared/.git");
        let operation = GitOperation::Status {
            repository: repository.clone(),
        };

        let first = handle.try_submit(operation.clone()).unwrap();
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "refresh status"
        );
        handle.cancel(first);
        // Let the monitor observe the cancellation while the job still runs.
        std::thread::sleep(Duration::from_millis(50));

        handle.try_submit(operation).unwrap();
        release.store(true, Ordering::Release);
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::Cancelled,
                ..
            }
        ));
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "refresh status"
        );
        let event = completed(&mut events);
        assert!(
            matches!(
                &event,
                GitServiceEvent::Completed {
                    state: GitServiceState::Completed,
                    coalesced: false,
                    ..
                }
            ),
            "{event:?}"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 2, "the read was not re-run");
    }

    #[test]
    fn an_idle_scheduler_blocks_but_still_wakes_for_a_later_request() {
        // With nothing active the scheduler blocks on the request channel
        // instead of polling it, so a request arriving after a long quiet
        // period must still wake it.
        let (worker, started, release, calls) = worker();
        release.store(true, Ordering::Release);
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::with_common_dir("/one", "/shared/.git");

        handle.try_submit(mutation(&repository, "a")).unwrap();
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "stage"
        );
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::Completed,
                ..
            }
        ));

        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(calls.load(Ordering::Relaxed), 1, "idle scheduler ran work");

        handle.try_submit(mutation(&repository, "b")).unwrap();
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "stage"
        );
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::Completed,
                ..
            }
        ));
    }

    #[test]
    fn dropping_the_last_handle_stops_the_scheduler_after_in_flight_work() {
        // A closed request channel reports `Disconnected` immediately, so the
        // scheduler must wait on completions rather than re-polling it while
        // a worker is still running.
        let (worker, started, release, _) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::with_common_dir("/one", "/shared/.git");
        handle.try_submit(mutation(&repository, "a")).unwrap();
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "stage"
        );

        drop(handle);
        std::thread::sleep(Duration::from_millis(50));
        release.store(true, Ordering::Release);

        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::Completed,
                ..
            }
        ));
        // The scheduler returns once its work drains, dropping the event
        // sender and closing the channel.
        assert!(events.blocking_recv().is_none());
    }

    #[test]
    fn mutations_are_ordered_within_one_common_repository() {
        let (worker, started, release, _) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::with_common_dir("/one", "/shared/.git");
        handle.try_submit(mutation(&repository, "a")).unwrap();
        handle.try_submit(mutation(&repository, "b")).unwrap();

        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "stage"
        );
        assert_eq!(
            started.recv_timeout(Duration::from_millis(80)),
            Err(RecvTimeoutError::Timeout),
            "the second mutation started before the first completed"
        );
        release.store(true, Ordering::Release);
        assert_eq!(
            started.recv_timeout(Duration::from_secs(1)).unwrap(),
            "stage"
        );
        completed(&mut events);
        completed(&mut events);
    }

    #[test]
    fn independent_repositories_use_workers_concurrently() {
        let (worker, started, release, _) = worker();
        let (handle, _events) = GitService::spawn_worker(worker);
        handle
            .try_submit(mutation(&Repository::new("/one"), "a"))
            .unwrap();
        handle
            .try_submit(mutation(&Repository::new("/two"), "b"))
            .unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        started
            .recv_timeout(Duration::from_secs(1))
            .expect("the independent repository did not start concurrently");
        release.store(true, Ordering::Release);
    }

    #[test]
    fn equivalent_refreshes_coalesce_onto_one_worker() {
        let (worker, started, release, calls) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::new("/one");
        let operation = GitOperation::Refresh {
            repository,
            spec: RefreshSpec::default(),
        };
        handle.try_submit(operation.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        handle.try_submit(operation).unwrap();
        release.store(true, Ordering::Release);
        let first = completed(&mut events);
        let second = completed(&mut events);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(matches!(
            (first, second),
            (
                GitServiceEvent::Completed {
                    coalesced: false,
                    ..
                },
                GitServiceEvent::Completed {
                    coalesced: true,
                    ..
                }
            )
        ));
    }

    #[test]
    fn read_coalescing_preserves_queued_mutation_and_reconciliation_barriers() {
        for queued_read in [false, true] {
            for reconcile in [false, true] {
                let (worker, started, release, calls) = worker();
                let (handle, mut events) = GitService::spawn_worker(worker);
                let repository = Repository::new("/coalescing-barrier");
                let read = GitOperation::Refresh {
                    repository: repository.clone(),
                    spec: RefreshSpec::default(),
                };
                let mut expected = Vec::new();
                if queued_read {
                    expected.push(
                        handle
                            .try_submit(GitOperation::Status {
                                repository: repository.clone(),
                            })
                            .unwrap(),
                    );
                    started.recv_timeout(Duration::from_secs(1)).unwrap();
                }
                expected.push(handle.try_submit(read.clone()).unwrap());
                if !queued_read {
                    started.recv_timeout(Duration::from_secs(1)).unwrap();
                }
                let barrier = if reconcile {
                    GitOperation::Reconcile {
                        repository: repository.clone(),
                        spec: RefreshSpec::default(),
                    }
                } else {
                    mutation(&repository, "file")
                };
                expected.push(handle.try_submit(barrier).unwrap());
                let last = handle.try_submit(read).unwrap();
                expected.push(last);
                // Admission progress precedes coalescing while the first
                // worker is held, so all requests occupy one known queue.
                while !matches!(events.blocking_recv(), Some(GitServiceEvent::Progress(progress)) if progress.id == last)
                {
                }
                release.store(true, Ordering::Release);
                for expected_id in &expected {
                    let GitServiceEvent::Completed {
                        id,
                        state,
                        coalesced,
                        ..
                    } = completed(&mut events)
                    else {
                        unreachable!()
                    };
                    assert_eq!(
                        id, *expected_id,
                        "queued={queued_read}, reconcile={reconcile}"
                    );
                    assert_eq!(state, GitServiceState::Completed);
                    assert!(!coalesced, "read crossed a queued repository barrier");
                }
                assert_eq!(calls.load(Ordering::Relaxed), expected.len() as u64);
            }
        }
    }

    #[test]
    fn post_change_reconciliation_does_not_join_an_active_refresh() {
        let (worker, started, release, calls) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::new("/one");
        let spec = RefreshSpec::default();
        handle
            .try_submit(GitOperation::Refresh {
                repository: repository.clone(),
                spec: spec.clone(),
            })
            .unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        handle
            .try_submit(GitOperation::Reconcile { repository, spec })
            .unwrap();

        release.store(true, Ordering::Release);

        started.recv_timeout(Duration::from_secs(1)).unwrap();
        let first = completed(&mut events);
        let second = completed(&mut events);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert!(matches!(
            (first, second),
            (
                GitServiceEvent::Completed {
                    coalesced: false,
                    ..
                },
                GitServiceEvent::Completed {
                    coalesced: false,
                    ..
                }
            )
        ));
    }

    #[test]
    fn equivalent_history_pages_coalesce_without_blocking_submission() {
        let (worker, started, release, calls) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let operation = GitOperation::Log {
            repository: Repository::new("/history"),
            request: LogRequest::default(),
        };
        handle.try_submit(operation.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        handle.try_submit(operation).unwrap();
        release.store(true, Ordering::Release);
        let first = completed(&mut events);
        let second = completed(&mut events);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(matches!(
            (first, second),
            (
                GitServiceEvent::Completed {
                    coalesced: false,
                    ..
                },
                GitServiceEvent::Completed {
                    coalesced: true,
                    ..
                }
            )
        ));
    }

    #[test]
    fn cancelling_a_mutation_reports_uncertain_state() {
        let (worker, started, _release, _) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let id = handle
            .try_submit(mutation(&Repository::new("/one"), "a"))
            .unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(handle.cancel(id));
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::CompletedWithUncertainState,
                ..
            }
        ));
    }

    #[test]
    fn cancelling_a_queued_mutation_prevents_it_from_starting() {
        let (worker, started, release, calls) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let repository = Repository::new("/queued-cancellation");
        handle.try_submit(mutation(&repository, "first")).unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        let cancelled = handle.try_submit(mutation(&repository, "second")).unwrap();
        assert!(handle.cancel(cancelled));
        release.store(true, Ordering::Release);

        let first = completed(&mut events);
        let second = completed(&mut events);
        assert!(matches!(
            first,
            GitServiceEvent::Completed {
                state: GitServiceState::Completed,
                ..
            }
        ));
        assert!(matches!(
            second,
            GitServiceEvent::Completed {
                id,
                state: GitServiceState::Cancelled,
                ..
            } if id == cancelled
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn cancellation_interrupts_a_repository_reservation_wait() {
        let repository = Repository::with_common_dir("/waiting", "/held/.git");
        let holder_repository = repository.common_dir().to_path_buf();
        let (held_tx, held_rx) = std_mpsc::channel();
        let (release_holder_tx, release_holder_rx) = std_mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _guard = super::super::repository_lock::acquire(&holder_repository);
            held_tx.send(()).unwrap();
            release_holder_rx.recv().unwrap();
        });
        held_rx.recv().unwrap();
        let (mut worker, started, _release, calls) = worker();
        worker.ordered_with_worktrees = true;
        let (handle, mut events) = GitService::spawn_worker(worker);
        let id = handle.try_submit(mutation(&repository, "path")).unwrap();
        loop {
            if matches!(
                events.blocking_recv().unwrap(),
                GitServiceEvent::Progress(GitServiceProgress {
                    id: progress_id,
                    state: GitServiceState::Running,
                    ..
                }) if progress_id == id
            ) {
                break;
            }
        }
        assert!(handle.cancel(id));

        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                id: completed_id,
                state: GitServiceState::Cancelled,
                ..
            } if completed_id == id
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(
            started.recv_timeout(Duration::from_millis(30)),
            Err(RecvTimeoutError::Timeout)
        );
        release_holder_tx.send(()).unwrap();
        holder.join().unwrap();
    }

    #[test]
    fn mutation_failure_response_has_failed_terminal_state() {
        let (mut worker, started, release, _) = worker();
        worker.mutation_failure = true;
        release.store(true, Ordering::Release);
        let (handle, mut events) = GitService::spawn_worker(worker);
        handle
            .try_submit(mutation(&Repository::new("/failed-mutation"), "path"))
            .unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(
            completed(&mut events),
            GitServiceEvent::Completed {
                state: GitServiceState::Failed,
                ..
            }
        ));
    }

    #[test]
    fn cancelling_a_read_discards_its_result_without_uncertainty() {
        let (worker, started, _release, _) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let id = handle
            .try_submit(GitOperation::Status {
                repository: Repository::new("/one"),
            })
            .unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(handle.cancel(id));
        let GitServiceEvent::Completed { result, state, .. } = completed(&mut events) else {
            unreachable!()
        };
        assert!(matches!(*result, Err(GitError::Failed { .. })));
        assert_eq!(state, GitServiceState::Cancelled);
    }

    #[test]
    fn an_equivalent_mutation_is_refused_instead_of_started_twice() {
        let (worker, started, release, calls) = worker();
        let (handle, mut events) = GitService::spawn_worker(worker);
        let operation = mutation(&Repository::new("/one"), "a");
        handle.try_submit(operation.clone()).unwrap();
        started.recv_timeout(Duration::from_secs(1)).unwrap();
        handle.try_submit(operation).unwrap();

        let GitServiceEvent::Completed {
            result, coalesced, ..
        } = completed(&mut events)
        else {
            unreachable!()
        };
        assert!(matches!(*result, Err(GitError::Failed { .. })));
        assert!(coalesced);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        release.store(true, Ordering::Release);
    }
}
