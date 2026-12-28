// SPDX-License-Identifier: MPL-2.0

//! A change that Git makes can end in a question or in another place: a pull
//! may ask to rebase, a commit returns to where it was started, and a new
//! worktree opens its session. Whoever is doing something else by then must
//! neither answer the question by accident nor be moved.

use super::git::staged_project;
use super::git_discovery::empty_snapshot;
use super::git_merges::MergeFixture;
use super::late_answers::{git_app, run_command};
use super::*;
use std::sync::mpsc::Receiver;

const UNASKED: &str =
    "main and origin/main have both moved on; the question to replay your commits did not open";

fn diverged() -> crate::git::GitError {
    crate::git::GitError::Diverged {
        branch: "main".into(),
        upstream: "origin/main".into(),
        ahead: 2,
        behind: 1,
    }
}

/// The change sent to Git, which must be the only request.
fn sent(app: &mut App, operations: &Receiver<GitOperation>) -> (GitRequestId, GitOperation) {
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(operations.try_recv().is_err());
    let id = app
        .git_state
        .action_origins_mut()
        .keys()
        .max_by_key(|id| id.get())
        .copied()
        .unwrap();
    (id, operation)
}

/// Git has done what was asked, or failed to.
fn finish(
    app: &mut App,
    request: (GitRequestId, GitOperation),
    failure: Option<crate::git::GitError>,
    summary: Option<&str>,
) {
    let state = if failure.is_some() {
        GitServiceState::Failed
    } else {
        GitServiceState::Completed
    };
    finish_as(app, request, failure, summary, state);
}

fn finish_as(
    app: &mut App,
    (id, operation): (GitRequestId, GitOperation),
    failure: Option<crate::git::GitError>,
    summary: Option<&str>,
    state: GitServiceState,
) {
    let GitOperation::Mutate {
        repository,
        mutation,
        ..
    } = &operation
    else {
        panic!("expected a change, got {operation:?}")
    };
    let response = GitResponse::Mutation {
        mutation: mutation.clone(),
        applied_paths: Vec::new(),
        summary: summary.map(str::to_owned),
        failure,
        snapshot: Box::new(Ok(empty_snapshot(repository, 1))),
    };
    complete(app, id, operation, Ok(response), state);
}

fn complete(
    app: &mut App,
    id: GitRequestId,
    operation: GitOperation,
    result: Result<GitResponse, crate::git::GitError>,
    state: GitServiceState,
) {
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(result),
        state,
        coalesced: false,
    });
}

/// Pulls from the changed-file list.
fn pull(app: &mut App, operations: &Receiver<GitOperation>) -> (GitRequestId, GitOperation) {
    if !app.active_buffer().is_git_status() {
        run_command(app, "git-status");
    }
    while operations.try_recv().is_ok() {}
    context_action(app, 'p');
    sent(app, operations)
}

