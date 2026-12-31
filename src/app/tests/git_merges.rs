// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::app::git_merges::ReviewPlan;
use crate::git::{
    BufferRevisionGuard, ConflictInventory, GitCliProvider, GitProvider, MergePreviewOutcome,
    ResolutionChoice,
};
use std::sync::mpsc::Receiver;

pub(super) struct MergeFixture(pub(super) PathBuf);
impl MergeFixture {
    pub(super) fn new(divergent: bool, conflict: bool) -> Self {
        let root = temporary("native-merge-ui");
        fs::create_dir_all(&root).unwrap();
        let fixture = Self(root.canonicalize().unwrap());
        fixture.git(&["init", "-q", "--initial-branch=main"]);
        for (key, value) in [
            ("user.name", "Runyte Test"),
            ("user.email", "runyte@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            fixture.git(&["config", key, value]);
        }
        fs::write(fixture.0.join("file"), "base\n").unwrap();
        fixture.commit("base");
        fixture.git(&["checkout", "-qb", "feature"]);
        fs::write(
            fixture.0.join(if conflict { "file" } else { "other" }),
            "other\n",
        )
        .unwrap();
        fixture.commit("feature");
        fixture.git(&["checkout", "-q", "main"]);
        if divergent {
            fs::write(fixture.0.join("file"), "current\n").unwrap();
            fixture.commit("current");
        }
        fixture
    }
    pub(super) fn git(&self, arguments: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(arguments)
            .current_dir(&self.0)
            .envs(crate::test_support::state_environment(
                std::path::Path::new(&(self.0.join("test-config"))),
            ))
            .env("XDG_CONFIG_HOME", self.0.join("test-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().into()
    }
    pub(super) fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", message]);
    }
    pub(super) fn provider(&self) -> GitCliProvider {
        GitCliProvider::discover(std::env::var_os("PATH").as_deref())
            .expect("these tests need a native Git executable on PATH")
    }
    pub(super) fn repository(&self) -> Repository {
        self.provider().discover(&self.0).unwrap().unwrap()
    }
    pub(super) fn app(&self) -> (App, Receiver<GitOperation>) {
        let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        )))));
        ports.replace_git(Box::new(
            crate::git::MemoryGitProvider::new(self.repository())
                .with_branches(&["main", "feature"], "main"),
        ));
        let mut app = App::new_in_isolated_project(&self.0, ports).unwrap();
        app.execute_command("git-branches").unwrap();
        let row = app
            .git_state
            .branch_rows()
            .iter()
            .position(|r| r.branch.as_ref().is_some_and(|b| b.name == "feature"))
            .unwrap();
        let offset = app.active_buffer().line_to_offset(row);
        app.active_mut().replace_selection(Selection::point(offset));
        let (service, operations) = GitServiceHandle::recording_for_test();
        app.attach_git_service(service);
        assert!(matches!(
            operations.recv_timeout(Duration::from_secs(1)).unwrap(),
            GitOperation::Discover { .. }
        ));
        app.git.attach(Some(self.repository()));
        (app, operations)
    }
    pub(super) fn drain_background(operations: &Receiver<GitOperation>) {
        while let Ok(operation) = operations.try_recv() {
            assert!(
                matches!(
                    operation,
                    GitOperation::StagedContent { .. } | GitOperation::Branches { .. }
                ),
                "unexpected foreground operation: {operation:?}"
            );
        }
    }
    pub(super) fn drain_details(operations: &Receiver<GitOperation>) {
        while let Ok(operation) = operations.try_recv() {
            assert!(
                matches!(operation, GitOperation::RevisionFile { .. }),
                "unexpected operation: {operation:?}"
            );
        }
    }
    pub(super) fn review(&self, app: &mut App, operations: &Receiver<GitOperation>) {
        Self::drain_background(operations);
        app.execute_command("git-merge-branch").unwrap();
        let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        let GitOperation::PrepareMerge {
            repository,
            source,
            guard,
        } = &operation
        else {
            panic!("expected prepare merge")
        };
        assert_eq!(source, "refs/heads/feature");
        let id = app.merge_ui.pending.as_ref().unwrap().id;
        let plan = self
            .provider()
            .prepare_merge(repository, source, guard.clone())
            .unwrap();
        app.apply_git_service_event(GitServiceEvent::Completed {
            id,
            operation,
            result: Box::new(Ok(GitResponse::PreparedMerge(Box::new(plan)))),
            state: GitServiceState::Completed,
            coalesced: false,
        });
        assert!(app.merge_ui.review.is_some());
    }
    pub(super) fn enter_conflicted_merge(&self, app: &mut App) {
        let repo = self.repository();
        let plan = self
            .provider()
            .prepare_merge(&repo, "refs/heads/feature", BufferRevisionGuard::new())
            .unwrap();
        let applied = self.provider().apply_merge(&repo, &plan).unwrap();
        app.show_git_conflicts(applied.inventory, true);
    }
}
impl Drop for MergeFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn merge_ui_preview_predictions_cancel_and_duplicate_approval() {
    for (divergent, conflict, prediction) in [
        (false, false, "Fast-forward"),
        (true, false, "Clean merge"),
        (true, true, "conflict resolution"),
    ] {
        let fixture = MergeFixture::new(divergent, conflict);
        let original = fixture.git(&["rev-parse", "HEAD"]);
        let (mut app, operations) = fixture.app();
        fixture.review(&mut app, &operations);
        let snapshot = app.merge_review_snapshot().unwrap();
        assert!(snapshot.message.unwrap().contains(prediction));
        assert_eq!(
            snapshot.rows[snapshot.selected.unwrap()].identity,
            "cancel".into()
        );
        assert_eq!(
            snapshot.rows[snapshot.selected.unwrap()].label,
            "[C]ancel merge"
        );
        assert_eq!(
            snapshot.rows[snapshot.rows.len() - 2].label,
            "[A]pprove merge"
        );
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(app.merge_ui.review.is_none());
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), original);
        assert!(operations.try_recv().is_err());
        fixture.review(&mut app, &operations);
        press(&mut app, 'a');
        assert!(matches!(
            operations.recv_timeout(Duration::from_secs(1)).unwrap(),
            GitOperation::Mutate {
                mutation: GitMutation::Merge(_),
                ..
            }
        ));
        app.approve_merge_review();
        assert!(operations.try_recv().is_err());
    }
}

