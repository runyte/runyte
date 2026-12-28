// SPDX-License-Identifier: MPL-2.0

//! A change that Git makes can end in a question or in another place: a pull
//! may ask to rebase. Whoever is doing something else by then must neither
//! answer the question by accident nor be moved.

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