/// What someone did since the request, and whether it is undisturbed.
type Case = (&'static str, fn(&mut App), fn(&App) -> bool);

const TYPING: &[Case] = &[
    (
        "a prompt",
        |app| type_text(app, ":ab"),
        |app| app.mode == Mode::Command && app.command == "ab",
    ),
    (
        "a search prompt",
        |app| type_text(app, "/ab"),
        |app| app.mode == Mode::Command && app.command == "ab",
    ),
    (
        "the finder",
        |app| type_text(app, " f"),
        |app| app.picker.is_some(),
    ),
    (
        "half a key sequence",
        |app| press(app, 'g'),
        |app| !app.pending_sequence().is_empty(),
    ),
];

fn insert_in_a_file(app: &mut App) {
    let root = app.project_root.clone();
    app.open_file(root.join("file")).unwrap();
    press(app, 'i');
}

const ELSEWHERE: Case = ("Insert mode in a file", insert_in_a_file, |app| {
    app.mode == Mode::Insert && app.active_buffer().path.is_some()
});

const MOVED: Case = (
    "a moved cursor",
    |app| press(app, 'l'),
    |app| app.mode == Mode::Normal,
);

#[test]
fn the_question_to_rebase_does_not_open_after_other_input() {
    let fixture = MergeFixture::new(true, false);
    for (case, act, undisturbed) in TYPING.iter().chain([&ELSEWHERE, &MOVED]) {
        let (mut app, operations) = git_app(&fixture);
        let request = pull(&mut app, &operations);
        act(&mut app);
        assert!(undisturbed(&app), "{case}: {:?}", app.status);
        let buffer = app.active().buffer;
        finish(&mut app, request, Some(diverged()), None);
        assert!(app.git_pull_rebase.is_none(), "{case}");
        assert!(undisturbed(&app), "{case}: {:?}", app.status);
        assert_eq!(app.active().buffer, buffer, "{case}");
        let reason = if *case == ELSEWHERE.0 {
            "because the view changed"
        } else {
            "because of other input"
        };
        assert_eq!(
            app.status,
            format!("{UNASKED} {reason}; pull again"),
            "{case}"
        );
        assert_eq!(app.unread_notification_counts().warnings, 1, "{case}");
        let kept = app.notifications().render().text;
        assert!(kept.contains("Rebase question did not open"), "{case}");
    }
}

#[test]
fn a_key_typed_elsewhere_does_not_start_a_rebase() {
    let fixture = MergeFixture::new(true, false);
    type Typed = (&'static str, fn(&mut App));
    let typed: [Typed; 3] = [
        ("/cur", |app| type_text(app, "/cur")),
        ("i", insert_in_a_file),
        ("j", |app| press(app, 'j')),
    ];
    for (keys, act) in typed {
        let (mut app, operations) = git_app(&fixture);
        let request = pull(&mut app, &operations);
        act(&mut app);
        finish(&mut app, request, Some(diverged()), None);
        if keys != "/cur" {
            let shown = app.displayed_status_message();
            assert!(shown.contains("did not open"), "{keys}: {shown}");
            assert!(app.displayed_status_message_is_error(), "{keys}");
        }
        while operations.try_recv().is_ok() {}
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        while let Ok(operation) = operations.try_recv() {
            assert!(!operation.is_mutation(), "{keys}: {operation:?}");
        }
    }
}

/// The prompt covers the message line, so the reason waits for it.
#[test]
fn the_reason_for_no_rebase_question_shows_after_the_prompt() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    let request = pull(&mut app, &operations);
    type_text(&mut app, ":ab");
    finish(&mut app, request, Some(diverged()), None);
    press(&mut app, 'c');
    assert_eq!(app.command, "abc");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.displayed_status_message().contains(UNASKED));
    // Asked for again, it opens.
    app.git_state.action_origins_mut().clear();
    while operations.try_recv().is_ok() {}
    let request = pull(&mut app, &operations);
    finish(&mut app, request, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_some(), "{:?}", app.status);
}

#[test]
fn an_undisturbed_pull_asks_and_a_cancelled_one_says_nothing_of_it() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    let request = pull(&mut app, &operations);
    finish(&mut app, request, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_some());
    assert_eq!(app.unread_notification_counts().warnings, 0);

    // Cancelled while it waits.
    let (mut app, operations) = git_app(&fixture);
    let (id, operation) = pull(&mut app, &operations);
    press(&mut app, 'l');
    let error = super::late_answers::refused("pull");
    complete(
        &mut app,
        id,
        operation,
        Err(error),
        GitServiceState::Cancelled,
    );
    assert_unasked_in_silence(&app);
    // Cancelled while it runs, before or after it saw the new commits.
    let killed = crate::git::GitError::Cancelled {
        command: "git pull".into(),
    };
    for failure in [killed, diverged()] {
        let (mut app, operations) = git_app(&fixture);
        let request = pull(&mut app, &operations);
        press(&mut app, 'l');
        let state = GitServiceState::CompletedWithUncertainState;
        finish_as(&mut app, request, Some(failure), None, state);
        assert_unasked_in_silence(&app);
    }
}

fn assert_unasked_in_silence(app: &App) {
    assert!(app.git_pull_rebase.is_none());
    assert!(!app.status.contains("did not open"), "{:?}", app.status);
    assert_eq!(app.unread_notification_counts().warnings, 0);
}

