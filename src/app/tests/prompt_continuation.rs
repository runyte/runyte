// SPDX-License-Identifier: MPL-2.0

//! Bindings whose steps go on after a prompt has been accepted (#179).

use super::*;

/// The same bindings with and without steps after the prompt.
const PROMPTS: &[(&str, &str)] = &[
    ("search", "F6"),
    ("search-regex", "F7"),
    ("selections-keep-matching", "F8"),
    ("selections-remove-matching", "F9"),
    ("join-selections", "F10"),
];

fn with(preset: &str, tables: &str, text: &str) -> App {
    let yaml = format!("keys:\n  preset: {preset}\nkey-tables:\n{tables}");
    let mut config: Config = serde_yaml::from_str(&yaml).unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    start(&mut app, text);
    app
}

/// Puts the editor back in Normal over `text`. Building one for every case is
/// slow.
fn start(app: &mut App, text: &str) {
    keys(app, "Esc Esc");
    let end = app.active_buffer().len_chars();
    app.apply_to_buffer(0, &Transaction::change(0, end, text));
    app.buffers[0].commit_undo_group();
    app.active_mut().replace_selection(Selection::point(0));
    app.registers.clear();
    app.selected_register = '"';
    app.prepare_view(preview_geometry());
}

/// An editor whose `F6` runs `program`.
fn editor(program: &str, text: &str) -> App {
    with(
        "runyte",
        &format!("  text-normal:\n    bind:\n      F6: {program}\n"),
        text,
    )
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

fn assert_ended(app: &App, label: &str) {
    assert!(app.prompt_continuation.is_none(), "{label}");
    assert!(app.accepted_search_preview.is_none(), "{label}");
    assert!(app.grammar.program_description().is_none(), "{label}");
    assert!(app.program_undo.is_none(), "{label}");
    assert_ne!(app.mode, Mode::Command, "{label}");
}

fn ranges(app: &mut App, ranges: &[(usize, usize)]) {
    let ranges = ranges
        .iter()
        .map(|&(anchor, head)| Range::new(anchor, head))
        .collect();
    app.replace_active_selection(Selection::new(ranges, 0));
}

#[test]
fn an_accepted_search_runs_the_steps_after_it() {
    let mut app = editor("[search, search-select-all-matches]", "one two one");
    keys(&mut app, "F6 O N E");
    assert_eq!(app.mode, Mode::Command);
    assert_eq!(app.active().selection, Selection::point(0));
    keys(&mut app, "Enter");
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::new(0, 2), Range::new(8, 10)]
    );
    assert_ended(&app, "search");

    let mut app = editor(
        "[search-regex, cut-selection, {action: mode-enter, arg: normal}]",
        "one two one",
    );
    keys(&mut app, "F6 o .");
    app.handle_input(InputEvent::Text("e".into())).unwrap();
    assert_eq!(text(&app), "one two one");
    keys(&mut app, "Enter");
    assert_eq!(text(&app), " two ", "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
    keys(&mut app, "u");
    assert_eq!(text(&app), "one two one");
}

#[test]
fn filtering_and_joining_keep_the_mode_for_the_steps_after_them() {
    for (action, expected) in [
        ("selections-keep-matching", "two three "),
        ("selections-remove-matching", "one two  four"),
    ] {
        let mut app = editor(&format!("[{action}, cut-selection]"), "one two three four");
        ranges(&mut app, &[(0, 3), (8, 12), (14, 17)]);
        keys(&mut app, "v F6 o Enter");
        assert_eq!(text(&app), expected, "{action}: {}", app.status);
        assert_eq!(app.mode, Mode::Select, "{action}");
        assert_ended(&app, action);
    }
    for (delimiter, expected) in [("- ", "!a-b"), ("", "!ab")] {
        let mut app = editor(
            "[join-selections, selection-collapse-start, {action: insert-text, arg: '!'}]",
            "a\nb",
        );
        ranges(&mut app, &[(0, 2)]);
        keys(&mut app, &format!("v F6 {delimiter} Enter"));
        assert_eq!(text(&app), expected, "{}", app.status);
        assert_eq!(app.mode, Mode::Select);
        keys(&mut app, "Esc u");
        assert_eq!(text(&app), "a\nb");
    }
}

