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

/// Whether a whole key binding exists in the active mode.
fn bound(app: &App, key: &str) -> bool {
    matches!(
        app.lookup_active_binding(&KeySequence::parse(key).unwrap()),
        crate::keymap::Lookup::Exact(_)
    )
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
    for heading in [
        "#### An operator like Vim's `d`",
        "#### Text objects, counts and registers",
    ] {
        let source = block_after(heading, 0);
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
        press(&mut app, "d d");
        assert_eq!(text(&app), "second line\nthird line\n");
        // One undo step covers the key and its after-each.
        press(&mut app, "u");
        assert_eq!(text(&app), "two three\nsecond line\nthird line\n");
        // The `a` from Normal leaves the submode, and after-each doesn't run.
        press(&mut app, "d a");
        assert_eq!(app.mode, Mode::Insert);
        assert_eq!(text(&app), "two three\nsecond line\nthird line\n");
    }
    // The other keys of Normal run `after-each` too.
    let mut app = app_with(
        &block_after("#### An operator like Vim's `d`", 0),
        "one two\n",
    );
    press(&mut app, "d w d u");
    assert_eq!(text(&app), "one wo\n");
}

#[test]
fn the_longer_operator_example_takes_objects_counts_and_registers() {
    let source = block_after("#### Text objects, counts and registers", 0);
    let words = "a b c d e f g h\n";
    for (keys, before, after) in [
        ("l d i w", "one two\n", " two\n"),
        ("3 d d", "1\n2\n3\n4\n", "4\n"),
        ("3 d 2 w", words, "g h\n"),
    ] {
        let mut app = app_with(&source, before);
        press(&mut app, keys);
        assert_eq!(text(&app), after, "{keys}");
    }
    let mut app = app_with(&source, "1\n2\n");
    press(&mut app, "\" a d d j \" a p");
    assert_eq!(text(&app).lines().filter(|line| *line == "1").count(), 1);
}

/// The text says which keys one mistake in `after-each` turns off.
#[test]
fn a_mistake_in_after_each_turns_off_the_keys_the_text_names() {
    let works = |source: &str, key: &str| bound(&app_with(source, LINES), key);
    let correct = "modes:\n  pending: {inherits: normal, after-each: [yank, {action: mode-enter, arg: normal}]}\nkeys:\n  bind:\n    normal:\n      F6: {action: mode-enter, arg: pending}\n      F9: yank\n    pending:\n      F7: move-right\n";
    assert_eq!(compile(correct), [""; 0]);
    assert!(works(correct, "F6") && works(correct, "F9"));

    // `select-line` can't run in Insert, which the step before it enters. The
    // keys of Normal work in the submode too, so they go with it.
    let broken = correct.replace("arg: normal}]", "arg: insert}, select-line]");
    assert!(
        compile(&broken)
            .iter()
            .any(|error| error.contains("after-each"))
    );
    for key in ["F6", "F9"] {
        assert!(!works(&broken, key), "{key}");
    }
    assert!(works(&broken, "w"), "the preset's keys stay");

    // A submode that doesn't inherit Normal loses only its own keys.
    let separate = broken.replace("{inherits: normal", "{inherits: common");
    assert!(works(&separate, "F6") && works(&separate, "F9"));
    let mut app = app_with(&separate, LINES);
    press(&mut app, "F6");
    assert_eq!(app.binding_mode_name().as_deref(), Some("pending"));
    assert!(!bound(&app, "F7"));

    // The same mistake in a mode of the preset takes out the changes to that
    // mode only.
    let preset = correct.replace(
        "modes:\n",
        "modes:\n  normal: {display-name: MINE, after-each: [{action: mode-enter, arg: insert}, select-line]}\n",
    );
    let errors = compile(&preset);
    assert!(
        errors.len() == 1 && errors[0].starts_with("modes.normal rejected: "),
        "{errors:?}"
    );
    assert!(works(&preset, "F6") && works(&preset, "F9") && works(&preset, "w"));
    let mut app = app_with(&preset, LINES);
    press(&mut app, "F6");
    assert!(bound(&app, "F7") && bound(&app, "w"));
    press(&mut app, "F7");
    assert_eq!(app.binding_mode_name().as_deref(), Some("normal"));

    // An unknown action takes every change to the modes with it.
    let unknown = correct.replace("[yank, {", "[does-not-exist, {");
    let errors = compile(&unknown);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("Runyte preset restored")),
        "{errors:?}"
    );
    assert!(works(&unknown, "F6") && works(&unknown, "F9") && works(&unknown, "w"));
    // The submode is left with the key bound in it, and stays active.
    let mut app = app_with(&unknown, LINES);
    press(&mut app, "F6");
    assert!(bound(&app, "F7") && !bound(&app, "w"));
    press(&mut app, "F7");
    assert_eq!(app.binding_mode_name().as_deref(), Some("pending"));

    // With the Vim preset, the submode goes as a whole, and the preset stays.
    let vim = "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F6: {action: mode-enter, arg: pending}\n      F9: yank\n    op-motions:\n      F8: move-right\nmodes:\n  pending: {inherits: operator-pending, after-each: [yank, {action: mode-enter, arg: insert}, select-line]}\n";
    for (source, expected) in [
        (vim.to_string(), "modes.pending rejected: "),
        (
            vim.replace("[yank, {", "[does-not-exist, {"),
            "mode graph rejected; Vim preset restored: ",
        ),
    ] {
        let errors = compile(&source);
        assert!(errors[0].starts_with(expected), "{errors:?}");
        let mut app = app_with(&source, LINES);
        assert_eq!(app.binding_mode_name().as_deref(), Some("vim-normal"));
        assert!(!bound(&app, "F6") && bound(&app, "F9") && bound(&app, "w"));
        press(&mut app, "d");
        assert!(bound(&app, "F8") && bound(&app, "e"), "{errors:?}");
    }
}

