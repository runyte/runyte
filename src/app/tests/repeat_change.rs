// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::{config::Config, keymap::KeySequence, selection::Selection};

fn app() -> App {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F7: {action: mode-enter, arg: waiting}
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
      c: {action: mode-enter, arg: change-pending, keep-count: true, keep-register: true}
      x: cut-selection
  delete-pending:
    inherits: text-normal
    motions: extend
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      d: select-line
  change-pending:
    inherits: text-normal
    motions: extend
    after-each: [cut-selection, {action: mode-enter, arg: insert}]
    bind:
      c: select-line
  waiting: {inherits: text-normal}
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    app.insert_text("one two three four five six seven eight\nsecond\nthird\nfourth\n");
    app.active_mut().replace_selection(Selection::point(0));
    app.buffers[0].commit_undo_group();
    app
}
fn press(app: &mut App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
        while app.macro_replay_pending() {
            app.advance_macro_replay().unwrap();
        }
    }
}
fn text(app: &App) -> String {
    app.active_buffer().text().to_string()
}
fn recorded(app: &App) -> String {
    app.last_change
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .map(|input| match input {
            InputEvent::Key(key) => key.to_string(),
            _ => "<text>".into(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}
#[test]
fn words_repeat_and_count_replaces() {
    let mut app = app();
    press(&mut app, "d w .");
    assert!(
        text(&app).starts_with("three four"),
        "{} / {}",
        text(&app),
        app.status
    );
    assert_eq!(recorded(&app), "d w");
    press(&mut app, "3 .");
    assert!(
        text(&app).starts_with("six seven"),
        "{} / {}",
        text(&app),
        app.status
    );
    press(&mut app, "u");
    assert!(text(&app).starts_with("three four"));
}
#[test]
fn inner_count_is_kept_and_outer_count_replaced() {
    let mut app = app();
    press(&mut app, "2 d 2 w");
    assert_eq!(recorded(&app), "d 2 w");
    assert_eq!(app.last_change.as_ref().unwrap().count, Some(2));
    press(&mut app, "1 .");
    assert!(
        text(&app).starts_with("seven eight"),
        "{} / {}",
        text(&app),
        app.status
    );
}
#[test]
fn change_insert_session_repeats_as_one_undo() {
    let mut app = app();
    press(&mut app, "c w a b c Esc");
    assert_eq!(recorded(&app), "c w a b c Esc");
    press(&mut app, "w");
    app.active_mut().replace_selection(Selection::point(3));
    let before = text(&app);
    press(&mut app, ".");
    assert_ne!(text(&app), before, "{}", app.status);
    press(&mut app, "u");
    assert_eq!(text(&app), before);
}
#[test]
fn register_is_reused_and_overridden() {
    let mut app = app();
    press(&mut app, "\" a d d .");
    assert_eq!(app.registers[&'a'].text, "second\n");
    assert_eq!(recorded(&app), "d d");
    press(&mut app, "\" b .");
    assert_eq!(app.registers[&'b'].text, "third\n");
    assert_eq!(app.registers[&'a'].text, "second\n");
}
#[test]
fn character_change_and_empty_repeat() {
    let mut app = app();
    press(&mut app, ".");
    assert!(app.status.contains("no text change"));
    press(&mut app, "x .");
    assert!(
        text(&app).starts_with("e two"),
        "{} / {}",
        text(&app),
        app.status
    );
    assert_eq!(recorded(&app), "x");
}
#[test]
fn operands_and_replace_sessions_are_complete_units() {
    let mut app = app();
    press(&mut app, "r z .");
    assert!(text(&app).starts_with("zne"));
    assert_eq!(recorded(&app), "r z");
    press(&mut app, "R a b Esc");
    assert_eq!(recorded(&app), "R a b Esc");
}
#[test]
fn noop_and_prompt_units_keep_previous_change() {
    let mut app = app();
    press(&mut app, "x h : Esc / Esc u U");
    assert_eq!(recorded(&app), "x");
    press(&mut app, "i Esc");
    assert_eq!(recorded(&app), "x");
}
#[test]
fn last_inner_macro_change_is_recorded() {
    let mut app = app();
    app.macros.insert(
        'q',
        KeySequence::parse("x d w")
            .unwrap()
            .as_slice()
            .iter()
            .copied()
            .map(InputEvent::Key)
            .collect(),
    );
    app.replay_macro('q', 1).unwrap();
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
    }
    assert_eq!(recorded(&app), "d w");
    let before = text(&app);
    press(&mut app, ".");
    assert_ne!(text(&app), before);
}

#[test]
fn explicit_unnamed_register_overrides_recorded_named_register() {
    let mut app = app();
    press(&mut app, "\" a d d");
    let named = app.registers[&'a'].text.clone();
    press(&mut app, "\" \" .");
    assert_eq!(app.registers[&'a'].text, named);
    assert_eq!(app.registers[&'"'].text, "second\n");
}

#[test]
fn replacement_with_identical_text_is_not_a_change() {
    let mut app = app();
    press(&mut app, "x r n");
    assert_eq!(recorded(&app), "x");
}

#[test]
fn bulk_text_retains_macro_event_semantics() {
    let mut app = app();
    press(&mut app, "i");
    app.handle_input(InputEvent::Text("λé".into())).unwrap();
    press(&mut app, "Esc .");
    assert!(
        text(&app).starts_with("λéλéone"),
        "{} / {}",
        text(&app),
        app.status
    );
    assert!(matches!(
        app.last_change.as_ref().unwrap().inputs[1],
        InputEvent::Text(_)
    ));
}

#[test]
fn insert_unit_can_end_in_another_buffer_type() {
    let mut app = app();
    press(&mut app, "i a");
    let root = crate::test_support::TestRuntimeRoot::new("repeat-buffer-type").unwrap();
    let path = root.join("other.md");
    std::fs::write(&path, "text\n").unwrap();
    app.open_file(path).unwrap();
    // A destination change can rebind the active Insert role. The unit remains
    // open until the named modal root of the new type is reached.
    press(&mut app, "Esc");
    assert_eq!(recorded(&app), "i a Esc");
    assert_eq!(
        app.key_binding_scope(),
        crate::keymap::BindingScope::Markdown
    );
    let before = text(&app);
    press(&mut app, ".");
    assert_ne!(text(&app), before);
    press(&mut app, "u");
    assert_eq!(text(&app), before);
}

#[test]
fn changed_live_binding_is_used_and_recursion_is_bounded() {
    let mut app = app();
    press(&mut app, "x");
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {x: toggle-case}}}").unwrap();
    app.keymap =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
            .keymap;
    press(&mut app, ".");
    assert!(text(&app).starts_with("Ne"), "{}", text(&app));
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {x: repeat-last-change}}}").unwrap();
    app.keymap =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
            .keymap;
    press(&mut app, ".");
    assert!(app.status.contains("recursive"), "{}", app.status);
    assert!(app.repeat_undo.is_none());
    assert_eq!(recorded(&app), "x");
}

