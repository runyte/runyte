// SPDX-License-Identifier: MPL-2.0

//! Git can take a while to prepare a merge review. One that is ready while the
//! person is typing something else must not open and take the next key.

use super::git_merges::MergeFixture;
use super::*;
use crate::{
    app::plugin_interaction::Surface,
    git::{GitProvider, ResolutionChoice},
    plugin::{application::CapturedContext, interaction::Field},
};
use std::sync::mpsc::Receiver;

/// A clean merge that waits for its commit, shown from an ordinary file.
fn merging() -> (MergeFixture, App, Receiver<GitOperation>) {
    let fixture = MergeFixture::new(true, false);
    fixture.git(&["merge", "--no-ff", "--no-commit", "feature"]);
    let (mut app, operations) = fixture.app();
    app.open_file(fixture.0.join("file")).unwrap();
    app.active_mut().wrap_width = 80;
    MergeFixture::drain_background(&operations);
    (fixture, app, operations)
}

fn run_command(app: &mut App, command: &str) {
    press(app, ':');
    type_text(app, command);
    key(app, KeyCode::Enter, Modifiers::NONE);
}

pub(super) fn configure(app: &mut App, source: &str) {
    let config: Config = serde_yaml::from_str(source).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
}

fn asked(app: &App, operations: &Receiver<GitOperation>) -> (GitRequestId, GitOperation) {
    let operation = loop {
        let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        // A rewritten list also reads the conflicts again.
        if !matches!(operation, GitOperation::Conflicts { .. }) {
            break operation;
        }
    };
    let id = match &operation {
        GitOperation::ConflictSides { .. } => app.merge_ui.details_request,
        _ => app.merge_ui.pending.as_ref().map(|pending| pending.id),
    };
    (id.unwrap(), operation)
}

/// Lets Git answer, and returns whether what it prepared may still be used.
fn answer(
    fixture: &MergeFixture,
    app: &mut App,
    (id, operation): (GitRequestId, GitOperation),
) -> impl Fn() -> bool + use<> {
    let provider = fixture.provider();
    let (response, guard) = match &operation {
        GitOperation::PrepareMerge {
            repository,
            source,
            guard,
        } => {
            let plan = provider
                .prepare_merge(repository, source, guard.clone())
                .unwrap();
            let guard = plan.guard.clone();
            (GitResponse::PreparedMerge(Box::new(plan)), guard)
        }
        GitOperation::PrepareMergeCompletion { repository, guard } => {
            let plan = provider
                .prepare_merge_completion(repository, guard.clone())
                .unwrap();
            let guard = plan.guard.clone();
            (GitResponse::PreparedMergeCompletion(Box::new(plan)), guard)
        }
        GitOperation::PrepareResolution {
            repository,
            path,
            choice,
            guard,
        } => {
            let plan = provider
                .prepare_resolution(repository, path, *choice, guard.clone())
                .unwrap();
            let guard = plan.guard.clone();
            (GitResponse::PreparedResolution(Box::new(plan)), guard)
        }
        GitOperation::ConflictSides { repository, entry } => (
            GitResponse::ConflictSides {
                sides: provider.conflict_sides(repository, entry).unwrap(),
                entry: *entry.clone(),
            },
            BufferRevisionGuard::new(),
        ),
        other => panic!("expected a review, got {other:?}"),
    };
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Ok(response)),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    move || guard.is_valid()
}

fn answer_preflight(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.commit_preflight.as_ref().unwrap().0;
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Ok(GitResponse::Conflicts(
            fixture.provider().conflicts(&fixture.repository()).unwrap(),
        ))),
        state: GitServiceState::Completed,
        coalesced: false,
    });
}

fn assert_not_opened(app: &App, valid: bool, case: &str) {
    assert!(app.merge_ui.review.is_none(), "{case}");
    assert!(app.merge_ui.pending.is_none(), "{case}");
    assert!(!valid, "{case}: the plan can still be applied");
    assert!(
        app.status.contains("did not open") && app.status.contains("ask for it again"),
        "{case}: {:?}",
        app.status
    );
    // The prompt or menu keeps the message line, so a notification stays too.
    let kept = app.notifications().render().text;
    assert!(kept.contains("Merge review did not open"), "{kept}");
    assert_eq!(app.unread_notification_counts().warnings, 1, "{case}");
}

