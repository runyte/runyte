// SPDX-License-Identifier: MPL-2.0
//! The configurations shown in the key binding chapters load, and do
//! what the text around them says.
use super::*;
use crate::{config::Config, input::InputEvent, keymap::KeySequence};

/// The chapters about key bindings, one after the other as in the guide.
static CHAPTER: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    [
        include_str!("../../../docs/user-guide/custom-key-bindings.md"),
        include_str!("../../../docs/user-guide/key-binding-basics.md"),
        include_str!("../../../docs/user-guide/key-binding-syntax.md"),
        include_str!("../../../docs/user-guide/key-binding-advanced.md"),
        include_str!("../../../docs/user-guide/key-binding-reference.md"),
    ]
    .concat()
});

/// The outline in "The whole structure", with words in capitals to replace.
fn is_outline(text: &str) -> bool {
    text.contains("TABLE:")
}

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

/// The advice a whole configuration gets: reports that keep what it wrote.
fn advice(source: &str) -> Vec<String> {
    let config: Config = serde_yaml::from_str(source).unwrap();
    crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
        .advice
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
/// A `macros.d` file also starts with `keys`, but its keys are a string. A
/// block that starts with an old member, `modes` or `tables`, counts too, so
/// that one left in these pages fails.
fn is_configuration(text: &str) -> bool {
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let macro_file = serde_yaml::from_str::<serde_yaml::Value>(text)
        .is_ok_and(|value| value.get("keys").is_some_and(serde_yaml::Value::is_string));
    !macro_file
        && [
            "keys:",
            "key-tables:",
            "buffer-types:",
            "pointer:",
            "modes:",
            "tables:",
        ]
        .iter()
        .any(|top| first.starts_with(top))
}

#[test]
fn chapter_configurations_load_and_the_error_examples_fail() {
    let blocks = yaml_blocks();
    let configurations: Vec<_> = blocks
        .iter()
        .filter(|(_, text)| is_configuration(text) && !is_outline(text))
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
            // Not read, and only noted: the member is `key-tables`.
            assert!(
                !text.lines().any(|line| line.starts_with("tables:")),
                "line {line}: {text}"
            );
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
fn the_steps_example_moves_the_git_status_and_adds_a_key() {
    let source = block_after("#### From the preset to your keys", 0);
    let app = app_with(&source, LINES);
    assert!(bound(&app, "Ctrl-x g g"));
    assert!(bound(&app, "Ctrl-p"));
    for old in ["Space g g", "Ctrl-x G g"] {
        assert!(!bound(&app, old), "{old}");
    }
}

#[test]
fn a_mode_for_typing_markdown_leaves_other_text_alone() {
    let source = block_after("#### A key only while you type Markdown", 0);
    for (markdown, mode, expected) in [
        (true, "markdown-insert", "x**y\nz"),
        (false, "text-insert", "xy\nz"),
    ] {
        let mut config: Config = serde_yaml::from_str(&source).unwrap();
        config.editor.scratch_markdown = markdown;
        let mut app = App::new(config, None).unwrap();
        assert!(app.key_configuration_errors().is_empty());
        press(&mut app, "i x Alt-b y Enter z");
        assert_eq!(app.binding_mode_name().as_deref(), Some(mode));
        assert_eq!(text(&app), expected);
    }
}

#[test]
fn moving_in_markdown_can_leave_the_selection_alone() {
    let source = block_after("#### Another Normal mode for one buffer type", 1);
    let config: Config = serde_yaml::from_str(&source).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.insert_text("one two");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "w d");
    assert_eq!(text(&app), "one wo");
}

#[test]
fn the_three_visual_modes_share_the_keys_of_visual() {
    let source = "keys: {preset: vim}\nkey-tables: {text-select: {bind: {F7: yank}}, visual-line: {bind: {F8: yank}}}\n";
    for (key, mode, label) in [
        ("v", "text-select", "VISUAL"),
        ("V", "visual-line", "V-LINE"),
        ("Ctrl-v", "visual-block", "V-BLOCK"),
    ] {
        let row = format!("| `select` | `{mode}` | `{label}` |");
        assert!(CHAPTER.contains(&row), "{row}");
        let mut app = app_with(source, LINES);
        press(&mut app, key);
        assert_eq!(app.binding_mode_name().as_deref(), Some(mode));
        let graph = app.keymap.mode_graph().unwrap();
        assert_eq!(
            graph.get(graph.id(mode).unwrap()).unwrap().display_name(),
            label
        );
        assert!(bound(&app, "F7"), "{mode}");
        assert_eq!(bound(&app, "F8"), mode == "visual-line", "{mode}");
    }
}

/// The two diagrams of "How it works" and the text between them.
#[test]
fn the_vim_modes_have_the_roles_and_parents_the_diagram_shows() {
    use crate::keymap::mode_graph::EditingRole::{self, Insert, Normal, Replace, Select};
    use serde_yaml::Value;
    let preset: Value = serde_yaml::from_str(crate::keymap::presets::VIM).unwrap();
    let excerpt: Value = serde_yaml::from_str(&block_after("#### What a role is for", 0)).unwrap();
    assert_eq!(
        excerpt["buffer-types"]["text"],
        preset["buffer-types"]["text"]
    );

    let source = block_after("#### What happens when you press a key", 0);
    let app = app_with(&source, LINES);
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    assert!(bound(&app, "F9"));
    assert!(!bound(&app_with("keys: {preset: vim}", LINES), "F9"));
    let graph = app.keymap.mode_graph().unwrap();
    let parents = |mode: &str| -> Vec<String> {
        graph
            .chain(graph.id(mode).unwrap())
            .skip(1)
            .map(|id| graph.get(id).unwrap().name().to_owned())
            .collect()
    };
    for (mode, role, starts, inherits) in [
        (
            "text-normal",
            Normal,
            true,
            "vim-normal vim-nav modal common",
        ),
        ("text-select", Select, true, "visual vim-nav modal common"),
        (
            "visual-line",
            Select,
            false,
            "text-select visual vim-nav modal common",
        ),
        (
            "visual-block",
            Select,
            false,
            "text-select visual vim-nav modal common",
        ),
        ("text-insert", Insert, true, "text-typing typing common"),
        ("text-replace", Replace, true, "text-typing typing common"),
    ] {
        let id = graph.id(mode).unwrap();
        assert_eq!(graph.editing_role("text", id), Some(role), "{mode}");
        let started: Option<EditingRole> = EditingRole::ALL
            .into_iter()
            .find(|role| graph.role_mode("text", *role) == Some(id));
        assert_eq!(started, starts.then_some(role), "{mode}");
        // The diagram leaves out the two modes between visual and vim-nav.
        let found: Vec<_> = parents(mode)
            .into_iter()
            .filter(|name| !name.starts_with("vim-visual-"))
            .collect();
        assert_eq!(found.join(" "), inherits, "{mode}");
    }
}

/// The example in "What a role is for": the editor asks for Select, and
/// the buffer type says which mode that is.
#[test]
fn selecting_with_the_mouse_enters_the_select_mode_of_the_buffer() {
    use crate::input::{Modifiers, PointerButton, PointerEvent, PointerEventKind};
    let project = crate::test_support::OwnedTempDir::new().unwrap();
    fs::write(project.path().join("one-long-name.txt"), LINES).unwrap();
    let file = project.path().join("one-long-name.txt");
    for (preset, path, mode) in [
        ("runyte", file.as_path(), "text-select"),
        ("vim", file.as_path(), "text-select"),
        ("runyte", project.path(), "directory-select"),
        ("vim", project.path(), "directory-select"),
    ] {
        let config: Config = serde_yaml::from_str(&format!("keys: {{preset: {preset}}}")).unwrap();
        let mut app = App::new(config, Some(path.to_path_buf())).unwrap();
        for (kind, cell) in [
            (PointerEventKind::Down(PointerButton::Left), 1),
            (PointerEventKind::Drag(PointerButton::Left), 5),
            (PointerEventKind::Up(PointerButton::Left), 5),
        ] {
            let screen = Rect {
                width: 60,
                height: 10,
                ..Rect::default()
            };
            let view = app.prepare_view(FrameGeometry {
                screen,
                editor: Rect {
                    height: 8,
                    ..screen
                },
                status: Rect::default(),
                message: Rect::default(),
            });
            let body = view.pane(app.active_pane).unwrap().body;
            app.handle_pointer(
                PointerEvent {
                    kind,
                    column: body.x + cell,
                    row: body.y,
                    modifiers: Modifiers::NONE,
                },
                &view,
            )
            .unwrap();
        }
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some(mode),
            "{preset} {}",
            path.display()
        );
    }
}

