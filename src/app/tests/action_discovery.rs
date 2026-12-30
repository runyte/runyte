// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::command::discovery;

fn app() -> App {
    App::new(Config::default(), None).unwrap()
}
fn inspect(app: &mut App, keys: &[char]) {
    app.execute_command(discovery::DESCRIBE_KEY).unwrap();
    for &c in keys {
        press(app, c);
    }
}

#[test]
fn describing_edit_quit_and_operand_keys_never_executes_them() {
    for keys in [vec!['d'], vec!['p'], vec!['f'], vec![' ', 'q']] {
        let mut app = app();
        seed(&mut app, "unchanged");
        let buffer = app.active().buffer;
        inspect(&mut app, &keys);
        assert_eq!(app.buffers[buffer].text().to_string(), "unchanged");
        assert!(!app.should_quit);
        assert!(
            app.active_buffer()
                .text()
                .to_string()
                .contains("Inspection did not execute")
        );
        assert!(app.grammar.pending_sequence().is_empty());
    }
}

#[test]
fn describe_prefix_escape_paste_and_changed_context_cancel_without_edits() {
    let mut app = app();
    seed(&mut app, "abc");
    inspect(&mut app, &[' ']);
    assert!(app.describe_key.is_some());
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.describe_key.is_none());
    assert_eq!(app.active_buffer().text().to_string(), "abc");
    inspect(&mut app, &[]);
    app.handle_input(InputEvent::Text("pasted text".into()))
        .unwrap();
    assert_eq!(app.active_buffer().text().to_string(), "abc");
    inspect(&mut app, &[]);
    app.mode = Mode::Select;
    press(&mut app, 'd');
    assert!(app.describe_key.is_none());
    assert_eq!(app.active_buffer().text().to_string(), "abc");
}

#[test]
fn inspected_keys_are_not_recorded_in_a_macro() {
    let mut app = app();
    app.start_describe_key();
    app.recording_macro = Some('a');
    let before = app.macros.get(&'a').cloned();
    press(&mut app, 'd');
    assert_eq!(app.macros.get(&'a').cloned(), before);
    assert!(app.macro_staging.is_empty());
}

#[test]
fn palette_discovery_remembers_insert_mode_and_terminal_child_routing() {
    let mut app = app();
    let id = app.terminals.insert_test_session(80, 24);
    app.active_mut().terminal = Some(id);
    app.mode = Mode::Insert;
    app.open_prompt_with_value(PromptKind::Command, discovery::DESCRIBE_KEY.into());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Insert);
    press(&mut app, 'x');
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Mode: terminal-insert"), "{text}");
    assert!(text.contains("Nothing was sent"), "{text}");
}

#[test]
fn action_browser_inspects_without_running_and_filters_using_scoped_admission() {
    let mut app = app();
    seed(&mut app, "abc");
    let buffer = app.active().buffer;
    app.execute_command(discovery::ACTION_BROWSER).unwrap();
    let list = app.list.as_mut().unwrap();
    for c in "delete-selection".chars() {
        list.push_filter(c);
    }
    assert!(list.selected_preview().is_some());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.buffers[buffer].text().to_string(), "abc");
    assert!(
        app.active_buffer()
            .text()
            .to_string()
            .contains("Character operands")
    );
    assert!(!discovery::admitted_here(
        CommandId::Editor(EditorCommand::DeleteSelection),
        Mode::Insert,
        BindingScope::Terminal
    ));
    assert!(discovery::admitted_here(
        CommandId::Editor(EditorCommand::DirectoryTreeOpen),
        Mode::Normal,
        BindingScope::DirectoryTree
    ));
}

#[test]
fn describe_exact_prefix_waits_for_longer_chord_and_context_changes_cancel() {
    use crate::keymap::{Binding, Keymap};
    let mut app = app();
    app.keymap = std::sync::Arc::new(
        Keymap::new(vec![
            Binding::implemented(
                &[Mode::Normal],
                KeySequence::parse("z").unwrap(),
                EditorCommand::DeleteSelection,
            ),
            Binding::implemented(
                &[Mode::Normal],
                KeySequence::parse("z z").unwrap(),
                EditorCommand::Yank,
            ),
        ])
        .unwrap(),
    );
    seed(&mut app, "abc");
    let buffer = app.active().buffer;
    inspect(&mut app, &['z']);
    assert!(app.describe_key.is_some());
    assert_eq!(app.active().selection, Selection::point(0));
    press(&mut app, 'z');
    assert!(app.describe_key.is_none());
    assert_eq!(app.buffers[buffer].text().to_string(), "abc");
    assert!(app.active_buffer().text().to_string().contains("yank"));
    app.start_describe_key();
    app.keymap = std::sync::Arc::new(crate::keymap::default_keymap().clone());
    press(&mut app, 'd');
    assert!(app.describe_key.is_none());
}