fn assert_no_mutation(operations: &Receiver<GitOperation>, case: &str) {
    while let Ok(operation) = operations.try_recv() {
        assert!(
            !matches!(operation, GitOperation::Mutate { .. }),
            "{case}: {operation:?}"
        );
    }
}

fn plugin_question(app: &mut App) {
    let fields = vec![Field::text("name", "Name".into())];
    app.note_plugin_frontend(true);
    app.plugins.input = Some(Surface {
        owner: 7,
        handle: "u:test".into(),
        context: CapturedContext {
            foreground_allowed: true,
            native_handoff_allowed: true,
            action: None,
            pane: app.active_pane,
            buffer: app.active().buffer,
            terminal: None,
            attachment: app.plugins.attachment_generation,
            foreground: app.plugins.foreground_generation,
        },
        title: "Account".into(),
        values: fields.iter().map(Field::initial).collect(),
        fields,
        selected: 0,
        completion_selected: 0,
        cursor: 0,
        error: None,
        picker: None,
        confirmation: false,
        validation: Default::default(),
    });
}

#[test]
fn a_review_does_not_open_while_something_else_reads_the_keys() {
    type Case = (&'static str, fn(&mut App), fn(&App) -> bool);
    let cases: &[Case] = &[
        (
            "a command prompt",
            |app| press(app, ':'),
            |app| app.mode == Mode::Command,
        ),
        (
            "a search",
            |app| press(app, '/'),
            |app| app.mode == Mode::Command,
        ),
        (
            "the finder",
            |app| type_text(app, " f"),
            |app| app.picker.is_some(),
        ),
        (
            "a list",
            |app| type_text(app, " bb"),
            |app| app.list.is_some(),
        ),
        (
            "a question about a list row",
            |app| app.request_buffer_close(app.active().buffer),
            |app| app.list_close.is_some(),
        ),
        (
            "an action menu",
            |app| {
                app.execute_command("path").unwrap();
                key(app, KeyCode::Tab, Modifiers::NONE);
            },
            |app| app.path_action_menu.is_some(),
        ),
        (
            "a confirmation",
            |app| app.buffer_discard_confirmation = Some(app.active().buffer),
            |app| app.buffer_discard_confirmation.is_some(),
        ),
        ("a plugin's question", plugin_question, |app| {
            app.plugins.input.is_some()
        }),
        (
            "a context grant",
            |app| {
                use crate::app::context_access::{Detail, Grant, Surface};
                app.context_ui.surface = Some(Surface::new(
                    Grant {
                        identity: "agent".into(),
                        permissions: Default::default(),
                        remember: false,
                    },
                    "MCP permissions".into(),
                    vec![Detail::note("a note")],
                    app.plugins.attachment_generation,
                ));
            },
            |app| app.context_overlay_active(),
        ),
        (
            "jump labels",
            |app| type_text(app, "gw"),
            |app| app.jump.is_some(),
        ),
        (
            "a key sequence",
            |app| press(app, 'g'),
            |app| !app.pending_sequence().is_empty(),
        ),
        (
            "a count",
            |app| press(app, '3'),
            |app| app.pending_count().is_some(),
        ),
        (
            "an awaited character",
            |app| press(app, 'f'),
            |app| app.awaiting_character_command().is_some(),
        ),
        (
            "a macro replay",
            |app| {
                let left = InputEvent::Key(KeyStroke::plain(KeyCode::Left));
                app.macros.insert('a', vec![left; 400]);
                app.replay_macro('a', 1).unwrap();
            },
            |app| app.macro_replay_pending(),
        ),
        (
            "Insert mode",
            |app| press(app, 'i'),
            |app| app.mode == Mode::Insert,
        ),
        (
            "Replace mode",
            |app| press(app, 'R'),
            |app| app.mode == Mode::Replace,
        ),
    ];
    for (case, occupy, busy) in cases {
        let (fixture, mut app, operations) = merging();
        run_command(&mut app, "git-merge-abort");
        let request = asked(&app, &operations);
        occupy(&mut app);
        assert!(busy(&app), "{case}: {:?}", app.status);
        let valid = answer(&fixture, &mut app, request);
        assert!(busy(&app), "{case} was disturbed");
        assert_not_opened(&app, valid(), case);
        press(&mut app, 'a');
        while app.macro_replay_pending() {
            app.advance_macro_replay().unwrap();
        }
        assert_no_mutation(&operations, case);

        // Asked for again once the keys are free, it opens.
        app.plugins.input = None;
        app.context_ui.surface = None;
        for _ in 0..3 {
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
        }
        app.list_close = None;
        app.buffer_discard_confirmation = None;
        let buffer = app.active().buffer;
        while app.buffers[buffer].undo() {}
        app.buffers[buffer].dirty = false;
        MergeFixture::drain_background(&operations);
        run_command(&mut app, "git-merge-abort");
        let request = asked(&app, &operations);
        let valid = answer(&fixture, &mut app, request);
        assert!(app.merge_ui.review.is_some(), "{case}: {:?}", app.status);
        assert!(valid(), "{case}");
    }
}

/// Committing during a merge asks Git twice. The review belongs to the moment
/// of the command, not to that of the first answer.
#[test]
fn a_commit_review_remembers_what_was_typed_before_the_first_answer() {
    for (key, case) in [('d', "operator"), ('v', "visual"), ('h', "motion")] {
        let (fixture, mut app, operations) = merging();
        configure(&mut app, "keys: {preset: vim}");
        run_command(&mut app, "git-commit");
        press(&mut app, key);
        answer_preflight(&fixture, &mut app, &operations);
        let request = asked(&app, &operations);
        let valid = answer(&fixture, &mut app, request);
        if key != 'h' {
            assert_not_opened(&app, valid(), case);
            type_text(&mut app, "aw");
            assert_no_mutation(&operations, case);
        } else {
            assert!(app.merge_ui.review.is_some(), "{:?}", app.status);
        }
    }
}

/// Nobody hears of an answer that is dropped in silence.
#[test]
fn an_answer_for_a_view_that_was_left_says_so() {
    for kind in ["commit", "sides"] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations) = fixture.app();
        fixture.enter_conflicted_merge(&mut app);
        let row = app.active_buffer().line_to_offset(2);
        app.active_mut().replace_selection(Selection::point(row));
        MergeFixture::drain_background(&operations);
        let before = app.unread_notification_counts().infos;
        if kind == "commit" {
            app.merge_ui.inventory = None;
            run_command(&mut app, "git-commit");
            press(&mut app, 'l');
            answer_preflight(&fixture, &mut app, &operations);
            assert!(app.merge_ui.commit_preflight.is_none());
            assert_eq!(app.unread_notification_counts().warnings, 1);
        } else {
            run_command(&mut app, "git-conflict-sides");
            let request = asked(&app, &operations);
            press(&mut app, 'l');
            let _ = answer(&fixture, &mut app, request);
            assert!(app.merge_ui.details_request.is_none());
            assert_eq!(app.unread_notification_counts().infos, before + 1);
        }
        assert!(app.merge_ui.review.is_none(), "{kind}");
        assert!(app.status.contains("view changed"), "{:?}", app.status);
        assert!(app.status_error, "{kind}");
        assert!(operations.try_recv().is_err(), "{kind}");
    }
}

