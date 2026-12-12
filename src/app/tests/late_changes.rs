// SPDX-License-Identifier: MPL-2.0

//! A Git change that asks first is reported by the key that answered the
//! question, because that was the last thing done. The question itself leaves
//! nothing on the message line, so the result stands there alone.

use super::git_discovery::empty_snapshot;
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app, refused, run_command};
use super::*;
use crate::git::GitProvider;
use std::sync::mpsc::Receiver;

type Ask = fn(&mut App);

fn ask_to_delete_a_branch(app: &mut App) {
    app.git_branch_deletion = Some(BranchDeletionConfirmation {
        plan: BranchDeletionPlan {
            branch: "topic".into(),
            tip: "a".repeat(40),
            upstream: None,
            retaining_branches: vec!["main".into()],
            required_authorization: DeletionAuthorization::Enter,
        },
        cascade: None,
        input: String::new(),
        cursor: 0,
    });
}

fn ask_to_drop_a_stash(app: &mut App) {
    app.git_stash_confirmation = Some(GitStashConfirmation {
        repository: app.git.repository().unwrap().clone(),
        mutation: StashMutation::Drop {
            oid: "a".repeat(40),
        },
        message: "Drop selected stash?".into(),
    });
}

fn ask_to_discard(app: &mut App) {
    app.git_discard_confirmation = Some(GitDiscardConfirmation {
        paths: vec!["file".into()],
        skipped_untracked: 0,
    });
}

fn ask_to_rebase(app: &mut App) {
    app.git_pull_rebase = Some(PullRebaseConfirmation {
        branch: "main".into(),
        upstream: "origin/main".into(),
        ahead: 1,
        behind: 2,
    });
}

/// Git has made the change. `summary` is what it printed about it.
fn changed(app: &mut App, operations: &Receiver<GitOperation>, summary: Option<&str>) {
    answer(app, operations, |operation| {
        let GitOperation::Mutate {
            repository,
            mutation,
            ..
        } = operation
        else {
            panic!("expected a change, got {operation:?}")
        };
        Ok(GitResponse::Mutation {
            mutation: mutation.clone(),
            applied_paths: Vec::new(),
            summary: summary.map(str::to_owned),
            failure: None,
            snapshot: Box::new(Ok(empty_snapshot(repository, 1))),
        })
    });
}