#[test]
fn the_complete_examples_do_what_their_comments_say() {
    let runyte = block_after("#### Runyte's keys with a few changes", 0);
    let mut app = app_with(&runyte, LINES);
    press(&mut app, "J");
    assert_eq!(text(&app), LINES, "J does nothing");
    press(&mut app, "F8 d");
    assert_eq!(text(&app), "second line\nthird line\n");

    let vim = block_after("#### Vim's keys with a few changes", 0);
    let mut app = app_with(&vim, "  one two\nsecond\n");
    press(&mut app, "g l");
    assert_eq!(app.active().selection.primary().head, 8);
    press(&mut app, "0 w d g l");
    assert_eq!(text(&app), "  \nsecond\n");
    press(&mut app, "j d x");
    assert_eq!(text(&app), "  \n", "d x deletes the line");
    assert!(bound(&app, "K") && bound(&app, "Ctrl-p"));

    let rust = |source: &str, keys: &str| {
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let path = root.path().join("lib.rs");
        std::fs::write(&path, "one();\ntwo();\n\nthree();\n").unwrap();
        let config: Config = serde_yaml::from_str(source).unwrap();
        let mut app = App::new(config, Some(path)).unwrap();
        press(&mut app, keys);
        (text(&app), app.binding_mode_name())
    };
    let normal = Some("vim-normal".to_string());
    for (keys, expected) in [
        ("g c c", "// one();\ntwo();\n\nthree();\n"),
        ("g c j", "// one();\n// two();\n\nthree();\n"),
        ("2 g c c", "// one();\n// two();\n\nthree();\n"),
        ("g c i p", "// one();\n// two();\n\nthree();\n"),
        ("g c Esc", "one();\ntwo();\n\nthree();\n"),
    ] {
        assert_eq!(
            rust(&vim, keys),
            (expected.to_string(), normal.clone()),
            "{keys}"
        );
    }
    // What the text says about the preset without these lines.
    let preset = "keys: {preset: vim, bind: {normal: {F6: yank}, select: {F7: yank}}}\n";
    let app = app_with(preset, LINES);
    let crate::keymap::Lookup::Exact(binding) =
        app.lookup_active_binding(&KeySequence::parse("g c").unwrap())
    else {
        panic!("g c is bound");
    };
    assert!(
        format!("{binding:?}").contains("WindowCenter"),
        "{binding:?}"
    );
    let mut app = app_with(preset, LINES);
    assert!(!bound(&app, "F6"));
    press(&mut app, "v");
    assert!(!bound(&app, "F7"));
}

