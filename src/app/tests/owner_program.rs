// SPDX-License-Identifier: MPL-2.0

//! Programs bound in lists and merge reviews (#176).

use super::*;

/// An editor with these bindings and an open list of `rows` rows.
fn list(bindings: &str, rows: usize) -> App {
    let mut app = editor(bindings);
    open(&mut app, rows);
    app
}

/// An editor with these bindings in its lists.
fn editor(bindings: &str) -> App {
    configured(&format!("key-tables:\n  list:\n    bind:\n{bindings}"))
}

fn configured(yaml: &str) -> App {
    let mut config: Config = serde_yaml::from_str(yaml).unwrap();
    config.editor.scratch_markdown = false;
    let app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    app
}

fn open(app: &mut App, rows: usize) {
    app.list = Some(ListPicker::new(
        "Results",
        (0..rows)
            .map(|row| PickerItem::new(format!("row {row}"), "", row))
            .collect(),
    ));
    app.list_actions = Vec::new();
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

fn stroke(key: &str) -> InputEvent {
    InputEvent::Key(KeyStroke::parse(key).unwrap())
}

fn selected(app: &App) -> usize {
    app.list.as_ref().unwrap().selected
}

fn replay(app: &mut App, register: char, count: usize) {
    app.replay_macro(register, count).unwrap();
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
    }
}

#[test]
fn every_step_of_a_list_binding_runs_in_order() {
    let mut app = list(
        "      F6: [list-last, list-previous, list-previous]\n      F7: {steps: [list-first], description: Top}\n",
        9,
    );
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 6);
    keys(&mut app, "F7");
    assert_eq!(selected(&app), 0);
}

#[test]
fn a_fixed_count_repeats_a_list_motion() {
    let mut app = list(
        "      F6: {action: list-next, count: 5}\n      F7: {action: list-previous, count: 3}\n      F8: {action: list-page-down, count: 2}\n      F9: {action: list-page-up, count: 2}\n      F10: {action: list-next, count: 999999}\n      F11: {action: list-next, count: none}\n",
        100,
    );
    for (key, row) in [
        ("F6", 5),
        ("F7", 2),
        ("F7", 99),
        ("F6", 4),
        ("F8", 24),
        ("F9", 4),
        ("F11", 5),
        // Wraps as that many presses would.
        ("F10", (5 + 999_999) % 100),
    ] {
        keys(&mut app, key);
        assert_eq!(selected(&app), row, "{key}");
    }

    open(&mut app, 100);
    app.list = app.list.take().map(ListPicker::as_report);
    keys(&mut app, "F6");
    assert_eq!(app.list.as_ref().unwrap().report_offset, 5);
}

#[test]
fn digits_filter_instead_of_counting() {
    let mut app = list("      F6: [list-next, list-next]\n", 30);
    keys(&mut app, "2 F6");
    assert_eq!(app.list.as_ref().unwrap().filter, "2");
    assert_eq!(selected(&app), 2);
}

#[test]
fn conditions_choose_the_steps_of_a_list_binding() {
    let mut app = list(
        "      F6: [{if: recording-macro, then: [list-last], else: [{if: register-empty, then: [list-next], else: []}]}, list-next]\n",
        9,
    );
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 2);
    app.registers.insert(
        '"',
        Register {
            text: "text".into(),
            ..Default::default()
        },
    );
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 3);
    app.start_macro_recording('a');
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 0);
}

#[cfg(not(windows))]
#[test]
fn a_list_binding_ends_where_another_list_opens() {
    let mut app = editor("      F6: [list-accept, list-next]\n      F7: [list-next, list-next]\n");
    app.update_plugin_manager(vec![
        super::plugin_manager::entry(0, "alpha", crate::plugin::manager::Phase::Running, Some(1)),
        super::plugin_manager::entry(1, "beta", crate::plugin::manager::Phase::Running, Some(2)),
    ]);
    app.execute_command("plugins").unwrap();
    keys(&mut app, "F6");
    assert_eq!(app.list.as_ref().unwrap().title, "Plugin actions");
    assert_eq!(selected(&app), 0);
}

#[test]
fn a_list_binding_ends_where_a_confirmation_opens() {
    let mut app = editor(
        "      F6: [list-close-target, list-accept]\n      F7: [list-close-target, list-next]\n",
    );
    app.insert_text("unsaved");
    app.open_scratch_buffer();
    for key in ["F6", "F7"] {
        app.open_buffer_picker();
        let before = selected(&app);
        keys(&mut app, key);
        assert!(app.list_close.is_some(), "{key}");
        assert_eq!(selected(&app), before, "{key}");
        // The key that asked cannot answer.
        keys(&mut app, key);
        assert!(app.closed_buffers.is_empty(), "{key}");
        app.list_close = None;
        app.list = None;
    }
}

fn ask_for_lsp(app: &mut App) {
    app.list = Some(ListPicker::new(
        "LSP permission",
        vec![
            PickerItem::new("Keep off", "", 0),
            PickerItem::new("Allow", "", 1),
        ],
    ));
    app.list_actions = [false, true]
        .map(|allowed| ListAction::LspTrust {
            allowed,
            remember: false,
        })
        .into();
    app.lsp_workspace_allowed = false;
}

#[test]
fn a_repeated_key_never_gives_a_language_server_permission() {
    for key in ["Enter", "Ctrl-Enter", "F6", "F7", "F8", "F9"] {
        let mut app = editor(
            "      F6: list-accept\n      F7: [list-accept, {action: insert-text, arg: a}]\n      F8: {if: recording-macro, then: [], else: [list-accept]}\n      F9: [{action: list-accept, continue-on-failure: true}, list-accept]\n",
        );
        ask_for_lsp(&mut app);
        keys(&mut app, "Down");
        for _ in 0..3 {
            app.handle_repeated_input(stroke(key)).unwrap();
            assert!(!app.lsp_workspace_allowed, "{key}");
            assert_eq!(selected(&app), 1, "{key}");
            assert!(app.status_error, "{key}");
        }
        assert!(app.input_requires_presented_approval(&stroke(key)));
        assert_eq!(document(&app), "");
        keys(&mut app, key);
        assert!(app.lsp_workspace_allowed, "{key}");
        assert!(app.list.is_none(), "{key}");
    }

    // Moving and refusing are no approval.
    let mut app = editor("      F6: list-accept\n");
    ask_for_lsp(&mut app);
    app.lsp_workspace_allowed = true;
    app.handle_repeated_input(stroke("Down")).unwrap();
    app.handle_repeated_input(stroke("Up")).unwrap();
    app.handle_repeated_input(stroke("F6")).unwrap();
    assert!(!app.lsp_workspace_allowed);
    assert!(app.list.is_none());
}