#[test]
fn every_kind_of_review_waits_for_free_keys() {
    for kind in ["merge", "continue", "commit", "resolution", "sides"] {
        for busy in [true, false] {
            let fixture = MergeFixture::new(true, matches!(kind, "resolution" | "sides"));
            if matches!(kind, "continue" | "commit") {
                fixture.git(&["merge", "--no-ff", "--no-commit", "feature"]);
            }
            let (mut app, operations) = fixture.app();
            if matches!(kind, "resolution" | "sides") {
                fixture.enter_conflicted_merge(&mut app);
                let row = app.active_buffer().line_to_offset(2);
                app.active_mut().replace_selection(Selection::point(row));
            }
            MergeFixture::drain_background(&operations);
            match kind {
                "merge" => app.prepare_branch_merge(),
                "continue" => run_command(&mut app, "git-merge-continue"),
                "commit" => {
                    run_command(&mut app, "git-commit");
                    answer_preflight(&fixture, &mut app, &operations);
                }
                "resolution" => {
                    app.request_conflict_resolution(ResolutionChoice::SavedFile {
                        allow_literal_markers: true,
                    });
                }
                _ => run_command(&mut app, "git-conflict-sides"),
            }
            let request = asked(&app, &operations);
            if busy {
                press(&mut app, ':');
            }
            let valid = answer(&fixture, &mut app, request);
            if busy {
                // Looking at the sides changes nothing, so there is no plan.
                assert_not_opened(&app, valid() && kind != "sides", kind);
                assert!(app.merge_ui.details_request.is_none(), "{kind}");
                press(&mut app, 'a');
                assert_eq!(app.mode, Mode::Command, "{kind}");
                assert_no_mutation(&operations, kind);
            } else {
                assert!(app.merge_ui.review.is_some(), "{kind}: {:?}", app.status);
                assert_eq!(app.unread_notification_counts().warnings, 0, "{kind}");
            }
        }
    }
}