#[test]
fn merge_ui_noop_and_dirty_repository_disable_mutation() {
    let fixture = MergeFixture::new(false, false);
    fixture.git(&["merge", "--ff-only", "feature"]);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    assert!(
        matches!(&app.merge_ui.review.as_ref().unwrap().plan, ReviewPlan::Merge(plan) if matches!(plan.outcome, MergePreviewOutcome::AlreadyContained))
    );
    assert!(!app.merge_ui.review.as_ref().unwrap().approval_available());
    app.approve_merge_review();
    assert!(operations.try_recv().is_err());
    app.cancel_merge_review();
    let branches = app.active().buffer;
    app.open_file(fixture.0.join("file")).unwrap();
    app.edit(Transaction::insert(0, "dirty\n"));
    app.active_mut().retarget(branches);
    let row = app
        .git_state
        .branch_rows()
        .iter()
        .position(|r| r.branch.as_ref().is_some_and(|b| b.name == "feature"))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    MergeFixture::drain_background(&operations);
    context_action(&mut app, 'm');
    assert!(operations.try_recv().is_err());
    assert!(app.status.contains("save repository file buffers"));
}

#[test]
fn merge_ui_late_request_never_consumes_newer_pending_review() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    app.prepare_branch_merge();
    let GitOperation::PrepareMerge {
        repository,
        source,
        guard,
    } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!()
    };
    let old_id = app.merge_ui.pending.as_ref().unwrap().id;
    let old_plan = fixture
        .provider()
        .prepare_merge(&repository, &source, guard)
        .unwrap();
    app.prepare_branch_merge();
    let GitOperation::PrepareMerge {
        repository,
        source,
        guard,
    } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!()
    };
    let new_id = app.merge_ui.pending.as_ref().unwrap().id;
    let new_plan = fixture
        .provider()
        .prepare_merge(&repository, &source, guard)
        .unwrap();
    app.receive_merge_plan(Some(old_id), ReviewPlan::Merge(Box::new(old_plan)));
    assert_eq!(app.merge_ui.pending.as_ref().unwrap().id, new_id);
    app.receive_merge_plan(Some(new_id), ReviewPlan::Merge(Box::new(new_plan)));
    assert!(app.merge_ui.review.is_some());
}

#[test]
fn merge_ui_navigation_detach_and_buffer_revisions_invalidate_authority() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    let branches = app.active().buffer;
    app.open_file(fixture.0.join("file")).unwrap();
    let file = app.active().buffer;
    app.active_mut().retarget(branches);
    let row = app
        .git_state
        .branch_rows()
        .iter()
        .position(|r| r.branch.as_ref().is_some_and(|b| b.name == "feature"))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    fixture.review(&mut app, &operations);
    app.buffers[file].apply(&Transaction::insert(0, "edit"));
    assert!(!app.merge_ui.review.as_ref().unwrap().approval_available());
    app.cancel_merge_review();
    assert!(app.buffers[file].undo());
    app.buffers[file].save(false).unwrap();
    fixture.review(&mut app, &operations);
    app.active_mut().replace_selection(Selection::point(0));
    app.approve_merge_review();
    assert!(app.merge_ui.review.is_none());
    assert!(operations.try_recv().is_err());
    app.active_mut().replace_selection(Selection::point(offset));
    fixture.review(&mut app, &operations);
    app.persistent_session = true;
    app.request_detach();
    assert!(app.merge_ui.review.is_none());
}