#[test]
fn replayed_input_never_gives_a_language_server_permission() {
    // A recorded macro.
    let mut app = editor("      F6: list-accept\n");
    for accept in ["Enter", "F6"] {
        ask_for_lsp(&mut app);
        app.macros.insert('a', vec![stroke("Down"), stroke(accept)]);
        replay(&mut app, 'a', 1);
        assert!(!app.lsp_workspace_allowed);
        assert_eq!(selected(&app), 1);
    }
    keys(&mut app, "F6");
    assert!(app.lsp_workspace_allowed);

    // Macros that open the question, alone and inside another.
    let mut app = configured(
        "key-tables:\n  text-normal:\n    bind:\n      F6: {macro-keys: ':lsp-trust<Enter><Down><Enter>'}\n",
    );
    for outer in [false, true] {
        app.lsp_workspace_allowed = false;
        app.list = None;
        if outer {
            app.macros.insert('a', vec![stroke("F6")]);
            replay(&mut app, 'a', 1);
        } else {
            keys(&mut app, "F6");
            finish_macro_replay(&mut app);
        }
        assert!(!app.lsp_workspace_allowed);
        assert_eq!(selected(&app), 1);
        keys(&mut app, "Enter");
        assert!(app.lsp_workspace_allowed);
    }

    // One replayed key, as `.` sends it.
    ask_for_lsp(&mut app);
    keys(&mut app, "Down");
    app.handle_replayed_input(stroke("Enter")).unwrap();
    assert!(!app.lsp_workspace_allowed);
    keys(&mut app, "Enter");
    assert!(app.lsp_workspace_allowed);
}

#[test]
fn only_a_key_gives_a_language_server_permission() {
    let mut app = editor("      F6: list-accept\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "Down");
    app.execute_counted_editor_command(EditorCommand::ListAccept, 1)
        .unwrap();
    assert!(!app.lsp_workspace_allowed);
    for text in ["\n", "Allow\n", "Allow"] {
        app.handle_input(InputEvent::Text(text.into())).unwrap();
        assert!(!app.lsp_workspace_allowed);
        assert!(app.list.is_some());
    }
    ask_for_lsp(&mut app);
    keys(&mut app, "Down Enter");
    assert!(app.lsp_workspace_allowed);
}

#[test]
fn a_repeated_key_remembers_no_language_server_permission() {
    let root = crate::test_support::TestRuntimeRoot::new("repeated-permission").unwrap();
    let mut app = editor("      F6: list-accept\n");
    app.project_root = root.create_private_dir("project").unwrap();
    app.configure_lsp_trust(Some(root.join("private/trust")));
    keys(&mut app, "Down Down");
    app.handle_repeated_input(stroke("F6")).unwrap();
    assert!(!app.lsp_workspace_allowed);
    assert_eq!(app.lsp_trust.as_ref().unwrap().load().unwrap(), None);
    assert_eq!(selected(&app), 2);
    keys(&mut app, "F6");
    assert!(app.lsp_workspace_allowed);
    assert_eq!(app.lsp_trust.as_ref().unwrap().load().unwrap(), Some(true));
}

#[test]
fn only_a_first_step_gives_a_language_server_permission() {
    let mut app = editor(
        "      F6: [list-next, list-accept, list-previous]\n      F7: [list-accept, list-next]\n      F8: {if: recording-macro, then: [], else: [list-accept]}\n      F9: [list-next, list-next]\n",
    );
    ask_for_lsp(&mut app);
    for (key, asks) in [("F6", true), ("F7", true), ("F8", true), ("F9", false)] {
        assert_eq!(
            app.input_requires_presented_approval(&stroke(key)),
            asks,
            "{key}"
        );
    }
    keys(&mut app, "F6");
    assert!(!app.lsp_workspace_allowed);
    assert_eq!(selected(&app), 1);
    assert!(app.status_error);
    assert_eq!(
        app.status,
        "list-accept approves this choice and must be the binding's first step"
    );
    // A key that accepts first does, once the choice is selected.
    for key in ["F7", "F8"] {
        ask_for_lsp(&mut app);
        keys(&mut app, &format!("Down {key}"));
        assert!(app.lsp_workspace_allowed, "{key}");
        assert!(app.list.is_none(), "{key}");
    }
}

#[test]
fn a_failed_step_that_may_continue_is_reported_at_the_end() {
    let mut app = editor(
        "      F6: [list-next, {action: list-accept, continue-on-failure: true}, list-previous]\n",
    );
    ask_for_lsp(&mut app);
    keys(&mut app, "F6");
    assert!(!app.lsp_workspace_allowed);
    assert_eq!(selected(&app), 0);
    assert!(app.status_error);
    assert!(app.status.contains("must be the binding's first step"));
}

#[test]
fn only_a_first_step_carries_the_authority_of_its_key() {
    let mut app = list(
        "      F6: [list-next, list-accept]\n      F7: [list-accept, list-accept]\n      F8: {if: recording-macro, then: [list-next], else: [list-accept]}\n",
        3,
    );
    for (key, fresh) in [("F6", false), ("F7", true), ("F8", true)] {
        assert_eq!(
            app.fresh_physical_approval_key(&stroke(key)),
            fresh,
            "{key}"
        );
    }
    app.plugin_physical_input = true;
    let binding = app
        .list_binding_for(KeyStroke::parse("F6").unwrap())
        .cloned()
        .unwrap();
    app.run_list_program(&binding).unwrap();
    assert!(!app.plugin_physical_input);
}

#[test]
fn a_binding_never_acts_on_a_row_its_selection_fell_back_to() {
    let mut app = editor("      F6: [list-next, list-accept]\n      F7: [list-next, list-next]\n");
    app.open_scratch_buffer();
    app.open_navigator();
    app.navigator_selection_lost = true;
    keys(&mut app, "F6");
    assert!(app.status.contains("selected destination closed"));
    assert!(app.list.is_some());
    assert!(app.navigator_selection_lost);
    keys(&mut app, "F7");
    assert!(!app.navigator_selection_lost);
}

#[test]
fn list_steps_leave_the_pane_under_the_list_alone() {
    let mut app = editor("      F6: [list-next, list-next]\n");
    app.insert_text("text");
    let revision = app.active_buffer().revision();
    let selection = app.active().selection.clone();
    let change = app.last_change.as_ref().map(Arc::as_ptr);
    open(&mut app, 5);
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 2);
    assert!(app.program_undo.is_none());
    assert!(app.grammar.program_description().is_none());
    assert_eq!(app.active_buffer().revision(), revision);
    assert_eq!(app.active().selection, selection);
    assert_eq!(app.last_change.as_ref().map(Arc::as_ptr), change);
}

#[test]
fn a_macro_records_the_key_of_a_list_binding_and_replays_its_steps() {
    let mut app = list("      F6: [list-next, list-next]\n", 30);
    app.start_macro_recording('a');
    keys(&mut app, "F6");
    app.recording_macro = None;
    assert_eq!(app.macros[&'a'], [stroke("F6")]);
    replay(&mut app, 'a', 3);
    assert_eq!(selected(&app), 8);
}