/// Moving to the directory tree or to a terminal in the same pane is moving on
/// as well: their keys mean something else.
#[test]
fn a_review_does_not_open_over_a_tree_that_took_the_focus() {
    let (fixture, mut app, operations) = merging();
    run_command(&mut app, "git-merge-abort");
    let request = asked(&app, &operations);
    app.directory_tree.visible = true;
    app.directory_tree.focused = true;
    let valid = answer(&fixture, &mut app, request);
    assert!(app.merge_ui.review.is_none());
    assert!(!valid());
    assert!(app.status.contains("view changed"), "{:?}", app.status);
}

/// A fast answer can come right after the last key of whatever asked.
#[test]
fn a_review_opens_for_keys_and_macros_that_end_by_asking_for_it() {
    for case in [
        "key",
        "sequence",
        "counted",
        "program",
        "submode",
        "macro",
        "long macro",
        "recording",
    ] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations) = fixture.app();
        fixture.enter_conflicted_merge(&mut app);
        MergeFixture::drain_background(&operations);
        configure(
            &mut app,
            r#"
key-tables:
  git-conflicts-normal:
    bind:
      F6: git-merge-abort
      F7 a: git-merge-abort
      F8: [move-right, move-left, git-merge-abort]
      F9: {action: mode-enter, arg: merge-keys}
  merge-keys:
    inherits: git-conflicts-normal
    after-each: [{action: mode-enter, arg: normal}]
    bind:
      a: git-merge-abort
"#,
        );
        let function = |app: &mut App, number| key(app, KeyCode::Function(number), Modifiers::NONE);
        match case {
            "key" => function(&mut app, 6),
            "sequence" => {
                function(&mut app, 7);
                press(&mut app, 'a');
            }
            "counted" => {
                press(&mut app, '3');
                function(&mut app, 6);
            }
            "program" => function(&mut app, 8),
            "submode" => {
                function(&mut app, 9);
                press(&mut app, 'a');
            }
            "recording" => {
                app.recording_macro = Some('b');
                run_command(&mut app, "git-merge-abort");
            }
            _ => {
                let moves = if case == "macro" { 1 } else { 127 };
                let mut inputs: Vec<InputEvent> =
                    vec![KeyStroke::plain(KeyCode::Left).into(); moves];
                inputs.push(KeyStroke::plain(KeyCode::Function(6)).into());
                app.macros.insert('a', inputs);
                app.replay_macro('a', 1).unwrap();
                app.advance_macro_replay().unwrap();
            }
        }
        let request = asked(&app, &operations);
        let valid = answer(&fixture, &mut app, request);
        assert!(app.merge_ui.review.is_some(), "{case}: {:?}", app.status);
        assert!(valid(), "{case}");
        press(&mut app, 'a');
        assert!(
            matches!(
                operations.try_recv().unwrap(),
                GitOperation::Mutate {
                    mutation: GitMutation::AbortMerge(_),
                    ..
                }
            ),
            "{case}"
        );
    }
}

/// A mode entered after the request gives the next key another meaning, also
/// one that lasts, such as Visual with nothing more selected yet.
#[test]
fn a_review_does_not_open_in_a_mode_entered_since() {
    const VIM: &str = "keys: {preset: vim}";
    const LASTING: &str = "{key-tables: {text-normal: {bind: {F9: {action: mode-enter, arg: lasting}}}, lasting: {inherits: text-normal}}}";
    for (case, config, keys) in [
        ("operator", VIM, "d"),
        ("visual", VIM, "v"),
        ("lasting submode", LASTING, "F9"),
    ] {
        let (fixture, mut app, operations) = merging();
        configure(&mut app, config);
        run_command(&mut app, "git-merge-abort");
        let request = asked(&app, &operations);
        let mode = app.binding_mode_name();
        for key in crate::keymap::KeySequence::parse(keys).unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
        assert_ne!(app.binding_mode_name(), mode, "{case}");
        let valid = answer(&fixture, &mut app, request);
        assert_not_opened(&app, valid(), case);
    }
}

