// SPDX-License-Identifier: MPL-2.0

//! Stopping, renaming, numbering and forgetting a session is the work of the
//! session service. The command that asked tells on the message line how it
//! went, unless something newer is there by then.

use super::late_answers::run_command;
use super::workspace::session_manager_with_running_and_stopped_rows;
use super::*;

/// The project directories of a test, removed with it.
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The session manager over a running and a stopped session, and a session
/// service that never answers by itself.
fn manager(name: &str) -> (App, Root, impl Sized + use<>) {
    let (mut app, root) = session_manager_with_running_and_stopped_rows(name, true);
    let root = Root(root.canonicalize().unwrap());
    let (service, requests) = WorkspaceServiceHandle::idle_for_test();
    app.attach_workspace_service(service);
    (app, root, requests)
}

/// The answer to the request that was just sent.
fn answered(app: &App, path: PathBuf, change: Change, fails: bool) -> WorkspaceEvent {
    let generation = app.workspace_generation;
    let selection = app
        .workspace_pending_selection
        .as_ref()
        .map(|(_, selection)| selection.clone());
    let refused = || "the session is busy".to_owned();
    let result = if fails { Err(refused()) } else { Ok(()) };
    match change {
        Change::Stop => WorkspaceEvent::Stopped {
            generation,
            selector: path,
            selection,
            result,
        },
        Change::Rename => WorkspaceEvent::Renamed {
            generation,
            path,
            selection,
            name: "topic".to_owned(),
            result,
        },
        Change::Number => WorkspaceEvent::Numbered {
            generation,
            path,
            selection,
            number: Some(3),
            result: result.map(|()| None),
        },
        Change::Forget => WorkspaceEvent::Forgotten {
            generation,
            path: app
                .workspace_pending_forget
                .as_ref()
                .unwrap()
                .1
                .project_root()
                .to_path_buf(),
            result: result.map(|()| true),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Stop,
    Rename,
    Number,
    Forget,
}

/// Asks for a change of the session at the path.
type Ask = fn(&mut App, &Path);

fn keys(app: &mut App, codes: &[KeyCode]) {
    for code in codes {
        key(app, *code, Modifiers::NONE);
    }
}

fn cases() -> Vec<(Ask, Change, &'static str, &'static str)> {
    use KeyCode::{Delete, Down, Enter, Escape, Tab};
    vec![
        (
            |app, path| {
                keys(app, &[Escape]);
                run_command(app, &format!("session-stop {}", path.display()));
            },
            Change::Stop,
            ":session-stop",
            "stopped session for ",
        ),
        (
            |app, path| {
                keys(app, &[Escape]);
                run_command(app, &format!("session-rename {} topic", path.display()));
            },
            Change::Rename,
            ":session-rename",
            "renamed session for ",
        ),
        (
            |app, _| keys(app, &[Delete, Down, Enter]),
            Change::Stop,
            "",
            "stopped session for ",
        ),
        (
            |app, _| {
                keys(app, &[Tab, Down, Enter]);
                assert_eq!(app.prompt_kind, PromptKind::SessionRename);
                type_text(app, "topic");
                keys(app, &[Enter]);
            },
            Change::Rename,
            "",
            "renamed session for ",
        ),
        (
            |app, _| {
                keys(app, &[Tab, Down, Down, Enter]);
                assert_eq!(app.prompt_kind, PromptKind::SessionNumber);
                type_text(app, "3");
                keys(app, &[Enter]);
            },
            Change::Number,
            "",
            "session for ",
        ),
        (
            |app, _| keys(app, &[Down, Tab, Down, Down, Enter]),
            Change::Forget,
            "",
            "forgot session record for ",
        ),
    ]
}

#[test]
fn a_session_change_reports_how_it_went() {
    for (ask, change, spelling, expected) in cases() {
        for fails in [false, true] {
            for moved_on in [false, true] {
                let case = format!("{change:?} {spelling:?}, fails {fails}");
                let (mut app, root, _requests) = manager("late-session-change");
                let path = root.0.join("current");
                let before = app.workspace_generation;
                ask(&mut app, &path);
                assert_eq!(
                    app.workspace_generation,
                    before + 1,
                    "{case}: {}",
                    app.status
                );
                if moved_on {
                    keys(&mut app, &[KeyCode::Escape]);
                    press(&mut app, ':');
                    keys(&mut app, &[KeyCode::Escape]);
                    press(&mut app, 'l');
                }
                let event = answered(&app, path, change, fails);
                app.apply_workspace_event(event);
                let shown = app.displayed_status_message().to_owned();
                if moved_on {
                    assert_eq!(shown, "l (Move right)", "{case}");
                } else if fails {
                    assert!(shown.contains("the session is busy"), "{case}: {shown:?}");
                    assert!(shown.starts_with(spelling), "{case}: {shown:?}");
                } else if spelling.is_empty() {
                    assert!(shown.starts_with(expected), "{case}: {shown:?}");
                } else {
                    let start = format!("{spelling} ({expected}");
                    assert!(shown.starts_with(&start), "{case}: {shown:?}");
                }
                assert_eq!(
                    app.displayed_status_message_is_error(),
                    fails && !moved_on,
                    "{case}"
                );
                // The list is read again after a change. That is no news.
                if !fails {
                    app.apply_workspace_event(WorkspaceEvent::Refreshed {
                        generation: app.workspace_generation,
                        result: Err("no answer".to_owned()),
                    });
                    assert_eq!(app.displayed_status_message(), shown, "{case}");
                }
            }
        }
    }
}

/// Whether the notifications say that the request failed.
fn told(app: &App) -> bool {
    app.notifications()
        .render()
        .text
        .contains("the session is busy")
}

/// Only the latest of two requests can still be on the message line.
#[test]
fn an_answer_to_an_earlier_session_command_leaves_the_line_alone() {
    let (mut app, root, _requests) = manager("late-session-order");
    let path = root.0.join("current");
    keys(&mut app, &[KeyCode::Escape]);
    run_command(&mut app, &format!("session-stop {}", path.display()));
    let first = answered(&app, path.clone(), Change::Stop, true);
    run_command(
        &mut app,
        &format!("session-rename {} topic", path.display()),
    );
    let shown = app.displayed_status_message().to_owned();
    assert!(!told(&app));
    app.apply_workspace_event(first);
    assert_eq!(app.displayed_status_message(), shown);
    assert!(told(&app));
    let second = answered(&app, path, Change::Rename, false);
    app.apply_workspace_event(second);
    let shown = app.displayed_status_message();
    assert!(
        shown.starts_with(":session-rename (renamed session for "),
        "{shown}"
    );
}

/// After a second request for another session, the failure of the first names
/// its own. The second is the one on the message line, and needs no name. The
/// list is read again soon after a success that nobody waits for.
#[test]
fn the_failure_of_a_replaced_request_names_its_session() {
    for fails in [false, true] {
        let (mut app, root, _requests) = manager("late-session-replaced");
        keys(&mut app, &[KeyCode::Escape]);
        let [a, b] = ["current", "stopped"].map(|name| root.0.join(name));
        run_command(&mut app, &format!("session-stop {}", a.display()));
        let first = answered(&app, a.clone(), Change::Stop, fails);
        run_command(&mut app, &format!("session-stop {}", b.display()));
        let second = answered(&app, b.clone(), Change::Stop, true);
        let named = |path: &Path| format!("session for {}: the session is busy", path.display());
        app.next_workspace_status_poll = Instant::now() + Duration::from_secs(60);
        app.apply_workspace_event(first);
        assert_eq!(
            app.notifications().render().text.contains(&named(&a)),
            fails
        );
        assert_eq!(app.next_workspace_status_poll <= Instant::now(), !fails);
        assert_eq!(
            app.displayed_status_message(),
            ":session-stop (stopping session…)"
        );
        app.apply_workspace_event(second);
        assert!(
            app.displayed_status_message()
                .contains("the session is busy")
        );
        assert!(!app.notifications().render().text.contains(&named(&b)));
    }
}

/// Reading the list of sessions again is no answer, and takes nothing away
/// from the request before it.
#[test]
fn a_session_change_is_reported_after_the_list_was_read_again() {
    for (ask, change, spelling, expected) in cases() {
        for fails in [false, true] {
            let case = format!("{change:?} {spelling:?}, fails {fails}");
            let (mut app, root, _requests) = manager("late-session-refresh");
            let path = root.0.join("current");
            ask(&mut app, &path);
            let event = answered(&app, path, change, fails);
            app.request_workspace_refresh();
            app.apply_workspace_event(event);
            let shown = app.displayed_status_message();
            let expected = if fails {
                "the session is busy"
            } else {
                expected
            };
            assert!(shown.contains(expected), "{case}: {shown:?}");
            assert_eq!(app.displayed_status_message_is_error(), fails, "{case}");
            assert_eq!(told(&app), fails, "{case}");
        }
    }
}

/// A request that the session service never took on has no answer to wait
/// for, so the one before it keeps its place.
#[test]
fn a_refused_request_does_not_hide_the_answer_to_the_one_before() {
    let (mut app, root, requests) = manager("late-session-refused");
    let path = root.0.join("current");
    keys(&mut app, &[KeyCode::Escape]);
    run_command(&mut app, &format!("session-stop {}", path.display()));
    let event = answered(&app, path.clone(), Change::Stop, true);
    drop(requests);
    run_command(
        &mut app,
        &format!("session-rename {} topic", path.display()),
    );
    assert!(app.displayed_status_message_is_error());
    let shown = app.displayed_status_message().to_owned();
    app.apply_workspace_event(event);
    assert_eq!(app.displayed_status_message(), shown);
    assert!(told(&app));
    assert!(app.status.contains("the session is busy"), "{}", app.status);
}

/// Removing a worktree stops its session and forgets its record on the way.
/// These steps have an owner of their own.
#[test]
fn the_steps_of_a_worktree_removal_leave_a_session_command_alone() {
    for forgets in [false, true] {
        let (mut app, root, _requests) = manager("late-session-removal");
        let path = root.0.join("current");
        keys(&mut app, &[KeyCode::Escape]);
        run_command(&mut app, &format!("session-stop {}", path.display()));
        let event = answered(&app, path, Change::Stop, false);
        let other = root.0.join("stopped");
        let step = if forgets {
            app.forget_workspace(other)
        } else {
            app.request_session_stop(other, false)
        };
        assert!(step.is_some());
        app.apply_workspace_event(event);
        let shown = app.displayed_status_message();
        assert!(
            shown.starts_with(":session-stop (stopped session for "),
            "{shown}"
        );
    }
}

/// The answer closes the action menu that sent the request. One that was
/// opened since is about something else.
#[test]
fn an_answer_closes_only_the_action_menu_that_asked() {
    for reopened in [false, true] {
        for refreshed in [false, true] {
            for fails in [false, true] {
                let case = format!("reopened {reopened}, refreshed {refreshed}, fails {fails}");
                let (mut app, root, _requests) = manager("late-session-menu");
                let path = root.0.join("stopped");
                keys(
                    &mut app,
                    &[
                        KeyCode::Down,
                        KeyCode::Tab,
                        KeyCode::Down,
                        KeyCode::Down,
                        KeyCode::Enter,
                    ],
                );
                assert!(app.session_action_menu.is_some(), "{case}");
                let event = answered(&app, path, Change::Forget, fails);
                if reopened {
                    keys(&mut app, &[KeyCode::Escape, KeyCode::Up, KeyCode::Tab]);
                }
                if refreshed {
                    app.request_workspace_refresh();
                }
                app.apply_workspace_event(event);
                assert_eq!(app.session_action_menu.is_some(), reopened, "{case}");
                assert!(app.list.is_some(), "{case}");
            }
        }
    }
}

/// Going to the next session looks for the running ones first when none is
/// known yet.
#[test]
fn the_next_session_reports_that_there_is_none() {
    for arrow in [KeyCode::Left, KeyCode::Right] {
        for fails in [false, true] {
            for moved_on in [false, true] {
                let case = format!("{arrow:?}, fails {fails}, moved on {moved_on}");
                let (mut app, _root, _requests) = manager("late-session-cycle");
                keys(&mut app, &[KeyCode::Escape]);
                app.workspace_rows.clear();
                key(&mut app, arrow, Modifiers::SHIFT);
                if moved_on {
                    press(&mut app, 'l');
                }
                app.apply_workspace_event(WorkspaceEvent::Observed {
                    result: if fails {
                        Err("no answer".to_owned())
                    } else {
                        Ok(Vec::new())
                    },
                });
                let shown = app.displayed_status_message().to_owned();
                let expected = if fails {
                    "cannot discover running sessions: no answer"
                } else {
                    "no running sessions are available"
                };
                if moved_on {
                    assert_eq!(shown, "l (Move right)", "{case}");
                } else {
                    assert!(
                        shown.starts_with(&format!("Shift-{arrow:?} (")),
                        "{case}: {shown:?}"
                    );
                    assert!(shown.contains(expected), "{case}: {shown:?}");
                }
                assert!(
                    app.notifications().render().text.contains(expected),
                    "{case}"
                );
                // Later observations are no answer to anything.
                app.apply_workspace_event(WorkspaceEvent::Observed {
                    result: Err("no answer".to_owned()),
                });
                assert_eq!(app.displayed_status_message(), shown, "{case}");
            }
        }
    }
}

/// An open session manager keeps its own rows, and these say nothing about
/// what was found.
#[test]
fn running_sessions_found_behind_an_open_manager_are_not_denied() {
    for found in [false, true] {
        let (mut app, _root, _requests) = manager("late-session-cycle-manager");
        let mut rows = std::mem::take(&mut app.workspace_rows);
        rows.retain(|row| row.running == found);
        keys(&mut app, &[KeyCode::Escape]);
        key(&mut app, KeyCode::Right, Modifiers::SHIFT);
        press(&mut app, ' ');
        press(&mut app, ' ');
        assert!(app.list.is_some());
        app.apply_workspace_event(WorkspaceEvent::Observed { result: Ok(rows) });
        assert!(app.workspace_rows.is_empty());
        assert!(app.take_workspace_switch().is_none());
        let denied = "no running sessions are available";
        assert_eq!(
            app.notifications().render().text.contains(denied),
            !found,
            "{found}"
        );
        assert!(app.session_navigation.pending_cycle.is_none());
    }
}
