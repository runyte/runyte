// SPDX-License-Identifier: MPL-2.0
use super::*;

fn editor() -> App {
    let mut config: Config =
        serde_yaml::from_str("keys:\n  preset: vim\nkey-tables:\n  vim-normal: {bind: {}}\n")
            .unwrap();
    config.editor.scratch_markdown = false;
    for (key, action) in [("F6", "goto-word"), ("F7", "describe-key")] {
        config.tables.as_mut().unwrap()["vim-normal"]["bind"][key] = action.into();
    }
    let mut app = App::new(config, None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    seed(&mut app, "abc def");
    app
}

fn inputs(source: &str) -> Vec<InputEvent> {
    if source.is_empty() {
        return Vec::new();
    }
    crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
        .iter()
        .copied()
        .map(InputEvent::Key)
        .collect()
}

fn keys(app: &mut App, source: &str) {
    for input in inputs(source) {
        app.handle_input(input).unwrap();
    }
}

#[test]
fn one_command_waits_for_prefixes_operands_and_operator_completion() {
    for (prefix, final_key) in [
        ("2", "l"),
        ("d", "w"),
        ("f", "d"),
        ("g", "g"),
        ("\" a", "y y"),
    ] {
        let mut app = editor();
        keys(&mut app, "i Ctrl-o");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.command_mode.is_some());
        keys(&mut app, prefix);
        assert_ne!(app.mode, Mode::Insert, "{prefix}");
        assert!(app.command_mode.is_some(), "{prefix}");
        keys(&mut app, final_key);
        assert_eq!(app.mode, Mode::Insert, "{prefix} {final_key}");
        assert!(app.command_mode.is_none());
    }
}

#[test]
fn one_command_cancelled_or_failed_prefix_returns_without_consuming_insert_text() {
    for command in [
        "\" a F12",
        "\" a g Esc",
        "d Esc",
        "f Esc",
        "f z",
        "d h",
        "F12",
        "g Esc",
    ] {
        let mut app = editor();
        keys(&mut app, "i Ctrl-o");
        keys(&mut app, command);
        assert_eq!(app.mode, Mode::Insert, "{command}");
        assert!(app.command_mode.is_none(), "{command}");
        keys(&mut app, "Z Esc");
        assert_eq!(text(&app), "Zabc def", "{command}");
    }
}

#[test]
fn one_command_visual_replace_and_explicit_insert_have_distinct_lifetimes() {
    let mut app = editor();
    keys(&mut app, "i Ctrl-o v l");
    assert_eq!(app.mode, Mode::Select);
    assert!(app.command_mode.is_some());
    keys(&mut app, "d");
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.command_mode.is_none());
    assert_eq!(text(&app), "c def");
    for (entry, expected) in [("R", Mode::Replace), ("a", Mode::Insert)] {
        let mut app = editor();
        keys(&mut app, "i Ctrl-o");
        keys(&mut app, entry);
        assert_eq!(app.mode, expected);
        assert!(app.command_mode.is_none());
        keys(&mut app, "Z Esc");
        assert_eq!(app.mode, Mode::Normal);
    }
}

#[test]
fn one_command_nested_macros_return_before_the_callers_next_input() {
    for (a, b, c, expected) in [
        ("i Ctrl-o l Z Esc", "", "", "aZbc def"),
        ("i Ctrl-o @ b Z Esc", "l", "", "aZbc def"),
        ("@ b @ c Z Esc", "i Ctrl-o", "l", "aZbc def"),
        ("i Ctrl-o @ b Z Esc", "", "", "Zabc def"),
        ("i Ctrl-o 2 @ b Z Esc", "l", "", "abZc def"),
    ] {
        let mut app = editor();
        for (register, source) in [('a', a), ('b', b), ('c', c)] {
            app.macros.insert(register, inputs(source));
        }
        keys(&mut app, "@ a");
        finish_macro_replay(&mut app);
        assert_eq!(text(&app), expected, "a={a}, b={b}, c={c}");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.command_mode.is_none());
    }
}

