// SPDX-License-Identifier: MPL-2.0
//! The configurations shown in the Custom key bindings chapter load, and do
//! what the text around them says.
use super::*;
use crate::{config::Config, input::InputEvent, keymap::KeySequence};

const CHAPTER: &str = include_str!("../../../docs/user-guide/custom-key-bindings.md");

/// Every fenced YAML block of the chapter, with the line it starts on.
fn yaml_blocks() -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (index, line) in CHAPTER.lines().enumerate() {
        match current.as_mut() {
            None if line.trim_end() == "```yaml" => current = Some((index + 1, String::new())),
            None => {}
            Some(_) if line.trim_end() == "```" => blocks.push(current.take().unwrap()),
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    blocks
}

fn compile(source: &str) -> Vec<String> {
    let config: Config = serde_yaml::from_str(source).unwrap();
    crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
        .errors
        .into_iter()
        .map(|error| error.to_string())
        .collect()
}

/// A block is a whole configuration when it starts at the top of the file.
/// A `macros.d` file also starts with `keys`, but its keys are a string.
fn is_configuration(text: &str) -> bool {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let macro_file = serde_yaml::from_str::<serde_yaml::Value>(text)
        .is_ok_and(|value| value.get("keys").is_some_and(serde_yaml::Value::is_string));
    !macro_file
        && ["keys:", "modes:", "buffer-types:"]
            .iter()
            .any(|top| first.starts_with(top))
}

#[test]
fn chapter_configurations_load_and_the_error_examples_fail() {
    let blocks = yaml_blocks();
    let configurations: Vec<_> = blocks
        .iter()
        .filter(|(_, text)| is_configuration(text))
        .collect();
    assert!(
        configurations.len() > 30,
        "checked only {} configurations",
        configurations.len()
    );
    for (line, text) in configurations {
        let errors = compile(text);
        if text.contains("# error") {
            // The one error example binds both Ctrl-w and Ctrl-w l.
            assert!(
                errors.iter().any(|error| error.contains("Ctrl-w")),
                "line {line}: {errors:?}"
            );
        } else {
            assert!(errors.is_empty(), "line {line}: {errors:?}\n{text}");
        }
    }
}

fn block_after(heading: &str, nth: usize) -> String {
    let start = CHAPTER.find(heading).unwrap_or_else(|| panic!("{heading}"));
    let line = CHAPTER[..start].lines().count();
    yaml_blocks()
        .into_iter()
        .filter(|(at, _)| *at > line)
        .nth(nth)
        .unwrap()
        .1
}

fn app_with(source: &str, text: &str) -> App {
    let mut config: Config = serde_yaml::from_str(source).unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    app.insert_text(text);
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    app.enter_normal_mode();
    app
}

fn press(app: &mut App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
        while app.macro_replay.is_some() {
            app.advance_macro_replay().unwrap();
        }
    }
}

fn text(app: &App) -> String {
    app.active_buffer().text().to_string()
}

const LINES: &str = "one two three\nsecond line\nthird line\n";

#[test]
fn the_overview_configuration_does_what_its_comments_say() {
    let source = block_after("### How key bindings work", 0);

    let mut app = app_with(&source, LINES);
    press(&mut app, "F7");
    assert_eq!(text(&app), "second line\nthird line\n", "F7 is x then d");

    let mut app = app_with(&source, LINES);
    press(&mut app, "F8");
    assert_eq!(app.binding_mode_name().as_deref(), Some("delete-pending"));
    press(&mut app, "w");
    assert_eq!(
        text(&app),
        "two three\nsecond line\nthird line\n",
        "{}",
        app.status
    );
    assert_eq!(app.binding_mode_name().as_deref(), Some("normal"));

    let mut app = app_with(&source, LINES);
    press(&mut app, "F8 d");
    assert_eq!(text(&app), "second line\nthird line\n");

    let mut app = app_with(&source, LINES);
    press(&mut app, "F8 Esc");
    assert_eq!(text(&app), LINES);
    assert_eq!(app.binding_mode_name().as_deref(), Some("normal"));
}