#[test]
fn merge_ui_details_have_back_without_approval_and_drop_late_results() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    app.merge_ui.review.as_mut().unwrap().focus = 0;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.details_request.unwrap();
    let GitOperation::RevisionFile {
        repository,
        comparison,
        file,
        split,
    } = &operation
    else {
        panic!()
    };
    let result = fixture
        .provider()
        .revision_file(repository, comparison, file, *split)
        .unwrap();
    assert_eq!(
        app.merge_review_snapshot()
            .unwrap()
            .rows
            .iter()
            .rev()
            .nth(1)
            .unwrap()
            .identity,
        "back".into()
    );
    press(&mut app, 'a');
    assert!(operations.try_recv().is_err());
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.merge_ui.review.as_ref().unwrap().detail.is_none());
    assert!(!app.receive_merge_detail(Some(id), result));
    assert_eq!(app.merge_ui.review.as_ref().unwrap().focus, 0);
}

#[test]
fn merge_ui_acknowledgment_treats_letters_as_text_and_registry_supports_chords() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    let review = app.merge_ui.review.as_mut().unwrap();
    review.requires_ack = true;
    review.focus = review.rows.len();
    for c in "ca".chars() {
        press(&mut app, c);
    }
    assert_eq!(app.merge_ui.review.as_ref().unwrap().acknowledgment, "ca");
    assert!(operations.try_recv().is_err());
    let review = app.merge_ui.review.as_mut().unwrap();
    review.acknowledgment = "main".into();
    review.cursor = 4;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let mut bindings = app
        .keymap
        .bindings()
        .iter()
        .filter(|b| b.target != BindingTarget::Editor(EditorCommand::MergeReviewApprove))
        .cloned()
        .collect::<Vec<_>>();
    bindings.push(Binding::implemented_in(
        &[Mode::Normal],
        BindingScope::GitMergeReview,
        [crate::keymap::Key::char('q'), crate::keymap::Key::char('q')],
        EditorCommand::MergeReviewApprove,
    ));
    app.keymap = crate::keymap::Keymap::new(bindings).unwrap().into();
    press(&mut app, 'q');
    assert!(operations.try_recv().is_err());
    press(&mut app, 'q');
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(1)).unwrap(),
        GitOperation::Mutate {
            mutation: GitMutation::Merge(_),
            ..
        }
    ));
}

#[test]
fn merge_ui_only_a_cancelled_review_says_it_was_cancelled() {
    use crate::app::git_merges::ReviewIntent;
    const CANCELLED: &str = "Git review cancelled; no reviewed mutation was submitted";
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    app.status = "before".into();
    fixture.review(&mut app, &operations);
    assert_ne!(app.status, CANCELLED);
    MergeFixture::drain_details(&operations);
    press(&mut app, 'c');
    assert!(app.merge_ui.review.is_none());
    assert_eq!(app.status, CANCELLED);
    assert_eq!(app.displayed_status_message(), format!("c ({CANCELLED})"));

    // With no review open there is nothing to cancel.
    app.status = "before".into();
    app.cancel_merge_review();
    assert_eq!(app.status, "before");
    // Neither is there in a page that only shows the sides of a conflict.
    app.merge_ui.review = Some(crate::app::git_merge_review::MergeReview::new(
        crate::app::git_merges::ReviewPlan::Sides,
        false,
    ));
    app.cancel_merge_review();
    assert!(app.merge_ui.review.is_none());
    assert_eq!(app.status, "before");

    fixture.enter_conflicted_merge(&mut app);
    app.status = "before".into();
    app.request_conflict_resolution(crate::git::ResolutionChoice::Current);
    assert!(app.merge_ui.pending.is_some());
    assert_ne!(app.status, CANCELLED);
    for intent in [ReviewIntent::Abort, ReviewIntent::Continue] {
        if intent == ReviewIntent::Continue {
            app.merge_ui.inventory.as_mut().unwrap().entries.clear();
        }
        app.status = "before".into();
        app.request_merge_completion(intent);
        assert!(app.merge_ui.pending.is_some(), "{}", app.status);
        assert_ne!(app.status, CANCELLED);
    }
}