#[test]
fn a_prompt_in_a_branch_waits_for_the_steps_after_the_condition() {
    for (selection, expected) in [((0, 2), " two one"), ((0, 0), " two ")] {
        let mut app = editor(
            "[{if: selection-has-text, then: [selections-keep-matching], else: [search]}, cut-selection]",
            "one two one",
        );
        ranges(&mut app, &[selection]);
        keys(&mut app, "F6 o n e Enter");
        assert_eq!(text(&app), expected, "{}", app.status);
        assert_ended(&app, "branch");
    }
}

#[test]
fn a_program_is_one_undo_step_whether_its_prompt_is_accepted_or_cancelled() {
    let program = "[{action: insert-text, arg: x}, search, {action: insert-text, arg: y}]";
    for (input, expected) in [
        ("F6 o Enter", "xyo"),
        ("F6 o Esc", "xo"),
        ("F6 z Enter", "xo"),
        ("F6 Enter", "xo"),
    ] {
        let mut app = editor(program, "o");
        keys(&mut app, input);
        assert_eq!(text(&app), expected, "{input}: {}", app.status);
        assert_ended(&app, input);
        keys(&mut app, "Esc u");
        assert_eq!(text(&app), "o", "{input}");
    }
}

#[test]
fn a_refused_pattern_ends_the_program() {
    for (input, message) in [
        ("F6 Enter", "search pattern is empty"),
        ("F7 [ Enter", "invalid regular expression"),
        ("F8 Enter", "filter pattern is empty"),
        ("F8 z Enter", "that would remove every selection"),
    ] {
        let binds: String = PROMPTS
            .iter()
            .map(|(action, key)| format!("      {key}: [{action}, cut-selection]\n"))
            .collect();
        let mut app = with(
            "runyte",
            &format!("  text-normal:\n    bind:\n{binds}"),
            "one two",
        );
        keys(&mut app, input);
        assert_eq!(text(&app), "one two", "{input}");
        assert!(app.status.contains(message), "{input}: {}", app.status);
        assert!(app.status_error, "{input}");
        assert_ended(&app, input);
    }
    let mut app = editor("[search, cut-selection]", "one two");
    keys(&mut app, "F6");
    app.handle_input(InputEvent::Text("o".repeat(4097)))
        .unwrap();
    keys(&mut app, "Enter");
    assert_eq!(text(&app), "one two");
    assert!(app.status.contains("4096 bytes"), "{}", app.status);
    assert_ended(&app, "long pattern");
}

#[test]
fn a_step_that_may_fail_goes_on_unless_its_prompt_is_cancelled() {
    let program = "[{action: search, continue-on-failure: true}, {action: insert-text, arg: x}]";
    for (input, expected) in [("F6 z Enter", "xone"), ("F6 z Esc", "one")] {
        let mut app = editor(program, "one");
        keys(&mut app, input);
        assert_eq!(text(&app), expected, "{input}");
        assert_ended(&app, input);
    }
}

/// Everything about a cancelled prompt that the next key could notice.
fn state(app: &App) -> (Mode, Option<String>, Selection, bool, bool, char) {
    (
        app.mode,
        app.binding_mode_name(),
        app.active().selection.clone(),
        app.active().selection_semantics().is_half_open(),
        app.submode_return.is_some(),
        app.selected_register,
    )
}

#[test]
fn cancelling_leaves_what_cancelling_the_prompt_alone_leaves() {
    for (preset, mode, entries) in [
        (
            "runyte",
            "text-normal",
            &["", "v l l", "x", "F5", "v F5"][..],
        ),
        ("vim", "vim-normal", &["", "i Ctrl-o", "F5"][..]),
        (
            "vim",
            "visual",
            &["v l", "V j", "Ctrl-v j l", "v j", "g g v G", "Ctrl-v j F5"][..],
        ),
    ] {
        let binds: String = PROMPTS
            .iter()
            .map(|(action, key)| {
                format!("      {key} 1: {action}\n      {key} 2: [{action}, yank]\n")
            })
            .collect();
        let mut app = with(
            preset,
            &format!(
                "  {mode}:\n    bind:\n      F5: {{action: mode-enter, arg: waiting}}\n{binds}  waiting: {{inherits: {mode}, bind: {{}}}}\n"
            ),
            "",
        );
        for (action, key) in PROMPTS {
            for entry in entries {
                let label = format!("{preset} {entry} {action}");
                let mut ends = Vec::new();
                for form in ["1", "2"] {
                    start(&mut app, "one two\nthree one\nfour\n");
                    if !entry.is_empty() {
                        keys(&mut app, entry);
                    }
                    keys(&mut app, &format!("\" a {key} {form}"));
                    assert_eq!(app.mode, Mode::Command, "{label}: {}", app.status);
                    assert_eq!(app.prompt_continuation.is_some(), form == "2", "{label}");
                    keys(&mut app, "o Esc");
                    assert_ended(&app, &label);
                    assert!(!app.registers.contains_key(&'a'), "{label}");
                    ends.push(state(&app));
                }
                assert_eq!(ends[0], ends[1], "{label}");
            }
        }
    }
}

