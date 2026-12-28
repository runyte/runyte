// SPDX-License-Identifier: MPL-2.0

//! Git, and then the session of a worktree, are asked before the question to
//! delete a branch or to remove a worktree opens. Whoever has pressed a key by
//! then is not asked, and has to hear about it.

use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app, refused, run_command};
use super::*;
use crate::git::GitProvider;
use std::sync::mpsc::Receiver;

const UNASKED: &str = "did not open";

fn git_says(fixture: &MergeFixture, operation: &GitOperation) -> GitResponse {
    let git = fixture.provider();
    match operation {
        GitOperation::Branches { repository } => {
            GitResponse::Branches(git.branch_list(repository).unwrap())
        }
        GitOperation::Worktrees { repository } => {
            GitResponse::Worktrees(git.worktrees(repository).unwrap())
        }
        GitOperation::PrepareBranchDeletion {
            repository,
            branch,
            cascade_checkout,
        } => GitResponse::PreparedBranchDeletion(match cascade_checkout {
            Some(checkout) => git
                .prepare_branch_deletion_through(repository, branch, checkout)
                .unwrap(),
            None => git.prepare_branch_deletion(repository, branch).unwrap(),
        }),
        GitOperation::PrepareWorktreeRemoval { repository, path } => {
            GitResponse::PreparedWorktreeRemoval(
                git.prepare_worktree_removal(repository, path).unwrap(),
            )
        }
        _ => panic!("unexpected {operation:?}"),
    }
}

fn reply(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    answer(app, operations, |operation| {
        Ok(git_says(fixture, operation))
    });
}

fn linked(fixture: &MergeFixture) {
    fixture.git(&["worktree", "add", "-q", "linked-tree", "feature"]);
}

/// The list with the cursor on its row for `feature`, whose deletion has been
/// asked for.
fn asked(fixture: &MergeFixture, list: &str, row: &str) -> (App, Receiver<GitOperation>) {
    let (mut app, operations) = git_app(fixture);
    run_command(&mut app, list);
    reply(fixture, &mut app, &operations);
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    let text = app.active_buffer().to_string();
    let row = text.lines().position(|line| line.contains(row)).unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    context_action(&mut app, 'D');
    (app, operations)
}

fn assert_unasked(app: &App, what: &str, case: &str) {
    assert!(app.git_branch_deletion.is_none(), "{case}");
    assert!(app.git_worktree_removal.is_none(), "{case}");
    assert!(
        app.status.contains(what) && app.status.contains(UNASKED),
        "{case}: {:?}",
        app.status
    );
    assert!(
        app.status.contains("ask for the"),
        "{case}: {:?}",
        app.status
    );
    assert!(app.status_error, "{case}");
    assert_eq!(app.unread_notification_counts().warnings, 1, "{case}");
    let shown = app.displayed_status_message();
    assert!(shown.contains(UNASKED), "{case}: {shown}");
    assert!(app.displayed_status_message_is_error(), "{case}");
}

#[test]
fn a_deletion_question_that_another_key_stopped_says_so() {
    for (list, row, checkout, what) in [
        ("git-branches", "feature", false, "delete the branch"),
        // The checkout is reviewed before the branch.
        ("git-branches", "feature", true, "delete the branch"),
        ("git-worktrees", "linked-tree", true, "remove the worktree"),
    ] {
        let fixture = MergeFixture::new(true, false);
        if checkout {
            linked(&fixture);
        }
        for keys in ["h", "j", "k"] {
            for fails in [false, true] {
                let case = format!("{list} {checkout} {keys} {fails}");
                let (mut app, operations) = asked(&fixture, list, row);
                type_text(&mut app, keys);
                answer(&mut app, &operations, |operation| {
                    if fails {
                        Err(refused("git"))
                    } else {
                        Ok(git_says(&fixture, operation))
                    }
                });
                assert_unasked(&app, what, &case);
                assert!(operations.try_recv().is_err(), "{case}");
            }
        }
    }
}

#[test]
fn a_deletion_question_says_so_after_a_prompt_closes() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = asked(&fixture, "git-branches", "feature");
    type_text(&mut app, ":ab");
    reply(&fixture, &mut app, &operations);
    assert!(app.git_branch_deletion.is_none());
    assert_eq!(app.command, "ab");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let shown = app.displayed_status_message();
    assert!(shown.contains(UNASKED), "{shown}");
}

#[test]
fn the_second_answer_of_a_cascade_says_that_the_question_did_not_open() {
    let fixture = MergeFixture::new(true, false);
    linked(&fixture);
    let (mut app, operations) = asked(&fixture, "git-branches", "feature");
    reply(&fixture, &mut app, &operations);
    assert!(!app.status.contains(UNASKED), "{:?}", app.status);
    press(&mut app, 'h');
    reply(&fixture, &mut app, &operations);
    assert_unasked(&app, "delete the branch", "cascade");
}

#[test]
fn an_undisturbed_or_cancelled_deletion_says_nothing_of_the_kind() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = asked(&fixture, "git-branches", "feature");
    reply(&fixture, &mut app, &operations);
    assert!(app.git_branch_deletion.is_some());
    assert_eq!(app.unread_notification_counts().warnings, 0);

    // `:git-cancel` is the key that stopped this one.
    let (mut app, operations) = asked(&fixture, "git-branches", "feature");
    press(&mut app, 'h');
    let id = *app.git_state.action_origins_mut().keys().next().unwrap();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation: operations.recv_timeout(Duration::from_secs(1)).unwrap(),
        result: Box::new(Err(refused("git"))),
        state: GitServiceState::Cancelled,
        coalesced: false,
    });
    assert!(!app.status.contains(UNASKED), "{:?}", app.status);
    assert_eq!(app.unread_notification_counts().warnings, 0);
}

/// The session of the worktree is asked last.
#[cfg(unix)]
#[test]
fn a_late_session_answer_says_that_the_question_did_not_open() {
    let fixture = MergeFixture::new(true, false);
    linked(&fixture);
    let path = fixture.0.join("linked-tree");
    let git = fixture.provider();
    let repository = fixture.repository();
    for (list, row, what) in [
        ("git-branches", "feature", "delete the branch"),
        ("git-worktrees", "linked-tree", "remove the worktree"),
    ] {
        for keys in ["", "h"] {
            let (mut app, _operations) = asked(&fixture, list, row);
            app.worktree_removal_generation = 7;
            app.worktree_removal_action = app.action_feedback.as_ref().map(|echo| echo.id);
            app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
                plan: git.prepare_worktree_removal(&repository, &path).unwrap(),
                authorization: None,
                origin: Some((app.active().buffer, app.next_action_id)),
                branch: (list == "git-branches").then(|| {
                    git.prepare_branch_deletion_through(&repository, "feature", &path)
                        .unwrap()
                }),
            });
            type_text(&mut app, keys);
            app.apply_workspace_event(WorkspaceEvent::Inspected {
                generation: 7,
                path: path.clone(),
                result: Box::new(Ok(None)),
            });
            if keys.is_empty() {
                assert!(app.git_branch_deletion.is_some() || app.git_worktree_removal.is_some());
                assert_eq!(app.unread_notification_counts().warnings, 0);
            } else {
                assert_unasked(&app, what, list);
            }
        }
    }
}
