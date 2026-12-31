// SPDX-License-Identifier: MPL-2.0

//! Asynchronous reviewed merging and index-authoritative conflict workflows.

use super::{App, Buffer, EditorCommand, Mode, Selection, Transaction};
use crate::git::{
    self, BufferRevisionGuard, ConflictEntry, ConflictInventory, GitMutation, GitOperation,
    GitRequestId, MergeCompletionPlan, MergePlan, Repository, ResolutionChoice, ResolutionPlan,
};
use std::path::{Path, PathBuf};

const COMMIT_VIEW_CHANGED: &str =
    "the commit message did not open because the view changed; ask for it again";

#[derive(Default)]
pub(super) struct MergeUi {
    pub review: Option<super::git_merge_review::MergeReview>,
    pub editor_area: Option<crate::layout::Rect>,
    pub keys: crate::keymap::KeySequence,
    pub pending: Option<PendingReview>,
    pub inventory: Option<ConflictInventory>,
    pub rows: Vec<Option<PathBuf>>,
    pub conflict_buffer: Option<usize>,
    pub file: Option<PathBuf>,
    pub commit: Option<Box<MergeCompletionPlan>>,
    pub commit_buffer: Option<usize>,
    pub commit_request: Option<GitRequestId>,
    pub guards: Vec<BufferRevisionGuard>,
    pub details_request: Option<GitRequestId>,
    pub details_origin: Option<RequestOrigin>,
    pub details_inventory: Option<ConflictInventory>,
    pub detail_append_result: bool,
    pub conflict_read: Option<(GitRequestId, RequestOrigin, bool)>,
    pub mutation_origin: Option<RequestOrigin>,
    pub commit_preflight: Option<(GitRequestId, RequestOrigin)>,
}

/// Where someone was when they asked Git for something that takes the focus.
#[derive(Clone, Debug)]
pub(super) struct RequestOrigin {
    buffer: usize,
    pane: usize,
    revision: u64,
    selection: Selection,
    /// A terminal or a focused directory tree reads the keys instead of the
    /// buffer.
    terminal: Option<crate::terminal::TerminalId>,
    tree_focused: bool,
    mode: (Mode, Option<String>),
    /// The action that asked.
    action: Option<u64>,
    /// The number the next action gets, to tell later input by when no action
    /// asked.
    next_action: u64,
}
impl RequestOrigin {
    pub(super) fn matches(&self, app: &App) -> bool {
        self.same_view(app)
            && self.revision == app.active_buffer().revision()
            && self.selection == app.active().selection
    }

    fn same_view(&self, app: &App) -> bool {
        self.buffer == app.active().buffer
            && self.pane == app.active_pane
            && self.terminal == app.active_terminal()
            && self.tree_focused == app.directory_tree.focused
    }

    /// Whether the pointer or something else has left the view, when no key
    /// could. A list of changed files may have been refreshed under the cursor,
    /// which is not the same.
    fn left_without_keys(&self, app: &App) -> bool {
        !self.same_view(app)
            || self.revision == app.active_buffer().revision()
                && self.selection != app.active().selection
    }

    /// Whether it was asked for from one of these buffers.
    pub(super) fn is_in(&self, app: &App, matches: impl Fn(&Buffer) -> bool) -> bool {
        app.buffers.get(self.buffer).is_some_and(matches)
    }

    /// Whether there has been no input since the request.
    fn is_latest_input(&self, app: &App) -> bool {
        self.action
            .map_or(self.next_action == app.next_action_id, |id| {
                app.is_latest_action(id)
            })
    }
}

