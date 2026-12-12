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
            path,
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
    app.apply_workspace_event(first);
    assert_eq!(app.displayed_status_message(), shown);
    let second = answered(&app, path, Change::Rename, false);
    app.apply_workspace_event(second);
    let shown = app.displayed_status_message();
    assert!(
        shown.starts_with(":session-rename (renamed session for "),
        "{shown}"
    );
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