#[test]
fn prefixes_reach_the_steps_after_the_prompt_and_end_with_a_cancelled_one() {
    let mut app = editor("[search, yank, move-right]", "one two one two");
    keys(&mut app, "\" a 3 F6 t w o Enter");
    assert_eq!(app.registers[&'a'].text, "two\ntwo");
    assert_eq!(app.active().selection.ranges()[0].head, 9);

    let mut app = editor("[search, yank, move-right]", "one two one two");
    keys(&mut app, "\" a 3 F6 t w o Esc y l");
    assert!(!app.registers.contains_key(&'a'));
    assert_eq!(app.registers[&'"'].text, "o");
    assert_eq!(app.active().head(), 1);
}

#[test]
fn an_accepted_prompt_is_typed_again_by_repeat_and_by_macros() {
    let program = "[search, {action: insert-text, arg: x}, {action: mode-enter, arg: normal}]";
    let mut app = editor(program, "o a o");
    keys(&mut app, "F6 o Enter");
    assert_eq!(text(&app), "xo a xo");
    keys(&mut app, ".");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "xxo a xxo", "{}", app.status);
    assert_ended(&app, "repeat");
    keys(&mut app, "u");
    assert_eq!(text(&app), "xo a xo");

    // A cancelled prompt is no change, so `.` still repeats the one before.
    keys(&mut app, "F6 a Esc .");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "xxo a xxo", "{}", app.status);

    let mut app = with(
        "vim",
        &format!("  vim-normal:\n    bind:\n      F6: {program}\n"),
        "o a o",
    );
    keys(&mut app, "q a F6 o Enter q 2 @ a");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "xxxo a xxxo", "{}", app.status);
    assert_ended(&app, "macro");
}

#[test]
fn a_prompt_alone_still_records_no_change() {
    let mut app = editor("join-selections", "ab\nc\nd");
    keys(&mut app, "d");
    let changed = text(&app);
    ranges(&mut app, &[(0, 3)]);
    keys(&mut app, "F6 - Enter");
    assert_eq!(text(&app), "b-c\nd");
    assert_eq!(changed, "b\nc\nd");
    ranges(&mut app, &[(0, 0)]);
    keys(&mut app, ".");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "-c\nd");
}

#[test]
fn a_changed_owner_ends_the_program_at_acceptance() {
    for change in ["text", "selection", "keymap", "pane"] {
        let mut app = editor("[search, cut-selection]", "one two one");
        keys(&mut app, "F6 o n e");
        let mut expected = "one two one";
        match change {
            "text" => {
                app.apply_to_buffer(app.active().buffer, &Transaction::insert(0, "x"));
                expected = "xone two one";
            }
            "selection" => {
                app.replace_active_selection(Selection::point(4));
            }
            "keymap" => app.set_keymap(Arc::clone(&app.keymap)),
            _ => app.split(Axis::Vertical, None).unwrap(),
        }
        keys(&mut app, "Enter");
        assert_eq!(text(&app), expected, "{change}");
        assert_eq!(app.mode, Mode::Normal, "{change}");
        assert_eq!(app.active().selection.len(), 1, "{change}");
        assert!(app.search.pattern.is_empty(), "{change}");
        assert_ended(&app, change);
    }
}