/// Two files in conflict, with the list open in the active pane.
fn two_conflicts(fixture: &MergeFixture) -> (App, Receiver<GitOperation>, ConflictInventory) {
    for branch in ["feature", "main"] {
        fixture.git(&["checkout", "-q", branch]);
        fs::write(fixture.0.join("second"), format!("{branch}\n")).unwrap();
        fixture.commit("second");
    }
    let (mut app, operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let inventory = app.merge_ui.inventory.clone().unwrap();
    assert_eq!(inventory.entries.len(), 2);
    MergeFixture::drain_background(&operations);
    (app, operations, inventory)
}

fn caret_on(app: &mut App, path: &str) {
    let row = app
        .merge_ui
        .rows
        .iter()
        .position(|row| row.as_deref() == Some(Path::new(path)))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
}

/// The list is often read again while a review is being prepared. An answer
/// that changes nothing must not cost the person that review.
#[test]
fn merge_ui_review_survives_a_list_answer_that_says_nothing_new() {
    for changed in [false, true] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations, mut inventory) = two_conflicts(&fixture);
        app.refresh_conflict_inventory();
        let list = app.merge_ui.conflict_read.as_ref().unwrap().0;
        let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        caret_on(&mut app, "second");
        app.request_conflict_resolution(crate::git::ResolutionChoice::Current);
        let GitOperation::PrepareResolution {
            repository,
            path,
            choice,
            guard,
        } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!("expected a resolution")
        };
        let review = app.merge_ui.pending.as_ref().unwrap().id;
        let plan = fixture
            .provider()
            .prepare_resolution(&repository, &path, choice, guard)
            .unwrap();
        if changed {
            inventory
                .entries
                .retain(|entry| entry.path == Path::new("second"));
        }
        app.receive_conflict_inventory(Some(list), inventory);
        assert_eq!(app.selected_conflict().unwrap().path, Path::new("second"));
        app.receive_merge_plan(Some(review), ReviewPlan::Resolution(Box::new(plan)));
        assert_eq!(app.merge_ui.review.is_some(), !changed);
        assert_eq!(
            app.status.contains("changed before the review was ready"),
            changed,
            "{}",
            app.status
        );
    }
}

#[test]
fn merge_ui_background_refresh_keeps_a_request_to_open_the_list() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    let branches = app.active().buffer;
    fixture.enter_conflicted_merge(&mut app);
    let inventory = app.merge_ui.inventory.clone().unwrap();
    for moved_on in [false, true] {
        app.active_mut().retarget(branches);
        app.open_git_conflicts();
        app.refresh_conflict_inventory();
        while operations.try_recv().is_ok() {}
        if moved_on {
            app.execute_editor_command(EditorCommand::NewBuffer)
                .unwrap();
        }
        let id = app.merge_ui.conflict_read.as_ref().unwrap().0;
        app.receive_conflict_inventory(Some(id), inventory.clone());
        assert_eq!(app.active_buffer().is_git_conflicts(), !moved_on);
    }
}

#[test]
fn merge_ui_caret_follows_its_file_in_a_pane_without_focus() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations, mut inventory) = two_conflicts(&fixture);
    caret_on(&mut app, "second");
    let list = app.active_pane;
    app.execute_editor_command(EditorCommand::SplitVertical)
        .unwrap();
    assert_ne!(app.active_pane, list);
    app.execute_editor_command(EditorCommand::NewBuffer)
        .unwrap();
    let before = app.active().selection.clone();
    inventory
        .entries
        .retain(|entry| entry.path == Path::new("second"));
    app.show_git_conflicts(inventory, false);
    assert_eq!(app.active().selection, before);
    let buffer = app.merge_ui.conflict_buffer.unwrap();
    let row = app.buffers[buffer].offset_to_row(app.panes[&list].head());
    assert_eq!(app.merge_ui.rows[row].as_deref(), Some(Path::new("second")));
}

#[test]
fn merge_ui_approval_shows_its_progress_and_result() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    press(&mut app, 'a');
    assert_eq!(app.displayed_status_message(), "a (merging…)");
    let GitOperation::Mutate { mutation, .. } =
        operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!("approval must submit the merge")
    };
    let action = app.action_feedback.as_ref().map(|feedback| feedback.id);
    app.apply_git_mutation_result(
        mutation,
        vec![],
        Some("merged feature".into()),
        None,
        GitServiceState::Completed,
        action,
    );
    assert_eq!(app.displayed_status_message(), "a (merged feature)");
}

