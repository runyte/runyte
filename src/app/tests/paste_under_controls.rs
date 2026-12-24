// SPDX-License-Identifier: MPL-2.0

//! Pasted text under a control that takes no text is swallowed by it, as
//! its keys are (#332): it never reaches the picker, list, buffer or
//! terminal beneath.

use super::*;
use crate::{
    git::{Repository, StashMutation},
    test_support::TestRuntimeRoot,
};

fn project(label: &str) -> (App, TestRuntimeRoot) {
    let root = TestRuntimeRoot::new(label).unwrap();
    let app = App::new_in_isolated_project(
        &*root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    (app, root)
}

fn paste(app: &mut App) {
    app.handle_input(InputEvent::Text("pasted".into())).unwrap();
}

/// The controls of #332 and the two smaller cases, each opened over
/// whatever the test has set up, with a check that it is still open.
/// A control's name, how to open it, and whether it is still open.
type Control = (&'static str, fn(&mut App, &Path), fn(&App) -> bool);

fn controls() -> Vec<Control> {
    vec![
        (
            "file reload",
            |app, root| {
                let path = root.join("reloaded.txt");
                fs::write(&path, "on disk\n").unwrap();
                app.open_file(path.clone()).unwrap();
                assert!(app.edit(Transaction::insert(0, "edited ")));
                fs::write(&path, "changed on disk\n").unwrap();
                app.reload_file().unwrap();
            },
            |app| app.file_reload_confirmation.is_some(),
        ),
        (
            "discard",
            |app, _| {
                app.git_discard_confirmation = Some(GitDiscardConfirmation {
                    paths: vec!["file.txt".into()],
                    skipped_untracked: 0,
                });
            },
            |app| app.git_discard_confirmation.is_some(),
        ),
        (
            "stash",
            |app, _| {
                app.git_stash_confirmation = Some(GitStashConfirmation {
                    repository: Repository::new("/example"),
                    mutation: StashMutation::Drop {
                        oid: "a".repeat(40),
                    },
                    message: "Drop selected stash?".into(),
                });
            },
            |app| app.git_stash_confirmation.is_some(),
        ),
        (
            "pull rebase",
            |app, _| {
                app.git_pull_rebase = Some(PullRebaseConfirmation {
                    branch: "main".into(),
                    upstream: "origin/main".into(),
                    ahead: 1,
                    behind: 1,
                });
            },
            |app| app.git_pull_rebase.is_some(),
        ),
        (
            "path popup",
            |app, _| {
                app.path_popup = Some(PathPopup {
                    path: "example.txt".into(),
                });
            },
            |app| app.path_popup.is_some(),
        ),
        (
            "path menu",
            |app, _| {
                app.path_popup = Some(PathPopup {
                    path: "example.txt".into(),
                });
                app.handle_key(KeyStroke::plain(KeyCode::Tab)).unwrap();
            },
            |app| app.path_action_menu.is_some(),
        ),
    ]
}

#[test]
fn a_paste_under_a_control_does_not_reach_the_picker_beneath() {
    for (name, open, still_open) in controls() {
        let (mut app, root) = project("paste-picker");
        open(&mut app, &root);
        app.open_project_picker().unwrap();
        assert!(still_open(&app), "{name}");
        paste(&mut app);
        assert!(still_open(&app), "{name}");
        assert_eq!(app.picker.as_ref().unwrap().query, "", "{name}");
    }
}

#[test]
fn a_paste_under_a_control_does_not_reach_the_buffer_beneath() {
    for (name, open, still_open) in controls() {
        let (mut app, root) = project("paste-buffer");
        seed(&mut app, "alpha\n");
        open(&mut app, &root);
        app.set_editing_role(Mode::Insert);
        assert!(still_open(&app), "{name}");
        let before = text(&app);
        paste(&mut app);
        assert!(still_open(&app), "{name}");
        assert_eq!(text(&app), before, "{name}");
    }
    // Without a control the paste is typed: the test sees a paste.
    let (mut app, _root) = project("paste-buffer-control");
    seed(&mut app, "alpha\n");
    app.set_editing_role(Mode::Insert);
    paste(&mut app);
    assert_eq!(text(&app), "pastedalpha\n");
}

#[test]
fn a_paste_under_a_control_does_not_reach_the_list_filter_beneath() {
    for (name, open, still_open) in controls() {
        let (mut app, root) = project("paste-list");
        open(&mut app, &root);
        app.open_buffer_picker();
        assert!(still_open(&app), "{name}");
        paste(&mut app);
        assert_eq!(app.list.as_ref().unwrap().filter, "", "{name}");
    }
    // The session action menu over the session list.
    let (mut app, root) = project("paste-session-menu");
    app.open_buffer_picker();
    let path = root.to_path_buf();
    let row = WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: crate::workspace::workspace_id(&path),
        name: None,
        number: Some(1),
        last_active_unix_seconds: None,
        project_root: path,
        running: false,
        incompatible_protocol: None,
        unsaved_buffers: None,
        open_buffers: None,
        pending_wait_requests: None,
        plugin_jobs: None,
        activity_leases: None,
        activities: Vec::new(),
        live_terminals: None,
        terminal_sessions: None,
        terminal_line_activity_unix_seconds: None,
        interactive_attached: Some(false),
        git: None,
        attachment: None,
        missing_directory: false,
    };
    app.session_action_menu = Some(SessionActionMenu {
        selection: row.selection(),
        actions: Vec::new(),
        selected: 0,
        force_armed: false,
        request: None,
    });
    paste(&mut app);
    assert_eq!(app.list.as_ref().unwrap().filter, "");
    // Without a menu the paste filters the list: the test sees a paste.
    app.session_action_menu = None;
    paste(&mut app);
    assert_eq!(app.list.as_ref().unwrap().filter, "pasted");
}

#[cfg(unix)]
#[test]
fn a_paste_under_a_control_does_not_reach_the_terminal_beneath() {
    use crate::terminal::SentTextUndo;

    for (name, open, still_open) in controls() {
        let (mut app, root) = project("paste-terminal");
        open(&mut app, &root);
        app.open_terminal(Some(terminal_fixture_command()));
        let terminal = app.active_terminal().unwrap();
        app.set_editing_role(Mode::Insert);
        assert!(still_open(&app), "{name}");
        paste(&mut app);
        assert!(
            matches!(
                app.terminals.get_mut(terminal).unwrap().undo_sent_text(),
                SentTextUndo::NothingSent
            ),
            "{name}"
        );
        close_test_terminal(&mut app, terminal);
    }
    // Without a control the paste reaches the program: the test sees one.
    let (mut app, _root) = project("paste-terminal-control");
    app.open_terminal(Some(terminal_fixture_command()));
    let terminal = app.active_terminal().unwrap();
    app.set_editing_role(Mode::Insert);
    paste(&mut app);
    assert!(!matches!(
        app.terminals.get_mut(terminal).unwrap().undo_sent_text(),
        SentTextUndo::NothingSent
    ));
    close_test_terminal(&mut app, terminal);
}