#[test]
fn a_replayed_count_is_bounded_like_any_other() {
    let mut app = list(
        "      F6: [{action: list-next, count: 999999, continue-on-failure: true}, list-next]\n",
        30,
    );
    app.macros.insert('a', vec![stroke("F6")]);
    replay(&mut app, 'a', 1);
    assert_eq!(selected(&app), 0);
    assert!(app.status.contains("limit"), "{}", app.status);
}

#[test]
fn hints_name_the_one_action_a_key_would_run() {
    let mut app = list(
        "      F6: [list-next, list-accept]\n      F7: [list-accept]\n      F8: {steps: [list-accept, list-next], description: Both}\n      F9: {action: list-next, count: 5}\n      F10: {if: recording-macro, then: [list-page-up], else: [list-first]}\n",
        3,
    );
    app.list = app.list.take().map(ListPicker::with_key_legend);
    let accept = app.list_action_keys(EditorCommand::ListAccept);
    assert!(
        accept.contains("F7") && !accept.contains("F6") && !accept.contains("F8"),
        "{accept}"
    );
    let legend = format!("{:?}", app.list_legend());
    assert!(
        legend.contains("F9") && !legend.contains("F6") && !legend.contains("F8"),
        "{legend}"
    );
    assert!(
        app.list_action_keys(EditorCommand::ListFirst)
            .contains("F10")
    );
    app.start_macro_recording('a');
    assert!(
        !app.list_action_keys(EditorCommand::ListFirst)
            .contains("F10")
    );

    // A key that does more is still better than none.
    let app = list(
        "      Enter: [list-accept, list-next]\n      F6: [list-next, list-accept]\n",
        3,
    );
    assert_eq!(app.list_action_keys(EditorCommand::ListAccept), "Enter");

    // And better than an alias that does nothing else.
    let mut app = editor("      Delete: [list-close-target, list-first]\n");
    app.open_buffer_picker();
    let close = |app: &App| {
        app.list_legend()
            .into_iter()
            .filter(|action| action.label == "close buffer…")
            .map(|action| action.key_hint)
            .collect::<Vec<_>>()
    };
    assert_eq!(close(&app), ["Delete"]);
    // But not than a key that does it alone.
    let mut app =
        editor("      Delete: [list-close-target, list-first]\n      F8: list-close-target\n");
    app.open_buffer_picker();
    assert_eq!(close(&app), ["F8"]);
}

#[test]
fn a_binding_can_ask_whether_the_list_is_filtered() {
    let mut app = list(
        "      Esc: {if: list-filter-empty, then: [list-close], else: [list-clear-filter]}\n",
        9,
    );
    app.list = app.list.take().map(ListPicker::with_key_legend);
    let close = app.list_action_keys(EditorCommand::ListClose);
    assert!(close.contains("Esc"), "{close}");
    keys(&mut app, "r o w");
    let close = app.list_action_keys(EditorCommand::ListClose);
    assert!(!close.contains("Esc"), "{close}");
    assert!(format!("{:?}", app.list_legend()).contains("clear filter"));
    keys(&mut app, "Esc");
    assert_eq!(app.list.as_ref().unwrap().filter, "");
    keys(&mut app, "Esc");
    assert!(app.list.is_none());
}

#[test]
fn a_lists_completion_program_follows_its_bindings() {
    let mut app = configured(
        "key-tables:\n  list:\n    after-each: [list-next]\n    bind:\n      F6: [list-first, list-next]\n      F7: {if: recording-macro, then: [list-first], else: []}\n      F8: list-accept\n      F9: list-clear-filter\n      F10: [list-clear-filter, list-first]\n",
    );
    open(&mut app, 9);
    for (keys_, row) in [
        ("Down", 2),
        ("F6", 2),
        // It ran no action.
        ("F7", 2),
        // Editing the filter is not followed, with a binding or without.
        ("r", 0),
        ("o", 0),
        ("Backspace", 0),
        ("F9", 0),
        ("F10", 1),
    ] {
        keys(&mut app, keys_);
        assert_eq!(selected(&app), row, "{keys_}");
    }
    keys(&mut app, "Esc");
    assert!(app.list.is_none());
    assert!(!app.status_error, "{}", app.status);

    // Nor does it follow a step that failed, or approve anything.
    ask_for_lsp(&mut app);
    keys(&mut app, "Down");
    assert_eq!(selected(&app), 0);
    let mut app = configured("key-tables: {list: {after-each: [list-accept]}}\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "Down");
    assert!(!app.lsp_workspace_allowed);
    assert!(app.list.is_some());
    assert!(app.status.contains("must be the binding's first step"));
}

#[test]
fn a_key_whose_completion_program_asks_to_close_cannot_answer() {
    let mut app = configured(
        "key-tables: {list: {after-each: [list-close-target], bind: {F6: list-first}}, question: {bind: {Any-Enter: null, F6: accept, F7: accept, Any-Tab: null, j: null, Any-Down: null, Any-Ctrl-n: null, F8: next, Any-Esc: null, Any-Ctrl-c: null, Leader: null, Esc: cancel}}}\n",
    );
    app.open_scratch_buffer();
    app.open_buffer_picker();
    keys(&mut app, "F6");
    let closed = app.closed_buffers.len();
    keys(&mut app, "F8 F6");
    assert!(app.list_close.is_some());
    assert_eq!(app.closed_buffers.len(), closed);
    // Another key can, and this one when it did not ask.
    keys(&mut app, "F7");
    assert!(app.list_close.is_none());
    assert_eq!(app.closed_buffers.len(), closed + 1);
    app.request_buffer_close(app.active().buffer);
    keys(&mut app, "F8 F6");
    assert_eq!(app.closed_buffers.len(), closed + 2);
}

#[test]
fn the_session_manager_inherits_or_replaces_the_lists_completion_program() {
    for (modes, row) in [
        ("list: {after-each: [list-next]}", 2),
        (
            "list: {after-each: [list-next]}, session-manager: {after-each: null}",
            1,
        ),
        ("session-manager: {after-each: [list-last]}", 8),
    ] {
        let mut app = configured(&format!("key-tables: {{{modes}}}\n"));
        open(&mut app, 9);
        app.list.as_mut().unwrap().title = "Sessions".into();
        keys(&mut app, "Down");
        assert_eq!(selected(&app), row, "{modes}");
    }
}

/// A merge review with a focusable row for the one changed file, one for
/// conflicts, then Approve and the initially focused Cancel.
fn review(
    yaml: &str,
) -> (
    git_merges::MergeFixture,
    App,
    std::sync::mpsc::Receiver<GitOperation>,
) {
    let fixture = git_merges::MergeFixture::new(false, false);
    let (mut app, operations) = fixture.app();
    let config: Config = serde_yaml::from_str(yaml).unwrap();
    let compiled = crate::keymap::configured::compile_configuration(&config, &app.keymap);
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
    fixture.review(&mut app, &operations);
    assert_eq!(focus(&app), 3);
    (fixture, app, operations)
}

fn focus(app: &App) -> usize {
    app.merge_ui.review.as_ref().unwrap().focus
}

#[test]
fn merge_review_bindings_run_every_step() {
    let (_fixture, mut app, operations) = review(
        "key-tables:\n  git-merge-review-normal:\n    bind:\n      F6 x: [git-review-previous, git-review-previous]\n      F7: {action: git-review-previous, count: 999999}\n      F8: [git-review-enter, git-review-next, git-review-back, git-review-next]\n      F9: {if: recording-macro, then: [], else: [git-review-next]}\n",
    );
    keys(&mut app, "F6 x");
    assert_eq!(focus(&app), 1);
    keys(&mut app, "F9");
    assert_eq!(focus(&app), 2);
    keys(&mut app, "F7");
    assert_eq!(focus(&app), 0);
    // Into the change's details and out again, as one review.
    keys(&mut app, "F8");
    assert!(app.merge_ui.review.as_ref().unwrap().detail.is_none());
    assert_eq!(focus(&app), 1);
    assert!(matches!(
        operations.try_recv(),
        Ok(GitOperation::RevisionFile { .. })
    ));
    assert!(operations.try_recv().is_err());
}

#[test]
fn only_a_first_step_approves_a_merge_review() {
    let bindings = "key-tables:\n  git-merge-review-normal:\n    bind:\n      F6: [git-review-previous, git-review-enter]\n      F7: [git-review-enter, git-review-next]\n      F8: [{if: recording-macro, then: [], else: [git-review-previous]}, git-review-enter]\n";
    let (_fixture, mut app, operations) = review(bindings);
    for key in ["F6", "F7", "F8"] {
        assert!(app.input_requires_presented_approval(&stroke(key)), "{key}");
    }
    for key in ["F6", "F8"] {
        app.merge_ui.review.as_mut().unwrap().focus = 3;
        keys(&mut app, key);
        assert!(app.merge_ui.review.is_some(), "{key}");
        assert!(operations.try_recv().is_err(), "{key}");
        assert_eq!(
            app.status,
            "git-review-enter approves this choice and must be the binding's first step",
            "{key}"
        );
        assert_eq!(focus(&app), 2, "{key}");
    }
    // The focus is on Approve, and the key's first step activates it.
    keys(&mut app, "F7");
    assert!(app.merge_ui.review.is_none());
    assert!(!app.status_error, "{}", app.status);
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(1)).unwrap(),
        GitOperation::Mutate {
            mutation: GitMutation::Merge(_),
            ..
        }
    ));
}