/// The service refuses a pull while an equal one is queued or runs.
#[test]
fn a_pull_asked_for_twice_does_not_open_the_question() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    let first = pull(&mut app, &operations);
    let (id, operation) = pull(&mut app, &operations);
    assert_ne!(first.0, id);
    let duplicate = "an equivalent mutation is already queued or running";
    complete(
        &mut app,
        id,
        operation,
        Err(crate::git::GitError::Failed {
            command: "pull current branch".into(),
            code: None,
            signal: None,
            stderr: duplicate.into(),
        }),
        GitServiceState::Failed,
    );
    assert!(app.status.contains(duplicate), "{:?}", app.status);
    finish(&mut app, first, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_none());
    assert_eq!(
        app.status,
        format!("{UNASKED} because of other input; pull again")
    );
    assert_eq!(app.unread_notification_counts().warnings, 1);
}

/// The service was done with the first pull, and took the second, before the
/// editor had read the answer to the first.
#[test]
fn a_pull_that_crosses_the_answer_to_the_one_before_asks() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    let first = pull(&mut app, &operations);
    let second = pull(&mut app, &operations);
    finish(&mut app, first, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_none());
    assert_eq!(app.unread_notification_counts().warnings, 0);
    finish(&mut app, second, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_some(), "{:?}", app.status);
}

#[test]
fn a_pull_does_not_ask_whoever_attached_since() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = git_app(&fixture);
    app.enable_persistent_session();
    let request = pull(&mut app, &operations);
    app.note_frontend_attached();
    finish(&mut app, request, Some(diverged()), None);
    assert!(app.git_pull_rebase.is_none());
    assert_eq!(
        app.status,
        format!("{UNASKED} because a client has attached since; pull again")
    );
}

/// An agent or a plugin can edit a buffer without a key.
#[test]
fn a_rebase_is_refused_when_a_buffer_changed_since_the_pull() {
    let fixture = MergeFixture::new(true, false);
    for while_open in [false, true] {
        let (mut app, operations) = git_app(&fixture);
        let buffer = app.active().buffer;
        let request = pull(&mut app, &operations);
        let edit = Transaction::insert(0, "unsaved ");
        if !while_open {
            app.buffers[buffer].apply(&edit);
        }
        finish(&mut app, request, Some(diverged()), None);
        assert!(app.git_pull_rebase.is_some());
        if while_open {
            app.buffers[buffer].apply(&edit);
        }
        while operations.try_recv().is_ok() {}
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(operations.try_recv().is_err());
        assert!(app.git_pull_rebase.is_none());
        let refusal = "cannot rebase with unsaved file-buffer changes; save them and pull again";
        assert_eq!(app.status, refusal);
        assert_eq!(app.displayed_status_message(), refusal);
        assert!(app.buffers[buffer].dirty);
    }
}

const KEPT: &str = "the message stayed open while keys went elsewhere; close it with :c";

/// A commit that was started from the changed-file list or a file, with its
/// message written but not saved. The buffers are where it was started and the
/// message.
fn written(from_file: bool) -> (PathBuf, App, Receiver<GitOperation>, usize, usize) {
    // Tests that start together can read the same time, which names the
    // directory.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (root, mut app, _) = staged_project(&format!("late-commit-{number}"));
    if from_file {
        let path = root.join("a.txt");
        fs::write(&path, "text\n").unwrap();
        app.open_file(path).unwrap();
    } else {
        app.execute_command("git-status").unwrap();
    }
    let origin = app.active().buffer;
    app.execute_command("git-commit").unwrap();
    let message = app.active().buffer;
    assert!(app.active_buffer().is_commit_message());
    type_text(&mut app, "Subject");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    (root, app, operations, origin, message)
}

fn committed(app: &mut App, request: (GitRequestId, GitOperation)) {
    finish(app, request, None, Some("[main abc123] Subject"));
}