pub(super) struct PendingReview {
    pub id: GitRequestId,
    pub origin: RequestOrigin,
    pub guard: BufferRevisionGuard,
    pub intent: ReviewIntent,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ReviewIntent {
    Merge,
    Resolution,
    Continue,
    Abort,
}

impl ReviewIntent {
    /// Whether the review is about the repository and not about what the view
    /// it was asked for from shows.
    fn ends_merge(self) -> bool {
        matches!(self, Self::Continue | Self::Abort)
    }
}

pub(super) enum ReviewPlan {
    Sides,
    Merge(Box<MergePlan>),
    Resolution(Box<ResolutionPlan>),
    Completion(Box<MergeCompletionPlan>, ReviewIntent),
}

impl ReviewPlan {
    pub fn invalidate(&self) {
        match self {
            Self::Sides => {}
            Self::Merge(p) => p.invalidate(),
            Self::Resolution(p) => p.invalidate(),
            Self::Completion(p, _) => p.invalidate(),
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Sides => false,
            Self::Merge(p) => p.guard.is_valid(),
            Self::Resolution(p) => p.guard.is_valid(),
            Self::Completion(p, _) => p.guard.is_valid(),
        }
    }
}

impl App {
    pub(super) fn invalidate_unsubmitted_merge_review(&mut self) {
        if let Some(pending) = self.merge_ui.pending.take() {
            pending.guard.invalidate();
        }
        if let Some(review) = self.merge_ui.review.take() {
            review.plan.invalidate();
        }
        self.merge_ui.details_request = None;
        self.merge_ui.details_origin = None;
        self.merge_ui.details_inventory = None;
        self.merge_ui.conflict_read = None;
        self.merge_ui.commit_preflight = None;
        self.merge_ui.keys.clear();
        if self.merge_ui.commit_request.is_none() {
            if let Some(plan) = self.merge_ui.commit.take() {
                plan.invalidate();
            }
            self.merge_ui.commit_buffer = None;
        }
    }
    /// Drops what was known about a merge in a repository that is no longer
    /// attached: an unsubmitted review or completion plan, and the conflict
    /// inventory that would otherwise route `Space g c` and refuse ordinary
    /// commits in the repository attached now. A merge commit already running
    /// keeps its plan until it reports.
    pub(super) fn forget_repository_merge(&mut self) {
        self.invalidate_unsubmitted_merge_review();
        self.merge_ui.inventory = None;
        self.merge_ui.rows.clear();
        self.merge_ui.conflict_buffer = None;
        self.merge_ui.file = None;
    }
    pub(super) fn merge_commit_running(&self, buffer: usize) -> bool {
        self.merge_ui.commit_buffer == Some(buffer) && self.merge_ui.commit_request.is_some()
    }
    pub(super) fn refuse_running_merge_message(&mut self, buffer: usize) -> bool {
        if !self.merge_commit_running(buffer) {
            return false;
        }
        self.action_failed(
            "the reviewed merge commit is running; wait for its result before closing the message",
        );
        true
    }
    pub(super) fn close_merge_origin(&mut self, buffer: usize) {
        if self.merge_ui.commit_buffer == Some(buffer) && self.merge_ui.commit_request.is_none() {
            if let Some(plan) = self.merge_ui.commit.take() {
                plan.invalidate();
            }
            self.merge_ui.commit_buffer = None;
        }
        let owns = self
            .merge_ui
            .pending
            .as_ref()
            .is_some_and(|p| p.origin.buffer == buffer)
            || self
                .merge_ui
                .review
                .as_ref()
                .and_then(|r| r.origin.as_ref())
                .is_some_and(|o| o.buffer == buffer);
        if owns {
            self.invalidate_unsubmitted_merge_review();
        }
    }
    pub(super) fn merge_request_failed(&mut self, id: GitRequestId) {
        if self.merge_ui.commit_request == Some(id) {
            self.merge_ui.commit_request = None;
        }
        if self
            .merge_ui
            .commit_preflight
            .as_ref()
            .is_some_and(|(request, _)| *request == id)
        {
            self.merge_ui.commit_preflight = None;
        }
        if self
            .merge_ui
            .pending
            .as_ref()
            .is_some_and(|pending| pending.id == id)
        {
            self.merge_ui.pending.take().unwrap().guard.invalidate();
        }
        if self.merge_ui.details_request == Some(id) {
            self.merge_ui.details_request = None;
            if let Some(review) = self.merge_ui.review.as_mut() {
                let failed = "The reviewed detail could not be read. Back returns to the review.";
                review.show_detail(None, vec![failed.into()]);
            }
        }
        if self
            .merge_ui
            .conflict_read
            .as_ref()
            .is_some_and(|(request, _, _)| *request == id)
        {
            self.merge_ui.conflict_read = None;
        }
    }
    pub(super) fn request_commit_operation_preflight(&mut self) {
        // Asking again replaces a commit that has not opened yet.
        self.forget_commit_open_request();
        self.forget_page_request();
        if let Some(repository) = self.git.repository().cloned()
            && let Some(id) = self.request_git(GitOperation::Conflicts { repository })
        {
            self.merge_ui.commit_preflight = Some((id, self.request_origin()));
            self.status("checking the repository operation before commit…");
        }
    }
    pub(super) fn refresh_conflict_inventory(&mut self) {
        if self.merge_ui.inventory.as_ref().is_none_or(|i| {
            matches!(i.operation, git::RepositoryOperation::Idle)
                && self.merge_ui.conflict_buffer.is_none()
        }) {
            return;
        }
        // Only someone waiting for the list to open gets to hear of a failure.
        let waiting = match &self.merge_ui.conflict_read {
            Some((id, _, true)) => self.git_state.action_origin(*id),
            _ => None,
        };
        if let Some(repository) = self.git.repository().cloned()
            && let Some(id) =
                self.request_git_for_action(GitOperation::Conflicts { repository }, waiting)
        {
            // The newer answer opens the list for them too.
            let (origin, activate) = match self.merge_ui.conflict_read.take() {
                Some((_, origin, true)) => (origin, true),
                _ => (self.request_origin(), false),
            };
            self.merge_ui.conflict_read = Some((id, origin, activate));
        }
    }
    pub(super) fn receive_conflict_inventory(
        &mut self,
        request: Option<GitRequestId>,
        inventory: ConflictInventory,
    ) {
        if self
            .merge_ui
            .commit_preflight
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) == request)
        {
            let (_, origin) = self.merge_ui.commit_preflight.take().unwrap();
            if self.left_view(&origin) {
                self.report_unopened_commit(&origin, COMMIT_VIEW_CHANGED);
                return;
            }
            let active_merge =
                matches!(inventory.operation, git::RepositoryOperation::Merge { .. });
            let ordinary_commit = matches!(inventory.operation, git::RepositoryOperation::Idle);
            self.merge_ui.inventory = Some(inventory);
            if active_merge {
                self.request_merge_completion_from(ReviewIntent::Continue, origin);
            } else if ordinary_commit {
                self.request_commit_open_refresh(origin);
            } else {
                self.action_failed(
                    "this non-merge Git operation must be continued or aborted with Git",
                );
            }
            return;
        }