#[test]
fn a_reviews_completion_program_follows_bindings_of_the_same_part() {
    let (_fixture, mut app, operations) = review(
        "key-tables: {git-merge-review-normal: {after-each: [git-review-previous]}, git-merge-detail-normal: {after-each: [git-review-next]}}\n",
    );
    keys(&mut app, "Up");
    assert_eq!(focus(&app), 1);
    keys(&mut app, "Up");
    assert_eq!(focus(&app), 0);
    // Enter opens the details, which are another part.
    keys(&mut app, "Enter");
    let review = app.merge_ui.review.as_mut().unwrap();
    review.detail = Some(vec!["line".into(); 9]);
    assert_eq!(review.detail_scroll, 0);
    keys(&mut app, "Down");
    assert_eq!(app.merge_ui.review.as_ref().unwrap().detail_scroll, 2);
    keys(&mut app, "Esc");
    assert_eq!(focus(&app), 0);
    git_merges::MergeFixture::drain_details(&operations);
    // It cannot approve.
    let review = app.merge_ui.review.as_mut().unwrap();
    review.focus = 2;
    app.keymap = {
        let config: Config = serde_yaml::from_str(
            "key-tables: {git-merge-review-normal: {after-each: [git-review-enter]}}\n",
        )
        .unwrap();
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
            .keymap
    };
    keys(&mut app, "Left");
    assert!(app.merge_ui.review.is_some());
    assert!(operations.try_recv().is_err());
    assert!(app.status.contains("must be the binding's first step"));
}

#[test]
fn review_hints_name_the_one_action_a_key_would_run() {
    for (binding, hint) in [
        ("Enter: [git-review-enter, git-review-next]", "Enter"),
        (
            "Enter: null, F6: [git-review-next, git-review-enter], F7: {action: git-review-enter, continue-on-failure: true}",
            "F7",
        ),
    ] {
        let (_fixture, app, _operations) = review(&format!(
            "key-tables: {{git-merge-review-normal: {{bind: {{{binding}}}}}}}"
        ));
        let snapshot = app.merge_review_snapshot().unwrap();
        assert_eq!(snapshot.actions[0].key_hint, hint, "{binding}");
    }
}

/// A list whose only row opens a file of `text` with this name.
fn results(app: &mut App, root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::write(&path, text).unwrap();
    open(app, 1);
    app.list_actions = vec![ListAction::OpenPath(path)];
}

fn document(app: &App) -> String {
    app.active_buffer().text().to_string()
}

fn assert_idle(app: &App) {
    assert!(app.list.is_none());
    assert!(app.program_undo.is_none());
    assert!(app.prompt_continuation.is_none());
    assert!(app.grammar.program_description().is_none());
    assert!(app.grammar.awaiting_character().is_none());
}

#[test]
fn steps_after_a_list_closes_run_in_the_editor() {
    let root = crate::test_support::TestRuntimeRoot::new("owner-program-editor").unwrap();
    let mut app = editor(
        "      F6: [list-accept, {action: move-line-end, continue-on-failure: true}, {action: insert-text, arg: '1'}, {action: insert-text, arg: '2'}]\n      F7: [list-close, {if: {mode: normal}, then: [select-all], else: []}]\n      F8: {if: list-filter-empty, then: [list-close, select-all, yank], else: []}\n",
    );
    results(&mut app, &root, "a.txt", "one\ntwo\n");
    keys(&mut app, "F6");
    assert!(!app.status_error, "{}", app.status);
    assert_idle(&app);
    let edited = document(&app);
    assert!(edited.contains('1') && edited.contains('2'), "{edited:?}");
    // One undo step.
    keys(&mut app, "u");
    assert_eq!(document(&app), "one\ntwo\n");

    open(&mut app, 3);
    keys(&mut app, "F7");
    assert_idle(&app);
    assert_eq!(app.active().selection.primary().to(), 8);
    keys(&mut app, ";");
    open(&mut app, 3);
    keys(&mut app, "F8");
    assert_idle(&app);
    assert_eq!(app.registers[&'"'].text, "one\ntwo\n");
}