#[test]
fn describe_tree_key_focuses_result_but_cancel_preserves_tree_focus() {
    let mut app = app();
    app.directory_tree.focused = true;
    inspect(&mut app, &[]);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.directory_tree.focused);
    inspect(&mut app, &['j']);
    assert!(!app.directory_tree.focused);
    assert!(
        app.active_buffer()
            .text()
            .to_string()
            .contains("directory-tree")
    );
}

#[test]
fn copy_inspected_binding_uses_clipboard_and_new_capture_clears_it() {
    let mut app = app();
    let clipboard = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    app.set_system_clipboard(Box::new(MemoryClipboard(clipboard.clone())));
    inspect(&mut app, &['l']);
    app.execute_command(discovery::COPY_BINDING).unwrap();
    assert!(clipboard.lock().unwrap().contains("move-right"));
    app.start_describe_key();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.described_binding.is_none());
}

#[test]
fn plugin_binding_is_identified_without_claiming_builtin_source_or_yaml() {
    use crate::keymap::{Binding, BindingTarget, Keymap};
    let mut app = app();
    app.keymap = std::sync::Arc::new(
        Keymap::new(vec![Binding::implemented(
            &[Mode::Normal],
            KeySequence::parse("x").unwrap(),
            BindingTarget::Plugin(42),
        )])
        .unwrap(),
    );
    inspect(&mut app, &['x']);
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("runtime plugin action 42"), "{text}");
    assert!(!text.contains("Source: built-in"));
    assert!(app.described_binding.is_none());
}

#[test]
fn binding_yaml_accepts_a_key_bound_in_a_view_scoped_plugin_layer() {
    use crate::keymap::{Binding, BindingScope, BindingTarget};
    let mut app = app();
    // A view-scoped plugin binding is expanded into one copy per owner mode.
    // Recompiling the copied YAML over that layer used to panic the host.
    let mut binding = Binding::implemented(
        &[Mode::Normal, Mode::Select],
        KeySequence::parse("Enter").unwrap(),
        BindingTarget::Plugin(42),
    );
    binding.scope = BindingScope::Plugin(1);
    app.keymap = std::sync::Arc::new(app.keymap.with_plugin_bindings(vec![binding]).unwrap());
    inspect(&mut app, &['r']);
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Copy with :"), "{text}");
    assert!(
        app.described_binding
            .as_deref()
            .is_some_and(|yaml| yaml.contains("replace")),
        "{:?}",
        app.described_binding
    );
}

#[test]
fn binding_yaml_accepts_a_key_bound_in_a_mode_and_its_custom_child() {
    // A custom mode rebinding a key its parent binds gives two bindings that
    // differ only in their owner mode. Copying either used to panic.
    let mut config: Config = serde_yaml::from_str(
        "key-tables:\n  text-normal:\n    bind:\n      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}\n  delete-pending:\n    inherits: text-normal\n    motions: extend\n    after-each: [cut-selection, {action: mode-enter, arg: normal}]\n    bind:\n      d: select-line\n",
    )
    .unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    inspect(&mut app, &['d']);
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Copy with :"), "{text}");
    assert!(
        app.described_binding
            .as_deref()
            .is_some_and(|yaml| yaml.contains("delete-pending")),
        "{:?}",
        app.described_binding
    );
}

