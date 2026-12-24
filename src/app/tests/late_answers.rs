// SPDX-License-Identifier: MPL-2.0

//! A command that starts background work has returned long before the answer
//! arrives. The message line shows the answer, unless a later command has
//! taken the line over by then.

use super::git_discovery::empty_snapshot;
use super::git_merges::MergeFixture;
use super::language::{drain, ready, rust_app};
use super::*;
use crate::git::{GitError, GitProvider};

pub(super) fn run_command(app: &mut App, command: &str) {
    press(app, ':');
    type_text(app, command);
    key(app, KeyCode::Enter, Modifiers::NONE);
}

pub(super) fn git_app(fixture: &MergeFixture) -> (App, std::sync::mpsc::Receiver<GitOperation>) {
    let (mut app, operations) = fixture.app();
    app.open_file(fixture.0.join("file")).unwrap();
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    (app, operations)
}

/// Answers the one Git request made since the last answer.
pub(super) fn answer(
    app: &mut App,
    operations: &std::sync::mpsc::Receiver<GitOperation>,
    result: impl FnOnce(&GitOperation) -> Result<GitResponse, GitError>,
) {
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(operations.try_recv().is_err());
    let origins = app.git_state.action_origins_mut();
    assert_eq!(origins.len(), 1, "{operation:?}");
    let id = *origins.keys().next().unwrap();
    let result = result(&operation);
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        state: if result.is_ok() {
            GitServiceState::Completed
        } else {
            GitServiceState::Failed
        },
        operation,
        result: Box::new(result),
        coalesced: false,
    });
}

pub(super) fn refused(command: &str) -> GitError {
    GitError::Failed {
        command: command.to_owned(),
        code: Some(1),
        signal: None,
        stderr: "refused".to_owned(),
    }
}

#[test]
fn git_blame_shows_the_commit_of_the_line() {
    let fixture = MergeFixture::new(true, false);
    for moved_on in [false, true] {
        let (mut app, operations) = git_app(&fixture);
        run_command(&mut app, "git-blame");
        if moved_on {
            press(&mut app, 'l');
        }
        answer(&mut app, &operations, |operation| {
            let GitOperation::Blame {
                repository,
                request,
                source,
            } = operation
            else {
                panic!("expected blame, got {operation:?}")
            };
            Ok(GitResponse::Blame {
                source: source.clone(),
                lines: fixture.provider().blame(repository, request).unwrap(),
            })
        });
        let oid = fixture.git(&["rev-parse", "HEAD"]);
        let expected = format!("{} · Runyte Test · current", &oid[..12]);
        assert_eq!(app.status, expected);
        assert_eq!(
            app.displayed_status_message(),
            if moved_on {
                "l (Move right)".to_owned()
            } else {
                format!(":git-blame ({expected})")
            }
        );
        assert!(!app.displayed_status_message_is_error());
    }
}

#[test]
fn a_failed_git_read_is_reported_by_the_command_that_asked() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    run_command(&mut app, "git-blame");
    answer(&mut app, &operations, |_| Err(refused("git blame")));
    let shown = app.displayed_status_message();
    assert!(
        shown.starts_with(":git-blame (") && shown.contains("failed: `git blame` failed"),
        "{shown}"
    );
    assert!(app.displayed_status_message_is_error());
}

/// Nobody asked for the staged text of a file by opening it.
#[test]
fn a_failed_background_read_leaves_the_command_alone() {
    let fixture = MergeFixture::new(true, false);
    fs::write(fixture.0.join("second"), "text\n").unwrap();
    let (mut app, operations) = git_app(&fixture);
    run_command(&mut app, "open second");
    let shown = app.displayed_status_message().to_owned();
    assert!(shown.starts_with(":open"), "{shown}");
    answer(&mut app, &operations, |operation| {
        assert!(
            matches!(operation, GitOperation::StagedContent { .. }),
            "{operation:?}"
        );
        Err(refused("git show"))
    });
    assert!(app.status.contains("refused"));
    assert_eq!(app.displayed_status_message(), shown);
}