#[test]
fn a_continued_step_impossible_in_what_opened_ends_the_binding() {
    let root = crate::test_support::TestRuntimeRoot::new("owner-program-media").unwrap();
    let mut app = editor(
        "      F6: [list-accept, {action: select-all, continue-on-failure: true}, {action: insert-text, arg: x}]\n      F7: [list-accept, {action: mode-enter, arg: insert}]\n",
    );
    app.native_media = true;
    results(&mut app, &root, "image.png", "");
    keys(&mut app, "F6");
    assert_idle(&app);
    assert!(app.status_error);
    assert_eq!(app.status, "select-all is unavailable here");
    assert_eq!(app.key_binding_scope(), crate::keymap::BindingScope::Media);
    // The editor's own refusals still apply.
    results(&mut app, &root, "other.png", "");
    keys(&mut app, "F7");
    assert_idle(&app);
    assert!(app.status_error, "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn a_continued_step_is_checked_in_the_mode_the_editor_is_in() {
    let mut app = editor("      F6: [list-close, yank]\n");
    app.insert_text("text");
    app.set_editing_role(Mode::Insert);
    open(&mut app, 3);
    keys(&mut app, "F6");
    assert_idle(&app);
    assert_eq!(app.status, "yank is unavailable here");
    assert!(app.registers.is_empty());
    assert_eq!(app.mode, Mode::Insert);
}

#[test]
fn continued_steps_can_wait_for_a_prompt_or_a_character() {
    let mut app = editor(
        "      F6: [list-close, search, search-select-all-matches]\n      F7: [list-close, find-next-char, {action: insert-text, arg: '!'}]\n",
    );
    app.insert_text("one two one");
    app.active_mut().replace_selection(Selection::point(0));
    app.prepare_view(prompt_continuation::preview_geometry());
    open(&mut app, 3);
    keys(&mut app, "F6 o n e");
    assert_eq!(app.mode, Mode::Command);
    keys(&mut app, "Enter");
    assert_idle(&app);
    assert_eq!(app.active().selection.len(), 2);

    keys(&mut app, "Esc Esc");
    app.active_mut().replace_selection(Selection::point(0));
    open(&mut app, 3);
    keys(&mut app, "F7");
    assert!(app.list.is_none());
    assert_eq!(
        app.grammar.awaiting_character(),
        Some(EditorCommand::FindNextChar)
    );
    keys(&mut app, "t");
    assert_idle(&app);
    assert!(document(&app).contains('!'));
    // Cancelling either ends the binding.
    keys(&mut app, "u");
    let before = document(&app);
    open(&mut app, 3);
    keys(&mut app, "F7 Esc");
    assert_idle(&app);
    open(&mut app, 3);
    keys(&mut app, "F6 o Esc");
    assert_idle(&app);
    assert_eq!(document(&app), before);
}

#[test]
fn a_continued_step_that_opens_a_list_is_the_last_one() {
    let mut app =
        editor("      F6: [list-close, open-buffer-picker, {action: insert-text, arg: a}]\n");
    open(&mut app, 3);
    keys(&mut app, "F6");
    assert!(app.has_input_overlay(), "{}", app.status);
    assert!(!app.status_error, "{}", app.status);
    assert!(app.program_undo.is_none());
    assert!(app.grammar.program_description().is_none());
    assert_eq!(document(&app), "");
}

#[test]
fn continued_steps_are_no_change_to_repeat() {
    let mut app = editor("      F6: [list-close, select-all, delete-selection]\n");
    app.insert_text("abcdef");
    app.active_mut().replace_selection(Selection::point(0));
    keys(&mut app, "d");
    assert_eq!(document(&app), "bcdef");
    open(&mut app, 3);
    keys(&mut app, "F6");
    assert_eq!(document(&app), "");
    keys(&mut app, "u");
    app.active_mut().replace_selection(Selection::point(0));
    keys(&mut app, ".");
    finish_macro_replay(&mut app);
    assert_eq!(document(&app), "cdef");
}

#[test]
fn a_macro_replays_the_steps_that_continue() {
    let mut app = editor(
        "      F6: [list-close, {action: insert-text, arg: a}, {action: insert-text, arg: b}]\n",
    );
    open(&mut app, 3);
    app.start_macro_recording('a');
    keys(&mut app, "F6");
    app.recording_macro = None;
    // Each insertion leaves the caret where it was.
    assert_eq!(document(&app), "ba");
    assert_eq!(app.macros[&'a'], [stroke("F6")]);
    open(&mut app, 3);
    replay(&mut app, 'a', 1);
    assert_eq!(document(&app), "baba");
    assert_idle(&app);
}

#[test]
fn no_completion_program_follows_steps_that_continue() {
    let mut app = configured(
        "key-tables: {list: {after-each: [list-next], bind: {F6: [list-close, {action: insert-text, arg: a}]}}, text-normal: {after-each: [{action: insert-text, arg: '!'}]}}\n",
    );
    open(&mut app, 3);
    keys(&mut app, "F6");
    assert_eq!(document(&app), "a");
    assert!(!app.status_error, "{}", app.status);

    // A step of one can close the list too.
    let mut app = configured(
        "key-tables: {list: {after-each: [list-close, {action: insert-text, arg: a}]}}\n",
    );
    open(&mut app, 3);
    keys(&mut app, "Down");
    assert_idle(&app);
    assert_eq!(document(&app), "a");
}

#[test]
fn a_binding_ends_where_it_gives_permission_and_goes_on_where_it_declines() {
    let mut app = editor("      F6: [list-accept, {action: insert-text, arg: a}]\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "Down F6");
    assert!(app.lsp_workspace_allowed);
    assert_eq!(document(&app), "");
    assert_idle(&app);

    let mut app = editor("      F6: [list-accept, {action: insert-text, arg: a}]\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "F6");
    assert!(!app.lsp_workspace_allowed);
    assert!(app.list.is_none());
    assert_eq!(document(&app), "a");
}

#[test]
fn steps_after_a_review_closes_run_in_the_editor() {
    let (_fixture, mut app, operations) = review(
        "key-tables:\n  git-merge-review-normal:\n    bind:\n      F6: [git-review-cancel, select-all]\n      F7: [git-review-enter, select-all]\n",
    );
    app.merge_ui.review.as_mut().unwrap().focus = 2;
    // Approving ends the binding.
    let before = app.active().selection.clone();
    keys(&mut app, "F7");
    assert!(app.merge_ui.review.is_none());
    assert_eq!(app.active().selection, before);
    assert!(operations.recv_timeout(Duration::from_secs(1)).is_ok());

    let (_fixture, mut app, _operations) = review(
        "key-tables: {git-merge-review-normal: {bind: {F6: [git-review-cancel, select-all], F7: [git-review-enter, select-all]}}}",
    );
    let before = app.active().selection.clone();
    keys(&mut app, "F7");
    assert!(app.merge_ui.review.is_none());
    assert_ne!(app.active().selection, before);
    assert_idle(&app);
}

#[test]
fn an_exported_keymap_shows_and_approves_with_the_same_list_keys() {
    let commands = [
        EditorCommand::ListAccept,
        EditorCommand::ListClose,
        EditorCommand::ListNext,
        EditorCommand::ListPrevious,
        EditorCommand::ListPageDown,
        EditorCommand::ListOpenActions,
    ];
    let enters = [
        "Enter",
        "Shift-Enter",
        "Ctrl-Enter",
        "Alt-Enter",
        "Ctrl-Alt-Shift-Enter",
        "Ctrl-y",
        "F2",
        "F3",
        "F4",
    ];
    for fast in [false, true] {
        for source in [
            "{}",
            "key-tables: {list: {bind: {Ctrl-Enter: list-accept, Alt-Enter: null, F2: [list-accept, list-next], F3: [list-next, list-accept], F4: {if: recording-macro, then: [], else: [list-accept]}, Down: list-previous, Ctrl-n: {action: list-next}}}, session-manager: {bind: {F5: [list-next, list-next]}}, git-merge-review-normal: {bind: {F6: [git-review-previous, git-review-enter]}}}",
        ] {
            let mut config: Config = serde_yaml::from_str(source).unwrap();
            config.editor.fast_pane_keys = fast;
            let original = App::new(config, None).unwrap();
            let exported = crate::keymap::export::yaml(&original.keymap).unwrap();
            let mut config: Config = serde_yaml::from_str(&exported).unwrap();
            config.editor.fast_pane_keys = fast;
            let loaded = App::new(config, None).unwrap();
            assert!(loaded.key_configuration_errors().is_empty());
            assert_eq!(
                crate::keymap::export::yaml(&loaded.keymap).unwrap(),
                exported
            );
            let seen = [original, loaded].map(|mut app| {
                ask_for_lsp(&mut app);
                (
                    app.list_legend(),
                    commands.map(|command| app.list_action_keys(command)),
                    enters.map(|key| {
                        (
                            app.fresh_physical_approval_key(&stroke(key)),
                            app.input_requires_presented_approval(&stroke(key)),
                        )
                    }),
                )
            });
            assert_eq!(seen[0], seen[1], "{source}");
            // Only a key the person chose approves beside Enter.
            assert!(seen[1].2[0].0);
            assert_eq!(seen[1].2[2].0, source != "{}");
            assert!(!seen[1].2[1].0);
        }
    }
}

// Sequences in the overlay lists (stage 5h).

/// The message line's pending keys, if any.
fn pending(app: &App) -> Option<String> {
    app.pending_control_display()
}

#[test]
fn a_list_runs_a_sequence_and_shows_its_prefix_with_hints() {
    let mut app = list(
        "      F5: {menu: Rows}\n      F5 F6: [list-last]\n      F5 Down: [list-next, list-next]\n      F5 F7: {menu: More rows}\n      F5 F7 Down: [list-first]\n",
        9,
    );
    keys(&mut app, "F5");
    assert_eq!(selected(&app), 0);
    // The prefix's own title shows, as a control's does.
    assert_eq!(
        pending(&app).as_deref(),
        Some("F5 … Rows (list; Esc drops the keys)")
    );
    let hints = app.list_prefix_hints().unwrap();
    assert_eq!(hints.title, "Keys: F5 … Rows");
    assert!(
        hints.rows.iter().any(|row| row.label == "F5 F6"),
        "{:?}",
        hints.rows
    );
    // A menu under the prefix shows with its title.
    assert!(
        hints
            .rows
            .iter()
            .any(|row| row.label == "F5 F7" && row.detail.starts_with("More rows")),
        "{:?}",
        hints.rows
    );
    assert!(
        app.overlay_snapshots()
            .iter()
            .any(|overlay| overlay.kind == crate::snapshot::OverlayKind::KeyHints)
    );
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 8);
    assert_eq!(pending(&app), None);
    assert!(app.list_prefix_hints().is_none());
    keys(&mut app, "F5 Down");
    assert_eq!(selected(&app), 1);
}

#[test]
fn under_a_list_prefix_esc_and_the_leader_drop_only_the_prefix() {
    let mut app = list("      F5 F6: [list-last]\n", 9);
    for key in ["Esc", "Space", "Ctrl-c"] {
        keys(&mut app, "F5");
        assert!(pending(&app).is_some(), "{key}");
        keys(&mut app, key);
        assert!(app.list.is_some(), "{key}");
        assert_eq!(pending(&app), None, "{key}");
        assert!(!app.status_error, "{key}: {}", app.status);
    }
    // Without a prefix they close the list, as before.
    keys(&mut app, "Esc");
    assert!(app.list.is_none());
}

#[test]
fn under_a_list_prefix_text_is_typed_and_other_keys_are_reported() {
    let mut app = list("      F5 F6: [list-last]\n", 9);
    keys(&mut app, "F5 a");
    assert_eq!(pending(&app), None);
    assert_eq!(app.list.as_ref().unwrap().filter, "a");
    // With text in the filter, Space is text too.
    keys(&mut app, "F5 Space");
    assert_eq!(app.list.as_ref().unwrap().filter, "a ");
    keys(&mut app, "F5 F8");
    assert_eq!(pending(&app), None);
    assert!(app.list.is_some());
    assert!(
        app.status.contains("F5 F8 is not bound here"),
        "{}",
        app.status
    );
    // A paste drops the prefix and goes into the filter.
    keys(&mut app, "F5");
    app.handle_input(InputEvent::Text("b".into())).unwrap();
    assert_eq!(pending(&app), None);
    assert_eq!(app.list.as_ref().unwrap().filter, "a b");
}

#[test]
fn a_held_key_starts_no_list_prefix_and_is_read_by_nobody_after_one() {
    let mut app = list("      F5 F6: [list-last]\n", 9);
    app.handle_repeated_input(stroke("F5")).unwrap();
    assert_eq!(pending(&app), None);
    keys(&mut app, "F5");
    app.handle_repeated_input(stroke("Down")).unwrap();
    assert_eq!(selected(&app), 0);
    assert_eq!(pending(&app), None);
}

#[test]
fn rows_replaced_under_a_list_prefix_drop_it() {
    let mut app = list("      F5 F6: [list-last]\n", 9);
    keys(&mut app, "F5");
    assert!(pending(&app).is_some());
    app.list.as_mut().unwrap().items[3].label = "another row".into();
    assert_eq!(pending(&app), None);
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 0);

    // Rows that stand for something are compared by what they stand for,
    // not by their labels.
    let paths = |names: [&str; 2]| {
        names
            .map(|name| ListAction::OpenPath(std::path::PathBuf::from(name)))
            .to_vec()
    };
    open(&mut app, 2);
    app.list_actions = paths(["a.txt", "b.txt"]);
    keys(&mut app, "F5");
    app.list.as_mut().unwrap().items[0].label = "relabelled".into();
    assert!(pending(&app).is_some());
    app.list_actions = paths(["a.txt", "c.txt"]);
    assert_eq!(pending(&app), None);
}

#[test]
fn a_typed_step_on_the_selection_is_refused_when_the_rows_changed() {
    let mut app = list("      F5 F6: [list-next, list-accept]\n", 9);
    let binding = app
        .list_sequence_binding(&crate::keymap::KeySequence::parse("F5 F6").unwrap())
        .cloned()
        .unwrap();
    let instance = app.control_instance(super::super::control_input::Surface::List, None);
    let rows = app.list_rows();
    app.run_typed_list_program(&binding, instance, rows.wrapping_add(1))
        .unwrap();
    assert_eq!(selected(&app), 1);
    assert!(app.list.is_some());
    assert!(
        app.status
            .contains("the list changed while the keys were typed"),
        "{}",
        app.status
    );
}

#[test]
fn a_held_key_completes_no_list_sequence_that_approves() {
    let mut app = editor("      F5 Enter: [list-accept]\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "Down F5");
    app.handle_repeated_input(stroke("Enter")).unwrap();
    assert!(!app.lsp_workspace_allowed);
    keys(&mut app, "F5 Enter");
    assert!(app.lsp_workspace_allowed);
}

#[test]
fn meta_hyper_and_super_characters_can_be_bound_in_a_list() {
    let mut app = list(
        "      Meta-x: [list-last]\n      Hyper-x: [list-first]\n      Super-x: [list-next]\n",
        9,
    );
    keys(&mut app, "Meta-x");
    assert_eq!(selected(&app), 8);
    keys(&mut app, "Hyper-x");
    assert_eq!(selected(&app), 0);
    keys(&mut app, "Super-x");
    assert_eq!(selected(&app), 1);
    assert_eq!(app.list.as_ref().unwrap().filter, "");
}

#[test]
fn a_list_entry_follows_the_text_rule_and_the_limit() {
    for (entry, error) in [
        (
            "x: list-next",
            "key-tables.list.bind.x: x is filter text in a list; write { steps: [...], when: input-empty } so the entry holds only while the filter is empty, or null to remove the preset's entry",
        ),
        (
            "F5 x: list-next",
            "key-tables.list.bind.F5 x: x is filter text in a list, so an entry of several keys can't have it",
        ),
        (
            "\"x F5\": {steps: [list-next], when: input-empty}",
            "key-tables.list.bind.x F5: x is filter text in a list, so an entry of several keys can't have it",
        ),
        (
            "F5 F6 F7 F8 F9: list-next",
            "key-tables.list.bind.F5 F6 F7 F8 F9: a list entry has at most 4 keys",
        ),
        (
            "F5 Esc: list-next",
            "key-tables.list.bind.F5 Esc: after the first key, Esc drops an unfinished key sequence here; use another key there",
        ),
    ] {
        let config: Config =
            serde_yaml::from_str(&format!("key-tables: {{list: {{bind: {{{entry}}}}}}}")).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            &crate::keymap::keymap_for(false),
        );
        assert_eq!(compiled.errors, [error], "{entry}");
    }
    // One key that types holds only while the filter is empty.
    configured("key-tables: {list: {bind: {x: {steps: [list-next], when: input-empty}}}}");
    configured("key-tables: {list: {bind: {F5 F6 F7 F8: list-next}}}");
}

/// The session manager over sessions in these project roots, rebuilt as a
/// status poll rebuilds it.
#[cfg(any(unix, windows))]
fn sessions(app: &mut App, roots: &[&std::path::Path]) {
    app.workspace_rows = roots
        .iter()
        .map(|root| crate::workspace::WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: crate::workspace::workspace_id(root),
            name: None,
            number: None,
            last_active_unix_seconds: None,
            project_root: root.to_path_buf(),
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
        })
        .collect();
    if app.list.is_none() {
        app.list = Some(ListPicker::new("Sessions", Vec::new()));
    }
    app.rebuild_workspace_picker();
}