#[test]
fn a_finished_commit_leaves_whoever_is_typing_in_the_message() {
    let cases = TYPING.iter().copied().chain([(
        "Insert mode",
        (|app| press(app, 'i')) as fn(&mut App),
        (|app| app.mode == Mode::Insert) as fn(&App) -> bool,
    )]);
    for (case, act, undisturbed) in cases {
        for from_file in [false, true] {
            let (root, mut app, operations, origin, message) = written(from_file);
            run_command(&mut app, if from_file { "w" } else { "wq" });
            let request = sent(&mut app, &operations);
            act(&mut app);
            committed(&mut app, request);
            assert!(undisturbed(&app), "{case}: {:?}", app.status);
            assert_eq!(app.active().buffer, message, "{case}");
            assert!(app.active_buffer().to_string().starts_with("Subject"));
            assert_eq!(app.status, format!("[main abc123] Subject; {KEPT}"));
            assert!(!app.status_error, "{case}");
            assert_eq!(app.unread_notification_counts().warnings, 0, "{case}");

            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            assert!(!app.displayed_status_message_is_error(), "{case}");
            if app.mode != Mode::Normal || app.picker.is_some() {
                key(&mut app, KeyCode::Escape, Modifiers::NONE);
            }
            run_command(&mut app, "c");
            assert!(app.closed_buffers.contains(&message), "{case}");
            assert_eq!(app.active().buffer, origin, "{case}");
            assert_eq!(
                app.status, "closed the commit message; already committed: [main abc123] Subject",
                "{case}"
            );
            fs::remove_dir_all(root).unwrap();
        }
    }
}