#[test]
fn a_program_whose_edit_is_interrupted_keeps_its_prompt_open() {
    for search in ["search", "search-cursor-forward"] {
        for saved in [false, true] {
            for end in ["d Enter", "d Esc"] {
                let label = format!("{search} {saved} {end}");
                let mut app = editor(
                    &format!("[{{action: insert-text, arg: '1'}}, {search}, cut-selection]"),
                    "one end",
                );
                keys(&mut app, "F6 o n");
                if saved {
                    app.commit_edit_checkpoint(0);
                } else {
                    app.apply_to_buffer(0, &Transaction::insert(0, "y"));
                }
                let expected = if saved { "1one end" } else { "y1one end" };
                // The rest of the pattern is still typed into the prompt.
                keys(&mut app, end);
                assert_eq!(text(&app), expected, "{label}: {}", app.status);
                assert_eq!(app.mode, Mode::Normal, "{label}");
                assert_eq!(app.status_error, end == "d Enter", "{label}");
                assert!(!app.status.contains("character"), "{label}");
                assert_ended(&app, &label);
                // Each owner undoes its own edit.
                if !saved {
                    app.buffers[0].commit_undo_group();
                    keys(&mut app, "u");
                    assert_eq!(text(&app), "1one end", "{label}");
                }
                keys(&mut app, "u");
                assert_eq!(text(&app), "one end", "{label}");
            }
        }
    }
}

#[test]
fn a_discarded_prompt_is_no_change_to_repeat() {
    let root = crate::test_support::TestRuntimeRoot::new("prompt-change").unwrap();
    let path = root.path().join("note.txt");
    fs::write(&path, "onto\n").unwrap();
    let program = "[{action: insert-text, arg: '1'}, search, cut-selection]";
    for outside in ["file", "keymap", "refused"] {
        let mut app = editor(program, "one end");
        keys(&mut app, "F6 o n");
        match outside {
            "file" => {
                app.host_open_wait_files(vec![path.clone()], true, &HashSet::new())
                    .unwrap();
            }
            "keymap" => app.set_keymap(Arc::clone(&app.keymap)),
            _ => {
                app.commit_edit_checkpoint(0);
                keys(&mut app, "Enter");
            }
        }
        assert!(app.last_change.is_none(), "{outside}");
        // The next change is recorded on its own.
        keys(&mut app, "d");
        let before = text(&app).chars().count();
        keys(&mut app, ".");
        finish_macro_replay(&mut app);
        assert_eq!(text(&app).chars().count(), before - 1, "{outside}");
        assert!(app.prompt_continuation.is_none(), "{outside}");
        assert_eq!(app.mode, Mode::Normal, "{outside}");
    }

    // Cancelling is part of the gesture.
    let mut app = editor(program, "one end");
    keys(&mut app, "F6 o n Esc .");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app).matches('1').count(), 2);
}

#[cfg(unix)]
#[test]
fn a_switch_to_another_session_leaves_the_prompt_waiting() {
    let root = crate::test_support::TestRuntimeRoot::new("prompt-switch").unwrap();
    let mut app = editor("[search, cut-selection]", "one two one");
    app.enable_persistent_session();
    keys(&mut app, "F6 o n");
    // A worktree that has just been created, for instance.
    assert!(app.request_workspace_switch_for_platform(root.path().to_path_buf(), true));
    assert!(app.take_workspace_switch().is_some());
    assert!(app.prompt_continuation.is_some());
    keys(&mut app, "e Enter");
    assert_eq!(text(&app), " two ");
    assert_ended(&app, "switch");
}

#[test]
fn cancelling_leaves_a_mode_that_is_left_on_failure() {
    let binds: String = PROMPTS
        .iter()
        .map(|(action, key)| format!("      {key}: {action}\n"))
        .collect();
    let mut app = with(
        "runyte",
        &format!(
            "  text-normal:\n    bind:\n      F5: {{action: mode-enter, arg: pending}}\n  pending:\n    inherits: text-normal\n    motions: extend\n    leave-on-failure: true\n    after-each: [cut-selection, {{action: mode-enter, arg: normal}}]\n    bind:\n{binds}"
        ),
        "",
    );
    for (action, key) in PROMPTS {
        for end in ["o Esc", "Ctrl-c"] {
            start(&mut app, "one two");
            keys(&mut app, &format!("F5 {key} {end}"));
            assert_ended(&app, action);
            assert_eq!(
                app.binding_mode_name().as_deref(),
                Some("text-normal"),
                "{action}"
            );
            assert!(app.submode_return.is_none(), "{action}");
            keys(&mut app, "l w");
            assert_eq!(text(&app), "one two", "{action}");
        }
    }
}

