// SPDX-License-Identifier: MPL-2.0

//! `:git-commit` asks Git twice before it opens the commit message: about the
//! repository, then about what is staged. Someone who is doing something else
//! by then must not end up typing into the message.

use super::git_discovery::empty_snapshot;
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app, run_command};
use super::merge_review_keys::configure;
use super::*;
use crate::git::GitProvider;
use std::sync::mpsc::Receiver;

const NOT_OPENED: &str = "Commit message did not open";

/// An ordinary repository with one staged file, shown in the editor.
fn staged() -> (MergeFixture, App, Receiver<GitOperation>) {
    let fixture = MergeFixture::new(true, false);
    fs::write(fixture.0.join("file"), "one two three\nfour\n").unwrap();
    fixture.git(&["add", "file"]);
    let (app, operations) = git_app(&fixture);
    (fixture, app, operations)
}

fn answer_operation(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    answer(app, operations, |operation| {
        let GitOperation::Conflicts { repository } = operation else {
            panic!("expected the operation check, got {operation:?}")
        };
        Ok(GitResponse::Conflicts(
            fixture.provider().conflicts(repository).unwrap(),
        ))
    });
}

fn answer_staged(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    answer(app, operations, |operation| {
        let GitOperation::Refresh { repository, .. } = operation else {
            panic!("expected the staged files, got {operation:?}")
        };
        let mut snapshot = empty_snapshot(repository, 1);
        snapshot.status = fixture.provider().status(repository).unwrap();
        Ok(GitResponse::Snapshot(Box::new(snapshot)))
    });
}

fn has_message(app: &App) -> bool {
    app.buffers.iter().any(Buffer::is_commit_message)
}

fn assert_not_opened(app: &App, case: &str) {
    assert!(!has_message(app), "{case}");
    assert!(
        app.status.contains("did not open"),
        "{case}: {:?}",
        app.status
    );
    assert!(app.status.contains("ask for it again"), "{case}");
    assert_eq!(app.unread_notification_counts().warnings, 1, "{case}");
    let kept = app.notifications().render().text;
    assert!(kept.contains(NOT_OPENED), "{case}: {kept}");
}

fn assert_opened(app: &App, case: &str) {
    assert!(
        app.active_buffer().is_commit_message(),
        "{case}: {:?}",
        app.status
    );
    assert_eq!(app.mode, Mode::Insert, "{case}");
    assert_eq!(app.unread_notification_counts().warnings, 0, "{case}");
}