/// `docs/keymaps/runyte.yaml` shows the preset as ordinary configuration. The
/// preset's own file also has fields a configuration can't use.
#[test]
fn the_readable_runyte_keymap_matches_the_preset_and_loads() {
    use serde_yaml::Value;
    const READABLE: &str = include_str!("../../../docs/keymaps/runyte.yaml");
    assert_eq!(compile(READABLE), [""; 0]);

    let preset: Value = serde_yaml::from_str(crate::keymap::presets::RUNYTE).unwrap();
    let readable: Value = serde_yaml::from_str(READABLE).unwrap();
    for section in ["buffer-types", "modes"] {
        assert_eq!(preset[section], readable[section], "{section}");
    }
    let internal = ["target", "role", "alias", "alias-modes", "platforms"];
    // A configuration can't bind these, so the readable file has them as
    // comments.
    let fixed = [
        ("modal-keys", "Tab"),
        ("git-merge-input", "Left"),
        ("git-merge-input", "Right"),
    ];
    for (mode, keys) in preset["keys"]["bind"].as_mapping().unwrap() {
        let shown = readable["keys"]["bind"][mode].as_mapping().unwrap();
        let mut count = 0;
        for (key, binding) in keys.as_mapping().unwrap() {
            // One comment stands for these in the readable file.
            if mode == "list"
                && let Some((_, last)) = key.as_str().unwrap().rsplit_once('-')
                && let Some(plain) = keys.get(last)
                && ["Enter", "Tab", "Backspace"].contains(&last)
            {
                let runs = |binding: &Value| match binding.get("steps") {
                    Some(steps) => steps.clone(),
                    None => Value::Sequence(vec![binding.clone()]),
                };
                assert_eq!(runs(binding), runs(plain), "{key:?}");
                continue;
            }
            if key
                .as_str()
                .is_some_and(|key| fixed.contains(&(mode.as_str().unwrap(), key)))
            {
                continue;
            }
            let mut expected = binding.clone();
            if let Value::Mapping(record) = &mut expected {
                if record.contains_key("availability") {
                    continue;
                }
                record.retain(|name, _| !internal.contains(&name.as_str().unwrap()));
                if record.len() == 1
                    && let Some(steps) = record.get("steps").cloned()
                {
                    expected = match steps.as_sequence().map(Vec::as_slice) {
                        Some([only]) => only.clone(),
                        _ => steps,
                    };
                }
            }
            count += 1;
            assert_eq!(shown.get(key), Some(&expected), "{mode:?} {key:?}");
        }
        assert_eq!(shown.len(), count, "{mode:?} has keys the preset lacks");
    }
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

/// The excerpts in "How a preset is put together" are what the preset says.
#[test]
fn the_vim_excerpts_match_the_preset() {
    use serde_yaml::Value;
    let preset: Value = serde_yaml::from_str(crate::keymap::presets::VIM).unwrap();
    let excerpt = |index| -> Value {
        serde_yaml::from_str(&block_after("#### How a preset is put together", index)).unwrap()
    };
    let text = &excerpt(0)["buffer-types"]["text"];
    assert_eq!(text, &preset["buffer-types"]["text"]);
    for index in [1, 3] {
        for (mode, keys) in excerpt(index)["keys"]["bind"].as_mapping().unwrap() {
            for (key, binding) in keys.as_mapping().unwrap() {
                assert_eq!(binding, &preset["keys"]["bind"][mode][key], "{key:?}");
            }
        }
    }
    let modes = &excerpt(2)["modes"];
    for (mode, property) in [
        ("operator-pending", "use-bindings"),
        ("operator-pending", "motions"),
        ("operator-pending", "leave-on-failure"),
        ("delete-pending", "inherits"),
        ("delete-pending", "display-name"),
    ] {
        assert_eq!(modes[mode][property], preset["modes"][mode][property]);
    }
}

/// The two files in "Presets of your own", saved where their first lines say.
#[test]
fn the_preset_example_loads_from_its_file() {
    let directory = crate::test_support::OwnedTempDir::new().unwrap();
    fs::create_dir(directory.path().join("presets.d")).unwrap();
    for nth in 0..2 {
        let block = block_after("### Presets of your own", nth);
        let name = block.lines().next().unwrap().strip_prefix("# ").unwrap();
        fs::write(directory.path().join(name), &block).unwrap();
    }
    let (config, _) = Config::load(Some(&directory.path().join("config.yaml"))).unwrap();
    let app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    for (key, action) in [("n", "move-down"), ("e", "move-up"), ("i", "move-right")] {
        match app.lookup_active_binding(&KeySequence::parse(key).unwrap()) {
            crate::keymap::Lookup::Exact(binding) => assert_eq!(binding.target.name(), action),
            other => panic!("{key}: {other:?}"),
        }
    }
}

#[test]
fn the_git_list_example_does_what_the_text_says() {
    use super::own_presets::runs;
    const LISTS: [&str; 9] = [
        "git-status",
        "git-branches",
        "git-worktrees",
        "git-log",
        "git-network",
        "git-blame",
        "git-stash",
        "git-comparison",
        "git-conflicts",
    ];
    let example = block_after("#### Keys for all the Git lists", 0);
    for (preset, log_select) in [("runyte", "git-log-next-page"), ("vim", "move-down")] {
        let source = example.replacen("keys:\n", &format!("keys:\n  preset: {preset}\n"), 1);
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(&source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors, [""; 0]);
        let runs = |mode: &str, key: &str| runs(&compiled.keymap, mode, key);
        for list in LISTS {
            let select = format!("{list}-select");
            let (normal_j, select_j) = match list {
                "git-log" => ("git-log-next-page", log_select),
                _ => ("move-down", "move-down"),
            };
            assert_eq!(runs(list, "Alt-j").as_deref(), Some(normal_j), "{list}");
            assert_eq!(runs(&select, "Alt-j").as_deref(), Some(select_j), "{list}");
            for mode in [list, &select] {
                assert_eq!(runs(mode, "Alt-k").as_deref(), Some("move-up"), "{mode}");
            }
            // Only the stash list has no Enter, and in the Vim preset Visual
            // has none in any of them.
            let enter = list != "git-stash";
            assert_eq!(runs(list, "Enter").is_some(), enter, "{preset} {list}");
            assert_eq!(
                runs(&select, "Enter").is_some(),
                enter && preset == "runyte",
                "{preset} {select}"
            );
        }
    }
}

/// The examples in "More about some actions" of the action reference.
#[test]
fn the_action_details_do_what_the_text_says() {
    let mut wrong = Vec::new();
    for (before, keys, after) in [
        ("one\ntwo\n", "Ctrl-v j I # Space Esc", "# one\n# two\n"),
        ("port = 8080\n", "Ctrl-a", "port = 8081\n"),
        ("x = 3\n", "5 Ctrl-x", "x = -2\n"),
        ("007\n", "Ctrl-a", "008\n"),
        ("0xff\n", "Ctrl-a", "0x100\n"),
        ("0\n0\n0\n", "V 2 j g Ctrl-a", "1\n2\n3\n"),
        ("one\n", "3 i - Esc", "---one\n"),
        ("one\n", "3 i - Esc u", "one\n"),
        ("one\n", "4 r x", "one\n"),
        ("one\ntwo\nthree\n", "2 J", "one two\nthree\n"),
        ("one\ntwo\n", "2 $ x", "one\ntw\n"),
        ("<a><b>x</b></a>\n", "4 l d i t", "<a><b></b></a>\n"),
        ("<a><b>x</b></a>\n", "6 l 2 d i t", "<a></a>\n"),
        ("<a><b>xy</b></a>\n", "6 l v i t i t d", "<a></a>\n"),
        // Keys on a rectangle.
        ("one\nx\ntwo\n", "2 l Ctrl-v 2 j I - Esc", "on-e\nx\ntw-o\n"),
        (
            "one\nx\ntwo\n",
            "2 l Ctrl-v 2 j A - Esc",
            "one-\nx  -\ntwo-\n",
        ),
        ("one\ntwo\n", "Ctrl-v j I - Enter Esc", "-\none\ntwo\n"),
        ("ab\ncd\n", "y l Ctrl-v j l p", "a\na\n"),
        ("ab\ncd\n", "y y Ctrl-v j d", "b\nd\n"),
        ("ab\ncd\n", "y y Ctrl-v j p", "b\nd\nab\n"),
        (
            "one\nx\ntwo\n",
            "2 l Ctrl-v 2 j $ A - Esc",
            "one-\nx-\ntwo-\n",
        ),
        ("2026-12-13\n", "5 l Ctrl-a", "2026-11-13\n"),
        ("<a></a>\n", "d i t", "</a>\n"),
        ("f(\n)\n", "J", "f()\n"),
        ("a (b) c\n", "% x", "a (b c\n"),
        // Whole lines only when the delete covers several.
        ("one\ntwo\n", "d w", "\ntwo\n"),
        ("one\ntwo\nthree\n", "2 d w", "three\n"),
        ("one two\nthree\n", "w y w P", "one twotwo\nthree\n"),
    ] {
        let mut app = app_with("keys: {preset: vim}\n", before);
        app.prepare_view(super::prompt_continuation::preview_geometry());
        press(&mut app, keys);
        if text(&app) != after {
            wrong.push((before, keys, after, text(&app)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