#[cfg(any(unix, windows))]
#[test]
fn a_session_list_rebuilt_with_the_same_sessions_keeps_a_prefix() {
    let root = crate::test_support::TestRuntimeRoot::new("owner-program-sessions").unwrap();
    let [first, second, third] = ["first", "second", "third"].map(|name| root.join(name));
    let mut app =
        configured("key-tables:\n  session-manager:\n    bind:\n      F5 F6: [list-last]\n");
    app.enable_persistent_session();
    sessions(&mut app, &[&first, &second, &third]);
    assert!(app.list.as_ref().unwrap().title.starts_with("Sessions"));
    keys(&mut app, "F5");
    assert!(pending(&app).is_some());
    sessions(&mut app, &[&first, &second, &third]);
    assert!(pending(&app).is_some(), "the same sessions keep the prefix");
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 2);

    // Other sessions, or the same ones in another order, drop it.
    for rows in [vec![&first, &second], vec![&first, &third, &second]] {
        sessions(&mut app, &[&first, &second, &third]);
        keys(&mut app, "F5");
        assert!(pending(&app).is_some(), "{rows:?}");
        let rows = rows.iter().map(|path| path.as_path()).collect::<Vec<_>>();
        sessions(&mut app, &rows);
        assert_eq!(pending(&app), None, "{rows:?}");
        // Back to the sessions the prefix was typed at: it stays dropped.
        sessions(&mut app, &[&first, &second, &third]);
        assert_eq!(pending(&app), None, "{rows:?} and back");
    }
}