#[test]
fn the_operator_example_shows_its_display_name_and_returns() {
    let source = block_after("#### An operator like Vim's `d`", 0);
    let mut app = app_with(&source, LINES);
    press(&mut app, "d");
    assert_eq!(app.binding_mode_name().as_deref(), Some("delete-pending"));
    assert_eq!(text(&app), LINES);
    press(&mut app, "w");
    assert_eq!(text(&app), "two three\nsecond line\nthird line\n");
    assert_eq!(app.binding_mode_name().as_deref(), Some("normal"));
    press(&mut app, "d Esc");
    assert_eq!(text(&app), "two three\nsecond line\nthird line\n");
    assert_eq!(app.binding_mode_name().as_deref(), Some("normal"));
}

#[test]
fn a_temporary_selection_returns_before_a_motion() {
    let source = block_after("#### Temporary modes", 0);
    let mut app = app_with(&source, LINES);
    press(&mut app, "F6");
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, "x");
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, "j");
    assert_eq!(app.mode, Mode::Normal, "j runs in Normal");
    let range = app.active().selection.primary();
    assert!(
        range.anchor.min(range.head) >= "one two three\n".len(),
        "j moved instead of extending the two lines: {range:?}"
    );

    // Acting on the selection ends the temporary state in Select, which is
    // why the preset's d enters Normal itself.
    let source = source.replace("    normal:\n", "    normal:\n      F7: cut-selection\n");
    let mut app = app_with(&source, LINES);
    press(&mut app, "F6 F7");
    assert_eq!(text(&app), "second line\nthird line\n");
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, "j");
    assert_eq!(app.mode, Mode::Select, "the temporary state is over");
}

#[test]
fn a_temporary_command_returns_to_insert() {
    let one_command = block_after("#### Temporary modes", 1);
    let mut app = app_with(&one_command, LINES);
    press(&mut app, "j i Ctrl-o g g");
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(app.active().selection.primary().head, 0);

    // With the operator of the submode section, the one command is d w.
    let operator = block_after("#### An operator like Vim's `d`", 0);
    let mut config: serde_yaml::Value = serde_yaml::from_str(&operator).unwrap();
    let insert: serde_yaml::Value =
        serde_yaml::from_str("{Ctrl-o: {action: mode-enter, arg: normal, temporary: command}}")
            .unwrap();
    config["keys"]["bind"]["insert"] = insert;
    let mut app = app_with(&serde_yaml::to_string(&config).unwrap(), LINES);
    press(&mut app, "i Ctrl-o d w");
    assert_eq!(
        text(&app),
        "two three\nsecond line\nthird line\n",
        "{}",
        app.status
    );
    assert_eq!(app.mode, Mode::Insert);
}

#[test]
fn ctrl_w_replaces_the_window_menu_in_insert_only() {
    let source = block_after("### Replacing a menu in one mode", 0);
    for window in ["", "  window: Ctrl-a\n"] {
        let source = source.replacen("keys:\n", &format!("keys:\n{window}"), 1);
        let mut app = app_with(&source, LINES);
        // w w selects "two ", and i puts the caret before it.
        press(&mut app, "w w i Ctrl-w");
        assert_eq!(
            text(&app),
            "two three\nsecond line\nthird line\n",
            "{window}"
        );
        assert_eq!(app.mode, Mode::Insert);
        press(&mut app, "Esc");
        let prefix = if window.is_empty() {
            "Ctrl-w"
        } else {
            "Ctrl-a"
        };
        assert!(
            matches!(
                app.lookup_active_binding(&KeySequence::parse(prefix).unwrap()),
                crate::keymap::Lookup::Prefix(_)
            ),
            "{prefix} opens the window menu in Normal"
        );
    }
}
