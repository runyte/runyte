// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::{config::Config, input::InputEvent, keymap::KeySequence};

fn app() -> App {
    configured_app(false)
}

fn configured_app(leave_on_failure: bool) -> App {
    let mut config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
      F5: {action: register-select, keep-count: true}
      F4: [{action: register-select, keep-count: true}, {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}]
  delete-pending:
    inherits: text-normal
    motions: extend
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      d: select-line
      w: move-word-forward
      h: move-left
      f: find-next-char
      F6: [select-line, extend-line-below]
      F7: [{if: recording-macro, then: [select-line], else: []}]
      F8: trim-trailing-whitespace
      F9: selection-redo
      F10: pane-focus-left
      F11: goto-definition
"#,
    )
    .unwrap();
    if leave_on_failure {
        config.tables.as_mut().unwrap()["delete-pending"]["leave-on-failure"] = true.into();
    }
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    app.insert_text("one two three four five six seven eight\nsecond\nthird\nfourth\n");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    app
}
fn press(app: &mut App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}
#[test]
fn delete_pending_count_and_escape() {
    let mut app = app();
    press(&mut app, "3 d 2 w");
    assert_eq!(
        app.active_buffer().text().to_string(),
        "seven eight\nsecond\nthird\nfourth\n",
        "{}",
        app.status
    );
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    let mut app = self::app();
    let before = app.active_buffer().text().to_string();
    press(&mut app, "d Esc");
    assert_eq!(app.active_buffer().text().to_string(), before);
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}
#[test]
fn delete_pending_lines_and_register() {
    let mut app = app();
    press(&mut app, "d 3 d");
    assert_eq!(
        app.active_buffer().text().to_string(),
        "fourth\n",
        "{}",
        app.status
    );
    let mut app = self::app();
    press(&mut app, "\" a d d");
    assert_eq!(
        app.active_buffer().text().to_string(),
        "second\nthird\nfourth\n",
        "{}",
        app.status
    );
    press(&mut app, "\" a p");
    assert!(
        app.active_buffer()
            .text()
            .to_string()
            .contains("one two three"),
        "{}",
        app.status
    );
}
#[test]
fn submode_noop_and_prefix_cancel() {
    for keys in ["d h", "d F7", "d Ctrl-r", "d F8", "d F9", "d F10"] {
        let mut app = app();
        let before = app.active_buffer().text().to_string();
        press(&mut app, keys);
        assert_eq!(
            app.active_buffer().text().to_string(),
            before,
            "{keys}: {}",
            app.status
        );
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some("delete-pending"),
            "{keys}"
        );
    }
    let mut app = app();
    press(&mut app, "d 3 Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("delete-pending"));
    press(&mut app, "Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}
#[test]
fn hook_waits_for_whole_binding_and_operand() {
    let mut app = app();
    press(&mut app, "d F6");
    assert_eq!(
        app.active_buffer().text().to_string(),
        "third\nfourth\n",
        "{}",
        app.status
    );
    let mut app = self::app();
    let before = app.active_buffer().text().to_string();
    press(&mut app, "d f");
    assert_eq!(app.active_buffer().text().to_string(), before);
    assert!(app.grammar.awaiting_character().is_some());
    press(&mut app, "t");
    assert!(app.active_buffer().text().len_chars() < before.chars().count());
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}
#[test]
fn leaving_hook_mode_skips_hook_and_prompt_cancel_preserves_return() {
    let mut app = app();
    let before = app.active_buffer().text().to_string();
    press(&mut app, "d a");
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(app.active_buffer().text().to_string(), before);
    let mut app = self::app();
    press(&mut app, "d : Esc Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    assert_eq!(app.active_buffer().text().to_string(), before);
}
#[test]
fn hooked_binding_is_one_undo_group_and_replay_runs_each_inner_hook() {
    let mut app = app();
    let before = app.active_buffer().text().to_string();
    press(&mut app, "d F6");
    press(&mut app, "u");
    assert_eq!(app.active_buffer().text().to_string(), before);
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    app.macros.insert(
        'q',
        KeySequence::parse("d d d d")
            .unwrap()
            .as_slice()
            .iter()
            .map(|key| InputEvent::Key(*key))
            .collect(),
    );
    app.replay_macro('q', 1).unwrap();
    for _ in 0..100 {
        if !app.macro_replay_pending() {
            break;
        }
        app.advance_macro_replay().unwrap();
    }
    assert!(!app.macro_replay_pending());
    assert_eq!(
        app.active_buffer().text().to_string(),
        "third\nfourth\n",
        "{}",
        app.status
    );
}

#[test]
fn carry_is_cleared_by_unbound_input_reload_and_focus() {
    for (carry, rest, boundary) in [
        ("3 d", "d", 0),
        ("3 d", "d", 1),
        ("3 d", "d", 2),
        ("3 F5 a", "d d", 0),
        ("3 F5 a", "d d", 1),
        ("3 F5 a", "d d", 2),
    ] {
        let mut app = app();
        let source = app.active_pane;
        if boundary == 2 {
            app.split(crate::layout::Axis::Vertical, None).unwrap();
            app.activate_pane(source);
        }
        press(&mut app, carry);
        match boundary {
            0 => press(&mut app, "F12"),
            1 => app.set_keymap(app.keymap.clone()),
            _ => {
                let other = *app.panes.keys().find(|&&id| id != source).unwrap();
                app.activate_pane(other);
                app.activate_pane(source);
            }
        }
        press(&mut app, rest);
        assert_eq!(
            app.active_buffer().text().to_string(),
            "second\nthird\nfourth\n",
            "{carry}, boundary {boundary}: {}",
            app.status
        );
    }
}

#[test]
fn register_select_keeps_a_count_for_the_next_binding() {
    for (keys, expected) in [
        ("3 F5 a d d", "fourth\n"),
        ("F5 a 3 d d", "fourth\n"),
        (
            "2 F5 a 2 d w",
            "five six seven eight\nsecond\nthird\nfourth\n",
        ),
        (
            "2 F5 a F5 b d w",
            "three four five six seven eight\nsecond\nthird\nfourth\n",
        ),
        // Two steps of one binding may both keep it.
        ("3 F4 a d", "fourth\n"),
        // Another binding in between takes the count.
        (
            "3 F5 a Home d w",
            "two three four five six seven eight\nsecond\nthird\nfourth\n",
        ),
        // Without the option the count ends with the binding.
        ("3 \" a d d", "second\nthird\nfourth\n"),
    ] {
        let mut app = app();
        press(&mut app, keys);
        assert_eq!(
            app.active_buffer().text().to_string(),
            expected,
            "{keys}: {}",
            app.status
        );
    }
}

#[test]
fn hook_inheritance_null_override_direct_escape_and_export() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  common: {bind: {'Ctrl-\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}
  text-normal:
    bind:
      F5: open-command-palette
      F6: {action: mode-enter, arg: child}
      F7: {action: mode-enter, arg: disabled}
  parent:
    inherits: text-normal
    after-each: [move-right]
    bind:
      h: move-right
  child:
    inherits: parent
    bind:
      Esc: move-left
  disabled: {inherits: parent, after-each: null}
keys:
  preset: null
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let exported = crate::keymap::export::yaml(&compiled.keymap).unwrap();
    let decoded: Config = serde_yaml::from_str(&exported).unwrap();
    let roundtrip =
        crate::keymap::configured::compile_configuration(&decoded, crate::keymap::default_keymap());
    assert!(roundtrip.errors.is_empty(), "{:?}", roundtrip.errors);
    let graph = roundtrip.keymap.mode_graph().unwrap();
    assert!(graph.after_each(graph.id("child").unwrap()).is_some());
    assert!(graph.after_each(graph.id("disabled").unwrap()).is_none());
    let mut app = App::new(config, None).unwrap();
    app.insert_text("abcdef");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6 h");
    assert_eq!(app.active().selection.primary().head, 2);
    press(&mut app, "Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("child"));
    assert_eq!(app.active().selection.primary().head, 2);
    app.enter_named_binding_mode("normal");
    press(&mut app, "F7 h");
    assert_eq!(app.active().selection.primary().head, 3);
}

#[test]
fn invalid_hook_admission_ui_ownership_and_shared_bounds_are_rejected() {
    for source in [
        "key-tables: {text-normal: {after-each: [insert-newline]}}",
        "key-tables: {list: {after-each: [move-right]}}",
        "key-tables: {session-manager: {after-each: [move-right]}}",
        "key-tables: {git-merge-review-normal: {after-each: [move-right]}}",
        "key-tables: {text-normal: {after-each: [does-not-exist]}}",
    ] {
        let config: Config = serde_yaml::from_str(source).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(!compiled.errors.is_empty(), "{source}");
    }
    let body = vec!["move-right"; 16].join(", ");
    let source = format!(
        "key-tables: {{text-normal: {{after-each: [move-right], bind: {{F6: [{body}]}}}}}}"
    );
    let config: Config = serde_yaml::from_str(&source).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(!compiled.errors.is_empty());
}

#[test]
fn exact_motion_witness_handles_input_eof_and_many_ranges() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: scribe}
  scribe:
    inherits: text-insert
    unbound-keys: pass-to-buffer
    after-each: [insert-newline]
    bind:
      F7: move-left
"#,
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.insert_text("x");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(1));
    press(&mut app, "F7");
    assert_eq!(
        app.active_buffer().text().to_string(),
        "\nx",
        "{}",
        app.status
    );
    let mut app = self::app();
    app.insert_text(&"ab ".repeat(4100));
    app.active_mut()
        .replace_selection(crate::selection::Selection::new(
            (0..4097)
                .map(|n| crate::selection::Range::point(n * 3))
                .collect(),
            0,
        ));
    press(&mut app, "d w");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}

#[test]
fn same_mode_reentry_preserves_return_and_source_hook_preserves_carry() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: source}
  source:
    inherits: text-normal
    after-each: [move-left]
    bind:
      F7: {action: mode-enter, arg: target, keep-count: true, keep-register: true}
  target:
    inherits: text-normal
    motions: extend
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      d: select-line
"#,
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.insert_text("one\ntwo\nthree\nfour\n");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6 F6 Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    press(&mut app, "F6 \" a 3 F7 d");
    assert_eq!(app.active_buffer().text().to_string(), "four\n");
    assert_eq!(app.registers[&'a'].text, "one\ntwo\nthree\n");
}