#[test]
fn one_command_macro_completion_and_failure_release_the_excursion() {
    for macro_keys in ["l", "@ a", "@ z"] {
        let mut app = editor();
        app.macros.insert('a', inputs(macro_keys));
        keys(&mut app, "i Ctrl-o @ a");
        assert_ne!(app.mode, Mode::Insert);
        finish_macro_replay(&mut app);
        assert_eq!(app.mode, Mode::Insert, "{macro_keys}");
        assert!(app.command_mode.is_none());
    }
    let mut app = editor();
    app.macros.insert('a', inputs("l l l"));
    keys(&mut app, "i Ctrl-o @ a");
    assert!(app.cancel_macro_replay());
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.command_mode.is_none());
}

#[test]
fn one_command_captures_prompts_and_owner_departure() {
    for cancel in [false, true] {
        let mut app = editor();
        keys(&mut app, "i Ctrl-o F7");
        assert!(app.describe_key.is_some());
        assert!(app.command_mode.is_some());
        keys(&mut app, if cancel { "Esc" } else { "l" });
        assert!(app.describe_key.is_none());
        assert!(app.command_mode.is_none());
        assert_eq!(app.mode, if cancel { Mode::Insert } else { Mode::Normal });
        // Completed inspection opens a generated page and therefore abandons
        // the originating buffer's return mode.
    }
    for command in ["Esc", "w Enter"] {
        let mut app = editor();
        keys(&mut app, "i Ctrl-o :");
        assert_eq!(app.mode, Mode::Command);
        assert!(app.command_mode.is_some());
        keys(&mut app, command);
        assert_eq!(app.mode, Mode::Insert);
        assert!(app.command_mode.is_none());
    }
    for cancel in [false, true] {
        let mut app = editor();
        app.active_mut().wrap_width = 80;
        keys(&mut app, "i Ctrl-o F6");
        assert!(app.jump.is_some());
        assert!(app.command_mode.is_some());
        keys(&mut app, if cancel { "Esc" } else { "s" });
        assert!(app.jump.is_none());
        assert!(app.command_mode.is_none());
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(cursor(&app).col, if cancel { 0 } else { 4 });
    }
    let mut app = editor();
    keys(&mut app, "i Ctrl-o Ctrl-w v");
    assert!(app.command_mode.is_none());
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.panes.len(), 2);
}

#[test]
fn one_command_deferred_count_finishes_before_the_next_insert_key() {
    let mut app = editor();
    app.macros.insert('a', inputs("i Ctrl-o 3 l Z Esc"));
    keys(&mut app, "@ a");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "abcZ def");
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.command_mode.is_none());
}

#[test]
fn one_command_custom_entry_returns_only_at_entry_or_a_role_root() {
    let mut config: Config = serde_yaml::from_str(
        r#"
key-tables:
  text-insert:
    bind:
      F6: {action: mode-enter, arg: command-root, temporary: command}
  command-root:
    inherits: text-normal
    bind:
      F7: {action: mode-enter, arg: pending}
  history-mode:
    inherits: text-normal
    bind:
      F8: {action: mode-enter, arg: command-root}
  pending: {inherits: text-normal, after-each: [{action: mode-enter, arg: command-root}]}
"#,
    )
    .unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    seed(&mut app, "abc");
    keys(&mut app, "i F6 F7");
    assert_eq!(app.binding_mode_name().as_deref(), Some("pending"));
    assert!(app.command_mode.is_some());
    keys(&mut app, "l");
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.command_mode.is_none());
    assert!(app.submode_return.is_none());
    keys(&mut app, "F6");
    // Selection history restores named identity without an operator owner.
    app.restore_binding_mode(Mode::Normal, Some("history-mode"));
    app.submode_return = None;
    app.begin_one_command_input();
    app.settle_one_command_mode();
    assert!(app.command_mode.is_some());
    assert_eq!(app.binding_mode_name().as_deref(), Some("history-mode"));
    keys(&mut app, "F8");
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.command_mode.is_none());
}

#[test]
fn one_command_reload_cancels_return_ownership() {
    let mut app = editor();
    keys(&mut app, "i Ctrl-o");
    assert!(app.command_mode.is_some());
    app.rebind_named_mode();
    assert!(app.command_mode.is_none());
    keys(&mut app, "l");
    assert_eq!(app.mode, Mode::Normal);
}