#[test]
fn nested_repeat_group_ends_before_later_macro_change() {
    let mut app = app();
    press(&mut app, "x");
    let before = text(&app);
    app.macros.insert(
        'q',
        KeySequence::parse(". x")
            .unwrap()
            .as_slice()
            .iter()
            .copied()
            .map(InputEvent::Key)
            .collect(),
    );
    app.replay_macro('q', 1).unwrap();
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
    }
    assert!(
        text(&app).starts_with(" two"),
        "{} / {}",
        text(&app),
        app.status
    );
    press(&mut app, "u");
    assert!(text(&app).starts_with("e two"));
    press(&mut app, "u");
    assert_eq!(text(&app), before);
}

#[test]
fn clipboard_or_prompt_after_an_edit_excludes_whole_unit() {
    let mut app = app();
    press(&mut app, "x i a");
    app.handle_input(InputEvent::ClipboardPaste).unwrap();
    press(&mut app, "Esc");
    assert_eq!(recorded(&app), "x");
    let config: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {F6: [cut-selection, open-command-palette]}}}",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
    press(&mut app, "F6 Esc");
    assert_eq!(recorded(&app), "x");
}

#[test]
fn repeat_has_text_defaults_and_preserves_directory_dot() {
    use crate::{
        command::CommandId,
        keymap::{BindingScope, BindingTarget},
    };
    let app = app();
    for mode in [Mode::Normal, Mode::Select] {
        assert_eq!(
            app.keymap
                .global_sequence_for(mode, BindingTarget::Editor(EditorCommand::RepeatLastChange))
                .unwrap()
                .to_string(),
            "."
        );
        for scope in [BindingScope::Directory, BindingScope::DirectoryTree] {
            let binding = app
                .keymap
                .bindings_for_scope(mode, scope)
                .find(|binding| binding.sequence.to_string() == ".")
                .unwrap();
            assert_eq!(
                binding.target.id(),
                CommandId::Editor(EditorCommand::ToggleHiddenFiles)
            );
        }
    }
}