#[test]
fn a_plugin_manager_refreshed_with_the_same_plugins_keeps_a_prefix() {
    use crate::plugin::manager::Phase;
    let entry = super::plugin_manager::entry;
    let mut app = editor("      F5 F6: [list-last]\n");
    let mut entries = vec![
        entry(0, "alpha", Phase::Running, Some(1)),
        entry(1, "beta", Phase::Running, Some(2)),
    ];
    app.update_plugin_manager(entries.clone());
    app.execute_command("plugins").unwrap();
    keys(&mut app, "F5");
    // A plugin that stopped is the same row.
    entries[0].phase = Phase::Failed;
    assert!(app.update_plugin_manager(entries.clone()));
    assert!(pending(&app).is_some());
    keys(&mut app, "F6");
    assert_eq!(selected(&app), 1);
    // A plugin gone from the configuration is not.
    keys(&mut app, "F5");
    entries.pop();
    assert!(app.update_plugin_manager(entries));
    assert_eq!(pending(&app), None);
}

#[test]
fn under_a_prefix_the_plugin_managers_return_key_drops_only_the_prefix() {
    use crate::plugin::manager::Phase;
    let mut app = editor("      F5 F6: [list-last]\n");
    app.update_plugin_manager(vec![super::plugin_manager::entry(
        0,
        "alpha",
        Phase::Running,
        Some(1),
    )]);
    app.execute_command("plugins").unwrap();
    for back in ["Esc", "Ctrl-c"] {
        app.open_plugin_manager_actions(0);
        assert!(app.plugin_manager_actions_open());
        keys(&mut app, "F5");
        assert!(pending(&app).is_some(), "{back}");
        keys(&mut app, back);
        assert_eq!(pending(&app), None, "{back}");
        assert!(app.plugin_manager_actions_open(), "{back}");
        keys(&mut app, back);
        assert_eq!(app.list.as_ref().unwrap().title, "Plugins", "{back}");
    }
}