#[test]
fn merge_ui_conflict_list_heading_describes_the_operation() {
    use crate::git::RepositoryOperation as Operation;
    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let heading = |app: &App| {
        app.active_buffer()
            .to_string()
            .lines()
            .next()
            .unwrap()
            .to_owned()
    };
    let other = fixture.git(&["rev-parse", "feature"]);
    assert_eq!(
        heading(&app),
        format!(
            "# Merge in progress · Current: main · Other: {}",
            &other[..8]
        )
    );
    let inventory = app.merge_ui.inventory.clone().unwrap();
    for (operation, expected) in [
        (Operation::Idle, "# Unresolved conflicts"),
        (Operation::Rebase, "# Rebase in progress · Current: main"),
        (Operation::CherryPick, "# Cherry-pick in progress · "),
        (Operation::Revert, "# Revert in progress · "),
        (Operation::Bisect, "# Bisect in progress · "),
        (Operation::Other, "# Git operation in progress · "),
    ] {
        let mut inventory = inventory.clone();
        inventory.operation = operation;
        app.show_git_conflicts(inventory, false);
        assert!(heading(&app).starts_with(expected), "{}", heading(&app));
    }
    let mut finished = inventory;
    finished.entries.clear();
    for (operation, expected) in [
        (Operation::CherryPick, "# Cherry-pick in progress"),
        (Operation::Revert, "# Revert in progress"),
        (Operation::Bisect, "# Bisect in progress"),
    ] {
        finished.operation = operation;
        app.show_git_conflicts(finished.clone(), false);
        assert_eq!(heading(&app), expected);
    }
    finished.operation = Operation::Idle;
    app.show_git_conflicts(finished, false);
    assert_eq!(
        app.active_buffer().to_string(),
        "# No merge in progress\n\nNo conflicts"
    );
}

#[test]
fn merge_ui_stale_inventory_preserves_new_request_and_does_not_steal_focus() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let original = app.merge_ui.inventory.clone().unwrap();
    app.open_git_conflicts();
    let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let old = app.merge_ui.conflict_read.as_ref().unwrap().0;
    app.open_git_conflicts();
    let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let new = app.merge_ui.conflict_read.as_ref().unwrap().0;
    app.receive_conflict_inventory(Some(old), original.clone());
    assert_eq!(app.merge_ui.conflict_read.as_ref().unwrap().0, new);
    app.execute_editor_command(EditorCommand::NewBuffer)
        .unwrap();
    let scratch = app.active().buffer;
    app.receive_conflict_inventory(Some(new), original.clone());
    assert_eq!(app.active().buffer, scratch);
    assert_eq!(app.merge_ui.inventory, Some(original));
}

#[test]
fn merge_ui_region_resolution_staging_preserves_undo_and_drops_resolved_row() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let row = app.active_buffer().line_to_offset(2);
    app.active_mut().replace_selection(Selection::point(row));
    app.open_git_conflict();
    let file = app.active().buffer;
    let original = app.active_buffer().to_string();
    app.choose_conflict_region(false);
    assert_eq!(app.active_buffer().to_string(), "current\n");
    app.buffers[file].save(false).unwrap();
    MergeFixture::drain_background(&operations);
    app.request_conflict_resolution(ResolutionChoice::SavedFile {
        allow_literal_markers: false,
    });
    let GitOperation::PrepareResolution {
        repository,
        path,
        choice,
        guard,
    } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!()
    };
    let id = app.merge_ui.pending.as_ref().unwrap().id;
    let plan = fixture
        .provider()
        .prepare_resolution(&repository, &path, choice, guard)
        .unwrap();
    app.receive_merge_plan(Some(id), ReviewPlan::Resolution(Box::new(plan)));
    app.approve_merge_review();
    let GitOperation::Mutate { mutation, .. } =
        operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!()
    };
    let GitMutation::ResolveConflict(plan) = &mutation else {
        panic!()
    };
    fixture
        .provider()
        .resolve_conflict(&repository, plan)
        .unwrap();
    app.apply_git_mutation_result(
        mutation,
        vec![path],
        None,
        None,
        GitServiceState::Completed,
        None,
    );
    assert_eq!(app.status, "staged reviewed resolution of file");
    let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.conflict_read.as_ref().unwrap().0;
    app.receive_conflict_inventory(Some(id), fixture.provider().conflicts(&repository).unwrap());
    assert!(app.merge_ui.inventory.as_ref().unwrap().entries.is_empty());
    assert_eq!(app.key_binding_scope(), BindingScope::Global);
    assert!(app.buffers[file].undo());
    assert_eq!(app.buffers[file].to_string(), original);
    assert!(app.buffers[file].dirty);
    assert_eq!(fixture.git(&["show", ":file"]), "current");
    assert!(fixture.git(&["ls-files", "-u"]).is_empty());
}