#[test]
fn a_binding_that_runs_a_macro_or_is_written_with_a_variable_can_be_copied() {
    let source = "editor: {scratch_markdown: false}\nkeys:\n  variables: {Go: F7}\n  macros:\n    hi: ihi\n    named: {keys: 'ihi<Esc>', description: Say hi}\n    other: iother\nkey-tables:\n  text-normal:\n    bind:\n      F6: {macro: hi}\n      F8: {macro: named}\n      F9: {macro-keys: 'ihi<Esc>'}\n      Go: {macro: hi}\n";
    for preset in ["", "  preset: vim\n"] {
        let source = source.replace("keys:\n  variables", &format!("keys:\n{preset}  variables"));
        let config: Config = serde_yaml::from_str(&source).unwrap();
        for (number, written, value) in [
            (6, "F6", "macro: hi"),
            (7, "Go", "macro: hi"),
            (8, "F8", "macro: named"),
            (9, "F9", "macro-keys: ihi<Esc>"),
        ] {
            let mut app = App::new(config.clone(), None).unwrap();
            let clipboard = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
            app.set_system_clipboard(Box::new(MemoryClipboard(clipboard.clone())));
            app.execute_command(discovery::DESCRIBE_KEY).unwrap();
            key(&mut app, KeyCode::Function(number), Modifiers::NONE);
            let text = app.active_buffer().text().to_string();
            assert!(text.contains("Copy with :"), "{text}");
            app.execute_command(discovery::COPY_BINDING).unwrap();
            // Only the binding, without the definition of its macro.
            assert_eq!(
                *clipboard.lock().unwrap(),
                format!(
                    "key-tables:\n  text-normal:\n    bind:\n      {written}:\n        {value}\n"
                ),
            );
        }
    }
}

#[test]
fn default_help_keys_start_discovery_without_executing_inspected_input() {
    let mut app = app();
    seed(&mut app, "abc");
    let source = app.active().buffer;
    for c in [' ', 'h', 'k'] {
        press(&mut app, c);
    }
    assert!(app.describe_key.is_some());
    press(&mut app, 'd');
    assert_eq!(app.buffers[source].text().to_string(), "abc");
    for c in [' ', 'h', 'a'] {
        press(&mut app, c);
    }
    assert!(app.list.is_some());
}

#[test]
fn describe_mode_shows_effective_values_and_inheritance_without_editing() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {selection-extent: linewise, leave-on-failure: true, insert-exit-previous: true, include-empty-row-break: true, stop-at-final-line-break: true, collapse-on-prompt-cancel: true, escape-runs-after-count: true}\n  custom: {inherits: text-normal, display-name: Custom}\nbuffer-types: {text: custom}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "unchanged");
    let buffer = app.active().buffer;
    assert_eq!(app.mode_display_name(), "Custom");
    app.execute_command("describe-mode").unwrap();
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Describe mode: custom"), "{text}");
    assert!(text.contains("custom → text-normal → modal → common"));
    assert!(text.contains("display-name: Custom"));
    assert!(text.contains("selection-extent: linewise"));
    assert!(text.contains("configuration key-tables.text-normal.selection-extent"));
    assert!(text.contains(
        "leave-on-failure: true\n  Source: configuration key-tables.text-normal.leave-on-failure"
    ));
    assert!(text.contains(
        "insert-exit-previous: true\n  Source: configuration key-tables.text-normal.insert-exit-previous"
    ));
    assert!(text.contains(
        "include-empty-row-break: true\n  Source: configuration key-tables.text-normal.include-empty-row-break"
    ));
    assert!(text.contains(
        "stop-at-final-line-break: true\n  Source: configuration key-tables.text-normal.stop-at-final-line-break"
    ));
    assert!(text.contains(
        "collapse-on-prompt-cancel: true\n  Source: configuration key-tables.text-normal.collapse-on-prompt-cancel"
    ));
    assert!(text.contains(
        "escape-runs-after-count: true\n  Source: configuration key-tables.text-normal.escape-runs-after-count"
    ));
    assert!(text.contains("configuration key-tables.custom.display-name"));
    assert!(text.contains("unbound-keys: report\n  Source: schema default"));
    assert_eq!(app.buffers[buffer].text().to_string(), "unchanged");
}

#[test]
fn describe_mode_does_not_attribute_rejected_properties_to_configuration() {
    let config: Config =
        serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables: {text-normal: {display-name: Rejected, inherits: missing}}\n")
            .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("display-name: NOR"), "{text}");
    assert!(
        text.contains("preset key-tables.text-normal.display-name"),
        "{text}"
    );
    assert!(
        !text.contains("configuration key-tables.text-normal"),
        "{text}"
    );
}