#[test]
fn the_syntax_outline_loads_with_its_capitals_replaced() {
    let outline = block_after("#### The whole structure", 0);
    let mut source = String::new();
    let mut parent = "";
    for line in outline.lines() {
        if let Some(name) = line.strip_suffix(':') {
            parent = name.trim();
        }
        // The first words on a line are names, the ones after the colon values.
        let (left, right) = line.split_once(':').unwrap_or((line, ""));
        let left = left
            .replace("CONTROL-ACTION", "next")
            .replace("CONTROL", "completion")
            .replace("GESTURE", "MiddleClick")
            .replace("REGION", "text")
            .replace("BUFFER-TYPE", "text")
            .replace("MACRO", "greeting")
            .replace("TABLE", "my-mode")
            .replace("VARIABLE", "Leader")
            .replace("KEYS", "F6");
        let right = right
            .replace("CONTROL-ACTION", "next")
            .replace("PRESET", "runyte")
            .replace(
                "KEYS",
                if parent == "variables" {
                    "Ctrl-x"
                } else {
                    "Leader G"
                },
            )
            .replace("the keys to press", "xd")
            .replace("MOUSE-ACTION", "copy")
            .replace("BINDING", "select-line")
            .replace("ACTION", "select-line")
            .replace("TEXT", "MINE")
            .replace("KEY", "Ctrl-j");
        // A role under `buffer-types` starts in the text buffer type's mode.
        let mode = match left.trim() {
            "inherits" => "text-normal".to_owned(),
            "use-bindings" => "typing".to_owned(),
            role => format!("text-{role}"),
        };
        let right = right.replace("TABLE", &mode).replace("MODE", &mode);
        source.push_str(&left);
        if line.contains(':') {
            source.push(':');
        }
        source.push_str(&right);
        source.push('\n');
    }
    assert!(
        !source.chars().collect::<Vec<_>>().windows(4).any(|word| {
            word.iter().all(char::is_ascii_uppercase) && word != ['M', 'I', 'N', 'E']
        }),
        "{source}"
    );
    let errors = compile(&source);
    assert!(errors.is_empty(), "{errors:?}\n{source}");
}