#[test]
fn terminal_motion_hooks_use_review_selection() {
    let config: Config = serde_yaml::from_str("key-tables: {terminal-normal: {after-each: [{action: yank, register: a}], bind: {F6: {action: move-right, extend: true}}}}").unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    let terminal = app.terminals.insert_test_session(80, 24);
    app.active_mut().terminal = Some(terminal);
    app.apply_terminal_output(crate::terminal::TerminalOutput::Bytes {
        id: terminal,
        bytes: b"abcdef".to_vec(),
    });
    app.set_editing_role(Mode::Normal);
    app.terminals
        .get_mut(terminal)
        .unwrap()
        .search_review("a", false)
        .unwrap();
    press(&mut app, "F6");
    assert_eq!(app.registers[&'a'].text, "ab");
}

#[test]
fn replay_reserves_flat_body_before_effects_and_skips_departed_hook_budget() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: carrier}
  carrier:
    inherits: text-normal
    after-each: [{action: move-right, count: 129}]
    bind:
      F7: {action: mode-enter, arg: normal}
      F8: [{action: mode-enter, arg: target, keep-count: true}, move-right]
      F9: [move-right, {action: move-right, count: 129}]
  target: {inherits: text-normal}
"#,
    )
    .unwrap();
    for (keys, expected_mode, expected_head) in [
        ("F7", "text-normal", 0),
        ("1 2 9 F8", "target", 1),
        ("F9", "carrier", 0),
    ] {
        let mut app = App::new(config.clone(), None).unwrap();
        app.insert_text(&"x".repeat(300));
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(0));
        press(&mut app, "F6");
        app.macros.insert(
            'q',
            KeySequence::parse(keys)
                .unwrap()
                .as_slice()
                .iter()
                .map(|key| InputEvent::Key(*key))
                .collect(),
        );
        app.replay_macro('q', 1).unwrap();
        for _ in 0..100 {
            if !app.macro_replay_pending() {
                break;
            }
            app.advance_macro_replay().unwrap();
        }
        assert!(!app.macro_replay_pending());
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some(expected_mode),
            "{keys}: {}",
            app.status
        );
        assert_eq!(
            app.active().selection.primary().head,
            expected_head,
            "{keys}: {}",
            app.status
        );
    }
}