#[test]
fn describe_mode_keeps_accepted_sources_when_config_reloads_without_the_keymap() {
    let mut config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables: {text-normal: {display-name: Accepted, motions: extend}}\n").unwrap();
    for property in ["display-name", "motions"] {
        config.key_sources.0.insert(
            vec!["modes".into(), "text-normal".into(), property.into()],
            crate::config::KeySourceLocation {
                file: "accepted.yaml".into(),
                line: Some(3),
            },
        );
    }
    let mut app = App::new(config, None).unwrap();
    // Plugin collision rollback retains the accepted map while other config
    // sections and their source locations advance to the new document.
    for location in app.config.key_sources.0.values_mut() {
        location.file = "rejected.yaml".into();
        location.line = Some(20);
    }
    app.execute_command("describe-mode").unwrap();
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("display-name: Accepted"), "{text}");
    assert_eq!(text.matches("accepted.yaml:3").count(), 2, "{text}");
    assert!(!text.contains("rejected.yaml"), "{text}");
}

#[test]
fn retained_binding_discovery_names_and_copies_the_actual_recipient() {
    let config: Config = serde_yaml::from_str(
        "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette}}}",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.open_help();
    inspect(&mut app, &['j']);
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Supplying mode: help-normal\n"), "{text}");
    let yaml: serde_yaml::Value =
        serde_yaml::from_str(app.described_binding.as_deref().unwrap()).unwrap();
    assert_eq!(
        yaml["key-tables"]["help-normal"]["bind"]["j"].as_str(),
        Some("move-down")
    );
}

#[test]
fn imported_binding_discovery_names_the_supplier() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables: {shared: {bind: {Q: move-left}}, text-normal: {use-bindings: [shared]}}").unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    inspect(&mut app, &['Q']);
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("Supplying mode: shared"), "{text}");
    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let text = app.active_buffer().text().to_string();
    assert!(text.contains("use-bindings: [shared]"), "{text}");
    assert!(
        text.contains("configuration key-tables.text-normal.use-bindings"),
        "{text}"
    );
}

#[test]
fn preset_bindings_name_the_preset_and_can_be_copied() {
    let config: Config = serde_yaml::from_str(
        "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      Z: undo\n",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    inspect(&mut app, &['x']);
    let text = app.active_buffer().text().to_string();
    assert!(
        text.contains("Source: Vim-style preset (key-tables.vim-normal.bind.x)"),
        "{text}"
    );
    assert!(
        app.described_binding
            .as_ref()
            .is_some_and(|yaml| yaml.contains("vim-normal")),
        "{text}"
    );
    // The person's own binding keeps its configuration source.
    let mut app = App::new(
        serde_yaml::from_str(
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      Z: undo\n",
        )
        .unwrap(),
        None,
    )
    .unwrap();
    inspect(&mut app, &['Z']);
    let text = app.active_buffer().text().to_string();
    assert!(
        text.contains("Source: configuration key-tables.vim-normal.bind.Z"),
        "{text}"
    );
}

#[test]
fn a_preset_binding_kept_under_a_mistake_names_the_preset() {
    let config: Config = serde_yaml::from_str(
        "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {x: does-not-exist}}}",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    inspect(&mut app, &['x']);
    let text = app.active_buffer().text().to_string();
    assert!(
        text.contains("Source: Vim-style preset (key-tables.vim-normal.bind.x)"),
        "{text}"
    );
    let yaml = app.described_binding.as_ref().expect("a copy of the key");
    assert!(!yaml.contains("does-not-exist"), "{yaml}");
}

#[test]
fn describing_a_key_and_a_mode_names_their_own_lines_below_a_comment() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("config.yaml");
    fs::write(
        &path,
        "key-tables:\n  # my modes\n  text-normal: # renamed\n    display-name: Edit\n    # my keys\n    bind: # more\n      F6: move-right\neditor: {scratch_markdown: false}\n",
    )
    .unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    app.execute_command(discovery::DESCRIBE_KEY).unwrap();
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    let text = app.active_buffer().text().to_string();
    let source = format!(
        "Source: {}:7 (key-tables.text-normal.bind.F6)",
        path.display()
    );
    assert!(text.contains(&source), "{text}");

    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let text = app.active_buffer().text().to_string();
    let source = format!("display-name: Edit\n  Source: {}:4\n", path.display());
    assert!(text.contains(&source), "{text}");
}