/// The message line belongs to what is typed, but not once a prompt closes,
/// and in Insert mode it is free.
#[test]
fn a_kept_commit_message_is_explained_where_it_can_be_seen() {
    for keys in ["i", "ix", "/foo"] {
        let (root, mut app, operations, _, _) = written(false);
        run_command(&mut app, "w");
        let request = sent(&mut app, &operations);
        type_text(&mut app, keys);
        committed(&mut app, request);
        if keys == "/foo" {
            assert_eq!(app.command, "foo");
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
        }
        let shown = app.displayed_status_message();
        let expected = if keys == "ix" {
            "newer edits were kept in the commit-message buffer"
        } else {
            KEPT
        };
        assert_eq!(shown, format!("[main abc123] Subject; {expected}"));
        assert!(!app.displayed_status_message_is_error(), "{keys}");
        if keys == "ix" {
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            run_command(&mut app, "c!");
            assert_eq!(
                app.status,
                "closed the commit message; already committed: [main abc123] Subject; later edits were not committed"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn a_finished_commit_returns_when_nobody_is_typing() {
    for from_file in [false, true] {
        for keys in ["", "h"] {
            let (root, mut app, operations, origin, message) = written(from_file);
            run_command(&mut app, "w");
            let request = sent(&mut app, &operations);
            type_text(&mut app, keys);
            committed(&mut app, request);
            assert!(app.closed_buffers.contains(&message), "{keys:?}");
            assert_eq!(app.active().buffer, origin, "{keys:?}");
            assert_eq!(app.status, "[main abc123] Subject", "{keys:?}");
            fs::remove_dir_all(root).unwrap();
        }
    }
}

/// Someone who left the message and came back types in it as well.
#[test]
fn a_finished_commit_leaves_whoever_came_back_to_the_message() {
    for split in [false, true] {
        for (keys, mode) in [("i", Mode::Insert), ("/foo", Mode::Command)] {
            let (root, mut app, operations, _, message) = written(true);
            run_command(&mut app, "w");
            let request = sent(&mut app, &operations);
            if split {
                // The message is in both panes then.
                type_text(&mut app, " wv");
                assert_eq!(app.panes.len(), 2);
            } else {
                app.open_file(root.join("b.txt")).unwrap();
                app.switch_buffer(message);
            }
            type_text(&mut app, keys);
            committed(&mut app, request);
            assert_eq!(app.active().buffer, message, "{split} {keys}");
            assert_eq!(app.mode, mode, "{split} {keys}");
            assert!(app.status.ends_with(KEPT), "{:?}", app.status);
            fs::remove_dir_all(root).unwrap();
        }
    }
}

/// Nobody types in the message, so it closes, and whoever types elsewhere
/// stays there.
#[test]
fn a_finished_commit_closes_a_message_that_nobody_types_in() {
    let (root, mut app, operations, _, message) = written(false);
    run_command(&mut app, "w");
    let request = sent(&mut app, &operations);
    type_text(&mut app, " wv");
    app.open_file(root.join("b.txt")).unwrap();
    let elsewhere = app.active().buffer;
    press(&mut app, 'i');
    committed(&mut app, request);
    assert!(app.closed_buffers.contains(&message));
    assert_eq!(app.active().buffer, elsewhere);
    assert_eq!(app.mode, Mode::Insert);
    fs::remove_dir_all(root).unwrap();
}

/// A message that is committed and still open, in Normal mode.
fn kept(edit: &str) -> (PathBuf, App, Receiver<GitOperation>, usize, usize) {
    let (root, mut app, operations, origin, message) = written(false);
    run_command(&mut app, "w");
    let request = sent(&mut app, &operations);
    press(&mut app, 'i');
    type_text(&mut app, edit);
    committed(&mut app, request);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    while operations.try_recv().is_ok() {}
    (root, app, operations, origin, message)
}

/// Whatever was staged since must not become a second commit of the same name.
#[test]
fn a_kept_commit_message_is_not_committed_twice() {
    for command in ["w", "wq"] {
        let (root, mut app, operations, origin, message) = kept("");
        run_command(&mut app, command);
        assert!(operations.try_recv().is_err());
        assert_eq!(
            app.status,
            "already committed: [main abc123] Subject; close it with :c, then :git-commit starts another"
        );
        assert_eq!(app.active().buffer, message);
        run_command(&mut app, "c");
        assert!(app.closed_buffers.contains(&message));
        assert_eq!(app.active().buffer, origin);
        fs::remove_dir_all(root).unwrap();
    }
}

/// An edited message is a new commit. If Git refuses that one, the first is
/// still there.
#[test]
fn an_edited_kept_commit_message_is_a_new_commit() {
    for edit in ["x", ""] {
        let (root, mut app, operations, _, message) = kept(edit);
        if edit.is_empty() {
            type_text(&mut app, "ix");
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
        }
        run_command(&mut app, "w");
        let request = sent(&mut app, &operations);
        let refused = super::late_answers::refused("commit");
        finish(&mut app, request, Some(refused), None);
        assert_eq!(app.active().buffer, message);
        run_command(&mut app, "c!");
        assert_eq!(
            app.status,
            "closed the commit message; already committed: [main abc123] Subject; later edits were not committed"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

/// `:git-cancel` can stop a hook that runs after Git has made the commit.
#[test]
fn closing_a_message_after_a_cancelled_commit_does_not_deny_the_commit() {
    let uncertain = "its commit was cancelled but may have been made; see :git-log";
    let later = "already committed: [main abc123] Subject; a later commit was cancelled but may have been made; see :git-log";
    let cancel = |app: &mut App, operations: &Receiver<GitOperation>| {
        run_command(app, "w");
        let request = sent(app, operations);
        let failure = crate::git::GitError::Cancelled {
            command: "git commit".into(),
        };
        let state = GitServiceState::CompletedWithUncertainState;
        finish_as(app, request, Some(failure), None, state);
        while operations.try_recv().is_ok() {}
        app.git_state.action_origins_mut().clear();
    };
    for refused_again in [false, true] {
        for (kept_before, outcome) in [(false, uncertain), (true, later)] {
            let (root, mut app, operations, origin, message) = if kept_before {
                kept("x")
            } else {
                written(false)
            };
            cancel(&mut app, &operations);
            assert_eq!(app.active().buffer, message);
            if refused_again {
                // Nobody knows that it is committed, so Git is asked again.
                run_command(&mut app, "w");
                let request = sent(&mut app, &operations);
                let refused = super::late_answers::refused("commit");
                finish(&mut app, request, Some(refused), None);
            }
            run_command(&mut app, "c!");
            assert_eq!(app.active().buffer, origin);
            assert_eq!(app.status, format!("closed the commit message; {outcome}"));
            fs::remove_dir_all(root).unwrap();
        }
    }
    // The next one that Git answers for settles it.
    let (root, mut app, operations, _, message) = written(false);
    cancel(&mut app, &operations);
    run_command(&mut app, "w");
    let request = sent(&mut app, &operations);
    press(&mut app, 'i');
    committed(&mut app, request);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.active().buffer, message);
    run_command(&mut app, "c");
    assert_eq!(
        app.status,
        "closed the commit message; already committed: [main abc123] Subject"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn closing_a_message_whose_commit_runs_says_so() {
    let (root, mut app, operations, origin, message) = written(false);
    run_command(&mut app, "w");
    let request = sent(&mut app, &operations);
    run_command(&mut app, "c!");
    assert!(app.closed_buffers.contains(&message));
    assert_eq!(
        app.status,
        "closed the commit message; its commit is still running"
    );
    committed(&mut app, request);
    assert_eq!(app.active().buffer, origin);
    assert_eq!(app.status, "[main abc123] Subject");
    fs::remove_dir_all(root).unwrap();
}

/// The next message takes the place of the open one, and knows nothing of its
/// commit, but goes back to the same place.
#[test]
fn a_new_message_replaces_a_kept_one() {
    for running in [false, true] {
        let (root, mut app, operations, origin, message) =
            if running { written(false) } else { kept("") };
        let request = running.then(|| {
            run_command(&mut app, "w");
            sent(&mut app, &operations)
        });
        // Without the service the message opens at once.
        let (other, _, git) = staged_project("late-commit-again");
        app.ports.git_service = None;
        app.ports.git = Some(Box::new(git));
        app.execute_command("git-commit").unwrap();
        assert_eq!(app.active().buffer, message);
        if let Some(request) = request {
            committed(&mut app, request);
            assert!(!app.closed_buffers.contains(&message));
            assert_eq!(app.status, "[main abc123] Subject");
        }
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        run_command(&mut app, "c");
        assert_eq!(app.active().buffer, origin, "{running}");
        assert_eq!(
            app.status,
            "commit cancelled; nothing was committed and the index is unchanged"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(other).unwrap();
    }
}

/// Its text is in the commit, so it is an ordinary page that may go once it is
/// out of sight, but not while someone looks at it.
#[test]
fn a_kept_commit_message_is_only_retired_out_of_sight() {
    let (root, mut app, operations, _, message) = written(false);
    run_command(&mut app, "w");
    let request = sent(&mut app, &operations);
    press(&mut app, 'i');
    committed(&mut app, request);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let crowd = |app: &mut App| {
        for _ in 0..SPECIAL_BUFFER_RETENTION_LIMIT + 2 {
            app.buffers.push(Buffer::git_blame("filler"));
            app.syntax.push(None);
        }
        press(app, 'h');
    };
    crowd(&mut app);
    assert!(!app.closed_buffers.contains(&message));
    assert_eq!(app.active().buffer, message);
    app.open_scratch_buffer();
    crowd(&mut app);
    assert!(app.closed_buffers.contains(&message));
    assert!(!app.status.contains("commit cancelled"), "{:?}", app.status);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_finished_merge_commit_leaves_whoever_is_typing_in_the_message() {
    let fixture = MergeFixture::new(true, false);
    fixture.git(&["merge", "--no-ff", "--no-commit", "feature"]);
    let (mut app, operations) = fixture.app();
    app.request_merge_completion(crate::app::git_merges::ReviewIntent::Continue);
    let GitOperation::PrepareMergeCompletion { repository, guard } =
        operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!("expected the preparation of a merge commit")
    };
    let plan =
        crate::git::GitProvider::prepare_merge_completion(&fixture.provider(), &repository, guard)
            .unwrap();
    let id = app.merge_ui.pending.as_ref().unwrap().id;
    app.receive_merge_plan(
        Some(id),
        crate::app::git_merges::ReviewPlan::Completion(
            Box::new(plan),
            crate::app::git_merges::ReviewIntent::Continue,
        ),
    );
    app.approve_merge_review();
    let message = app.merge_ui.commit_buffer.unwrap();
    while operations.try_recv().is_ok() {}
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    run_command(&mut app, "w");
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.commit_request.unwrap();
    press(&mut app, 'i');
    committed(&mut app, (id, operation));
    assert_eq!(app.active().buffer, message);
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.status.ends_with(KEPT), "{:?}", app.status);
    assert!(app.merge_ui.commit_buffer.is_none());
}

/// Asks for a worktree of `feature` from the branch list, as a client of a
/// persistent session.
fn create(
    app: &mut App,
    operations: &Receiver<GitOperation>,
    path: &str,
) -> (GitRequestId, GitOperation) {
    while operations.try_recv().is_ok() {}
    context_action(app, 'w');
    type_text(app, path);
    key(app, KeyCode::Enter, Modifiers::NONE);
    let (id, operation) = sent(app, operations);
    assert!(
        matches!(&operation, GitOperation::Mutate { mutation: GitMutation::CreateWorktree(request), .. }
            if request.destination.ends_with(path)),
        "{operation:?}"
    );
    (id, operation)
}

fn branches(fixture: &MergeFixture) -> (App, Receiver<GitOperation>) {
    let (mut app, operations) = fixture.app();
    app.enable_persistent_session();
    app.git_state.action_origins_mut().clear();
    (app, operations)
}

fn assert_stayed(app: &mut App, path: &Path, detail: &str, case: &str) {
    assert!(app.take_workspace_switch().is_none(), "{case}");
    assert!(!app.should_quit, "{case}");
    assert_eq!(
        app.status,
        format!("created worktree at {}; {detail}", path.display()),
        "{case}"
    );
    assert!(!app.status_error, "{case}");
    let counts = app.unread_notification_counts();
    assert_eq!((counts.infos, counts.warnings), (1, 0), "{case}");
}

#[test]
fn a_new_worktree_does_not_switch_whoever_is_doing_something_else() {
    let fixture = MergeFixture::new(true, false);
    let path = fixture.0.join("linked");
    for (case, act, undisturbed) in TYPING.iter().chain([&ELSEWHERE]) {
        let (mut app, operations) = branches(&fixture);
        let request = create(&mut app, &operations, "linked");
        act(&mut app);
        finish(&mut app, request, None, None);
        assert!(undisturbed(&app), "{case}: {:?}", app.status);
        let reason = if *case == ELSEWHERE.0 {
            "because the view changed"
        } else {
            "while keys went elsewhere"
        };
        let detail = format!("its session did not open {reason}; open it from :git-worktrees");
        assert_stayed(&mut app, &path, &detail, case);
        if app.mode == Mode::Command {
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            let shown = app.displayed_status_message();
            assert!(shown.contains(":git-worktrees"), "{case}: {shown}");
            assert!(!app.displayed_status_message_is_error(), "{case}");
        }
    }
}

#[test]
fn a_new_worktree_opens_its_session_for_whoever_waits() {
    let fixture = MergeFixture::new(true, false);
    for keys in ["", "h", "k"] {
        let (mut app, operations) = branches(&fixture);
        let request = create(&mut app, &operations, "linked");
        type_text(&mut app, keys);
        finish(&mut app, request, None, None);
        let switch = app.take_workspace_switch();
        assert!(switch.is_some(), "{keys:?}: {:?}", app.status);
        assert_eq!(
            switch_target_path(&switch.unwrap()),
            fixture.0.join("linked")
        );
    }
}

/// An older worktree must not take the client away from the newer one, and
/// whoever attaches later has not asked for any.
#[test]
fn a_new_worktree_that_nobody_waits_for_only_says_how_to_open_it() {
    let fixture = MergeFixture::new(true, false);
    let detail = "open its session from :git-worktrees";
    let (mut app, operations) = branches(&fixture);
    let first = create(&mut app, &operations, "first");
    let second = create(&mut app, &operations, "second");
    finish(&mut app, first, None, None);
    assert_stayed(&mut app, &fixture.0.join("first"), detail, "older");
    finish(&mut app, second, None, None);
    assert!(app.take_workspace_switch().is_some());

    let (mut app, operations) = branches(&fixture);
    let request = create(&mut app, &operations, "linked");
    app.note_frontend_attached();
    finish(&mut app, request, None, None);
    assert_stayed(&mut app, &fixture.0.join("linked"), detail, "attached");
}