#[test]
fn the_syntax_page_names_what_a_binding_can_be() {
    let start = CHAPTER.find("#### What a key can do").unwrap();
    let forms: Vec<_> = CHAPTER[start..]
        .lines()
        .skip_while(|line| !line.starts_with("| --- |"))
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.split('`').nth(1).unwrap())
        .collect();
    assert_eq!(forms.len(), 10);
    for form in forms {
        let binding = form
            .replace(
                "{ action: ACTION, arg: TEXT }",
                "{ action: pipe, arg: sort }",
            )
            .replace("ACTION", "select-line")
            .replace("TEXT", "Save")
            .replace("CONDITION", "{ mode: select }")
            .replace("MACRO", "greeting");
        // A menu has keys under its prefix.
        let under = if form.starts_with("{ menu") {
            ", F6 a: save"
        } else {
            ""
        };
        // A condition is read in the overlay lists only.
        let (table, binding) = if form.contains("when:") {
            ("list", binding.replace("select-line", "list-next"))
        } else {
            ("text-normal", binding)
        };
        let errors = compile(&format!(
            "keys: {{macros: {{greeting: xd}}}}\nkey-tables: {{{table}: {{bind: {{F6: {binding}{under}}}}}}}"
        ));
        assert!(errors.is_empty(), "{form}: {errors:?}");
    }
    for wrong in [
        "keys: {binds: {normal: {F6: save}}}",
        "key-tables: {text-normal: {bind: {F6: [save, {macro-keys: xd}]}}}",
        "key-tables: {text-normal: {bind: {F6: {action: goto-line, arg: 3}}}}",
        "key-tables: {text-normal: {bind: {F6: {action: pipe}}}}",
        "key-tables: {text-normal: {bind: {F6: {action: save, args: x}}}}",
        "key-tables: {text-normal: {inherit: common}}",
        "buffer-types: {my-type: text-normal}",
    ] {
        assert!(!compile(wrong).is_empty(), "{wrong}");
    }
    assert!(compile("key-tables: {text-normal: {bind: {F6: write}}}").is_empty());
    // The page warns that a misspelled mode is not reported.
    assert!(compile("key-tables: {nromal: {bind: {F6: save}}}").is_empty());
}

/// The table at the start of the chapter: one example each of `bind`, a
/// variable and a macro.
#[test]
fn the_three_ways_to_change_a_key_do_what_the_table_says() {
    let source = block_after("#### bind, a variable or a macro?", 0);
    assert!(compile(&source).is_empty());
    let mut app = app_with(&source, LINES);
    for (key, works) in [("Ctrl-x g g", true), ("Space g g", false), ("Alt-j", true)] {
        assert_eq!(bound(&app, key), works, "{key}");
    }
    press(&mut app, "F7");
    assert_eq!(text(&app), LINES.split_once('\n').unwrap().1);
}

#[test]
fn the_word_by_word_example_deletes_the_line() {
    let source = block_after("#### An example, word by word", 0);
    let mut app = app_with(&source, LINES);
    press(&mut app, "F8 d");
    assert_eq!(text(&app), LINES.split_once('\n').unwrap().1);
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}

#[test]
fn the_configured_macros_press_their_keys() {
    let source = block_after("### Macros", 1);
    let mut app = app_with(&source, "");
    press(&mut app, "F6");
    assert_eq!(text(&app), "hello");

    let file: serde_yaml::Value =
        serde_yaml::from_str(&block_after("#### A file for each macro", 0)).unwrap();
    let keys = file["keys"].as_str().unwrap();
    let source = format!("key-tables: {{text-normal: {{bind: {{F6: {{macro-keys: {keys:?}}}}}}}}}");
    let mut app = app_with(&source, "one\ntwo\n");
    press(&mut app, "F6 F6");
    assert_eq!(text(&app), "one;\ntwo;\n");
}

