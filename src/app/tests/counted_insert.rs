// SPDX-License-Identifier: MPL-2.0
use super::*;

const PRESET: &str = "keys:\n  preset: vim\n";

fn editor(initial: &str, start: usize) -> App {
    let mut config: Config = serde_yaml::from_str(PRESET).unwrap();
    config.editor.scratch_markdown = false;
    config.editor.tab_width = 2;
    let mut app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    seed(&mut app, initial);
    app.replace_active_selection(Selection::point(start));
    app
}
fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

#[test]
fn counted_insert_positions_and_open_lines_repeat_as_one_undo_unit() {
    for (initial, start, input, expected, head) in [
        ("abc\n", 1, "3 i X Y Esc", "aXYXYXYbc\n", 6),
        ("abc\n", 1, "3 a X Esc", "abXXXc\n", 4),
        ("  abc\n", 3, "3 I X Esc", "  XXXabc\n", 4),
        ("abc\n", 1, "3 A X Esc", "abcXXX\n", 5),
        (
            "  abc\n",
            2,
            "3 o f o o Esc",
            "  abc\n  foo\n  foo\n  foo\n",
            22,
        ),
        (
            "  abc\n",
            2,
            "3 O f o o Esc",
            "  foo\n  foo\n  foo\n  abc\n",
            16,
        ),
        ("abc\n", 1, "3 o Esc", "abc\n\n\n\n", 6),
        ("abc\r\n", 1, "3 o X Esc", "abc\r\nX\r\nX\r\nX\r\n", 11),
    ] {
        let mut app = editor(initial, start);
        keys(&mut app, input);
        assert_eq!(text(&app), expected, "{input}: {}", app.status);
        assert_eq!(app.active().selection.primary().head, head, "{input}");
        keys(&mut app, "u");
        assert_eq!(text(&app), initial, "undo {input}");
    }
}

#[test]
fn counted_insert_replays_semantic_edits_and_cancels_when_leaving_the_inserted_span() {
    for (initial, start, input, expected) in [
        ("  abc", 2, "3 i x y Backspace z Esc", "  xzxzxzabc"),
        ("  abc", 2, "3 i x Ctrl-t y Esc", "        xyxyxyabc"),
        ("  abc", 2, "3 i x Ctrl-d y Esc", "xyxyxyabc"),
        ("abc", 0, "3 i x Enter y Esc", "x\nyx\nyx\nyabc"),
        ("abc", 2, "3 i Backspace x Esc", "axc"),
        ("abc", 1, "3 i x Left y Esc", "ayxbc"),
        ("abc", 1, "3 i x Ctrl-o h y Esc", "ayxbc"),
    ] {
        let mut app = editor(initial, start);
        keys(&mut app, input);
        assert_eq!(text(&app), expected, "{input}: {}", app.status);
    }
}

#[test]
fn counted_insert_preserves_multiple_carets_and_graphemes() {
    let mut app = editor("ab\ncd", 1);
    app.replace_active_selection(Selection::new(vec![Range::point(1), Range::point(4)], 1));
    keys(&mut app, "3 i");
    app.handle_input(InputEvent::Text("🇵🇱".into())).unwrap();
    keys(&mut app, "Esc");
    assert_eq!(text(&app), "a🇵🇱🇵🇱🇵🇱b\nc🇵🇱🇵🇱🇵🇱d");
    assert_eq!(app.active().selection.primary_index(), 1);
    let heads: Vec<_> = app
        .active()
        .selection
        .ranges()
        .iter()
        .map(|range| range.head)
        .collect();
    assert_eq!(heads, vec![5, 14]);
    keys(&mut app, "u");
    assert_eq!(text(&app), "ab\ncd");
}

#[test]
fn counted_register_payloads_are_frozen_and_prepend_literals_are_not_lost() {
    for payload in ["XY", "\u{0600}"] {
        let mut app = editor("abc", 0);
        app.registers.insert(
            'a',
            Register {
                text: payload.into(),
                linewise: false,
                directory: None,
                block: None,
                literal_returns: false,
            },
        );
        keys(&mut app, "3 i Ctrl-r a");
        app.registers.get_mut(&'a').unwrap().text = "different".into();
        keys(&mut app, "Esc");
        assert_eq!(
            text(&app),
            format!("{}abc", payload.repeat(3)),
            "{payload:?}"
        );
        keys(&mut app, "u");
        assert_eq!(text(&app), "abc");
    }
}