#[test]
fn merge_ui_physical_branch_and_conflict_namespaces_use_registry() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    let service = app.ports.git_service.take();
    press(&mut app, ' ');
    press(&mut app, 'g');
    press(&mut app, 'b');
    assert!(app.active_buffer().is_git_branches());
    app.ports.git_service = service;
    let row = app
        .git_state
        .branch_rows()
        .iter()
        .position(|r| r.branch.as_ref().is_some_and(|b| b.name == "feature"))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    context_action(&mut app, 'm');
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(1)).unwrap(),
        GitOperation::PrepareMerge { .. }
    ));
    app.cancel_merge_review();
    press(&mut app, ' ');
    press(&mut app, 'g');
    press(&mut app, 'c');
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(operation, GitOperation::Conflicts { .. }));
    let id = app.merge_ui.conflict_read.as_ref().unwrap().0;
    app.receive_conflict_inventory(
        Some(id),
        fixture.provider().conflicts(&fixture.repository()).unwrap(),
    );
    assert!(app.active_buffer().is_git_conflicts());
    assert!(!app.command_capabilities().git_merge_active.is_available());
}

#[test]
fn merge_ui_backward_cross_file_navigation_selects_last_region() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let marker = "<<<<<<< Current\ncurrent\n=======\nother\n>>>>>>> Other\n";
    fs::write(
        fixture.0.join("first"),
        format!("{marker}between\n{marker}"),
    )
    .unwrap();
    fs::write(fixture.0.join("last"), marker).unwrap();
    let mut inventory = app.merge_ui.inventory.clone().unwrap();
    let mut first = inventory.entries[0].clone();
    first.path = "first".into();
    let mut last = first.clone();
    last.path = "last".into();
    inventory.entries = vec![first, last];
    app.show_git_conflicts(inventory, false);
    app.open_file(fixture.0.join("last")).unwrap();
    app.active_mut().replace_selection(Selection::point(0));
    app.focus_conflict_region(false, true);
    assert_eq!(
        app.active_buffer().path.as_deref(),
        Some(fixture.0.join("first").as_path())
    );
    let regions =
        crate::git::conflict_regions::parse_conflict_regions(&app.active_buffer().to_string(), 7)
            .unwrap();
    assert_eq!(app.active().head(), regions.last().unwrap().range.start);
}

#[test]
fn merge_ui_geometry_pages_tall_and_small_reviews_without_losing_back_focus() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    let review = app.merge_ui.review.as_mut().unwrap();
    review.rows = (0..600).map(|i| format!("file {i}")).collect();
    review.focus = 599;
    app.merge_ui.editor_area = Some(crate::layout::Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 800,
    });
    app.reflow_merge_review();
    let snapshot = app.merge_review_snapshot().unwrap();
    assert!(snapshot.row_offset >= 90);
    assert_eq!(snapshot.rows[snapshot.selected.unwrap()].label, "file 599");
    let root_scroll = app.merge_ui.review.as_ref().unwrap().root_scroll;
    let review = app.merge_ui.review.as_mut().unwrap();
    review.detail = Some((0..800).map(|i| format!("detail {i}")).collect());
    review.detail_scroll = 799;
    let detail = app.merge_review_snapshot().unwrap();
    assert_eq!(detail.rows[0].label, "detail 799");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(
        app.merge_ui.review.as_ref().unwrap().root_scroll,
        root_scroll
    );
    assert_eq!(app.merge_ui.review.as_ref().unwrap().focus, 599);
    app.merge_ui.editor_area = Some(crate::layout::Rect {
        x: 0,
        y: 0,
        width: 28,
        height: 8,
    });
    app.reflow_merge_review();
    let snapshot = app.merge_review_snapshot().unwrap();
    assert_eq!(snapshot.rows[snapshot.selected.unwrap()].label, "file 599");
    assert_eq!(snapshot.rows.last().unwrap().identity, "cancel".into());
    assert_eq!(
        snapshot.rows[snapshot.rows.len() - 2].identity,
        "approve".into()
    );
}

#[test]
fn merge_ui_continue_is_disabled_until_all_index_stages_are_resolved() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    assert!(app.command_capabilities().git_merge_active.is_available());
    let reason = app
        .command_capabilities()
        .git_merge_continue
        .reason()
        .unwrap()
        .to_owned();
    assert!(reason.contains("unmerged index entries"));
    app.open_context_actions();
    let snapshots = app.overlay_snapshots();
    let continuation = snapshots
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.label == "c")
        .unwrap();
    assert!(!continuation.available);
    assert_eq!(continuation.trailing_detail, reason);
    let abort = snapshots
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.label == "A")
        .unwrap();
    assert!(abort.available);
}