#[test]
fn a_mode_left_after_the_prompt_takes_its_rows_with_it() {
    for (action, typed) in [
        ("selections-keep-matching", "o"),
        ("search-cursor-forward", "t w"),
    ] {
        let mut app = with(
            "vim",
            &format!(
                "  visual:\n    bind:\n      F8: [{action}, yank, {{action: mode-enter, arg: normal}}]\n"
            ),
            "one\none two\nsix\n",
        );
        keys(&mut app, &format!("V j F8 {typed} Enter"));
        assert_eq!(app.mode, Mode::Normal, "{action}: {}", app.status);
        assert!(!app.active().selection.is_linewise(), "{action}");
        assert!(app.registers[&'"'].text.contains("two\n"), "{action}");
        assert_ended(&app, action);
    }
}

#[test]
fn a_join_that_joins_nothing_runs_no_hook() {
    for (binding, input) in [
        ("join-selections", "F6 - Enter"),
        ("{action: join-selections, arg: '-'}", "F6"),
    ] {
        for (selection, expected) in [((0, 1), "ab\ncd"), ((0, 4), "!ab-cd")] {
            let mut app = with(
                "runyte",
                &format!(
                    "  text-normal:\n    bind:\n      F5: {{action: mode-enter, arg: pending}}\n  pending:\n    inherits: text-normal\n    after-each: [selection-collapse-start, {{action: insert-text, arg: '!'}}]\n    bind:\n      F6: {binding}\n"
                ),
                "ab\ncd",
            );
            keys(&mut app, "F5");
            ranges(&mut app, &[selection]);
            keys(&mut app, input);
            assert_eq!(text(&app), expected, "{binding}: {}", app.status);
            assert_ended(&app, binding);
        }
    }
}

#[test]
fn a_prompt_closed_from_outside_does_not_claim_the_next_key() {
    let root = crate::test_support::TestRuntimeRoot::new("prompt-closed").unwrap();
    let path = root.path().join("note.txt");
    fs::write(&path, "note\n").unwrap();
    for program in [
        "[search, cut-selection]",
        "[search-cursor-forward, cut-selection]",
    ] {
        let mut app = editor(program, "one two one");
        keys(&mut app, "F6 o n e");
        app.host_open_wait_files(vec![path.clone()], true, &HashSet::new())
            .unwrap();
        assert_eq!(app.mode, Mode::Normal, "{program}");
        keys(&mut app, "l");
        assert_eq!(app.active().head(), 1, "{program}");
        assert_ended(&app, program);
        assert_eq!(text(&app), "note\n", "{program}");
    }
}

#[test]
fn a_hook_runs_once_a_prompt_is_accepted_in_its_mode() {
    let binds = "  text-normal:\n    bind:\n      F5: {action: mode-enter, arg: pending}\n  pending:\n    inherits: text-normal\n    motions: extend\n    after-each: [{action: insert-text, arg: x}]\n    bind:\n      F6: selections-keep-matching\n      F7: search\n      F8: {action: mode-enter, arg: normal}\n";
    for (input, expected, mode) in [
        ("F5 F6 [ e r ] Enter", "xone two xfour", "pending"),
        ("F5 F6 z Enter", "one two four", "pending"),
        ("F5 F6 o Esc", "one two four", "pending"),
        // A search ends in Select, which leaves the mode and skips its hook.
        ("F5 F7 o Enter", "one two four", "text-select"),
    ] {
        let mut app = with("runyte", binds, "one two four");
        ranges(&mut app, &[(2, 0), (5, 4), (11, 8)]);
        keys(&mut app, input);
        assert_eq!(text(&app), expected, "{input}: {}", app.status);
        assert_eq!(app.binding_mode_name().as_deref(), Some(mode), "{input}");
        assert_ended(&app, input);
    }
}