#[test]
fn ui_owner_can_explicitly_disable_inherited_hook() {
    let config: Config = serde_yaml::from_str(
        r#"
key-tables:
  shared: {after-each: [move-right]}
  child: {inherits: shared}
  list: {inherits: shared, after-each: null}
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
}

#[test]
fn media_motion_hooks_observe_native_view_requests() {
    let config: Config = serde_yaml::from_str(
        "key-tables: {media-normal: {after-each: [media-zoom-in], bind: {F6: move-right}}}",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let root = crate::test_support::TestRuntimeRoot::new("submode-media").unwrap();
    let mut app = App::new_in_project(config, None, &*root).unwrap();
    app.native_media = true;
    let buffer = app.active().buffer;
    app.buffers[buffer].media_path = Some(root.join("image.png"));
    app.set_editing_role(Mode::Normal);
    press(&mut app, "F6");
    assert_eq!(app.media_requests.len(), 2, "{}", app.status);
}

#[test]
fn cancellation_drops_register_and_reload_drops_removed_return() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: source}
  source:
    inherits: text-normal
    bind:
      F7: {action: mode-enter, arg: child}
  child: {inherits: text-normal}
"#,
    )
    .unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    press(&mut app, "F6 F7 \" a Esc");
    assert_eq!(app.selected_register, '"');
    assert_eq!(app.binding_mode_name().as_deref(), Some("source"));
    press(&mut app, "F7");
    let updated: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  source: {inherits: text-normal}
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&updated, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
    press(&mut app, "Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
}