#[test]
fn merge_ui_conflicted_preview_details_include_the_simulated_result() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    app.merge_ui.inventory = Some(fixture.provider().conflicts(&fixture.repository()).unwrap());
    fixture.review(&mut app, &operations);
    let review = app.merge_ui.review.as_mut().unwrap();
    let ReviewPlan::Merge(plan) = &review.plan else {
        panic!()
    };
    review.focus = plan.comparison.files.len().max(1);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.details_request.unwrap();
    let GitOperation::ConflictSides { repository, entry } = &operation else {
        panic!()
    };
    let sides = fixture
        .provider()
        .conflict_sides(repository, entry)
        .unwrap();
    let entry = *entry.clone();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Ok(GitResponse::ConflictSides { entry, sides })),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.details_request.unwrap();
    let GitOperation::RevisionFile {
        repository,
        comparison,
        file,
        split,
    } = &operation
    else {
        panic!()
    };
    assert!(*split);
    let result = fixture
        .provider()
        .revision_file(repository, comparison, file, *split)
        .unwrap();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Ok(GitResponse::RevisionFile(result))),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    let detail = app
        .merge_ui
        .review
        .as_ref()
        .unwrap()
        .detail
        .as_ref()
        .unwrap()
        .join("\n");
    for label in ["Base", "Current", "Other", "Provisional Result"] {
        assert!(detail.contains(label), "{detail}");
    }
    assert!(detail.contains("<<<<<<<"));
    assert!(detail.contains("Other (stage 3): refs/heads/feature"));
    assert!(operations.try_recv().is_err());
}

#[test]
fn merge_ui_submitted_commit_survives_close_attempts_and_detach_until_result() {
    for edit_message in [false, true] {
        let fixture = MergeFixture::new(true, false);
        fixture.git(&["merge", "--no-ff", "--no-commit", "feature"]);
        let (mut app, operations) = fixture.app();
        app.request_merge_completion(crate::app::git_merges::ReviewIntent::Continue);
        let GitOperation::PrepareMergeCompletion { repository, guard } =
            operations.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!()
        };
        let plan = fixture
            .provider()
            .prepare_merge_completion(&repository, guard)
            .unwrap();
        let guard = plan.guard.clone();
        let id = app.merge_ui.pending.as_ref().unwrap().id;
        app.receive_merge_plan(
            Some(id),
            ReviewPlan::Completion(
                Box::new(plan),
                crate::app::git_merges::ReviewIntent::Continue,
            ),
        );
        app.approve_merge_review();
        let message = app.merge_ui.commit_buffer.unwrap();
        app.commit_staged(message);
        let GitOperation::Mutate { mutation, .. } =
            operations.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!()
        };
        assert!(app.merge_ui.commit_request.is_some());
        app.commit_staged(message);
        assert!(operations.try_recv().is_err());
        app.close_buffer(message);
        app.close_buffer_discarding(message);
        app.close_buffer_returning_from_commit(message);
        app.request_view_quit(true);
        assert!(!app.closed_buffers.contains(&message));
        assert!(!app.should_quit);
        assert!(guard.is_valid());
        app.persistent_session = true;
        app.request_detach();
        // The host lets the client go before Git answers.
        assert!(app.take_persistent_exit_request().is_some());
        assert!(guard.is_valid());
        let request = app.merge_ui.commit_request.unwrap();
        if edit_message {
            app.insert_text("New message edits while merge hook runs\n");
            assert!(
                app.buffers[message]
                    .to_string()
                    .contains("New message edits")
            );
        }
        let message_before = app.buffers[message].to_string();
        let GitMutation::CommitMerge {
            plan,
            message: text,
        } = &mutation
        else {
            panic!()
        };
        fixture
            .provider()
            .commit_merge(&repository, plan, text)
            .unwrap();
        app.apply_git_mutation_result_for_request(
            mutation,
            vec![],
            Some("committed".into()),
            None,
            (Some(request), GitServiceState::Completed),
            None,
        );
        assert_eq!(app.closed_buffers.contains(&message), !edit_message);
        if edit_message {
            assert_eq!(app.buffers[message].to_string(), message_before);
            assert!(app.status.contains("newer edits were kept"));
        }
        assert!(app.merge_ui.commit_request.is_none());
        assert!(app.merge_ui.commit.is_none());
    }
}

#[test]
fn merge_ui_conflict_refresh_preserves_selected_row_over_the_last_opened_file() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let mut inventory = app.merge_ui.inventory.clone().unwrap();
    let mut next = inventory.entries[0].clone();
    next.path = "second".into();
    inventory.entries.push(next);
    app.show_git_conflicts(inventory.clone(), false);
    app.merge_ui.file = Some(fixture.0.join("file"));
    let row = app
        .merge_ui
        .rows
        .iter()
        .position(|p| p.as_deref() == Some(Path::new("second")))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    app.show_git_conflicts(inventory, false);
    assert_eq!(
        app.selected_conflict().unwrap().path,
        PathBuf::from("second")
    );
}