/// The limits named in "Leaders". When one of them goes away,
/// the page has to say so.
#[test]
fn the_special_prefixes_have_the_limits_the_text_names() {
    use crate::keymap::terminal_input::Route;

    // The leader alone hides its menu like any key, and that is said.
    let source = "key-tables: {text-normal: {bind: {Space: save}}}";
    assert!(compile(source).is_empty(), "{:?}", compile(source));
    assert_eq!(advice(source).len(), 1, "{:?}", advice(source));
    assert!(
        compile(
            "keys: {variables: {Leader: F2}}\nkey-tables: {text-normal: {bind: {Space: save}}}"
        )
        .is_empty()
    );
    assert!(!compile("keys: {variables: {Leader: g l}}").is_empty());
    assert!(!compile("keys: {variables: {Window: Space}}").is_empty());
    // Z has no variable: a name of one's own for it moves nothing and is
    // reported as unused.
    assert!(!advice("keys: {variables: {Sticky: F5}}").is_empty());
    // A misspelled leader is reported and the leader stays.
    let app = app_with("keys: {variables: {Leadr: Ctrl-x}}", "");
    assert_eq!(
        app.keymap.variables().single_key("Leader").unwrap(),
        KeySequence::parse("Space").unwrap().as_slice()[0]
    );

    let reaches_the_program = |keys: &str| {
        let app = app_with(&format!("keys: {keys}"), "");
        let key = KeySequence::parse("Ctrl-w").unwrap().as_slice()[0];
        app.keymap.terminal_input_route(key, false) == Route::Child
    };
    assert!(!reaches_the_program("{}"));
    assert!(!reaches_the_program(
        "{}\nkey-tables: {typing: {bind: {Ctrl-w: null}}, terminal-insert: {bind: {Ctrl-w: null}}}"
    ));
    assert!(reaches_the_program("{variables: {Window: F2}}"));

    let mut app = app_with("key-tables: {typing: {bind: {F5 a: save}}}", "");
    press(&mut app, "i");
    // Any prefix in a typing table opens the hints, not only the window key.
    for (key, hints) in [("F5", true), ("Ctrl-w", true), ("F6", false)] {
        let key = KeySequence::parse(key).unwrap().as_slice()[0];
        assert_eq!(app.key_hint_mode_for_key(key).is_some(), hints);
    }

    let lines = "line\n".repeat(80);
    for (keys, press_keys, active) in [
        ("{}", "Z j j", true),
        (
            "{}\nkey-tables: {text-normal: {bind: {Z x: view-scroll-down}}}",
            "Z x",
            false,
        ),
        (
            "{}\nkey-tables: {text-normal: {bind: {Z j: view-scroll-down}}}",
            "Z j",
            false,
        ),
    ] {
        let mut app = app_with(&format!("keys: {keys}"), &lines);
        press(&mut app, press_keys);
        assert_eq!(!app.grammar.pending_sequence().is_empty(), active, "{keys}");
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
fn a_mode_can_stay_active_like_z() {
    let source = block_after("#### The Z prefix", 0);
    for leave in ["Esc", "x"] {
        let mut app = app_with(&source, &"line\n".repeat(80));
        press(&mut app, "F5 j j k");
        assert_eq!(app.binding_mode_name().as_deref(), Some("scrolling"));
        press(&mut app, leave);
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    }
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
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
        press(&mut app, "d Esc");
        assert_eq!(text(&app), "two three\nsecond line\nthird line\n");
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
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
    let correct = "key-tables:\n  text-normal:\n    bind:\n      F6: {action: mode-enter, arg: pending}\n      F9: yank\n  pending:\n    inherits: text-normal\n    after-each: [yank, {action: mode-enter, arg: normal}]\n    bind:\n      F7: move-right\n";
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
    let separate = broken.replace("inherits: text-normal", "inherits: common");
    assert!(works(&separate, "F6") && works(&separate, "F9"));
    let mut app = app_with(&separate, LINES);
    press(&mut app, "F6");
    assert_eq!(app.binding_mode_name().as_deref(), Some("pending"));
    assert!(!bound(&app, "F7"));

    // The same mistake in a mode of the preset takes out the changes to that
    // mode only.
    let preset = correct.replace(
        "  text-normal:\n",
        "  text-normal:\n    display-name: MINE\n    after-each: [{action: mode-enter, arg: insert}, select-line]\n",
    );
    let errors = compile(&preset);
    assert!(
        errors.len() == 1 && errors[0].starts_with("key-tables.text-normal rejected: "),
        "{errors:?}"
    );
    assert!(works(&preset, "F6") && works(&preset, "F9") && works(&preset, "w"));
    let mut app = app_with(&preset, LINES);
    press(&mut app, "F6");
    assert!(bound(&app, "F7") && bound(&app, "w"));
    press(&mut app, "F7");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));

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
    let vim = "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      F6: {action: mode-enter, arg: pending}\n      F9: yank\n  op-motions:\n    bind:\n      F8: move-right\n  pending: {inherits: operator-pending, after-each: [yank, {action: mode-enter, arg: insert}, select-line]}\n";
    for (source, expected) in [
        (vim.to_string(), "key-tables.pending rejected: "),
        (
            vim.replace("[yank, {", "[does-not-exist, {"),
            "table properties rejected; Vim preset restored: ",
        ),
    ] {
        let errors = compile(&source);
        assert!(errors[0].starts_with(expected), "{errors:?}");
        let mut app = app_with(&source, LINES);
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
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
    let normal = Some("text-normal".to_string());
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
    let preset = "keys: {preset: vim}\nkey-tables: {text-normal: {bind: {F6: yank}}, text-select: {bind: {F7: yank}}}\n";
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
    // A key in `text-normal` or `text-select` works in text with this preset
    // too, and in Visual line mode as well.
    let mut app = app_with(preset, LINES);
    assert!(bound(&app, "F6"));
    press(&mut app, "v");
    assert!(bound(&app, "F7"));
    press(&mut app, "Esc V");
    assert_eq!(app.binding_mode_name().as_deref(), Some("visual-line"));
    assert!(bound(&app, "F7") && !bound(&app, "F6"));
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
    assert_eq!(preset["buffer-types"], readable["buffer-types"]);
    // The same tables, with the same properties.
    let properties = |document: &Value| -> Vec<(Value, Value)> {
        document["key-tables"]
            .as_mapping()
            .unwrap()
            .iter()
            .map(|(name, table)| {
                let mut table = table.as_mapping().cloned().unwrap_or_default();
                table.remove("bind");
                (name.clone(), Value::Mapping(table))
            })
            .collect()
    };
    let (mut expected, mut shown) = (properties(&preset), properties(&readable));
    expected.sort_by_key(|(name, _)| name.as_str().unwrap().to_owned());
    shown.sort_by_key(|(name, _)| name.as_str().unwrap().to_owned());
    assert_eq!(expected, shown);
    // A menu's capability is the preset's too.
    let internal = [
        "target",
        "role",
        "alias",
        "alias-modes",
        "platforms",
        "capability",
    ];
    // A configuration can't bind these, so the readable file has them as
    // comments.
    let fixed = [
        ("modal", "Tab"),
        ("git-merge-input-normal", "Left"),
        ("git-merge-input-normal", "Right"),
    ];
    for (mode, table) in preset["key-tables"].as_mapping().unwrap() {
        let Some(keys) = table.get("bind") else {
            assert!(
                readable["key-tables"][mode].get("bind").is_none(),
                "{mode:?}"
            );
            continue;
        };
        let shown = readable["key-tables"][mode]["bind"].as_mapping().unwrap();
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

/// "Action sequences", from the first list to undo.
#[test]
fn the_action_sequences_do_what_the_text_says() {
    let start = |source: &str, before: &str| app_with(source, before);

    let source = block_after("#### Arguments instead of prompts", 0);
    let mut app = start(&source, "key: value\n");
    press(&mut app, "F6");
    assert_eq!(app.active().selection.primary().head, "key:".len());
    let mut app = start(&source, "a\nFIXME b\n");
    press(&mut app, "F7");
    assert_eq!(app.registers[&'"'].text, "FIXME");
    let mut app = start(&source, "(one)\n");
    press(&mut app, "l F8");
    assert_eq!(text(&app), "[one]\n");

    let source = block_after("#### Steps after a prompt", 0);
    for (keys, after) in [
        ("F6 t w o Enter", "one \n\n"),
        ("F6 t w o Esc", "one two\ntwo\n"),
        ("F6 n o n e Enter", "one two\ntwo\n"),
    ] {
        let mut app = start(&source, "one two\ntwo\n");
        press(&mut app, keys);
        assert_eq!(text(&app), after, "{keys}");
    }

    // `pipe` has to come last, also with an argument. Renaming a terminal does not.
    for last in [
        "save",
        "goto-definition",
        "repeat-last-change",
        "macro-replay",
        "goto-word",
    ] {
        let source = format!("key-tables: {{text-normal: {{bind: {{F6: [{last}, move-right]}}}}}}");
        assert!(!compile(&source).is_empty(), "{last}");
    }
    for works in [
        "[pane-focus-right, move-left]",
        "[show-help, move-file-end]",
    ] {
        let source = format!("key-tables: {{text-normal: {{bind: {{F6: {works}}}}}}}");
        assert!(compile(&source).is_empty(), "{works}");
    }
    let list = |first: &str| {
        compile(&format!(
            "key-tables: {{terminal-normal: {{bind: {{F6: [{{action: {first}}}, pane-focus-right]}}}}}}"
        ))
    };
    assert!(
        !compile("key-tables: {text-normal: {bind: {F6: [{action: pipe, arg: sort}, yank]}}}")
            .is_empty()
    );
    assert!(!list("terminal-rename").is_empty());
    assert!(list("terminal-rename, arg: build").is_empty());

    let source = "key-tables: {text-normal: {bind: {F6: [yank, move-right, move-right], \
                  F7: [delete-selection, {action: mode-enter, arg: insert}], \
                  F8: [select-inside-parentheses, move-right], F9: select-all}}}";
    for (keys, offset) in [("F6", 2), ("3 F6", 4), ("F8", 0)] {
        let mut app = start(source, "abcdefgh\n");
        press(&mut app, keys);
        assert_eq!(app.active().selection.primary().head, offset, "{keys}");
    }
    let mut app = start(source, "one two\n");
    press(&mut app, "w F7 x y Esc");
    assert_eq!(text(&app), "xytwo\n");
    press(&mut app, "u");
    assert_eq!(text(&app), "one two\n");
    press(&mut app, "F9");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn the_step_options_do_what_the_text_says() {
    let source = block_after("### Options for one step", 0);
    let mut app = app_with(&source, "abcdefghij\n");
    press(&mut app, "5 F6");
    assert_eq!(app.registers[&'a'].text, "abc");
    let range = app.active().selection.primary();
    assert_eq!((range.anchor, range.head), (7, 7));
}

/// The new line in "Mode entry and conditional programs", and "One key with two
/// jobs", bound in Normal alone.
#[test]
fn one_key_copies_the_selection_or_the_whole_buffer() {
    let mut app = app_with(
        &block_after("### Mode entry and conditional programs", 0),
        "one\n",
    );
    press(&mut app, "F6 x");
    assert_eq!(text(&app), "\nxone\n");

    let source = block_after("#### One key with two jobs", 0);
    for (keys, copied) in [
        ("F7", LINES),
        ("v l F7", "on"),
        ("w F7", "one "),
        ("x F7", "one two three\n"),
    ] {
        let mut app = app_with(&source, LINES);
        press(&mut app, keys);
        assert_eq!(app.registers[&'"'].text, copied, "{keys}");
    }
}

/// The table in "How null and inheritance combine".
#[test]
fn a_binding_and_null_hide_what_the_table_says() {
    for (written, prefix, log) in [
        ("null", true, true),
        ("save", false, false),
        // The last row writes `Space g l`.
        ("", true, false),
    ] {
        let binding = if written.is_empty() {
            "Space g l: null".to_owned()
        } else {
            format!("Space g: {written}")
        };
        let source = format!("key-tables: {{text-normal: {{bind: {{{binding}}}}}}}");
        // A key that hides a menu is kept, and said.
        let errors = compile(&source);
        assert!(errors.is_empty(), "{binding}: {errors:?}");
        let said = advice(&source);
        assert_eq!(
            said.len(),
            usize::from(written == "save"),
            "{binding}: {said:?}"
        );
        assert!(
            said.iter()
                .all(|line| line.ends_with(" (Git) of table modal is hidden in this table")),
            "{binding}: {said:?}"
        );
        let app = app_with(&source, LINES);
        assert_eq!(bound(&app, "Space g g"), prefix, "{binding}");
        assert_eq!(bound(&app, "Space g l"), log, "{binding}");
    }
}

/// The last row of the table in "Temporary modes", the sentence below it, and
/// what ends `temporary: command`.
#[test]
fn a_temporary_mode_ends_as_the_text_says() {
    let source = "key-tables: {text-normal: {bind: {F6: {if: {mode: select}, then: [delete-selection], else: []}}}, \
                  text-insert: {bind: {Ctrl-o: {action: mode-enter, arg: normal, temporary: command}}}}";
    let mut app = app_with(source, LINES);
    press(&mut app, "x F6");
    assert_eq!(text(&app), LINES, "the temporary Select is not seen");
    press(&mut app, "v l F6");
    assert_ne!(text(&app), LINES);

    for failing in ["F11", "m i ("] {
        let mut app = app_with(source, LINES);
        press(&mut app, &format!("i Ctrl-o {failing}"));
        assert_eq!(app.mode, Mode::Insert, "{failing}");
    }
}

/// "Sharing binding tables": the mode itself, what it borrows from left to
/// right, and then its parent. A borrowed `null` counts.
#[test]
fn borrowed_tables_are_searched_in_the_order_the_text_gives() {
    let source = "key-tables: {text-normal: {use-bindings: [a, b], bind: {F5: save}}, \
                  a: {inherits: c, bind: {F5: undo, F6: undo, F7: null}}, \
                  b: {bind: {F6: redo, F7: redo, F8: redo}}, c: {bind: {F9: redo}}, \
                  modal: {bind: {F7: yank, F8: yank, F10: yank}}}";
    assert!(compile(source).is_empty());
    let app = app_with(source, "");
    for (key, action) in [
        ("F5", Some("save")),
        ("F6", Some("undo")),
        ("F7", None),
        ("F8", Some("redo")),
        ("F9", None),
        ("F10", Some("yank")),
    ] {
        let found = match app.lookup_active_binding(&KeySequence::parse(key).unwrap()) {
            crate::keymap::Lookup::Exact(binding) => Some(binding.target.name().to_owned()),
            _ => None,
        };
        assert_eq!(found.as_deref(), action, "{key}");
    }
}

/// The tables in "Without the built-in keys".
#[test]
fn without_a_preset_the_keys_the_table_names_stay() {
    let source = block_after("### Without the built-in keys", 0);
    let app = app_with(&source, "");
    let has = |scope, mode, key: &str| {
        matches!(
            app.keymap
                .lookup_in(mode, scope, &KeySequence::parse(key).unwrap()),
            crate::keymap::Lookup::Exact(_)
        )
    };
    use crate::keymap::BindingScope;
    for (scope, mode, key, stays) in [
        (BindingScope::Global, Mode::Normal, "h", true),
        (BindingScope::Global, Mode::Normal, "w", false),
        (BindingScope::Global, Mode::Normal, "Space f", false),
        (BindingScope::Global, Mode::Normal, "Ctrl-w v", false),
        (BindingScope::Global, Mode::Normal, "Ctrl-\\", false),
        (BindingScope::Terminal, Mode::Insert, "Ctrl-\\", true),
        // A legacy terminal's `Ctrl-4` reaches the `Ctrl-\\` written there.
        (BindingScope::Terminal, Mode::Insert, "Ctrl-4", true),
        // Nothing of the preset's stays in a terminal's typing tables.
        (BindingScope::Terminal, Mode::Insert, "Ctrl-w v", false),
        (BindingScope::Terminal, Mode::Insert, "Ctrl-w Ctrl-w", false),
        (BindingScope::Terminal, Mode::Insert, "Ctrl-w l", false),
        (BindingScope::Terminal, Mode::Insert, "Ctrl-C", false),
        (BindingScope::Global, Mode::Insert, "Delete", false),
        (BindingScope::Global, Mode::Insert, "Home", false),
        (BindingScope::Markdown, Mode::Normal, "w", false),
        (BindingScope::Markdown, Mode::Normal, "?", true),
        (BindingScope::Directory, Mode::Normal, "j", true),
        (BindingScope::Directory, Mode::Normal, "Space f", true),
        (BindingScope::GitLog, Mode::Normal, "Ctrl-w v", true),
        (BindingScope::Help, Mode::Normal, "j", true),
    ] {
        assert_eq!(has(scope, mode, key), stays, "{scope:?} {mode:?} {key}");
    }
}

/// The example in "Keys while you type in a terminal".
#[test]
fn the_terminal_example_keeps_and_gives_back_the_keys_it_names() {
    use crate::keymap::terminal_input::Route;
    let source = block_after("#### Keys while you type in a terminal", 0);
    let reaches_the_program = |source: &str, key: &str| {
        let app = app_with(source, "");
        let key = KeySequence::parse(key).unwrap().as_slice()[0];
        app.keymap.terminal_input_route(key, false) == Route::Child
    };
    for (key, before, after) in [
        ("F6", true, false),
        ("F7", true, false),
        ("Ctrl-\\", false, true),
        ("Ctrl-4", false, true),
        ("a", true, true),
    ] {
        assert_eq!(reaches_the_program("{}", key), before, "{key}");
        assert_eq!(reaches_the_program(&source, key), after, "{key}");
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
    let source = source.replace("    bind:\n", "    bind:\n      F7: cut-selection\n");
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
    config["key-tables"]["text-insert"]["bind"] = insert;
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
    let source = block_after("#### Replacing a menu in one mode", 0);
    for window in ["", "  variables:\n    Window: Ctrl-a\n"] {
        let source = if window.is_empty() {
            source.clone()
        } else {
            format!("keys:\n{window}{source}")
        };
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
        serde_yaml::from_str(&block_after("#### What d w does in the Vim preset", index)).unwrap()
    };
    let text = &excerpt(0)["buffer-types"]["text"];
    assert_eq!(text, &preset["buffer-types"]["text"]);
    for index in [1, 3] {
        for (mode, table) in excerpt(index)["key-tables"].as_mapping().unwrap() {
            for (key, binding) in table["bind"].as_mapping().unwrap() {
                assert_eq!(binding, &preset["key-tables"][mode]["bind"][key], "{key:?}");
            }
        }
    }
    let modes = &excerpt(2)["key-tables"];
    for (mode, property) in [
        ("operator-pending", "use-bindings"),
        ("operator-pending", "motions"),
        ("operator-pending", "leave-on-failure"),
        ("delete-pending", "inherits"),
        ("delete-pending", "display-name"),
    ] {
        assert_eq!(modes[mode][property], preset["key-tables"][mode][property]);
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
        let source = format!("keys:\n  preset: {preset}\n{example}");
        let compiled = crate::keymap::configured::compile_configuration(
            &serde_yaml::from_str(&source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors, [""; 0]);
        let runs = |mode: &str, key: &str| runs(&compiled.keymap, mode, key);
        for list in LISTS {
            let (normal, select) = (format!("{list}-normal"), format!("{list}-select"));
            let (normal_j, select_j) = match list {
                "git-log" => ("git-log-next-page", log_select),
                _ => ("move-down", "move-down"),
            };
            assert_eq!(runs(&normal, "Alt-j").as_deref(), Some(normal_j), "{list}");
            assert_eq!(runs(&select, "Alt-j").as_deref(), Some(select_j), "{list}");
            for mode in [&normal, &select] {
                assert_eq!(runs(mode, "Alt-k").as_deref(), Some("move-up"), "{mode}");
            }
            // Only the stash list has no Enter, and in the Vim preset Visual
            // has none in any of them.
            let enter = list != "git-stash";
            assert_eq!(runs(&normal, "Enter").is_some(), enter, "{preset} {list}");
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
/// "What the modes inherit" lists some modes by name and the rest in catch-all
/// rows. Every mode of both presets has to have the parent its row gives it, so
/// a new mode that differs can't fall into the wrong row.
#[test]
fn the_inheritance_table_matches_both_presets() {
    let names = |cell: &str| -> Vec<String> {
        cell.split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    };
    let start = CHAPTER.find("#### What the modes inherit").unwrap();
    let rows: Vec<Vec<&str>> = CHAPTER[start..]
        .lines()
        .skip_while(|line| !line.starts_with("| --- |"))
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .map(|line| line.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    for (column, preset) in [(1, "runyte"), (2, "vim")] {
        let app = app_with(&format!("keys: {{preset: {preset}}}"), "");
        let graph = app.keymap.mode_graph().unwrap();
        let types = CHAPTER
            .find("| Buffer type | What it is | Mode in Normal |")
            .unwrap();
        let normal_modes: Vec<_> = CHAPTER[types..]
            .lines()
            .skip(2)
            .take_while(|line| line.starts_with('|'))
            .map(|line| graph.starting_mode(&names(line)[0]).expect(line))
            .collect();
        let mut checked = 0;
        for (id, mode) in graph.modes() {
            let name = mode.name();
            let row = rows
                .iter()
                .find(|row| !row[0].contains("very other") && names(row[0]).contains(&name.into()))
                .or_else(|| {
                    let rest = if name.ends_with("-select") {
                        "Every other `-select` mode"
                    } else if normal_modes.contains(&id) {
                        "The Normal mode of every other buffer type"
                    } else {
                        return None;
                    };
                    Some(rows.iter().find(|row| row[0] == rest).expect(rest))
                });
            let Some(row) = row else { continue };
            let parents = names(row[column]);
            let expected = match row[column] {
                "not used" => continue,
                "-" => None,
                "the same name with `-normal` for `-select`" => {
                    Some(format!("{}-normal", name.strip_suffix("-select").unwrap()))
                }
                // Several modes with as many parents are in the same order.
                _ => {
                    let listed = names(row[0]);
                    let index = listed.iter().position(|listed| listed == name);
                    let index = index.filter(|_| parents.len() == listed.len());
                    Some(parents[index.unwrap_or(0)].clone())
                }
            };
            let parent = mode
                .parent()
                .map(|parent| graph.get(parent).unwrap().name().to_owned());
            assert_eq!(parent, expected, "{preset}: {name}");
            checked += 1;
        }
        assert!(checked > 50, "{preset}: checked only {checked} modes");
    }
}

/// The examples in "Variables" move what they say they move.
#[test]
fn the_variable_examples_move_the_keys_written_with_them() {
    let menu = block_after("#### Move a menu", 0);
    let app = app_with(&menu, LINES);
    for (key, works) in [
        ("Ctrl-x f", true),
        ("Ctrl-a v", true),
        ("Ctrl-x G g", true),
        ("Ctrl-x g g", false),
        ("Space f", false),
    ] {
        assert_eq!(bound(&app, key), works, "{key}");
    }
    let own = block_after("#### A variable of your own", 0);
    assert!(compile(&own).is_empty());
    let app = app_with(&own, LINES);
    assert!(bound(&app, "Space F5 a"));
    let one = block_after("#### Move one key", 0);
    assert!(compile(&one).is_empty());
    let app = app_with(&one, LINES);
    for (key, works) in [("Space L", true), ("Space g l", false), ("Space g g", true)] {
        assert_eq!(bound(&app, key), works, "{key}");
    }
}

/// The table of where Runyte looks for a key in a text file, with the Vim preset.
#[test]
fn the_vim_lookup_table_matches_the_preset() {
    let start = CHAPTER.find("| | In Normal | In Visual |").unwrap();
    let mut listed = [Vec::new(), Vec::new()];
    for line in CHAPTER[start..]
        .lines()
        .skip(2)
        .take_while(|line| line.starts_with('|'))
    {
        let cells: Vec<_> = line.split('|').collect();
        for (column, cell) in cells[2..4].iter().enumerate() {
            if let Some(name) = cell.split('`').nth(1) {
                listed[column].push(name.to_owned());
            }
        }
    }
    let app = app_with("keys: {preset: vim}", "");
    let graph = app.keymap.mode_graph().unwrap();
    for (mode, listed) in ["text-normal", "text-select"].into_iter().zip(listed) {
        let chain: Vec<_> = graph
            .binding_chain(graph.id(mode).unwrap())
            .map(|id| graph.get(id).unwrap().name().to_owned())
            .collect();
        assert_eq!(chain, listed, "{mode}");
    }
}

#[test]
fn the_short_form_of_a_buffer_type_sets_all_four_roles() {
    use crate::keymap::mode_graph::EditingRole;
    let full = block_after("#### Another Normal mode for one buffer type", 0);
    let modes = full.split("buffer-types:").next().unwrap();
    let short = format!("{modes}buffer-types: {{commit-message: plain}}\n");
    for (source, expected) in [
        (
            full.clone(),
            [
                "plain",
                "commit-message-select",
                "text-insert",
                "text-replace",
            ],
        ),
        (
            short.clone(),
            ["plain", "text-select", "text-insert", "text-replace"],
        ),
        (
            format!("{short}keys: {{preset: vim}}\n"),
            ["plain", "text-select", "text-insert", "text-replace"],
        ),
    ] {
        let app = app_with(&source, "");
        assert!(
            app.key_configuration_errors().is_empty(),
            "{:?}",
            app.key_configuration_errors()
        );
        let graph = app.keymap.mode_graph().unwrap();
        let roles = EditingRole::ALL.map(|role| {
            let id = graph.role_mode("commit-message", role).unwrap();
            graph.get(id).unwrap().name().to_owned()
        });
        assert_eq!(roles, expected);
    }
}

/// The terminals chapter binds `Ctrl-w t` to open a terminal from Normal.
#[test]
fn the_terminals_chapter_example_loads_and_binds_its_key() {
    let chapter = include_str!("../../../docs/user-guide/terminals.md").replace("\r\n", "\n");
    let start = chapter.find("```yaml\n").unwrap() + "```yaml\n".len();
    let source = &chapter[start..start + chapter[start..].find("```").unwrap()];
    assert_eq!(compile(source), [""; 0]);
    let app = app_with(source, LINES);
    assert!(matches!(
        app.lookup_active_binding(&KeySequence::parse("Ctrl-w t").unwrap()),
        crate::keymap::Lookup::Exact(binding) if binding.target.name() == "terminal-open"
    ));
}

/// "Migrating to 0.6": every 0.6 example loads without a mistake, mouse
/// gestures included, and every 0.5 example that is a whole configuration is
/// reported rather than loaded silently, since 0.6 does not read it.
#[test]
fn the_migration_examples_load_and_the_0_5_ones_are_reported() {
    let page = include_str!("../../../docs/user-guide/migrating-to-0.6.md").replace("\r\n", "\n");
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in page.lines() {
        match current.as_mut() {
            None if line.trim_end() == "```yaml" => current = Some(String::new()),
            None => {}
            Some(_) if line.trim_end() == "```" => blocks.push(current.take().unwrap()),
            Some(text) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    let (mut new, mut old) = (0, 0);
    for source in blocks {
        let label = source.lines().next().unwrap_or("");
        // A keybinds.d file, or a configuration: its first member decides.
        let first = source
            .lines()
            .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .unwrap_or("");
        let configuration = [
            "keys:",
            "key-tables:",
            "buffer-types:",
            "pointer:",
            "modes:",
        ]
        .iter()
        .any(|top| first.starts_with(top));
        if !configuration {
            continue;
        }
        let reports = || {
            let mut reports = compile(&source);
            reports.extend(advice(&source));
            reports
        };
        if label.starts_with("# 0.5") {
            old += 1;
            assert!(!reports().is_empty(), "loaded silently:\n{source}");
        } else if label.starts_with("# Before") {
            // Valid in both versions, or an old name the renaming test covers.
        } else {
            new += 1;
            assert_eq!(compile(&source), [""; 0], "{source}");
            let document: serde_yaml::Value = serde_yaml::from_str(&source).unwrap();
            let mut errors = Vec::new();
            crate::keymap::pointer_tables::Tables::configured(document.get("pointer"), &mut errors);
            assert_eq!(errors, [""; 0], "{source}");
        }
    }
    assert!(
        new >= 15 && old >= 7,
        "checked {new} 0.6 and {old} 0.5 examples"
    );
}