        if self
            .merge_ui
            .conflict_read
            .as_ref()
            .is_none_or(|(id, _, _)| Some(*id) != request)
        {
            return;
        }
        let (_, origin, activate) = self.merge_ui.conflict_read.take().unwrap();
        // Having moved on since the request only keeps the list from taking
        // the focus. What it says is still the newest answer.
        let activate = activate && self.page_may_open(Some(&origin), Buffer::is_git_conflicts);
        let listed = self
            .merge_ui
            .conflict_buffer
            .is_some_and(|buffer| !self.closed_buffers.contains(&buffer));
        if activate || listed {
            self.show_git_conflicts(inventory, activate);
        } else {
            self.merge_ui.inventory = Some(inventory);
        }
    }
}

/// What the conflict list says about the repository, above its rows.
fn conflict_list_heading(inventory: &ConflictInventory) -> String {
    use git::RepositoryOperation as Operation;
    let operation = match inventory.operation {
        Operation::Idle if inventory.entries.is_empty() => return "# No merge in progress".into(),
        // Applying a stash leaves conflicts without an operation to finish.
        Operation::Idle => return "# Unresolved conflicts".into(),
        Operation::Merge { .. } => "Merge",
        Operation::Rebase => "Rebase",
        Operation::CherryPick => "Cherry-pick",
        Operation::Revert => "Revert",
        Operation::Bisect => "Bisect",
        Operation::Other => "Git operation",
    };
    // Outside a merge the sides only explain the files listed below them.
    if inventory.entries.is_empty() && !matches!(inventory.operation, Operation::Merge { .. }) {
        return format!("# {operation} in progress");
    }
    format!(
        "# {operation} in progress · Current: {} · Other: {}",
        inventory.current_identity, inventory.other_identity
    )
}

impl App {
    pub(super) fn request_origin(&self) -> RequestOrigin {
        RequestOrigin {
            buffer: self.active().buffer,
            pane: self.active_pane,
            revision: self.active_buffer().revision(),
            selection: self.active().selection.clone(),
            terminal: self.active_terminal(),
            tree_focused: self.directory_tree.focused,
            mode: self.entered_mode(),
            action: self.active_action_id,
            next_action: self.next_action_id,
        }
    }

    /// The mode, and its name unless it is the buffer type's own for the role.
    /// That name changes with the buffer type, such as when a file stops being
    /// a conflict file, without anyone entering another mode.
    fn entered_mode(&self) -> (Mode, Option<String>) {
        let own = self
            .keymap
            .named_mode_for(self.mode, self.key_binding_scope());
        let name = (self.current_binding_mode() != own)
            .then(|| self.binding_mode_name())
            .flatten();
        (self.mode, name)
    }

    /// Whether what Git's answer opens would take a key meant for something
    /// else. The key could approve a review or end up in a commit message.
    ///
    /// Without input since the request, the person is still where they asked
    /// from, whatever that mode does with a key. Later, a mode entered since
    /// or one that types text has a use of its own for it.
    pub(super) fn answer_would_take_keys(&self, origin: &RequestOrigin) -> bool {
        !self.editor_reads_keys()
            || self.macro_replay.is_some()
            || self.grammar.command_in_progress()
            || self.change_register_prefix.is_some()
            || !origin.is_latest_input(self)
                && (self.command_mode.is_some()
                    // Its name is gone when the buffer type changed since.
                    || self.submode_return.is_some()
                    || self.entered_mode() != origin.mode
                    || self.accepts_text_input())
    }

    pub(super) fn report_unopened_review(&mut self, origin: &RequestOrigin) {
        self.report_unopened(
            origin,
            "Merge review did not open",
            "the review did not open while keys went elsewhere; ask for it again",
        );
    }

    /// Whether the person has left the place they asked for a commit from, or
    /// for the end of a merge.
    fn left_view(&self, origin: &RequestOrigin) -> bool {
        if origin.is_latest_input(self) {
            origin.left_without_keys(self)
        } else {
            !origin.matches(self)
        }
    }