#[test]
fn counted_insert_discards_ownership_on_tree_terminal_reload_and_external_edits() {
    for departure in ["tree", "terminal", "reload", "external"] {
        let mut app = editor("abc", 1);
        keys(&mut app, "3 i X");
        assert!(app.counted_insert.is_some());
        match departure {
            "tree" => app.directory_tree.focused = true,
            "terminal" => {
                app.active_mut().terminal = Some(crate::terminal::TerminalId::from_raw(999))
            }
            "reload" => app.rebind_named_mode(),
            "external" => {
                let buffer = app.active().buffer;
                app.apply_to_buffer(buffer, &Transaction::insert(0, "Q"));
            }
            _ => unreachable!(),
        }
        app.check_counted_insert();
        assert!(app.counted_insert.is_none(), "{departure}");
        app.directory_tree.focused = false;
        app.active_mut().terminal = None;
        keys(&mut app, "Esc");
        assert_eq!(
            text(&app),
            if departure == "external" {
                "QaXbc"
            } else {
                "aXbc"
            }
        );
    }
}

#[test]
fn counted_insert_limits_leave_insert_and_preserve_one_undo_unit() {
    let mut app = editor("abc", 0);
    keys(&mut app, "2 0 0 i X Ctrl-t Esc");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "  Xabc");
    assert!(app.status.contains("bounded edit work"), "{}", app.status);
    keys(&mut app, "u");
    assert_eq!(text(&app), "abc");

    let mut app = editor("abc", 0);
    keys(&mut app, "4 0 i");
    app.handle_input(InputEvent::Text("x".repeat(100))).unwrap();
    keys(&mut app, "Enter Esc");
    assert_eq!(app.mode, Mode::Normal);
    assert!(text(&app).len() > 103 && text(&app).len() < 4043);
    assert!(app.status.contains("stopped during copy"), "{}", app.status);
    keys(&mut app, "u");
    assert_eq!(text(&app), "abc");
}

#[test]
fn counted_insert_long_plain_input_and_many_carets_use_bounded_linear_paths() {
    let mut app = editor("", 0);
    keys(&mut app, "3 i");
    for _ in 0..300 {
        keys(&mut app, "x");
    }
    keys(&mut app, "Esc");
    assert_eq!(text(&app), "x".repeat(900));

    let initial = "ab\n".repeat(1000);
    let mut app = editor(&initial, 0);
    app.replace_active_selection(Selection::new(
        (0..1000).map(|row| Range::point(row * 3)).collect(),
        0,
    ));
    keys(&mut app, "2 i X Esc");
    assert_eq!(text(&app), "XXab\n".repeat(1000));
}

#[test]
fn counted_insert_consumes_temporary_select_before_entering_insert() {
    let mut app = editor("abc", 0);
    let origin = app.temporary_mode_origin();
    app.set_editing_role(Mode::Select);
    app.line_select = Some(origin);
    let invocation = CommandInvocation::from_parts(
        CommandId::Editor(EditorCommand::InsertCounted),
        InvocationParameters::OptionalText(Some("before".into())),
        CommandExecutionContext::default().with_count(std::num::NonZeroUsize::new(3).unwrap()),
    )
    .unwrap();
    app.execute(invocation).unwrap();
    assert!(app.line_select.is_none());
    keys(&mut app, "x Ctrl-t");
    assert_eq!(app.mode, Mode::Insert);
    keys(&mut app, "Esc");
    assert_eq!(text(&app), "      xxxabc");
}

#[test]
fn counted_insert_dot_and_macro_replay_repeat_inputs_once() {
    let mut app = editor("abc", 0);
    keys(&mut app, "3 i X Esc");
    assert_eq!(text(&app), "XXXabc");
    keys(&mut app, ".");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "XXXXXXabc");
    keys(&mut app, "u");
    assert_eq!(text(&app), "XXXabc");

    let mut app = editor("abc", 0);
    keys(&mut app, "q a 3 i X Esc q @ a");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "XXXXXXabc");
    assert_eq!(
        app.macros.get(&'a').unwrap().len(),
        4,
        "generated copies are not recorded as macro inputs"
    );
}

#[test]
fn counted_insert_requires_valid_position_and_admitted_writable_surface() {
    for position in [None, Some("invalid"), Some("before\n")] {
        let parameters = position
            .map(|position| InvocationParameters::OptionalText(Some(position.into())))
            .unwrap_or(InvocationParameters::None);
        assert!(
            CommandInvocation::from_parts(
                CommandId::Editor(EditorCommand::InsertCounted),
                parameters,
                CommandExecutionContext::default()
            )
            .is_err()
        );
    }
    let invocation = || {
        CommandInvocation::from_parts(
            CommandId::Editor(EditorCommand::InsertCounted),
            InvocationParameters::OptionalText(Some("before".into())),
            CommandExecutionContext::default(),
        )
        .unwrap()
    };
    let mut app = editor("abc", 0);
    app.directory_tree.focused = true;
    app.execute(invocation()).unwrap();
    assert!(app.status_error);
    assert_eq!(text(&app), "abc");
    app.directory_tree.focused = false;
    app.execute_editor_command(EditorCommand::ShowHelp).unwrap();
    let before = text(&app);
    app.execute(invocation()).unwrap();
    assert!(app.status_error);
    assert_eq!(text(&app), before);
}