#[test]
fn empty_body_path_does_not_admit_unreachable_hook() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  common: {bind: {'Ctrl-\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}
  quiet:
    after-each: [insert-newline]
    bind:
      F5: open-command-palette
      F6: [{if: recording-macro, then: [{action: mode-enter, arg: insert}], else: []}]
buffer-types:
  text: {normal: quiet, insert: text-insert}
keys:
  preset: null
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
}

#[test]
fn reload_promoting_submode_to_root_clears_return() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: source}
  source:
    inherits: text-normal
    bind:
      F7: {action: mode-enter, arg: child}
  child: {inherits: text-normal}
"#,
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    press(&mut app, "F6 F7");
    let updated: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  source: {inherits: text-normal}
  child: {inherits: text-normal}
buffer-types:
  text: {normal: child, select: text-select, insert: text-insert, replace: text-replace}
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&updated, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
    press(&mut app, "Esc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("child"));
}

#[test]
fn opening_picker_runs_hook_after_visible_effect() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: child}
  child:
    inherits: text-normal
    after-each: [move-right]
    bind:
      F7: open-buffer-picker
"#,
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.insert_text("abc");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6 F7");
    assert!(app.list.is_some());
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn tree_expansion_effect_runs_hook_but_repeated_collapse_does_not() {
    let config: Config = serde_yaml::from_str(
        r#"
key-tables:
  directory-tree-normal:
    after-each: [directory-tree-legend]
    bind:
      F6: directory-tree-collapse
      F7: directory-tree-expand
"#,
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let root = crate::test_support::TestRuntimeRoot::new("submode-tree").unwrap();
    let mut app = App::new_in_project(config, None, &*root).unwrap();
    app.directory_tree.show(false);
    app.directory_tree.legend_visible = false;
    app.enter_directory_tree();
    assert!(app.directory_tree.selected_expanded());
    press(&mut app, "F6");
    assert!(!app.directory_tree.selected_expanded());
    assert!(app.directory_tree.legend_visible);
    press(&mut app, "F6");
    assert!(app.directory_tree.legend_visible);
    press(&mut app, "F7");
    assert!(app.directory_tree.selected_expanded());
    assert!(!app.directory_tree.legend_visible);
}

#[test]
fn opening_path_popup_runs_hook_after_visible_effect() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: child}
  child:
    inherits: text-normal
    after-each: [move-right]
    bind:
      F7: path