#[test]
fn meta_and_hyper_digits_can_be_bound_in_a_list() {
    let mut app = list(
        "      Meta-1: [list-last]\n      Hyper-2: [list-first]\n",
        9,
    );
    keys(&mut app, "Meta-1");
    assert_eq!(selected(&app), 8);
    keys(&mut app, "Hyper-2");
    assert_eq!(selected(&app), 0);
    assert_eq!(app.list.as_ref().unwrap().filter, "");
    // A digit that types still chooses a session.
    let config: Config =
        serde_yaml::from_str("key-tables: {list: {bind: {'1': list-next}}}").unwrap();
    let compiled = crate::keymap::configured::compile_configuration(
        &config,
        &crate::keymap::keymap_for(false),
    );
    assert_eq!(
        compiled.errors,
        ["key-tables.list.bind.1: key is owned by structural input or an unmigrated UI action"]
    );
}

/// With Meta or Hyper a digit chooses no session in the session manager, so
/// that table can bind it too.
#[test]
fn the_session_manager_binds_meta_digits() {
    configured("key-tables: {session-manager: {bind: {Meta-2: list-last, Hyper-3: null}}}");
}

/// The plugin manager's lifecycle rows are decided by a fresh key: a held key
/// that would complete a sequence on one does nothing, though the key that
/// started it was fresh.
#[test]
fn a_held_key_completes_no_list_sequence_that_decides_a_plugin() {
    use crate::plugin::manager::Phase;
    let mut app = editor("      F5 F6: [list-accept]\n");
    app.update_plugin_manager(vec![super::plugin_manager::entry(
        0,
        "alpha",
        Phase::Running,
        Some(1),
    )]);
    app.execute_command("plugins").unwrap();
    app.open_plugin_manager_actions(0);
    assert!(matches!(
        app.selected_list_action(),
        Some(ListAction::PluginLifecycle(_))
    ));
    keys(&mut app, "F5");
    app.handle_repeated_input(stroke("F6")).unwrap();
    assert!(app.take_plugin_manager_intents().is_empty());
    assert!(app.plugin_manager_actions_open());
    keys(&mut app, "F5 F6");
    assert_eq!(app.take_plugin_manager_intents().len(), 1);
}

/// A continuation whose condition doesn't hold is left out of the hints.
#[test]
fn list_prefix_hints_leave_out_what_would_not_run() {
    let mut app = list(
        "      F5 F6: [list-last]\n      F5 F7: {steps: [list-first], when: input-empty}\n",
        9,
    );
    let rows = |app: &App| {
        app.list_prefix_hints()
            .map(|hints| {
                hints
                    .rows
                    .iter()
                    .map(|row| row.label.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    keys(&mut app, "F5");
    assert_eq!(rows(&app), ["F5 F6", "F5 F7"]);
    keys(&mut app, "Esc");
    app.list.as_mut().unwrap().filter = "row".into();
    keys(&mut app, "F5");
    assert_eq!(rows(&app), ["F5 F6"]);
}

/// A grant ends the binding even when the step counts as failed: the
/// language server manager refused the work the grant started, and
/// `continue-on-failure` would otherwise run the rest after the grant.
#[test]
fn a_grant_the_language_server_manager_refuses_still_ends_the_binding() {
    let config: Config = serde_yaml::from_str(
        "key-tables:\n  list:\n    bind:\n      F6: [{action: list-accept, continue-on-failure: true}, {action: insert-text, arg: a}]\n",
    )
    .unwrap();
    let (mut app, _path, queue) = super::language::configured_rust_app(config, "");
    // Nothing reads the manager's queue any more, so it refuses work.
    drop(queue);
    ask_for_lsp(&mut app);
    let unavailable = app.unavailable_revision;
    keys(&mut app, "Down F6");
    assert!(app.lsp_workspace_allowed);
    // The manager's refusal made the step count as failed.
    assert_ne!(app.unavailable_revision, unavailable);
    assert_eq!(document(&app), "");
    assert_idle(&app);
}

/// A held key that would complete a list sequence giving a language server
/// permission runs none of it: the accept would refuse the held key, but
/// `continue-on-failure` would then run the steps after it.
#[test]
fn a_held_key_runs_no_step_of_a_list_sequence_that_approves() {
    let mut app =
        editor("      F5 F6: [{action: list-accept, continue-on-failure: true}, list-previous]\n");
    ask_for_lsp(&mut app);
    keys(&mut app, "Down F5");
    app.handle_repeated_input(stroke("F6")).unwrap();
    assert!(!app.lsp_workspace_allowed);
    assert_eq!(selected(&app), 1);
    assert_eq!(pending(&app), None);
    keys(&mut app, "F5 F6");
    assert!(app.lsp_workspace_allowed);
}

/// An unbound `Ctrl-4`, as a legacy terminal reports `Ctrl-\`, reaches a
/// list's `Ctrl-\` entry alone and in a sequence, as in the other tables.
#[test]
fn a_list_reads_an_unbound_ctrl_4_as_ctrl_backslash() {
    let mut app = list(
        "      'Ctrl-\\': [list-last]\n      'F5 Ctrl-\\': [list-first]\n",
        9,
    );
    keys(&mut app, "Ctrl-4");
    assert_eq!(selected(&app), 8);
    keys(&mut app, "F5 Ctrl-4");
    assert_eq!(selected(&app), 0);
    assert_eq!(pending(&app), None);
}

/// Sequences and titles in a list table give no advice about keys the
/// preset hides, nor do they in a table inheriting it.
#[test]
fn list_sequences_give_no_advice() {
    let config: Config = serde_yaml::from_str(
        "key-tables:\n  list:\n    bind:\n      F5: {menu: Rows}\n      F5 F6: list-last\n      F5 F7: {steps: [list-first], when: input-empty}\n  session-manager:\n    bind:\n      F8 F9: list-next\n",
    )
    .unwrap();
    let compiled = crate::keymap::configured::compile_configuration(
        &config,
        &crate::keymap::keymap_for(false),
    );
    assert_eq!(compiled.errors, [""; 0]);
    assert_eq!(compiled.advice, [""; 0]);
}

/// A list's prefix hints do not scroll, so the keys that scroll the
/// editing modes' hints are free after the first key of a list sequence.
#[test]
fn a_list_sequence_may_continue_with_the_hint_scroll_keys() {
    let mut app = list(
        "      Ctrl-g Ctrl-n: [list-next, list-next]\n      Ctrl-g Down: list-last\n",
        9,
    );
    keys(&mut app, "Ctrl-g Ctrl-n");
    assert_eq!(selected(&app), 2);
    keys(&mut app, "Ctrl-g Down");
    assert_eq!(selected(&app), 8);
}