#[test]
fn external_edit_interrupts_yielded_repeat_and_keeps_undo_separate() {
    let mut app = app();
    press(&mut app, "i");
    for _ in 0..300 {
        app.handle_key(crate::input::KeyStroke::char('a')).unwrap();
    }
    press(&mut app, "Esc");
    app.handle_key(crate::input::KeyStroke::char('.')).unwrap();
    app.advance_macro_replay().unwrap();
    assert!(app.macro_replay_pending());
    let before_external = text(&app);
    let buffer = app.active().buffer;
    app.apply_to_buffer(buffer, &crate::text::Transaction::insert(0, "external"));
    assert!(!app.macro_replay_pending());
    app.undo();
    assert_eq!(text(&app), before_external);
}

#[test]
fn cancelled_register_prefix_does_not_override_repeat() {
    let mut app = app();
    press(&mut app, "\" a d d F7 \" b Esc .");
    assert_eq!(app.registers[&'a'].text, "second\n");
}

#[test]
fn explicit_step_register_none_overrides_recorded_register() {
    let mut app = app();
    press(&mut app, "\" a d d");
    let named = app.registers[&'a'].text.clone();
    let config: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {F6: {action: repeat-last-change, register: none}}}}",
    )
    .unwrap();
    let mut full = app.config.clone();
    let additions = config.tables.as_ref().unwrap()["text-normal"]["bind"]
        .as_mapping()
        .unwrap();
    full.tables.as_mut().unwrap()["text-normal"]["bind"]
        .as_mapping_mut()
        .unwrap()
        .extend(additions.clone());
    let compiled =
        crate::keymap::configured::compile_configuration(&full, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
    press(&mut app, "F6");
    assert_eq!(app.registers[&'a'].text, named);
    assert_eq!(app.registers[&'"'].text, "second\n");
}

#[test]
fn register_first_consumer_and_inherit_apply_to_repeat_step() {
    for (options, target) in [("", 'a'), (", register: inherit", 'b')] {
        let mut app = app();
        press(&mut app, "\" a d d");
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: [yank, {{action: repeat-last-change{options}}}]}}}}}}"
        ))
        .unwrap();
        let mut full = app.config.clone();
        let additions = config.tables.as_ref().unwrap()["text-normal"]["bind"]
            .as_mapping()
            .unwrap();
        full.tables.as_mut().unwrap()["text-normal"]["bind"]
            .as_mapping_mut()
            .unwrap()
            .extend(additions.clone());
        let compiled = crate::keymap::configured::compile_configuration(
            &full,
            crate::keymap::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        app.keymap = compiled.keymap;
        press(&mut app, "\" b F6");
        assert_eq!(app.registers[&target].text, "second\n", "{options}");
    }
}

#[test]
fn oversized_recording_keeps_previous_and_cancel_closes_repeat_group() {
    let mut app = app();
    press(&mut app, "x i");
    app.handle_input(InputEvent::Text("a".repeat(MAX_MACRO_REPLAY_WORK + 1)))
        .unwrap();
    press(&mut app, "Esc");
    assert_eq!(recorded(&app), "x");
    press(&mut app, "i");
    for _ in 0..300 {
        app.handle_key(crate::input::KeyStroke::char('b')).unwrap();
    }
    press(&mut app, "Esc");
    let before = text(&app);
    app.handle_key(crate::input::KeyStroke::char('.')).unwrap();
    app.advance_macro_replay().unwrap();
    assert!(app.macro_replay_pending());
    app.cancel_macro_replay();
    assert!(app.repeat_undo.is_none());
    app.undo();
    assert_eq!(text(&app), before);
}

#[test]
fn non_text_input_does_not_join_an_insert_unit() {
    let mut app = app();
    press(&mut app, "x i a");
    app.directory_tree.focused = true;
    app.handle_key(crate::input::KeyStroke::char('j')).unwrap();
    app.directory_tree.focused = false;
    press(&mut app, "Esc");
    assert_eq!(recorded(&app), "x");
}

#[test]
fn select_recording_over_budget_keeps_previous_change() {
    let mut app = app();
    press(&mut app, "x v");
    assert_eq!(recorded(&app), "x");
    // Text events count toward the same bound even when a modal mode rejects
    // their input. Staying in Select must not retain an unbounded key stream.
    app.handle_input(InputEvent::Text("a".repeat(MAX_MACRO_REPLAY_WORK + 1)))
        .unwrap();
    assert_eq!(app.mode, Mode::Select);
    assert!(app.change_unit.as_ref().unwrap().excluded);
    assert!(app.change_unit.as_ref().unwrap().change.inputs.len() < 3);
    press(&mut app, "Esc");
    assert_eq!(recorded(&app), "x");
}