/// A key that leaves everything as it was does not stop the review either.
#[test]
fn a_review_opens_after_a_key_that_changed_nothing() {
    let (fixture, mut app, operations) = merging();
    run_command(&mut app, "git-merge-abort");
    let request = asked(&app, &operations);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let valid = answer(&fixture, &mut app, request);
    assert!(app.merge_ui.review.is_some(), "{:?}", app.status);
    assert!(valid());
}

/// A file stops being a conflict file once its conflict is resolved. Its keys
/// differ then, but nobody has entered another mode.
#[test]
fn a_review_opens_when_only_the_buffer_type_changed() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    app.open_file(fixture.0.join("file")).unwrap();
    MergeFixture::drain_background(&operations);
    let conflict_file = app.binding_mode_name();
    fixture.git(&["add", "file"]);
    run_command(&mut app, "git-merge-abort");
    let request = asked(&app, &operations);
    let resolved = fixture.provider().conflicts(&fixture.repository()).unwrap();
    assert!(resolved.entries.is_empty());
    app.show_git_conflicts(resolved, false);
    assert_ne!(app.binding_mode_name(), conflict_file);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let valid = answer(&fixture, &mut app, request);
    assert!(app.merge_ui.review.is_some(), "{:?}", app.status);
    assert!(valid());
}

/// A command that is half typed stays so when the buffer type changes under
/// it, although its mode is gone.
#[test]
fn a_review_does_not_open_in_a_submode_whose_buffer_type_changed() {
    const PENDING: &str = "{key-tables: {git-conflict-file-normal: {bind: {F9: {action: mode-enter, arg: waiting}}}, waiting: {inherits: git-conflict-file-normal, leave-on-failure: true}}}";
    for (case, config, pending) in [
        ("submode", PENDING, KeyCode::Function(9)),
        ("operator", "keys: {preset: vim}", KeyCode::Char('d')),
    ] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations) = fixture.app();
        fixture.enter_conflicted_merge(&mut app);
        app.open_file(fixture.0.join("file")).unwrap();
        MergeFixture::drain_background(&operations);
        configure(&mut app, config);
        fixture.git(&["add", "file"]);
        run_command(&mut app, "git-merge-abort");
        let request = asked(&app, &operations);
        key(&mut app, pending, Modifiers::NONE);
        assert!(app.submode_return.is_some(), "{case}");
        let resolved = fixture.provider().conflicts(&fixture.repository()).unwrap();
        app.show_git_conflicts(resolved, false);
        let valid = answer(&fixture, &mut app, request);
        assert_not_opened(&app, valid(), case);
    }
}

/// Git rewrites the list of changed files while it prepares the review and
/// while the review is open. Nobody has moved on then.
#[test]
fn a_merge_can_be_finished_from_a_list_that_is_refreshed_meanwhile() {
    for command in ["git-commit", "git-merge-continue", "git-merge-abort"] {
        let (fixture, mut app, operations) = merging();
        let repository = fixture.repository();
        app.git
            .apply_status(fixture.provider().status(&repository).unwrap());
        app.execute_command("git-status").unwrap();
        while operations.try_recv().is_ok() {}
        let write = |file: &str| fs::write(fixture.0.join(file), "new\n").unwrap();
        let refresh = |app: &mut App| {
            let before = app.active_buffer().revision();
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
            assert_ne!(app.active_buffer().revision(), before);
        };
        run_command(&mut app, command);
        if command == "git-commit" {
            write("a1");
            refresh(&mut app);
            answer_preflight(&fixture, &mut app, &operations);
        }
        let request = asked(&app, &operations);
        write("a2");
        refresh(&mut app);
        // The plan already knows this file. The list hears of it later.
        write("a3");
        let valid = answer(&fixture, &mut app, request);
        assert!(app.merge_ui.review.is_some(), "{command}: {:?}", app.status);
        refresh(&mut app);
        assert!(valid());
        press(&mut app, 'a');
        if command == "git-merge-abort" {
            assert!(
                operations
                    .try_iter()
                    .any(|operation| matches!(operation, GitOperation::Mutate { .. })),
                "{:?}",
                app.status
            );
        } else {
            assert!(
                app.active_buffer().is_commit_message(),
                "{command}: {:?}",
                app.status
            );
        }
    }
}