/// One command can hear from several reads. Whichever order they end in, the
/// command has failed once one of them has.
#[test]
fn a_failure_stays_on_the_line_whatever_else_worked() {
    for fails_first in [true, false] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "abc");
        press(&mut app, 'l');
        let action = app.action_feedback.as_ref().map(|feedback| feedback.id);
        for fails in [fails_first, !fails_first] {
            app.apply_late_answer(action, |app| {
                if fails {
                    app.action_failed("refused");
                } else {
                    app.status("half of it is done");
                }
            });
        }
        assert_eq!(
            app.displayed_status_message(),
            if fails_first {
                "l (Move right · failed: refused)"
            } else {
                "l (half of it is done · failed: refused)"
            }
        );
        assert!(app.displayed_status_message_is_error());
    }
}

/// Each run of a command has an echo of its own, so an answer to the first
/// says nothing on the line of the second.
#[test]
fn answers_to_the_same_command_may_arrive_in_any_order() {
    let fixture = MergeFixture::new(true, false);
    for newest_first in [true, false] {
        let (mut app, operations) = git_app(&fixture);
        let mut requests = Vec::new();
        for fails in [true, false] {
            run_command(&mut app, "git-blame");
            let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
            let GitOperation::Blame {
                repository,
                request,
                source,
            } = &operation
            else {
                panic!("expected blame, got {operation:?}")
            };
            let result = if fails {
                Err(refused("git blame"))
            } else {
                Ok(GitResponse::Blame {
                    source: source.clone(),
                    lines: fixture.provider().blame(repository, request).unwrap(),
                })
            };
            let origins = app.git_state.action_origins_mut();
            let id = *origins.iter().max_by_key(|(_, action)| **action).unwrap().0;
            requests.push((id, operation, result));
        }
        if newest_first {
            requests.reverse();
        }
        for (id, operation, result) in requests {
            app.apply_git_service_event(GitServiceEvent::Completed {
                id,
                operation,
                state: GitServiceState::Completed,
                result: Box::new(result),
                coalesced: false,
            });
        }
        let shown = app.displayed_status_message();
        assert!(
            shown.starts_with(":git-blame (") && shown.ends_with("Runyte Test · current)"),
            "{shown}"
        );
        assert!(!app.displayed_status_message_is_error());
    }
}

/// A new snapshot also refreshes the conflict list. Nobody asked for that,
/// unless they are still waiting for the list to open.
#[test]
fn a_failed_follow_up_read_is_not_the_command_s_failure() {
    for waiting in [false, true] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations) = fixture.app();
        fixture.enter_conflicted_merge(&mut app);
        while operations.try_recv().is_ok() {}
        app.git_state.action_origins_mut().clear();
        if waiting {
            run_command(&mut app, "git-conflicts");
            assert!(matches!(
                operations.recv_timeout(Duration::from_secs(1)).unwrap(),
                GitOperation::Conflicts { .. }
            ));
            app.refresh_conflict_inventory();
        } else {
            run_command(&mut app, "git-index");
            answer(&mut app, &operations, |operation| {
                let GitOperation::Refresh { repository, .. } = operation else {
                    panic!("expected the staged changes, got {operation:?}")
                };
                Ok(GitResponse::Snapshot(Box::new(empty_snapshot(
                    repository, 1,
                ))))
            });
        }
        let shown = app.displayed_status_message().to_owned();
        let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(operation, GitOperation::Conflicts { .. }));
        let id = app.merge_ui.conflict_read.as_ref().unwrap().0;
        app.apply_git_service_event(GitServiceEvent::Completed {
            id,
            operation,
            state: GitServiceState::Failed,
            result: Box::new(Err(refused("git ls-files"))),
            coalesced: false,
        });
        assert!(app.status.contains("refused"));
        if waiting {
            let shown = app.displayed_status_message();
            assert!(shown.starts_with(":git-conflicts ("), "{shown}");
            assert!(shown.contains("failed: "), "{shown}");
        } else {
            assert_eq!(app.displayed_status_message(), shown);
        }
    }
}