#[test]
fn default_prompt_keys_wait_for_nothing() {
    for (preset, prompts) in [
        (
            "runyte",
            &["s", "/", "Space s k", "Space s r", "Space p j"][..],
        ),
        ("vim", &["Space s k", "Space s r", "Space p j"][..]),
    ] {
        for entry in ["", "v "] {
            for prompt in prompts {
                let mut app = with(preset, "  common: {bind: {}}\n", "one two one");
                keys(&mut app, &format!("{entry}{prompt}"));
                assert_eq!(app.mode, Mode::Command, "{preset} {prompt}");
                assert!(app.prompt_continuation.is_none(), "{preset} {prompt}");
                assert!(app.program_undo.is_none(), "{preset} {prompt}");
                assert!(app.grammar.program_description().is_none());
            }
        }
    }
    // A mode that leaves on failure has no steps of its own to run.
    let mut app = with(
        "runyte",
        "  text-normal: {bind: {F5: {action: mode-enter, arg: leaving}}}\n  leaving: {inherits: text-normal, leave-on-failure: true, bind: {F6: search}}\n",
        "one",
    );
    keys(&mut app, "F5 F6");
    assert_eq!(app.mode, Mode::Command);
    assert!(app.prompt_continuation.is_none());
}

#[test]
fn a_visual_selection_reaches_a_typed_argument_as_it_reaches_a_supplied_one() {
    let actions = [
        ("search", "o n e", "one", "F6"),
        ("selections-keep-matching", "o n e", "one", "F7"),
        ("selections-remove-matching", "z", "z", "F8"),
        ("join-selections", "-", "-", "F9"),
    ];
    let binds: String = actions
        .iter()
        .map(|(action, _, argument, key)| {
            format!(
                "      {key} 1: [{action}, yank]\n      {key} 2: [{{action: {action}, arg: '{argument}'}}, yank]\n"
            )
        })
        .collect();
    let mut app = with("vim", &format!("  visual:\n    bind:\n{binds}"), "");
    for (action, typed, _, key) in actions {
        for (entry, rows) in [
            ("V", 1),
            ("v $", 1),
            ("j V j", 2),
            ("v j $", 2),
            ("Ctrl-v j l l", 2),
        ] {
            let label = format!("{entry} {action}");
            let mut ends = Vec::new();
            for input in [format!("1 {typed} Enter"), "2".to_owned()] {
                start(&mut app, "one one\none two\ntwo one\nsix\n");
                keys(&mut app, entry);
                let selection = &app.active().selection;
                let row = |offset| app.active_buffer().text().offset_to_row(offset);
                let (first, last) = (
                    selection.ranges().iter().map(|range| range.from()).min(),
                    selection.ranges().iter().map(|range| range.to()).max(),
                );
                let spanned = row(last.unwrap()) - row(first.unwrap()) + 1;
                assert_eq!(spanned, rows, "{label}");
                keys(&mut app, &format!("{key} {input}"));
                assert_ended(&app, &label);
                ends.push((
                    state(&app),
                    text(&app),
                    app.registers
                        .get(&'"')
                        .map(|register| register.text.clone()),
                    app.status.clone(),
                ));
            }
            assert_eq!(ends[0], ends[1], "{label}");
            assert!(ends[0].2.is_some(), "{label}: {}", ends[0].3);
        }
    }
}

pub(super) fn preview_geometry() -> FrameGeometry {
    FrameGeometry {
        screen: Rect {
            width: 40,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    }
}

#[test]
fn an_accepted_search_keeps_the_view_it_previewed() {
    let document = format!("{}needle\n{}", "row\n".repeat(50), "row\n".repeat(50));
    for (rest, found) in [("Enter", true), ("x Enter", false), ("Esc", false)] {
        let mut app = editor("[search, yank]", &document);
        app.prepare_view(preview_geometry());
        keys(&mut app, "F6 n e e d l e");
        app.prepare_view(preview_geometry());
        let previewed = app.active().scroll_row;
        assert!(previewed > 40, "{previewed}");
        keys(&mut app, rest);
        let expected = if found { previewed } else { 0 };
        assert_eq!(app.active().scroll_row, expected, "{rest}");
        app.prepare_view(preview_geometry());
        assert_eq!(app.active().scroll_row, expected, "{rest}");
        assert_ended(&app, rest);
    }
}

#[test]
fn the_steps_after_a_prompt_are_one_selection_history_step() {
    let mut app = editor(
        "[search, search-select-all-matches, move-right]",
        "one two one ",
    );
    keys(&mut app, "F6 o n e Enter");
    assert_eq!(app.active().selection.len(), 2);
    app.execute(
        CommandInvocation::editor(EditorCommand::SelectionUndo, Default::default()).unwrap(),
    )
    .unwrap();
    assert_eq!(app.active().selection, Selection::point(0));
}