/// What someone did since the command, and whether it is undisturbed.
type Case = (&'static str, fn(&mut App), fn(&App) -> bool);

#[test]
fn a_commit_message_does_not_open_while_someone_does_something_else() {
    let cases: &[Case] = &[
        (
            "a prompt",
            |app| type_text(app, ":ab"),
            |app| app.mode == Mode::Command && app.command == "ab",
        ),
        (
            "a search prompt",
            |app| type_text(app, "/ab"),
            |app| app.mode == Mode::Command,
        ),
        (
            "the finder",
            |app| type_text(app, " f"),
            |app| app.picker.is_some(),
        ),
        (
            "a Vim operator",
            |app| {
                configure(app, "keys: {preset: vim}");
                press(app, 'd');
            },
            |app| app.binding_mode_name().as_deref() == Some("delete-pending"),
        ),
        (
            "Vim Visual",
            |app| {
                configure(app, "keys: {preset: vim}");
                press(app, 'v');
            },
            |app| app.mode == Mode::Select,
        ),
        (
            "Insert",
            |app| press(app, 'i'),
            |app| app.mode == Mode::Insert && !app.active_buffer().is_commit_message(),
        ),
        (
            "a moved cursor",
            |app| press(app, 'l'),
            |app| app.active().head() == 1,
        ),
        (
            "another pane",
            |app| type_text(app, " wv"),
            |app| app.panes.len() == 2,
        ),
        (
            "another buffer",
            |app| app.open_scratch_buffer(),
            |app| app.active_buffer().path.is_none(),
        ),
        (
            "the directory tree",
            |app| {
                app.directory_tree.visible = true;
                app.directory_tree.focused = true;
            },
            |app| app.directory_tree.focused,
        ),
    ];
    for (case, occupy, undisturbed) in cases {
        for before_answer in [1, 2] {
            let case = format!("{case} before answer {before_answer}");
            let (fixture, mut app, operations) = staged();
            run_command(&mut app, "git-commit");
            if before_answer == 1 {
                occupy(&mut app);
            }
            answer_operation(&fixture, &mut app, &operations);
            if before_answer == 2 {
                occupy(&mut app);
            }
            // One whose view changed is refused at the first answer.
            if app.git_state.action_origins_mut().is_empty() {
                assert!(before_answer == 1, "{case}");
            } else {
                answer_staged(&fixture, &mut app, &operations);
            }
            assert!(undisturbed(&app), "{case}");
            assert_not_opened(&app, &case);
        }
    }
}

/// The operator someone started still works on the file they started it in.
#[test]
fn a_vim_operator_outlives_a_late_commit_message() {
    let (fixture, mut app, operations) = staged();
    configure(&mut app, "keys: {preset: vim}");
    run_command(&mut app, "git-commit");
    press(&mut app, 'd');
    answer_operation(&fixture, &mut app, &operations);
    answer_staged(&fixture, &mut app, &operations);
    type_text(&mut app, "aw");
    assert_eq!(app.active_buffer().to_string(), "two three\nfour\n");
}

#[test]
fn the_message_line_says_why_a_commit_message_did_not_open() {
    for (keys, reason) in [(" f", "keys went elsewhere"), ("l", "view changed")] {
        for before_answer in [1, 2] {
            let (fixture, mut app, operations) = staged();
            run_command(&mut app, "git-commit");
            if before_answer == 1 {
                type_text(&mut app, keys);
            }
            answer_operation(&fixture, &mut app, &operations);
            if before_answer == 2 {
                type_text(&mut app, keys);
            }
            if !app.git_state.action_origins_mut().is_empty() {
                answer_staged(&fixture, &mut app, &operations);
            }
            let shown = app.displayed_status_message();
            assert!(shown.contains(reason), "{shown}");
            assert!(app.displayed_status_message_is_error());
        }
    }
}

/// Asking again would not help when there is nothing to commit.
#[test]
fn a_commit_without_staged_files_says_so_wherever_the_keys_go() {
    let (fixture, mut app, operations) = staged();
    fixture.git(&["reset", "-q"]);
    run_command(&mut app, "git-commit");
    answer_operation(&fixture, &mut app, &operations);
    type_text(&mut app, " f");
    answer_staged(&fixture, &mut app, &operations);
    assert_eq!(app.status, "nothing is staged for commit");
    assert_eq!(app.unread_notification_counts().warnings, 0);
}

#[test]
fn a_commit_message_opens_from_wherever_it_was_asked_for() {
    const BOUND: &str = r#"
key-tables:
  text-normal:
    bind:
      F6: git-commit
      F7 a: git-commit
      F8: [move-right, move-left, git-commit]
      F9: {action: mode-enter, arg: commit-keys}
  commit-keys:
    inherits: text-normal
    after-each: [{action: mode-enter, arg: normal}]
    bind:
      a: git-commit
"#;
    type Case = (&'static str, fn(&mut App));
    fn function(app: &mut App, number: u8) {
        key(app, KeyCode::Function(number), Modifiers::NONE);
    }
    let cases: &[Case] = &[
        ("the command", |app| run_command(app, "git-commit")),
        ("the palette", |app| {
            type_text(app, ":git-commi");
            key(app, KeyCode::Tab, Modifiers::NONE);
            key(app, KeyCode::Enter, Modifiers::NONE);
        }),
        ("Vim", |app| {
            configure(app, "keys: {preset: vim}");
            run_command(app, "git-commit");
        }),
        ("one command from Insert", |app| {
            configure(app, "keys: {preset: vim}");
            press(app, 'i');
            key(app, KeyCode::Char('o'), Modifiers::CONTROL);
            run_command(app, "git-commit");
        }),
        ("Normal that types text", |app| {
            configure(
                app,
                "key-tables: {text-normal: {unbound-keys: pass-to-buffer}}",
            );
            run_command(app, "git-commit");
        }),
        ("a binding", |app| function(app, 6)),
        ("a key sequence", |app| {
            function(app, 7);
            press(app, 'a');
        }),
        ("the last step of a program", |app| function(app, 8)),
        ("a submode", |app| {
            function(app, 9);
            press(app, 'a');
        }),
        ("the end of a macro", |app| {
            let mut inputs: Vec<InputEvent> = vec![KeyStroke::plain(KeyCode::Left).into(); 127];
            inputs.push(KeyStroke::plain(KeyCode::Function(6)).into());
            app.macros.insert('a', inputs);
            app.replay_macro('a', 1).unwrap();
            app.advance_macro_replay().unwrap();
            assert!(!app.macro_replay_pending());
        }),
        ("a macro being recorded", |app| {
            app.recording_macro = Some('b');
            run_command(app, "git-commit");
        }),
    ];
    for (case, ask) in cases {
        let (fixture, mut app, operations) = staged();
        configure(&mut app, BOUND);
        ask(&mut app);
        answer_operation(&fixture, &mut app, &operations);
        answer_staged(&fixture, &mut app, &operations);
        assert_opened(&app, case);
        let opened = app.active_buffer().to_string();
        assert!(opened.contains("M file"), "{case}: {opened}");
    }
}

/// Git's answers also rewrite the lists of changed files. That is not the
/// person moving on.
#[test]
fn a_commit_message_opens_from_a_git_list_that_is_refreshed_meanwhile() {
    for command in ["git-status", "git-index"] {
        let (fixture, mut app, operations) = staged();
        let repository = fixture.repository();
        app.git
            .apply_status(fixture.provider().status(&repository).unwrap());
        if command == "git-index" {
            app.open_git_index_result(String::new());
        } else {
            app.execute_command(command).unwrap();
        }
        while operations.try_recv().is_ok() {}
        app.git_state.action_origins_mut().clear();
        if command == "git-index" {
            run_command(&mut app, "git-commit");
        } else {
            key(&mut app, KeyCode::Tab, Modifiers::NONE);
            press(&mut app, 'c');
        }
        let asked_from = app.active_buffer().revision();
        fs::write(fixture.0.join("another"), "new\n").unwrap();
        fixture.git(&["add", "another"]);
        answer_operation(&fixture, &mut app, &operations);
        app.apply_git_service_event(GitServiceEvent::Completed {
            id: GitRequestId::from_raw(9_999),
            operation: GitOperation::Status {
                repository: repository.clone(),
            },
            result: Box::new(Ok(GitResponse::Status(
                fixture.provider().status(&repository).unwrap(),
            ))),
            state: GitServiceState::Completed,
            coalesced: false,
        });
        if command == "git-status" {
            assert_ne!(app.active_buffer().revision(), asked_from);
        }
        answer_staged(&fixture, &mut app, &operations);
        assert_opened(&app, command);
        assert!(app.active_buffer().to_string().contains("A another"));
    }
}

#[test]
fn a_commit_message_opens_after_a_key_that_changed_nothing() {
    let (fixture, mut app, operations) = staged();
    run_command(&mut app, "git-commit");
    answer_operation(&fixture, &mut app, &operations);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    answer_staged(&fixture, &mut app, &operations);
    assert_opened(&app, "Escape");
}

/// Someone who asks again before Git has answered gets one message, and no
/// complaint that the other did not open.
#[test]
fn asking_twice_opens_one_commit_message() {
    let (fixture, mut app, operations) = staged();
    run_command(&mut app, "git-commit");
    answer_operation(&fixture, &mut app, &operations);
    let first = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = *app.git_state.action_origins_mut().keys().next().unwrap();
    run_command(&mut app, "git-commit");
    let GitOperation::Refresh { repository, .. } = &first else {
        panic!("expected the staged files, got {first:?}")
    };
    let mut snapshot = empty_snapshot(repository, 1);
    snapshot.status = fixture.provider().status(repository).unwrap();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation: first,
        result: Box::new(Ok(GitResponse::Snapshot(Box::new(snapshot)))),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    assert!(!has_message(&app));
    answer_operation(&fixture, &mut app, &operations);
    answer_staged(&fixture, &mut app, &operations);
    assert_opened(&app, "asked twice");
}

/// A click is not typing, but it does choose another place.
#[test]
fn a_commit_message_does_not_open_over_a_click_elsewhere() {
    for before_answer in [1, 2] {
        let (fixture, mut app, operations) = staged();
        run_command(&mut app, "git-commit");
        if before_answer == 2 {
            answer_operation(&fixture, &mut app, &operations);
        }
        let editor = Rect {
            width: 40,
            height: 8,
            ..Rect::default()
        };
        let view = app.prepare_view(FrameGeometry {
            screen: editor,
            editor,
            status: Rect::default(),
            message: Rect::default(),
        });
        let body = view.pane(app.active_pane).unwrap().body;
        let (column, row) = (body.x + 8, body.y);
        for kind in [
            PointerEventKind::Down(PointerButton::Left),
            PointerEventKind::Up(PointerButton::Left),
        ] {
            let event = PointerEvent {
                kind,
                column,
                row,
                modifiers: Modifiers::NONE,
            };
            app.handle_pointer(event, &view).unwrap();
        }
        assert_ne!(app.active().head(), 0);
        if before_answer == 1 {
            answer_operation(&fixture, &mut app, &operations);
            assert!(app.git_state.action_origins_mut().is_empty());
        } else {
            answer_staged(&fixture, &mut app, &operations);
        }
        assert_not_opened(&app, "a click");
    }
}

/// The command can join a refresh that had already started. Git is asked once
/// more then, and the view of the command still counts.
#[test]
fn a_joined_refresh_keeps_the_place_the_commit_was_asked_from() {
    for keys in ["", " f", "l"] {
        let (fixture, mut app, operations) = staged();
        run_command(&mut app, "git-commit");
        answer_operation(&fixture, &mut app, &operations);
        let joined = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        let id = *app.git_state.action_origins_mut().keys().next().unwrap();
        type_text(&mut app, keys);
        let snapshot = empty_snapshot(&fixture.repository(), 1);
        app.apply_git_service_event(GitServiceEvent::Completed {
            id,
            operation: joined,
            result: Box::new(Ok(GitResponse::Snapshot(Box::new(snapshot)))),
            state: GitServiceState::Completed,
            coalesced: true,
        });
        assert!(!has_message(&app));
        answer_staged(&fixture, &mut app, &operations);
        if keys.is_empty() {
            assert_opened(&app, "joined");
        } else {
            assert_not_opened(&app, keys);
        }
    }
}

/// A list that still says the same has not been rewritten, so not even a key
/// typed meanwhile makes it another one.
#[test]
fn a_refresh_that_changes_no_row_leaves_the_git_list_alone() {
    let (fixture, mut app, operations) = staged();
    let repository = fixture.repository();
    let status = fixture.provider().status(&repository).unwrap();
    app.git.apply_status(status.clone());
    app.execute_command("git-status").unwrap();
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    run_command(&mut app, "git-commit");
    answer_operation(&fixture, &mut app, &operations);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    app.apply_git_service_event(GitServiceEvent::Completed {
        id: GitRequestId::from_raw(9_999),
        operation: GitOperation::Status { repository },
        result: Box::new(Ok(GitResponse::Status(status))),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    answer_staged(&fixture, &mut app, &operations);
    assert_opened(&app, "the same list");
}

/// A prompt covers the message line, and closing it clears the line. The
/// reason waits for that, and gives way to anything newer.
#[test]
fn the_message_line_says_why_once_the_prompt_is_closed() {
    type Close = fn(&mut App);
    let cases: &[(&str, &str, Close, bool)] = &[
        (
            ":ab",
            "cancelled",
            |app| key(app, KeyCode::Escape, Modifiers::NONE),
            true,
        ),
        (
            "/tw",
            "cancelled search",
            |app| key(app, KeyCode::Escape, Modifiers::NONE),
            true,
        ),
        (
            "/tw",
            "a search",
            |app| key(app, KeyCode::Enter, Modifiers::NONE),
            false,
        ),
        (
            ":",
            "another command",
            |app| {
                type_text(app, "open other");
                key(app, KeyCode::Enter, Modifiers::NONE);
            },
            false,
        ),
        (
            ":",
            "the command again",
            |app| {
                type_text(app, "git-commit");
                key(app, KeyCode::Enter, Modifiers::NONE);
            },
            false,
        ),
    ];
    for (typed, case, close, shown) in cases {
        let (fixture, mut app, operations) = staged();
        run_command(&mut app, "git-commit");
        answer_operation(&fixture, &mut app, &operations);
        type_text(&mut app, typed);
        answer_staged(&fixture, &mut app, &operations);
        assert_not_opened(&app, case);
        let reason = app.status.clone();
        if typed.len() > 1 {
            press(&mut app, 'o');
            assert_eq!(app.mode, Mode::Command, "{case}");
        }
        close(&mut app);
        assert_ne!(app.mode, Mode::Command, "{case}");
        assert_eq!(
            app.displayed_status_message() == reason,
            *shown,
            "{case}: {}",
            app.displayed_status_message()
        );
        assert_eq!(app.displayed_status_message_is_error(), *shown, "{case}");
        // It is not kept for later.
        press(&mut app, 'l');
        assert_ne!(app.displayed_status_message(), reason, "{case}");
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        press(&mut app, ':');
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        assert_ne!(app.displayed_status_message(), reason, "{case}");
    }
}

/// Something other than a key can close the prompt. The line is free then, and
/// the reason is not kept for the next key.
#[test]
fn the_reason_does_not_outlive_a_prompt_closed_without_a_key() {
    let (fixture, mut app, operations) = staged();
    run_command(&mut app, "git-commit");
    answer_operation(&fixture, &mut app, &operations);
    type_text(&mut app, ":ab");
    answer_staged(&fixture, &mut app, &operations);
    let reason = app.status.clone();
    app.finish_prompt();
    assert_ne!(app.mode, Mode::Command);
    assert_eq!(app.displayed_status_message(), reason);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.displayed_status_message().starts_with("Esc ("));
}