    /// Why a commit message asked for at `origin` must not open now.
    pub(super) fn commit_message_refusal(&self, origin: &RequestOrigin) -> Option<&'static str> {
        if self.left_view(origin) {
            Some(COMMIT_VIEW_CHANGED)
        } else if self.answer_would_take_keys(origin) {
            Some("the commit message did not open while keys went elsewhere; ask for it again")
        } else {
            None
        }
    }

    pub(super) fn report_unopened_commit(&mut self, origin: &RequestOrigin, reason: &str) {
        self.report_unopened(origin, "Commit message did not open", reason);
    }

    /// Why a read-only page asked for at `origin` must not open now. No key can
    /// change such a page, so having moved the cursor is no reason.
    pub(super) fn page_refusal(&self, origin: &RequestOrigin) -> Option<&'static str> {
        if !origin.same_view(self) {
            Some("because the view changed")
        } else if self.answer_would_take_keys(origin) {
            Some("while keys went elsewhere")
        } else {
            None
        }
    }

    /// Whether the page that Git has answered with may take the focus. If not,
    /// says so, unless it was asked for from the page itself or the person has
    /// gone there since: `is_page` knows the page, which is only brought up to
    /// date then.
    ///
    /// Without an origin nobody waits for the page, or not any more.
    pub(super) fn page_may_open(
        &mut self,
        origin: Option<&RequestOrigin>,
        is_page: impl Fn(&Buffer) -> bool,
    ) -> bool {
        let Some(origin) = origin else {
            return false;
        };
        let Some(reason) = self.page_refusal(origin) else {
            return true;
        };
        let in_front = self.active_terminal().is_none() && is_page(self.active_buffer());
        if !in_front && !origin.is_in(self, is_page) {
            let reason = format!("the Git page did not open {reason}; ask for it again");
            self.report_unopened(origin, "Git page did not open", &reason);
        }
        false
    }

    /// Says that a merge has stopped without showing its conflicts.
    pub(super) fn report_unopened_conflicts(&mut self, origin: &RequestOrigin, reason: &str) {
        let reason = format!(
            "the merge has conflicts; their list did not open {reason}; open it with :git-conflicts"
        );
        self.report_unopened(origin, "Conflict list did not open", &reason);
    }

    /// Asks Git for a page to open. The newest request is the one that counts:
    /// the page of an earlier one would only be in its way.
    pub(super) fn request_git_page(&mut self, operation: GitOperation) -> Option<GitRequestId> {
        self.request_git_page_from(operation, Some(self.request_origin()))
    }

    pub(super) fn request_git_page_from(
        &mut self,
        operation: GitOperation,
        origin: Option<RequestOrigin>,
    ) -> Option<GitRequestId> {
        let id = self.request_git(operation)?;
        if let Some(origin) = origin {
            self.forget_page_request();
            self.git_state.page_request = Some((id, origin));
        }
        Some(id)
    }

    /// Lets a page that was asked for and has not opened yet stay closed.
    fn forget_page_request(&mut self) {
        self.git_state.page_request = None;
        if let Some((_, _, activate)) = self.merge_ui.conflict_read.as_mut() {
            *activate = false;
        }
    }

    /// Says that an answer was dropped. Whatever has the keys has put its own
    /// echo on the message line, which would hide the reason.
    fn report_unopened(&mut self, origin: &RequestOrigin, title: &str, reason: &str) {
        self.report_unopened_by(origin.action, title, reason);
    }

    fn report_unopened_by(&mut self, action: Option<u64>, title: &str, reason: &str) {
        self.action_warning(title, reason);
        self.show_failure_over_echo(action, reason);
    }

    /// Says that the question to delete a branch, or else to remove a worktree,
    /// has not been asked. Any input since the request stops it, because a key
    /// meant for something else must not answer it. It was asked for from
    /// `source_buffer`, and `same_row` is whether its row is still under the
    /// cursor there.
    pub(super) fn report_unopened_deletion(
        &mut self,
        branch: bool,
        source_buffer: usize,
        same_row: bool,
    ) {
        let (question, again) = if branch {
            ("delete the branch", "deletion")
        } else {
            ("remove the worktree", "removal")
        };
        let because = if same_row {
            "of other input"
        } else if self.active().buffer == source_buffer {
            "the cursor is on another row"
        } else {
            "the view changed"
        };
        self.report_unopened_by(
            self.active_action_id,
            "Deletion question did not open",
            &format!(
                "the question to {question} did not open because {because}; ask for the {again} again"
            ),
        );
    }

    /// Why the question to rebase after a pull asked for at `origin` must not
    /// open now. As with a deletion, any input since the request stops it:
    /// the key that accepts it also opens a row of the list it was asked from.
    pub(super) fn rebase_question_refusal(&self, origin: &RequestOrigin) -> Option<&'static str> {
        if !origin.same_view(self) {
            Some("because the view changed")
        } else if !origin.is_latest_input(self) || self.answer_would_take_keys(origin) {
            Some("because of other input")
        } else {
            None
        }
    }

    pub(super) fn report_unopened_rebase(
        &mut self,
        action: Option<u64>,
        branch: &str,
        upstream: &str,
        reason: &str,
    ) {
        self.report_unopened_by(
            action,
            "Rebase question did not open",
            &format!(
                "{branch} and {upstream} have both moved on; the question to replay your commits did not open {reason}; pull again"
            ),
        );
    }

    pub(super) fn merge_scope(&self) -> Option<crate::keymap::BindingScope> {
        use crate::keymap::BindingScope as Scope;
        if let Some(review) = &self.merge_ui.review {
            return Some(if review.detail.is_some() {
                Scope::GitMergeDetail
            } else if review.input_focused() {
                Scope::GitMergeInput
            } else {
                Scope::GitMergeReview
            });
        }
        if self.directory_tree.focused || self.active_terminal().is_some() {
            return None;
        }
        if self.active_buffer().is_git_conflicts() {
            return Some(Scope::GitConflicts);
        }
        if self.selected_conflict().is_some() {
            return Some(if self.is_markdown_document(self.active().buffer) {
                Scope::GitConflictMarkdown
            } else {
                Scope::GitConflictFile
            });
        }
        None
    }

    fn merge_repository(&mut self) -> Option<Repository> {
        let repository = self.git.repository().cloned();
        if repository.is_none() {
            self.action_failed(self.git_project_refusal());
        }
        repository
    }

    fn merge_unsaved(&self, repository: &Repository) -> bool {
        self.buffers.iter().enumerate().any(|(i, b)| {
            !self.closed_buffers.contains(&i)
                && b.dirty
                && b.path.as_deref().is_some_and(|p| repository.contains(p))
        })
    }

    fn merge_guard(&mut self, repository: &Repository) -> BufferRevisionGuard {
        self.merge_ui
            .guards
            .retain(|guard| guard.is_valid() && guard.has_other_owners());
        let guard = BufferRevisionGuard::new();
        for (i, buffer) in self.buffers.iter_mut().enumerate() {
            if !self.closed_buffers.contains(&i)
                && buffer
                    .path
                    .as_deref()
                    .is_some_and(|p| repository.contains(p))
            {
                buffer.observe_revision(guard.revision_observer());
            }
        }
        self.merge_ui.guards.push(guard.clone());
        guard
    }

    pub(super) fn invalidate_merge_file_guards(&mut self, buffer: usize) {
        if self.buffers[buffer]
            .path
            .as_deref()
            .is_some_and(|p| self.git.repository().is_some_and(|repo| repo.contains(p)))
        {
            for guard in self.merge_ui.guards.drain(..) {
                guard.invalidate();
            }
        }
    }

    /// Close the open review and say so. Looking at the sides of a conflict
    /// submits nothing, so closing that cancels nothing.
    pub(super) fn cancel_merge_review(&mut self) {
        let reviewed = self
            .merge_ui
            .review
            .as_ref()
            .is_some_and(|review| !matches!(review.plan, ReviewPlan::Sides));
        self.dismiss_merge_review();
        if reviewed {
            self.status("Git review cancelled; no reviewed mutation was submitted");
        }
    }

    /// Drop an open or requested review without a message, to make room for
    /// the next one or for the reason it cannot go on.
    fn dismiss_merge_review(&mut self) {
        if let Some(pending) = self.merge_ui.pending.take() {
            pending.guard.invalidate();
        }
        if let Some(review) = self.merge_ui.review.take() {
            review.plan.invalidate();
        }
        self.merge_ui.details_request = None;
        self.merge_ui.details_origin = None;
        self.merge_ui.details_inventory = None;
        self.merge_ui.keys.clear();
    }

    pub(super) fn prepare_branch_merge(&mut self) {
        let Some(row) = self.selected_branch_row() else {
            return;
        };
        let source = row
            .branch
            .map(|b| format!("refs/heads/{}", b.name))
            .or_else(|| row.remote.map(|r| r.reference));
        let Some(source) = source else { return };
        let Some(repository) = self.merge_repository() else {
            return;
        };
        if self.merge_unsaved(&repository) {
            self.action_failed("save repository file buffers before reviewing a merge");
            return;
        }
        self.dismiss_merge_review();
        let guard = self.merge_guard(&repository);
        if let Some(id) = self.request_git(GitOperation::PrepareMerge {
            repository,
            source,
            guard: guard.clone(),
        }) {
            self.merge_ui.pending = Some(PendingReview {
                id,
                origin: self.request_origin(),
                guard,
                intent: ReviewIntent::Merge,
            });
        }
    }

    pub(super) fn request_merge_completion(&mut self, intent: ReviewIntent) {
        self.request_merge_completion_from(intent, self.request_origin());
    }

    fn request_merge_completion_from(&mut self, intent: ReviewIntent, origin: RequestOrigin) {
        let capabilities = self.command_capabilities();
        let availability = if intent == ReviewIntent::Continue {
            capabilities.git_merge_continue
        } else {
            capabilities.git_merge_active
        };
        if let Some(reason) = availability.reason() {
            self.action_failed(reason);
            return;
        }
        let Some(repository) = self.merge_repository() else {
            return;
        };
        if self.merge_unsaved(&repository) {
            self.action_failed(
                "save repository file buffers before continuing or aborting the merge",
            );
            return;
        }
        self.dismiss_merge_review();
        let guard = self.merge_guard(&repository);
        if let Some(id) = self.request_git(GitOperation::PrepareMergeCompletion {
            repository,
            guard: guard.clone(),
        }) {
            self.merge_ui.pending = Some(PendingReview {
                id,
                origin,
                guard,
                intent,
            });
        }
    }

    pub(super) fn receive_merge_plan(&mut self, request: Option<GitRequestId>, plan: ReviewPlan) {
        if self
            .merge_ui
            .pending
            .as_ref()
            .is_none_or(|pending| request != Some(pending.id))
        {
            plan.invalidate();
            return;
        }
        let Some(pending) = self.merge_ui.pending.take() else {
            plan.invalidate();
            return;
        };
        let left = if pending.intent.ends_merge() {
            self.left_view(&pending.origin)
        } else {
            !pending.origin.matches(self)
        };
        let refusal = if left {
            Some("the originating view changed before the review was ready; ask for it again")
        } else if !pending.guard.is_valid() || !plan.valid() {
            Some("a file changed before the review was ready; ask for it again")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            plan.invalidate();
            pending.guard.invalidate();
            self.action_failed(refusal);
            return;
        }
        if self.answer_would_take_keys(&pending.origin) {
            plan.invalidate();
            pending.guard.invalidate();
            self.report_unopened_review(&pending.origin);
            return;
        }
        if let ReviewPlan::Completion(p, _) = &plan
            && pending.intent == ReviewIntent::Continue
            && !p.inventory.entries.is_empty()
        {
            plan.invalidate();
            self.action_failed("resolve all index conflicts before continuing the merge");
            return;
        }
        self.set_editing_role(Mode::Normal);
        let mut review = super::git_merge_review::MergeReview::new(
            plan,
            self.terminals.iter().any(|t| t.live()),
        );
        review.origin = Some(pending.origin);
        self.merge_ui.review = Some(review);
    }

    pub(super) fn open_git_conflicts(&mut self) {
        if let Some(repository) = self.merge_repository()
            && let Some(id) = self.request_git(GitOperation::Conflicts { repository })
        {
            self.forget_page_request();
            self.merge_ui.conflict_read = Some((id, self.request_origin(), true));
        }
    }

    pub(super) fn show_git_conflicts(&mut self, inventory: ConflictInventory, activate: bool) {
        let opened = self.merge_ui.file.as_deref().and_then(|file| {
            let workdir = self.git.repository()?.workdir();
            file.strip_prefix(workdir).ok().map(Path::to_path_buf)
        });
        let selected = self
            .selected_conflict()
            .map(|entry| entry.path)
            .or_else(|| opened.clone());
        let mut lines = vec![conflict_list_heading(&inventory), String::new()];
        let mut rows = vec![None, None];
        if inventory.entries.is_empty() {
            lines.push(
                if matches!(inventory.operation, git::RepositoryOperation::Merge { .. }) {
                    "Merge ready to commit"
                } else {
                    "No conflicts"
                }
                .into(),
            );
            rows.push(None);
        }
        for entry in &inventory.entries {
            lines.push(format!(
                "!  {}  {}",
                git::display_path(&entry.path),
                entry.kind()
            ));
            rows.push(Some(entry.path.clone()));
            let related = inventory.related_paths(&entry.path);
            if related.len() > 1 {
                lines.push(format!(
                    "   Related paths: {} · resolve each saved file/deletion",
                    related
                        .iter()
                        .map(|p| git::display_path(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                rows.push(None);
            }
        }
        let text = lines.join("\n");
        let existing = self
            .merge_ui
            .conflict_buffer
            .filter(|b| !self.closed_buffers.contains(b));
        // A caret follows its file rather than the number of its row.
        let mut carets = Vec::new();
        let buffer = if let Some(b) = existing {
            // A requested review belongs to this exact text and caret, so an
            // answer that says nothing new must not touch either.
            if self.buffers[b].to_string() != text {
                for (pane, view) in self.panes.iter().filter(|(_, view)| view.buffer == b) {
                    let row = self.buffers[b].offset_to_row(view.head());
                    let path = self.merge_ui.rows.get(row).cloned().flatten();
                    carets.push((*pane, path.or_else(|| opened.clone())));
                }
                self.buffers[b].replace_virtual_text(&text);
            }
            b
        } else {
            self.buffers.push(Buffer::git_conflicts(&text));
            self.syntax.push(None);
            self.buffers.len() - 1
        };
        self.merge_ui.rows = rows;
        self.merge_ui.inventory = Some(inventory);
        self.merge_ui.conflict_buffer = Some(buffer);
        if activate {
            if self.active().buffer != buffer {
                carets.push((self.active_pane, selected));
            }
            self.push_jump();
            self.active_mut().retarget(buffer);
            self.set_editing_role(Mode::Normal);
        }
        for (pane, path) in carets {
            let row = path
                .and_then(|path| {
                    self.merge_ui
                        .rows
                        .iter()
                        .position(|row| row.as_ref() == Some(&path))
                })
                .unwrap_or(2);
            let offset = self.buffers[buffer].line_to_offset(row);
            if let Some(pane) = self.panes.get_mut(&pane) {
                pane.replace_selection(Selection::point(offset));
            }
        }
    }

    pub(super) fn selected_conflict(&self) -> Option<ConflictEntry> {
        let inventory = self.merge_ui.inventory.as_ref()?;
        if self.active_buffer().is_git_conflicts() {
            let row = self.active_buffer().offset_to_row(self.active().head());
            let path = self.merge_ui.rows.get(row)?.as_ref()?;
            inventory.entries.iter().find(|e| e.path == *path).cloned()
        } else {
            let path = self.active_buffer().path.as_deref()?;
            let relative = path.strip_prefix(self.git.repository()?.workdir()).ok()?;
            inventory
                .entries
                .iter()
                .find(|e| e.path == relative)
                .cloned()
        }
    }

    pub(super) fn open_git_conflict(&mut self) {
        let Some(entry) = self.selected_conflict() else {
            self.action_failed("this row is not an unresolved conflict");
            return;
        };
        let Some(repository) = self.merge_repository() else {
            return;
        };
        let path = repository.workdir().join(&entry.path);
        self.merge_ui.file = Some(path.clone());
        if !path.exists() {
            self.action_failed(
                "this conflict has no working file; inspect sides or review its deletion",
            );
            return;
        }
        if let Err(error) = self.open_file(path) {
            self.action_failed(error.to_string());
            return;
        }
        self.focus_conflict_region(true, false);
    }

    pub(super) fn focus_conflict_region(&mut self, forward: bool, advance: bool) {
        let Some(entry) = self.selected_conflict() else {
            self.action_failed("this file has no unresolved index stages");
            return;
        };
        let regions = match git::conflict_regions::parse_conflict_regions(
            &self.active_buffer().to_string(),
            entry.marker_width,
        ) {
            Ok(r) => r,
            Err(error) => {
                self.action_failed(error);
                return;
            }
        };
        let head = self.active().head();
        let region = if !advance {
            if forward {
                regions.first()
            } else {
                regions.last()
            }
        } else if forward {
            regions.iter().find(|r| r.range.start > head)
        } else {
            regions.iter().rev().find(|r| r.range.start < head)
        };
        if let Some(region) = region {
            self.active_mut()
                .replace_selection(Selection::point(region.range.start));
            return;
        }
        let Some(inventory) = &self.merge_ui.inventory else {
            return;
        };
        let Some(index) = inventory.entries.iter().position(|e| e.path == entry.path) else {
            return;
        };
        if !advance {
            self.status("this conflict has no recognized text regions; inspect index sides or review a whole-file choice");
            return;
        }
        let next = if forward {
            index + 1
        } else {
            index.wrapping_sub(1)
        };
        if let Some(entry) = inventory.entries.get(next) {
            let path = self.git.repository().unwrap().workdir().join(&entry.path);
            self.merge_ui.file = Some(path.clone());
            if self.open_file(path).is_ok() {
                self.focus_conflict_region(forward, false);
            }
        } else {
            self.status("no further unresolved regions or files");
        }
    }

    pub(super) fn choose_conflict_region(&mut self, other: bool) {
        let Some(entry) = self.selected_conflict() else {
            self.action_failed("this file has no unresolved index stages");
            return;
        };
        let regions = match git::conflict_regions::parse_conflict_regions(
            &self.active_buffer().to_string(),
            entry.marker_width,
        ) {
            Ok(r) => r,
            Err(error) => {
                self.action_failed(error);
                return;
            }
        };
        let head = self.active().head();
        let Some(region) = regions.into_iter().find(|r| r.range.contains(&head)) else {
            self.action_failed("place the caret inside one recognized unresolved region");
            return;
        };
        let side = if other { region.other } else { region.current };
        let content = self.active_buffer().slice(side.start, side.end);
        self.edit(Transaction::change(
            region.range.start,
            region.range.end,
            content,
        ));
    }

    pub(super) fn request_conflict_resolution(&mut self, choice: ResolutionChoice) {
        let Some(entry) = self.selected_conflict() else {
            self.action_failed("this row or file has no unresolved index stages");
            return;
        };
        let Some(repository) = self.merge_repository() else {
            return;
        };
        let path = repository.workdir().join(&entry.path);
        if self.merge_unsaved(&repository) {
            self.action_failed("save repository file buffers before reviewing resolution; this stages the whole file");
            return;
        }
        if !matches!(choice, ResolutionChoice::SavedFile { .. }) {
            let related = self
                .merge_ui
                .inventory
                .as_ref()
                .map(|i| i.related_paths(&entry.path))
                .unwrap_or_default();
            if related.len() > 1 {
                self.action_failed(format!("structural conflict spans {}; edit and save each path, then review its saved file or deletion", related.iter().map(|p| git::display_path(p)).collect::<Vec<_>>().join(", ")));
                return;
            }
        }
        self.dismiss_merge_review();
        let guard = self.merge_guard(&repository);
        if let Some(id) = self.request_git(GitOperation::PrepareResolution {
            repository,
            path,
            choice,
            guard: guard.clone(),
        }) {
            self.merge_ui.pending = Some(PendingReview {
                id,
                origin: self.request_origin(),
                guard,
                intent: ReviewIntent::Resolution,
            });
        }
    }

    pub(super) fn inspect_conflict_sides(&mut self) {
        let Some(entry) = self.selected_conflict() else {
            self.action_failed("this row or file has no unresolved index stages");
            return;
        };
        if let Some(repository) = self.merge_repository() {
            self.merge_ui.details_origin = Some(self.request_origin());
            self.merge_ui.details_inventory = self.merge_ui.inventory.clone();
            self.merge_ui.details_request = self.request_git(GitOperation::ConflictSides {
                repository,
                entry: Box::new(entry),
            });
        }
    }

    pub(super) fn return_to_git_conflicts(&mut self) {
        if let Some(buffer) = self
            .merge_ui
            .conflict_buffer
            .filter(|b| !self.closed_buffers.contains(b))
        {
            self.active_mut().retarget(buffer);
            self.set_editing_role(Mode::Normal);
        }
        self.open_git_conflicts();
    }

    pub(super) fn approve_merge_review(&mut self) {
        let Some(repository) = self.merge_repository() else {
            return;
        };
        if self.merge_unsaved(&repository) {
            self.action_failed("save repository file buffers and review again");
            return;
        }
        let Some(review) = self.merge_ui.review.as_ref() else {
            return;
        };
        let ends_merge =
            matches!(&review.plan, ReviewPlan::Completion(_, intent) if intent.ends_merge());
        // The keys since have gone to the review.
        if review.origin.as_ref().is_none_or(|origin| {
            if ends_merge {
                origin.left_without_keys(self)
            } else {
                !origin.matches(self)
            }
        }) {
            self.dismiss_merge_review();
            self.action_failed("the originating view changed; review again");
            return;
        }
        if self
            .merge_ui
            .editor_area
            .is_some_and(|area| !crate::merge_review_layout::merge_review_fits(area))
        {
            self.action_failed("make the window larger to approve this review");
            return;
        }
        if review.detail.is_some() || !review.approval_available() {
            self.action_failed("the reviewed operation cannot be approved in its current state");
            return;
        }
        let review = self.merge_ui.review.take().unwrap();
        match review.plan {
            ReviewPlan::Completion(plan, ReviewIntent::Continue) => {
                self.merge_ui.commit = Some(plan.clone());
                let text = format!(
                    "{}\n\n# Saving explicitly creates the merge commit.\n# Cancel leaves the merge pending.\n",
                    plan.message.trim_end()
                );
                self.commit_origin = Some(self.active().buffer);
                self.buffers.push(Buffer::commit_message(&text));
                self.syntax.push(None);
                let buffer = self.buffers.len() - 1;
                self.merge_ui.commit_buffer = Some(buffer);
                self.active_mut().retarget(buffer);
                self.set_editing_role(Mode::Insert);
                self.status("saving this message creates the merge commit");
            }
            plan => {
                let (mutation, started) = match plan {
                    ReviewPlan::Sides => return,
                    ReviewPlan::Merge(p) => (GitMutation::Merge(p), "merging…"),
                    ReviewPlan::Resolution(p) => (
                        GitMutation::ResolveConflict(p),
                        "staging the reviewed resolution…",
                    ),
                    ReviewPlan::Completion(p, _) => {
                        (GitMutation::AbortMerge(p), "aborting the merge…")
                    }
                };
                self.status(started);
                self.merge_ui.mutation_origin = Some(self.request_origin());
                let refresh = self.git_refresh_spec(&repository);
                let _ = self.request_git(GitOperation::Mutate {
                    repository,
                    mutation,
                    refresh,
                });
            }
        }
    }

    pub(super) fn commit_reviewed_merge(&mut self, buffer: usize, message: String) -> bool {
        if self.merge_ui.commit_buffer != Some(buffer) {
            return false;
        }
        if self.merge_ui.commit_request.is_some() {
            self.status("the reviewed merge commit is already running");
            return true;
        }
        let Some(plan) = self.merge_ui.commit.as_ref() else {
            return false;
        };
        let Some(repository) = self.git.repository().cloned() else {
            return true;
        };
        if self.merge_unsaved(&repository) {
            self.action_failed("save resolution file buffers before committing the merge");
            return true;
        }
        let refresh = self.git_refresh_spec(&repository);
        self.merge_ui.commit_request = self.request_git(GitOperation::Mutate {
            repository,
            mutation: GitMutation::CommitMerge {
                plan: plan.clone(),
                message,
            },
            refresh,
        });
        if let Some(id) = self.merge_ui.commit_request {
            self.note_commit_message_request(id, buffer);
        }
        true
    }

    pub(super) fn handle_merge_command(&mut self, command: EditorCommand) -> bool {
        use EditorCommand::*;
        match command {
            MergeBranch => self.prepare_branch_merge(),
            OpenGitConflicts => self.open_git_conflicts(),
            OpenGitConflict => self.open_git_conflict(),
            ContinueMerge => self.request_merge_completion(ReviewIntent::Continue),
            AbortMerge => self.request_merge_completion(ReviewIntent::Abort),
            NextConflict => self.focus_conflict_region(true, true),
            PreviousConflict => self.focus_conflict_region(false, true),
            KeepConflictCurrent => self.choose_conflict_region(false),
            TakeConflictOther => self.choose_conflict_region(true),
            InspectConflictSides => self.inspect_conflict_sides(),
            ResolveConflictLiteralMarkers => {
                self.request_conflict_resolution(ResolutionChoice::SavedFile {
                    allow_literal_markers: true,
                })
            }
            ResolveConflict => self.request_conflict_resolution(ResolutionChoice::SavedFile {
                allow_literal_markers: false,
            }),
            KeepConflictFileCurrent => self.request_conflict_resolution(ResolutionChoice::Current),
            TakeConflictFileOther => self.request_conflict_resolution(ResolutionChoice::Other),
            ReturnToGitConflicts => self.return_to_git_conflicts(),
            MergeReviewApprove => self.approve_merge_review(),
            MergeReviewCancel => self.cancel_merge_review(),
            MergeReviewBack | MergeReviewEnter | MergeReviewNext | MergeReviewPrevious
            | MergeReviewLeft | MergeReviewRight => self.review_motion(command),
            _ => return false,
        }
        true
    }
}