"#,
    )
    .unwrap();
    let root = crate::test_support::TestRuntimeRoot::new("submode-path").unwrap();
    let mut app = App::new_in_project(config, None, &*root).unwrap();
    app.insert_text("abc");
    let buffer = app.active().buffer;
    app.buffers[buffer].path = Some(root.join("document.txt"));
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6 F7");
    assert!(app.path_popup.is_some());
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn user_guide_delete_pending_example_compiles_and_deletes_inside_a_word() {
    // A Windows checkout may convert the guide to CRLF.
    let guide = crate::manual::USER_GUIDE.replace("\r\n", "\n");
    let section = &guide[guide
        .find("#### Text objects, counts and registers")
        .unwrap()..];
    let example = section
        .split("```yaml\n")
        .skip(1)
        .filter_map(|block| block.split_once("```").map(|(yaml, _)| yaml))
        .find(|yaml| yaml.contains("  delete-pending:\n    inherits: text-normal"))
        .expect("the user guide documents the delete-pending submode");
    let mut config: Config = serde_yaml::from_str(example).unwrap();
    config.editor.scratch_markdown = false;
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    app.insert_text("one two three\n");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(5));
    press(&mut app, "d i w");
    assert_eq!(app.active_buffer().text().to_string(), "one  three\n");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    // The submode's null leaves Normal's own `i` alone.
    press(&mut app, "i");
    assert_eq!(app.mode, Mode::Insert);
}

#[test]
fn opted_in_submodes_cancel_failed_input_and_preserve_pending_input() {
    for keys in [
        "d h", "d F7", "d F8", "d F9", "d F10", "d f z", "d F12", "d F11",
    ] {
        let mut app = configured_app(true);
        let before = app.active_buffer().text().to_string();
        press(&mut app, keys);
        assert_eq!(app.active_buffer().text().to_string(), before, "{keys}");
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some("text-normal"),
            "{keys}"
        );
    }
    for keys in ["d 3", "d f"] {
        let mut app = configured_app(true);
        press(&mut app, keys);
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some("delete-pending"),
            "{keys}"
        );
    }
}

#[test]
fn failure_policy_inherits_overrides_and_works_without_a_hook() {
    for (property, expected) in [("null", "text-normal"), ("false", "pending")] {
        let config: Config = serde_yaml::from_str(&format!(
            r#"
editor: {{scratch_markdown: false}}
key-tables:
  text-normal:
    bind:
      F6: {{action: mode-enter, arg: pending, keep-count: true, keep-register: true}}
  pending:
    inherits: policy
    leave-on-failure: {property}
    bind:
      h: move-left
      f: find-next-char
      g g: move-file-start
  policy: {{leave-on-failure: true}}
"#
        ))
        .unwrap();
        for keys in ["F6 h", "F6 f z", "F6 g x", "F6 x"] {
            let mut app = App::new(config.clone(), None).unwrap();
            app.insert_text("abc");
            app.active_mut()
                .replace_selection(crate::selection::Selection::point(0));
            press(&mut app, keys);
            assert_eq!(
                app.binding_mode_name().as_deref(),
                Some(expected),
                "{keys}: {property}"
            );
            assert_eq!(app.active_buffer().text().to_string(), "abc");
        }
        let mut app = App::new(config, None).unwrap();
        app.insert_text("abc");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        press(&mut app, "F6 h");
        assert_eq!(app.binding_mode_name().as_deref(), Some("pending"));
        assert_eq!(app.active().selection.primary().head, 0);
    }
}