#[test]
fn a_confirmed_git_change_reports_its_result() {
    let cases: &[(&str, Ask, &str)] = &[
        ("branch", ask_to_delete_a_branch, "deleted branch topic"),
        ("stash", ask_to_drop_a_stash, "stash dropped"),
        ("discard", ask_to_discard, "discarded changes"),
        ("rebase", ask_to_rebase, "replayed onto the upstream"),
    ];
    for (case, ask, expected) in cases {
        for summary in [None, Some("Git has done it")] {
            for moved_on in [false, true] {
                let fixture = MergeFixture::new(true, false);
                let (mut app, operations) = git_app(&fixture);
                ask(&mut app);
                key(&mut app, KeyCode::Enter, Modifiers::NONE);
                if moved_on {
                    press(&mut app, 'l');
                }
                changed(&mut app, &operations, summary);
                let shown = app.displayed_status_message();
                if moved_on {
                    assert_eq!(shown, "l (Move right)", "{case}");
                } else {
                    assert!(
                        shown.starts_with(summary.unwrap_or(expected)),
                        "{case}: {shown:?}"
                    );
                }
                assert!(!app.displayed_status_message_is_error(), "{case}");
                // What Git says about a change is kept as well.
                let kept = app.notifications().render().text;
                assert_eq!(
                    kept.contains("Git has done it"),
                    summary.is_some(),
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn a_confirmed_git_change_reports_its_failure() {
    let cases: &[(&str, Ask)] = &[
        ("branch", ask_to_delete_a_branch),
        ("stash", ask_to_drop_a_stash),
        ("discard", ask_to_discard),
        ("rebase", ask_to_rebase),
    ];
    for (case, ask) in cases {
        for moved_on in [false, true] {
            let fixture = MergeFixture::new(true, false);
            let (mut app, operations) = git_app(&fixture);
            ask(&mut app);
            key(&mut app, KeyCode::Enter, Modifiers::NONE);
            if moved_on {
                press(&mut app, 'l');
            }
            answer(&mut app, &operations, |_| Err(refused("git change")));
            let shown = app.displayed_status_message();
            if moved_on {
                assert_eq!(shown, "l (Move right)", "{case}");
            } else {
                assert!(
                    shown.starts_with("`git change` failed"),
                    "{case}: {shown:?}"
                );
                assert!(app.displayed_status_message_is_error(), "{case}");
            }
            assert_eq!(app.unread_notification_counts().errors, 1, "{case}");
        }
    }
}

#[test]
fn a_cancelled_confirmation_says_so() {
    let cases: &[(Ask, &str)] = &[
        (
            ask_to_delete_a_branch,
            "delete cancelled; the branch is still there",
        ),
        (ask_to_drop_a_stash, "stash action cancelled"),
        (ask_to_discard, "discard cancelled; nothing was changed"),
        (
            ask_to_rebase,
            "main was left as it is, still 2 commit(s) behind origin/main",
        ),
        (
            |app| {
                app.git_branch_switch = Some(BranchSwitchConfirmation {
                    repository: app.git.repository().unwrap().clone(),
                    action: BranchSwitch::Checkout {
                        branch: "topic".into(),
                    },
                    input: String::new(),
                    cursor: 0,
                });
            },
            "checkout cancelled; the branch was not changed",
        ),
        (
            |app| app.buffer_discard_confirmation = Some(app.active().buffer),
            "discard cancelled",
        ),
    ];
    for (ask, expected) in cases {
        let fixture = MergeFixture::new(true, false);
        let (mut app, operations) = git_app(&fixture);
        ask(&mut app);
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        let shown = app.displayed_status_message();
        assert!(shown.starts_with(expected), "{expected:?}: {shown:?}");
        assert!(!app.displayed_status_message_is_error());
        assert!(operations.try_recv().is_err(), "{expected}");
        press(&mut app, 'l');
        assert_eq!(app.displayed_status_message(), "l (Move right)");
    }
}

/// The change can also be refused before Git is asked.
#[test]
fn a_confirmation_that_no_longer_applies_says_so() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    ask_to_drop_a_stash(&mut app);
    app.git_stash_confirmation.as_mut().unwrap().repository =
        Repository::new(fixture.0.join("elsewhere"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        app.displayed_status_message(),
        "stash confirmation belongs to a different repository; retry"
    );
    assert!(app.displayed_status_message_is_error());
    assert!(operations.try_recv().is_err());
}

/// The lists open at once, or are open already, from what was last known.
/// Only a failure tells that it is out of date.
#[test]
fn a_refresh_that_fails_is_reported_by_the_command_that_asked() {
    for command in ["git-refresh", "git-status", "git-log", "git-stashes"] {
        for moved_on in [false, true] {
            let fixture = MergeFixture::new(true, false);
            let (mut app, operations) = git_app(&fixture);
            app.git_state.set_discovery_complete(true);
            match command {
                "git-log" => app.open_git_log_result(
                    LogRequest::default(),
                    fixture
                        .provider()
                        .log_page(&fixture.repository(), &LogRequest::default())
                        .unwrap(),
                    0,
                    true,
                ),
                "git-stashes" => app.open_git_stashes_result(Vec::new(), true),
                _ => {}
            }
            run_command(&mut app, command);
            if command == "git-refresh" {
                answer(&mut app, &operations, |operation| {
                    assert!(matches!(operation, GitOperation::Discover { .. }));
                    Ok(GitResponse::Discovered(Some(fixture.repository())))
                });
            }
            if moved_on {
                press(&mut app, 'h');
            }
            answer(&mut app, &operations, |operation| {
                assert!(
                    matches!(operation, GitOperation::Refresh { .. }),
                    "{command}: {operation:?}"
                );
                Err(refused("git status"))
            });
            let shown = app.displayed_status_message();
            if moved_on {
                assert_eq!(shown, "h (Move left)", "{command}");
            } else {
                assert!(shown.starts_with(&format!(":{command} (")), "{shown}");
                assert!(
                    shown.contains("failed: `git status` failed")
                        && shown.ends_with("showing the last known Git state)"),
                    "{shown}"
                );
                assert!(app.displayed_status_message_is_error());
            }
            assert_eq!(app.unread_notification_counts().errors, 1, "{command}");
        }
    }
}

#[test]
fn a_refresh_nobody_asked_for_fails_quietly() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    press(&mut app, 'l');
    let spec = app.git_refresh_spec(&fixture.repository());
    app.last_interaction -= Duration::from_secs(60);
    let id = app.request_automatic_git_refresh(spec).unwrap();
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Err(refused("git status"))),
        state: GitServiceState::Failed,
        coalesced: false,
    });
    assert_eq!(app.displayed_status_message(), "l (Move right)");
}

#[cfg(unix)]
mod worktree {
    use super::*;

    /// A worktree whose removal waits for an answer, and a session service
    /// that never gives one by itself.
    fn asked(fixture: &MergeFixture) -> (App, Receiver<GitOperation>, PathBuf, impl Sized + use<>) {
        let (mut app, operations) = git_app(fixture);
        let (service, requests) = WorkspaceServiceHandle::idle_for_test();
        app.attach_workspace_service(service);
        let path = fixture.0.join("linked");
        app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
            plan: WorktreeRemovalPlan {
                path: path.clone(),
                head: Some("a".repeat(40)),
                branch: Some("topic".into()),
                upstream: None,
                detached_retained: false,
                required_authorization: DeletionAuthorization::Enter,
            },
            session: None,
            input: String::new(),
            cursor: 0,
        });
        (app, operations, path, requests)
    }

    fn inspected(app: &mut App, path: &Path, row: Option<WorkspaceRow>) {
        app.apply_workspace_event(WorkspaceEvent::Inspected {
            generation: app.worktree_removal_generation,
            path: path.to_path_buf(),
            result: Box::new(Ok(row)),
        });
    }

    fn running(path: &Path, unsaved: usize) -> WorkspaceRow {
        let mut row =
            super::super::workspace::legend_session_row("aaaaaaaaaaaaaaaa", "linked", path, true);
        row.unsaved_buffers = Some(unsaved);
        row
    }

    const REFUSED: &str =
        "cannot remove this worktree because its persistent session has 2 unsaved file buffers";

    #[test]
    fn a_refused_removal_says_why() {
        for moved_on in [false, true] {
            let fixture = MergeFixture::new(true, false);
            let (mut app, operations, path, _requests) = asked(&fixture);
            key(&mut app, KeyCode::Enter, Modifiers::NONE);
            assert_eq!(
                app.displayed_status_message(),
                "checking the worktree session for unsaved buffers…"
            );
            if moved_on {
                press(&mut app, 'l');
            }
            inspected(&mut app, &path, Some(running(&path, 2)));
            assert_eq!(
                app.displayed_status_message(),
                if moved_on { "l (Move right)" } else { REFUSED }
            );
            assert_eq!(app.displayed_status_message_is_error(), !moved_on);
            let kept = app.notifications().render().text;
            assert_eq!(
                kept.matches("cannot remove this worktree").count(),
                1,
                "{kept}"
            );
            assert!(operations.try_recv().is_err());
        }
    }

    /// The session is also checked before the question is asked.
    #[test]
    fn a_removal_refused_before_the_question_says_why() {
        let fixture = MergeFixture::new(true, false);
        let (mut app, _operations, path, _requests) = asked(&fixture);
        let plan = app.git_worktree_removal.take().unwrap().plan;
        press(&mut app, 'l');
        app.active_action_id = app.action_feedback.as_ref().map(|feedback| feedback.id);
        assert!(app.request_worktree_session_check(plan, None, None));
        app.active_action_id = None;
        // The row of the worktree is not under this cursor.
        app.pending_worktree_removal.as_mut().unwrap().origin = None;
        inspected(&mut app, &path, Some(running(&path, 2)));
        assert_eq!(
            app.displayed_status_message(),
            format!("l (Move right · failed: {REFUSED})")
        );
    }

    /// Several answers lead to the one result.
    #[test]
    fn a_removal_reports_its_last_step() {
        for moved_on in [false, true] {
            for stops in [false, true] {
                let fixture = MergeFixture::new(true, false);
                let (mut app, operations, path, _requests) = asked(&fixture);
                key(&mut app, KeyCode::Enter, Modifiers::NONE);
                if moved_on {
                    press(&mut app, 'l');
                }
                inspected(&mut app, &path, Some(running(&path, 0)));
                let teardown = app.worktree_teardown.clone().unwrap();
                app.apply_workspace_event(WorkspaceEvent::Stopped {
                    generation: teardown.workspace_request_generation.unwrap(),
                    selector: teardown.root.clone(),
                    selection: None,
                    result: if stops {
                        Ok(())
                    } else {
                        Err("it is busy".to_owned())
                    },
                });
                if stops {
                    changed(&mut app, &operations, Some("Git has done it"));
                    let teardown = app.worktree_teardown.clone().unwrap();
                    app.apply_workspace_event(WorkspaceEvent::Forgotten {
                        generation: teardown.workspace_request_generation.unwrap(),
                        path: teardown.root,
                        result: Ok(true),
                    });
                    let kept = app.notifications().render().text;
                    assert!(kept.contains("Git has done it"), "{kept}");
                }
                assert!(app.worktree_teardown.is_none());
                let shown = app.displayed_status_message();
                if moved_on {
                    assert_eq!(shown, "l (Move right)");
                } else if stops {
                    assert!(
                        shown.starts_with("removed worktree ")
                            && shown.ends_with("; no branch was deleted"),
                        "{shown}"
                    );
                } else {
                    assert!(
                        shown.starts_with("cannot remove this worktree")
                            && shown.ends_with("it is busy"),
                        "{shown}"
                    );
                }
                assert_eq!(app.displayed_status_message_is_error(), !moved_on && !stops);
            }
        }
    }
}