/// Committing asks Git twice before it can say that there is nothing to do.
#[test]
fn the_last_of_several_answers_reaches_the_command() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    run_command(&mut app, "git-commit");
    answer(&mut app, &operations, |operation| {
        let GitOperation::Conflicts { repository } = operation else {
            panic!("expected the preflight, got {operation:?}")
        };
        Ok(GitResponse::Conflicts(
            fixture.provider().conflicts(repository).unwrap(),
        ))
    });
    answer(&mut app, &operations, |operation| {
        let GitOperation::Refresh { repository, .. } = operation else {
            panic!("expected the staged files, got {operation:?}")
        };
        Ok(GitResponse::Snapshot(Box::new(empty_snapshot(
            repository, 1,
        ))))
    });
    assert!(!app.active_buffer().is_commit_message());
    let shown = app.displayed_status_message();
    assert!(
        shown.starts_with(":git-commit (")
            && shown.ends_with("failed: nothing is staged for commit)"),
        "{shown}"
    );
}

#[test]
fn a_language_server_answer_reaches_the_keys_that_asked() {
    for moved_on in [false, true] {
        let (mut app, _path, mut queue) = rust_app("fn main() {}\n");
        ready(&mut app, Encoding::Utf8);
        drain(&mut queue);
        type_text(&mut app, "gd");
        if moved_on {
            press(&mut app, 'l');
        }
        let token = drain(&mut queue)
            .into_iter()
            .find_map(|command| match command {
                LspCommand::Request { token, .. } => Some(token),
                _ => None,
            })
            .unwrap();
        app.apply_lsp_event(LspEvent::Response {
            token,
            response: Response::Empty,
        });
        assert_eq!(app.status, "no definition found");
        assert_eq!(
            app.displayed_status_message(),
            if moved_on {
                "l (Move right)"
            } else {
                "g d (no definition found)"
            }
        );
    }
}

#[test]
fn a_request_sent_by_typing_does_not_report_its_failure() {
    let (mut app, _path, mut queue) = rust_app("fn main() {}\n");
    ready(&mut app, Encoding::Utf8);
    press(&mut app, 'i');
    drain(&mut queue);
    press(&mut app, '(');
    let tokens = drain(&mut queue)
        .into_iter()
        .filter_map(|command| match command {
            LspCommand::Request { token, .. } => Some(token),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!tokens.is_empty());
    let shown = app.displayed_status_message().to_owned();
    for token in tokens {
        app.apply_lsp_event(LspEvent::Response {
            token,
            response: Response::Failed("content modified".to_owned()),
        });
    }
    assert_eq!(app.status, "content modified");
    assert_eq!(app.displayed_status_message(), shown);
}

#[test]
fn a_workspace_search_reports_what_it_found() {
    for moved_on in [false, true] {
        let directory = temporary("late-workspace-search");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("example.txt"), "needle\n").unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.project_root = directory.clone();
        seed(&mut app, "abc");
        let (service, requests) = WorkspaceSearchService::controlled();
        app.attach_workspace_search(service);
        type_text(&mut app, " /s");
        type_text(&mut app, "needle");
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        if moved_on {
            press(&mut app, 'l');
        }
        let request = requests.try_recv().unwrap();
        let id = request.id;
        let (matches, limited) = crate::workspace_search::perform(request, || false)
            .unwrap()
            .unwrap();
        app.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
            id,
            matches,
            limited,
        });
        let shown = app.displayed_status_message();
        if moved_on {
            assert_eq!(shown, "l (Move right)");
        } else {
            // The prompt left nothing on the line for the answer to replace.
            assert_eq!(shown, "workspace search: 1 result");
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

#[cfg(any(unix, windows))]
#[test]
fn a_pipe_reports_how_it_ended() {
    for (result, expected) in [
        (Ok(()), ":pipe (Pipe completed)"),
        (
            Err("no such command".to_owned()),
            ":pipe (Pipe started; :pipe-cancel cancels · failed: no such command)",
        ),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "abc");
        run_command(&mut app, "pipe sort");
        app.pipe_finished(result.clone(), false);
        assert_eq!(app.displayed_status_message(), expected);

        run_command(&mut app, "pipe sort");
        press(&mut app, 'l');
        app.pipe_finished(result, false);
        assert_eq!(app.displayed_status_message(), "l (Move right)");
    }
}