/// The fixture's keys with `F8` repeating change commands as the Vim preset's
/// `.` does.
fn command_repeat_app() -> App {
    let mut app = app();
    let mut config = app.config.clone();
    let normal = config.tables.as_mut().unwrap()["text-normal"]["bind"]
        .as_mapping_mut()
        .unwrap();
    for (key, action) in [("F8", "repeat-last-change-command"), ("F9", "join-lines")] {
        normal.insert(key.into(), action.into());
    }
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
    app
}

fn recorded_command(app: &App) -> String {
    app.last_change_command
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .map(|input| match input {
            InputEvent::Key(key) => key.to_string(),
            _ => "<text>".into(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn command_repeat_remembers_commands_that_changed_nothing() {
    let mut app = command_repeat_app();
    press(&mut app, "F8");
    assert!(app.status.contains("no change"), "{}", app.status);
    press(&mut app, "x r n");
    assert_eq!(recorded(&app), "x");
    assert_eq!(recorded_command(&app), "r n");
    let before = text(&app);
    press(&mut app, "w F8");
    assert_ne!(text(&app), before);
    press(&mut app, "i Esc");
    assert_eq!(recorded_command(&app), "i Esc");
    // Neither repeat records itself, and `.` skips what changed nothing.
    assert_eq!(recorded(&app), "x");
    let before = text(&app);
    press(&mut app, "F8");
    assert_eq!(text(&app), before);
    press(&mut app, ".");
    assert_ne!(text(&app), before);
    assert_eq!(recorded(&app), "x");
    assert_eq!(recorded_command(&app), "i Esc");
}

#[test]
fn command_repeat_ignores_motions_yanks_undo_and_refusals() {
    let mut app = command_repeat_app();
    press(&mut app, "x h w y v Esc u U : Esc");
    assert_eq!(recorded_command(&app), "x");
    press(&mut app, "d Esc d f ~ Esc");
    assert_eq!(recorded_command(&app), "x");
    let end = app.active_buffer().text().len_chars();
    app.active_mut().replace_selection(Selection::point(end));
    press(&mut app, "F9");
    assert!(app.status.contains("no line below"), "{}", app.status);
    assert_eq!(recorded_command(&app), "x");
}

#[test]
fn command_repeat_count_replaces_every_count_and_stays() {
    let mut app = command_repeat_app();
    press(&mut app, "2 d 2 w");
    assert!(text(&app).starts_with("five"), "{}", text(&app));
    press(&mut app, "1 F8");
    assert!(text(&app).starts_with("six"), "{}", text(&app));
    assert_eq!(recorded_command(&app), "d w");
    assert_eq!(app.last_change_command.as_ref().unwrap().count, Some(1));
    // The other repeat keeps its own rule: the inner count stays.
    assert_eq!(recorded(&app), "d 2 w");
    press(&mut app, "F8");
    assert!(text(&app).starts_with("seven"), "{}", text(&app));
    press(&mut app, "u");
    assert!(text(&app).starts_with("six"), "{}", text(&app));
}

#[test]
fn command_repeat_keeps_the_count_before_a_cancelled_sequence() {
    let mut app = command_repeat_app();
    press(&mut app, "d 2 Esc w");
    assert!(text(&app).starts_with("two"), "{}", text(&app));
    assert_eq!(recorded_command(&app), "d 2 Esc w");
    press(&mut app, "3 F8");
    assert!(text(&app).starts_with("three"), "{}", text(&app));
    assert_eq!(recorded_command(&app), "d 2 Esc w");
}

#[test]
fn command_repeat_ignores_a_count_after_a_selection() {
    let mut app = command_repeat_app();
    press(&mut app, "v l l x Esc");
    let first = app.last_change_command.clone().unwrap();
    assert!(first.selected);
    let mut counted = command_repeat_app();
    press(&mut counted, "v l l x Esc 3 F8");
    press(&mut app, "F8");
    assert_eq!(text(&counted), text(&app));
    assert_eq!(counted.last_change_command.as_ref().unwrap().count, None);
}

#[test]
fn only_editing_commands_count_as_changes() {
    let names = EditorCommand::ALL
        .iter()
        .copied()
        .filter(|command| edits_text(*command))
        .map(|command| command.metadata().name)
        .collect::<Vec<_>>();
    for edit in [
        "cut-selection",
        "cut-characters",
        "indent",
        "reindent",
        "uppercase",
        "paste-after",
        "replace-char",
        "replace-characters",
        "join-lines",
        "number-increment",
        "block-cut",
        "insert-counted",
    ] {
        assert!(names.contains(&edit), "{edit}: {names:?}");
    }
    for other in [
        "yank",
        "undo",
        "redo",
        "save",
        "rename-symbol",
        "code-action",
        "trigger-completion",
        "repeat-last-change",
        "repeat-last-change-command",
        "macro-replay",
        "move-left",
    ] {
        assert!(!names.contains(&other), "{other}: {names:?}");
    }
}

fn preset_app(preset: &str, text: &str) -> App {
    let config = format!("editor: {{scratch_markdown: false}}\nkeys: {{preset: {preset}}}\n");
    let mut app = App::new(serde_yaml::from_str(&config).unwrap(), None).unwrap();
    app.insert_text(text);
    app.active_mut().replace_selection(Selection::point(0));
    app.buffers[0].commit_undo_group();
    app
}

/// The default preset's keys alone: the change is refused, and its text must
/// not run as commands.
#[test]
fn a_refused_change_is_repeated_without_its_text() {
    let mut app = preset_app("runyte", "one two three\nfour\n");
    press(&mut app, "i w w j Esc g g");
    assert_eq!(text(&app), "wwjone two three\nfour\n");
    let before = app.active().selection.clone();
    let kind = app.buffers[0].kind.clone();
    app.buffers[0].kind = crate::buffer::BufferKind::Help;
    press(&mut app, ".");
    assert_eq!(app.active().selection, before);
    assert_eq!(text(&app), "wwjone two three\nfour\n");
    assert!(app.repeat_undo.is_none());
    // The change is still there to repeat.
    app.buffers[0].kind = kind;
    press(&mut app, ".");
    assert_eq!(text(&app), "wwjwwjone two three\nfour\n");
}

#[test]
fn a_failed_repeat_ends_only_itself() {
    let mut app = preset_app("vim", "a\nb\nc\nd\n");
    press(&mut app, "2 c c d d Esc");
    assert_eq!(text(&app), "dd\nc\nd\n");
    // The repeat fails on the last row. The macro's other keys still run, and
    // its edit is its own undo step.
    app.macros.insert(
        'q',
        KeySequence::parse("G . r R")
            .unwrap()
            .as_slice()
            .iter()
            .copied()
            .map(InputEvent::Key)
            .collect(),
    );
    press(&mut app, "@ q");
    assert_eq!(text(&app), "dd\nc\nR\n");
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.repeat_undo.is_none());
    press(&mut app, "u");
    assert_eq!(text(&app), "dd\nc\nd\n");
}

/// These pass near Normal mode before their last key.
#[test]
fn a_repeat_runs_to_the_end_of_its_change() {
    for (preset, keys) in [
        ("runyte", "i x x Esc"),
        ("runyte", "c x x Esc"),
        ("runyte", "v l l c x Esc"),
        ("runyte", "r z"),
        ("runyte", "x d"),
        ("runyte", "o x x Esc"),
        ("vim", "d 2 w"),
        ("vim", "2 d 2 w"),
        ("vim", "c w x x Esc"),
        ("vim", "2 c c x x Esc"),
        ("vim", "3 x"),
        ("vim", "v l l d"),
        ("vim", "V j c x Esc"),
        ("vim", "r z"),
        ("vim", "d f o"),
        ("vim", "d / t w o Enter"),
        ("vim", "d i Backspace l"),
        ("vim", "3 i x Esc"),
        ("vim", "R x x Esc"),
        ("vim", "Ctrl-v j l c x Esc"),
    ] {
        for carets in [&[0][..], &[0, 14]] {
            let start = |app: &mut App| {
                let carets = carets.iter().copied().map(crate::selection::Range::point);
                let selection = Selection::new(carets.collect(), 0);
                app.active_mut().replace_selection(selection);
            };
            let text_before = "one two one\none two one\ntwo\none two\none\ntwo\n";
            let mut repeated = preset_app(preset, text_before);
            let mut typed = preset_app(preset, text_before);
            for app in [&mut repeated, &mut typed] {
                start(app);
                press(app, keys);
                start(app);
            }
            assert_ne!(text(&typed), text_before, "{preset}: {keys}");
            press(&mut typed, keys);
            press(&mut repeated, ".");
            assert_eq!(text(&repeated), text(&typed), "{preset}: {keys} {carets:?}");
            assert_eq!(repeated.mode, Mode::Normal, "{preset}: {keys}");
        }
    }
}
