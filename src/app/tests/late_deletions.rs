// SPDX-License-Identifier: MPL-2.0

//! Git, and then the session of a worktree, are asked before the question to
//! delete a branch or to remove a worktree opens. Whoever has pressed a key by
//! then is not asked, and has to hear about it.

use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app, refused, run_command};
use super::*;
use crate::git::GitProvider;
use std::{cell::RefCell, sync::mpsc::Receiver};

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
    ask(&mut app, row);
    (app, operations)
}

fn ask(app: &mut App, row: &str) {
    let text = app.active_buffer().to_string();
    let row = text.lines().position(|line| line.contains(row)).unwrap();
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    context_action(app, 'D');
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

/// A newer request takes the place of an older one of any kind, whichever of
/// them Git answers first.
#[test]
fn a_replaced_deletion_says_nothing_and_leaves_the_newer_question() {
    let fixture = MergeFixture::new(true, false);
    fixture.git(&["branch", "plain"]);
    linked(&fixture);
    // Nothing changes the repository, so Git says everything only once.
    let said = RefCell::new(BTreeMap::new());
    let git_says = |operation: &GitOperation| -> GitResponse {
        said.borrow_mut()
            .entry(format!("{operation:?}"))
            .or_insert_with(|| git_says(&fixture, operation))
            .clone()
    };
    let reply = |app: &mut App, operations: &Receiver<GitOperation>| {
        answer(app, operations, |operation| Ok(git_says(operation)));
    };
    let plain = ("git-branches", "plain");
    let cascade = ("git-branches", "feature");
    let removal = ("git-worktrees", "linked-tree");
    // The older request, whether its checkout has been reviewed, the newer one,
    // whether the older one fails, and whether the newer one is answered first.
    // Every case starts an editor of its own, so these are not all of them:
    // each pair in the order that can go wrong, then a failure in each place an
    // older request waits in, and an answer that finds the question open.
    for (older, second_stage, newer, fails, newest_first) in [
        (plain, false, cascade, false, false),
        (plain, false, removal, false, false),
        (cascade, false, plain, false, false),
        (cascade, false, removal, false, true),
        (cascade, true, cascade, false, false),
        (cascade, true, plain, false, false),
        (cascade, true, removal, false, false),
        (removal, false, plain, false, false),
        (removal, false, cascade, false, false),
        (plain, false, cascade, true, false),
        (cascade, false, removal, true, false),
        (removal, false, plain, true, false),
        (plain, false, cascade, false, true),
    ] {
        let case = format!("{older:?} {second_stage} {newer:?} {fails} {newest_first}");
        // Both lists are open, so that going to the other asks nothing.
        let (mut app, operations) = git_app(&fixture);
        let mut lists = BTreeMap::new();
        for list in ["git-branches", "git-worktrees"] {
            run_command(&mut app, list);
            reply(&mut app, &operations);
            while operations.try_recv().is_ok() {}
            app.git_state.action_origins_mut().clear();
            lists.insert(list, app.active().buffer);
        }
        app.active_mut().retarget(lists[older.0]);
        ask(&mut app, older.1);
        if second_stage {
            reply(&mut app, &operations);
        }
        let old_id = *app.git_state.action_origins_mut().keys().next().unwrap();
        let old = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        app.active_mut().retarget(lists[newer.0]);
        ask(&mut app, newer.1);
        let late = |app: &mut App| {
            let before = (
                app.status.clone(),
                app.displayed_status_message().to_owned(),
            );
            let result = if fails {
                Err(refused("git"))
            } else {
                Ok(git_says(&old))
            };
            app.apply_git_service_event(GitServiceEvent::Completed {
                id: old_id,
                operation: old.clone(),
                state: if fails {
                    GitServiceState::Failed
                } else {
                    GitServiceState::Completed
                },
                result: Box::new(result),
                coalesced: false,
            });
            let after = (
                app.status.clone(),
                app.displayed_status_message().to_owned(),
            );
            assert_eq!(after, before, "{case}");
            assert_eq!(app.unread_notification_counts().warnings, 0, "{case}");
        };
        if !newest_first {
            late(&mut app);
            assert!(app.git_branch_deletion.is_none(), "{case}");
            assert!(app.git_worktree_removal.is_none(), "{case}");
        } else {
            // Only the newer answer is left for `reply`.
            app.git_state.action_origins_mut().remove(&old_id);
        }
        reply(&mut app, &operations);
        if newer == cascade {
            reply(&mut app, &operations);
        }
        if newest_first {
            late(&mut app);
        }
        assert!(operations.try_recv().is_err(), "{case}");
        // Windows asks its session service, which is missing here.
        if cfg!(windows) && newer != plain {
            continue;
        }
        if newer == removal {
            assert!(app.git_branch_deletion.is_none(), "{case}");
            assert!(app.git_worktree_removal.is_some(), "{case}");
        } else {
            let asked = app.git_branch_deletion.as_ref().expect(&case);
            assert_eq!(asked.plan.branch, newer.1, "{case}");
            assert_eq!(asked.cascade.is_some(), newer == cascade, "{case}");
            assert!(app.git_worktree_removal.is_none(), "{case}");
        }
    }
}

/// The failed review of a checkout leaves its cascade behind, which must not
/// take the answer of a later removal for the review it waits for.
#[test]
fn a_removal_after_a_failed_cascade_asks_for_the_worktree() {
    let fixture = MergeFixture::new(true, false);
    linked(&fixture);
    let (mut app, operations) = asked(&fixture, "git-branches", "feature");
    answer(&mut app, &operations, |_| Err(refused("git worktree")));
    assert!(app.status.contains("refused"), "{:?}", app.status);
    assert!(app.git_branch_deletion.is_none());
    run_command(&mut app, "git-worktrees");
    reply(&fixture, &mut app, &operations);
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    ask(&mut app, "linked-tree");
    reply(&fixture, &mut app, &operations);
    assert!(operations.try_recv().is_err(), "the branch was reviewed");
    assert!(app.git_branch_deletion.is_none());
    assert!(!app.status.contains(UNASKED), "{:?}", app.status);
    // Windows asks its session service, which is missing here.
    if !cfg!(windows) {
        assert!(app.git_worktree_removal.is_some(), "{:?}", app.status);
    }
}

/// The reason names what happened: a key, another row or another view.
#[test]
fn an_unopened_deletion_question_names_the_reason() {
    let fixture = MergeFixture::new(true, false);
    type Case = (fn(&mut App), &'static str);
    let cases: [Case; 3] = [
        (|app| press(app, 'l'), "of other input"),
        (|app| press(app, 'k'), "the cursor is on another row"),
        (|app| app.open_scratch_buffer(), "the view changed"),
    ];
    for (act, reason) in cases {
        let (mut app, operations) = asked(&fixture, "git-branches", "feature");
        act(&mut app);
        reply(&fixture, &mut app, &operations);
        assert_eq!(
            app.status,
            format!(
                "the question to delete the branch did not open because {reason}; ask for the deletion again"
            )
        );
    }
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