#[test]
fn failed_submode_returns_to_exact_source_without_carried_prefixes() {
    let mut app = configured_app(true);
    let before = app.active_buffer().text().to_string();
    press(&mut app, "v 3 d F12");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-select"));
    assert_eq!(app.active_buffer().text().to_string(), before);
    assert!(app.grammar.pending_count().is_none());
    assert_eq!(app.selected_register, '"');
    press(&mut app, "l");
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn failure_policy_consumes_unbound_input_before_pass_through() {
    for policy in ["pass-to-buffer", "overwrite"] {
        for key in ["x", "Ctrl-a"] {
            let config: Config = serde_yaml::from_str(&format!(
                r#"
editor: {{scratch_markdown: false}}
key-tables:
  text-normal:
    bind:
      F6: {{action: mode-enter, arg: pending}}
  pending: {{leave-on-failure: true, unbound-keys: {policy}}}
"#
            ))
            .unwrap();
            let mut app = App::new(config, None).unwrap();
            app.insert_text("abc");
            app.active_mut()
                .replace_selection(crate::selection::Selection::point(0));
            press(&mut app, &format!("F6 {key}"));
            assert_eq!(
                app.binding_mode_name().as_deref(),
                Some("text-normal"),
                "{policy}: {key}"
            );
            assert_eq!(app.active_buffer().text().to_string(), "abc");
        }
    }
}

#[test]
fn cancelled_input_leaves_a_submode_with_the_failure_policy() {
    for keys in [
        "d f Esc",
        "d 3 f Esc",
        "d 3 Esc",
        "d Z Esc",
        "2 \" a d 3 f Esc",
    ] {
        for (policy, expected) in [(false, "delete-pending"), (true, "text-normal")] {
            let mut app = configured_app(policy);
            let before = app.active_buffer().text().to_string();
            press(&mut app, keys);
            assert_eq!(app.binding_mode_name().as_deref(), Some(expected), "{keys}");
            assert!(app.status.ends_with("cancelled"), "{keys}: {}", app.status);
            assert_eq!(app.grammar.next_count(), None, "{keys}");
            assert_eq!(app.selected_register, '"', "{keys}");
            assert_eq!(app.active_buffer().text().to_string(), before, "{keys}");
        }
    }
    // Taking back the last key is not cancelling.
    let mut app = configured_app(true);
    press(&mut app, "d Z Backspace");
    assert_eq!(app.binding_mode_name().as_deref(), Some("delete-pending"));
    // A key configured to cancel counts, and one that is not a character.
    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {bind: {F6: {action: mode-enter, arg: pending}}}\n  pending: {leave-on-failure: true, bind: {f: find-next-char, g g: move-file-start}}\n  character-input: {bind: {Any-Esc: null, F8: cancel}}\n  prefix: {bind: {Any-Esc: null, F8: cancel}}\n",
    )
    .unwrap();
    for keys in ["F6 f F8", "F6 g F8", "F6 3 F8", "F6 f Left"] {
        let mut app = App::new(config.clone(), None).unwrap();
        assert!(app.key_configuration_errors().is_empty());
        press(&mut app, keys);
        assert_eq!(
            app.binding_mode_name().as_deref(),
            Some("text-normal"),
            "{keys}"
        );
    }
}

/// `find-next-char` fails when there is no such character.
#[test]
fn a_failed_step_can_let_its_program_go_on() {
    for (option, mode, anchor) in [
        // The program stops where it failed, with its operand selected.
        ("", "pending", 0),
        (", continue-on-failure: false", "pending", 0),
        // The rest of it runs.
        (", continue-on-failure: true", "text-normal", 2),
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            r#"
editor: {{scratch_markdown: false}}
key-tables:
  text-normal:
    bind:
      F6: {{action: mode-enter, arg: pending}}
  pending:
    inherits: text-normal
    motions: extend
    after-each: [{{action: find-next-char, arg: z{option}}}, {{action: mode-enter, arg: normal}}, selection-collapse]
    bind:
      F7: {{action: move-right, count: 2}}
"#
        ))
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        app.insert_text("abc\nabc\n");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(0));
        press(&mut app, "F6 F7");
        assert_eq!(app.binding_mode_name().as_deref(), Some(mode), "{option}");
        let range = app.active().selection.primary();
        assert_eq!((range.anchor, range.head), (anchor, 2), "{option}");
        assert!(app.status_error, "{option}: {}", app.status);
        assert!(app.status.contains('z'), "{option}: {}", app.status);
    }
}

#[test]
fn a_binding_that_went_on_after_a_failure_still_skips_its_hook() {
    let config: Config = serde_yaml::from_str(
        r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: pending}
  pending:
    inherits: text-normal
    motions: extend
    leave-on-failure: true
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      F7: [{action: find-next-char, arg: z, continue-on-failure: true}, move-right]
"#,
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.insert_text("abc");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "F6 F7");
    assert_eq!(app.active_buffer().text().to_string(), "abc");
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    assert_eq!(app.active().selection.primary().head, 1);
    assert!(app.status_error);
}