fn configure_merge_actions(app: &mut App, source: &str) {
    let compiled = crate::keymap::configured::compile_configuration(
        &serde_yaml::from_str(source).unwrap(),
        &app.keymap,
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
}

#[test]
fn merge_acknowledgment_actions_preserve_cursor_semantics_and_pending_sequences() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    configure_merge_actions(
        &mut app,
        "key-tables:\n  merge-acknowledgment:\n    bind:\n      Any-Left: null\n      F2: move-left\n      Enter: move-left\n      Any-Right: null\n      F3: move-right\n      Any-Backspace: null\n      F4: backspace\n      Any-Delete: null\n      F5: delete\n  git-merge-input-normal:\n    bind:\n      F6 F7: git-review-enter\n      Left: git-review-next\n",
    );
    let review = app.merge_ui.review.as_mut().unwrap();
    review.requires_ack = true;
    review.focus = review.rows.len();
    review.acknowledgment = "a\u{301}bc".into();
    review.cursor = 4;
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    key(&mut app, KeyCode::Function(2), Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.merge_ui.review.as_ref().unwrap().cursor, 2);
    key(&mut app, KeyCode::Function(2), Modifiers::NONE);
    assert_eq!(
        app.merge_ui.review.as_ref().unwrap().cursor,
        1,
        "legacy cursor stepping counts scalar characters"
    );
    key(&mut app, KeyCode::Function(3), Modifiers::NONE);
    key(&mut app, KeyCode::Function(5), Modifiers::NONE);
    assert_eq!(
        app.merge_ui.review.as_ref().unwrap().acknowledgment,
        "a\u{301}c"
    );
    key(&mut app, KeyCode::Function(4), Modifiers::NONE);
    assert_eq!(app.merge_ui.review.as_ref().unwrap().acknowledgment, "c");
    assert_eq!(
        app.merge_ui.keys.len(),
        1,
        "editing leaves the pending scoped sequence intact"
    );
    let help = crate::help::render(
        crate::help::HelpTopic::GitMergeReview,
        crate::command::GrammarKind::Runyte,
        BindingScope::GitMergeInput,
        &app.keymap,
        false,
    );
    assert!(help.contains("F2/Enter"));
    assert!(
        !help
            .lines()
            .any(|line| line.trim_start().starts_with("Enter ") && line.contains("Inspect"))
    );
    let snapshot = app.merge_review_snapshot().unwrap();
    assert_eq!(
        snapshot.actions[0].key_hint, "F6 F7",
        "UI-owned Enter is hidden from scoped discovery"
    );
    assert!(
        !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
    );
    assert!(
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Left)))
    );
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert!(!app.merge_ui.review.as_ref().unwrap().input_focused());
    assert!(operations.try_recv().is_err());
    let review = app.merge_ui.review.as_mut().unwrap();
    review.focus = review.rows.len();
    key(&mut app, KeyCode::Left, Modifiers::NONE);
    assert!(
        !app.merge_ui.review.as_ref().unwrap().input_focused(),
        "released UI key reaches the scoped action"
    );
}

#[test]
fn merge_prefix_reset_preserves_default_alias_policy_and_can_be_reassigned() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    configure_merge_actions(
        &mut app,
        "key-tables:\n  git-merge-review-normal:\n    bind:\n      F6 F7: git-review-next\n",
    );
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    key(&mut app, KeyCode::Char('c'), Modifiers::CONTROL);
    assert!(
        app.merge_ui.review.is_some(),
        "inherited Ctrl-c does not interrupt a pending prefix"
    );
    assert!(app.merge_ui.keys.is_empty());
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::ALT);
    assert!(app.merge_ui.review.is_some());
    assert!(app.merge_ui.keys.is_empty());
    configure_merge_actions(
        &mut app,
        "key-tables:\n  merge-prefix:\n    bind:\n      Any-Esc: null\n      F8: reset-and-continue\n  git-merge-review-normal:\n    bind:\n      F6 Esc: git-review-next\n      F8: git-review-cancel\n",
    );
    app.merge_ui.review.as_mut().unwrap().focus = 0;
    let focus = app.merge_ui.review.as_ref().unwrap().focus;
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.merge_ui.review.as_ref().unwrap().focus, focus + 1);
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.merge_ui.review.is_none());
    assert!(operations.try_recv().is_err());
}