/// Typing starts with a key after the request. Without one, a mode that types
/// text is simply where the person asked from.
#[test]
fn a_review_asked_for_from_a_mode_that_types_text_opens() {
    for case in ["one command from Insert", "Normal that types text"] {
        for typed in [false, true] {
            let (fixture, mut app, operations) = merging();
            if case == "one command from Insert" {
                configure(&mut app, "keys: {preset: vim}");
                press(&mut app, 'i');
                key(&mut app, KeyCode::Char('o'), Modifiers::CONTROL);
            } else {
                configure(
                    &mut app,
                    "key-tables: {text-normal: {unbound-keys: pass-to-buffer}}",
                );
            }
            run_command(&mut app, "git-merge-abort");
            assert!(app.accepts_text_input(), "{case}");
            let request = asked(&app, &operations);
            if typed {
                key(&mut app, KeyCode::Left, Modifiers::NONE);
            }
            let valid = answer(&fixture, &mut app, request);
            if typed {
                assert_not_opened(&app, valid(), case);
            } else {
                assert!(app.merge_ui.review.is_some(), "{case}: {:?}", app.status);
                assert!(valid(), "{case}");
            }
        }
    }
}

/// Whatever is open now has left its own echo on the message line. Why the
/// review did not open matters more, but not more than another failure.
#[test]
fn the_message_line_says_why_a_review_did_not_open() {
    for (case, keys) in [("finder", " f"), ("list", " bb"), ("insert", "i")] {
        for failed in [false, true] {
            let (fixture, mut app, operations) = merging();
            run_command(&mut app, "git-merge-abort");
            let request = asked(&app, &operations);
            type_text(&mut app, keys);
            let echo = app.action_feedback.as_mut().unwrap();
            assert!(!echo.is_error, "{case}");
            if failed {
                echo.is_error = true;
            }
            let echo = echo.text.clone();
            let valid = answer(&fixture, &mut app, request);
            assert_not_opened(&app, valid(), case);
            let shown = app.displayed_status_message();
            if failed {
                assert_eq!(shown, echo, "{case}");
            } else {
                assert_eq!(shown, app.status, "{case}");
                assert!(shown.starts_with("the review did not open"), "{shown}");
            }
            assert!(app.displayed_status_message_is_error(), "{case}");
            if case != "insert" && !failed {
                key(&mut app, KeyCode::Escape, Modifiers::NONE);
                assert!(!app.has_input_overlay(), "{case}");
                assert_eq!(app.displayed_status_message(), app.status, "{case}");
            }
        }
    }
}

/// The review gets the key, so it decides whether the key approves something.
/// That has to be on screen first.
#[test]
fn an_approval_under_a_list_question_waits_to_be_drawn() {
    let (fixture, mut app, operations) = merging();
    run_command(&mut app, "git-merge-abort");
    let request = asked(&app, &operations);
    let _ = answer(&fixture, &mut app, request);
    let approve = InputEvent::Key(KeyStroke::char('a'));
    let cancel = InputEvent::Key(KeyStroke::plain(KeyCode::Down));
    assert!(app.input_requires_presented_approval(&approve));
    app.request_buffer_close(app.active().buffer);
    assert!(app.list_close.is_some());
    assert!(app.input_requires_presented_approval(&approve));
    press(&mut app, 'a');
    assert!(matches!(
        operations.try_recv().unwrap(),
        GitOperation::Mutate { .. }
    ));
    // Without the review the question reads the keys.
    app.merge_ui.review = None;
    assert!(app.list_close.is_some());
    assert!(!app.input_requires_presented_approval(&approve));
    assert!(!app.input_requires_presented_approval(&cancel));
    assert!(
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
    );
}

/// A key needs the painted question of whatever reads it, and a question about
/// a list row reads keys before a buffer confirmation does.
#[test]
fn a_list_question_decides_before_a_buffer_confirmation() {
    let (_fixture, mut app, _operations) = merging();
    configure(
        &mut app,
        "key-tables: {question: {bind: {Any-Enter: null, F2: accept}}}",
    );
    app.request_buffer_close(app.active().buffer);
    app.buffer_discard_confirmation = Some(app.active().buffer);
    let decides = |app: &App, code| {
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(code)))
    };
    assert!(decides(&app, KeyCode::Function(2)));
    assert!(!decides(&app, KeyCode::Enter));
    app.list_close = None;
    assert!(!decides(&app, KeyCode::Function(2)));
    assert!(decides(&app, KeyCode::Enter));
}
