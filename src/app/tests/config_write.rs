// SPDX-License-Identifier: MPL-2.0

//! `:write-config` and `:write-config!` writing the effective configuration.

use super::*;

/// A unique, empty temporary directory per test.
fn scratch(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = temporary_directory().join(format!(
        "runyte-config-write-{}-{nanos}-{name}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

/// An editor started from `source`, with that file as its loaded config.
fn editor(directory: &Path, source: &str) -> App {
    let path = directory.join("loaded.yaml");
    fs::write(&path, source).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    app
}

#[test]
fn write_config_writes_the_whole_effective_configuration_to_a_given_path() {
    let directory = scratch("given");
    let mut app = editor(
        &directory,
        "# a comment the copy does not keep\neditor:\n  tab_width: 2\ntheme: mine\nthemes:\n  mine:\n    accent: '#123456'\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n",
    );
    let target = directory.join("nested").join("written.yaml");

    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();

    assert!(!app.status_error, "{}", app.status);
    assert!(
        app.status.contains("wrote configuration to")
            && app.status.contains("and 1 file beside it in themes.d"),
        "{}",
        app.status
    );
    let beside = |relative: &str| fs::read_to_string(directory.join("nested").join(relative));
    let text = fs::read_to_string(&target).unwrap();
    assert!(!text.contains("a comment"), "{text}");
    // Themes have files of their own; the keys and every language server
    // are written in the configuration file.
    assert!(!text.contains("\nthemes:"), "{text}");
    assert!(
        text.contains(
            "\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n"
        ),
        "{text}"
    );
    // Only explicit assignments are written, no built-in keys.
    assert!(!text.contains("move-word-forward"), "{text}");
    assert!(text.contains("\nlsp:\n  enable:"), "{text}");
    assert!(!text.contains("servers:"), "{text}");
    assert!(text.contains("\ntheme: mine\n"), "{text}");
    assert!(
        beside("themes.d/mine.yaml")
            .unwrap()
            .contains("accent: '#123456'")
    );
    assert!(
        beside(&format!("themes.d/{}.yaml", crate::config::DEFAULT_THEME)).is_err(),
        "built-in themes are not written"
    );
    assert!(!directory.join("nested").join("keybinds.d").exists());

    let (written, _) = Config::load(Some(&target)).unwrap();
    assert_eq!(written.editor.tab_width, 2);
    assert_eq!(written.theme.as_deref(), Some("mine"));
    assert_eq!(written.themes["mine"].accent, "#123456");
    let keys = compile_configured_keymaps(&written);
    assert!(keys.errors.is_empty(), "{:?}", keys.errors);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn write_config_keeps_an_existing_file_unless_forced() {
    let directory = scratch("existing");
    let mut app = editor(&directory, "editor:\n  tab_width: 3\n");
    let target = directory.join("existing.yaml");
    fs::write(&target, "# hand-written\n").unwrap();

    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(app.status_error);
    assert!(app.status.contains("already exists"), "{}", app.status);
    assert!(app.status.contains(":write-config!"), "{}", app.status);
    assert_eq!(fs::read_to_string(&target).unwrap(), "# hand-written\n");

    app.execute_command(&format!("write-config! {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    // Nothing is written beside a configuration without themes or a preset.
    assert_eq!(
        app.status,
        format!("wrote configuration to {}", target.display())
    );
    let (written, _) = Config::load(Some(&target)).unwrap();
    assert_eq!(written.editor.tab_width, 3);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn write_config_without_a_path_uses_the_per_user_configuration_file() {
    let directory = scratch("default");
    let mut app = App::new(Config::default(), None).unwrap();
    assert_eq!(app.default_config_target, None);

    app.execute_command("write-config").unwrap();
    assert!(app.status_error);
    assert!(
        app.status.contains("no configuration directory"),
        "{}",
        app.status
    );

    let target = directory.join("runyte").join("config.yaml");
    app.default_config_target = Some(target.clone());
    app.execute_command("write-config").unwrap();
    assert!(!app.status_error, "{}", app.status);
    assert!(Config::load(Some(&target)).is_ok());

    app.execute_command("write-config").unwrap();
    assert!(app.status.contains("already exists"), "{}", app.status);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn write_config_writes_the_saved_value_of_a_setting_awaiting_restart() {
    let directory = scratch("restart");
    let mut app = editor(&directory, "editor:\n  mouse: true\n");
    fs::write(directory.join("loaded.yaml"), "editor:\n  mouse: false\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.config.editor.mouse, "the running value is kept");
    let target = directory.join("written.yaml");

    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();

    let (written, _) = Config::load(Some(&target)).unwrap();
    assert!(!written.editor.mouse);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn keymap_export_writes_a_new_fragment_and_never_replaces_a_file() {
    let directory = scratch("keymap-export");
    let mut app = editor(
        &directory,
        "key-tables: {text-normal: {bind: {F6: move-right}}}\n",
    );
    app.default_config_target = Some(directory.join("config.yaml"));
    app.execute_command("keymap-export").unwrap();
    let path = directory.join("keymap.yaml");
    let first = fs::read_to_string(&path).unwrap();
    assert!(first.contains("F6:"));
    assert!(first.contains("move-right"));
    app.execute_command("keymap-export").unwrap();
    assert!(app.status.contains("already exists"), "{}", app.status);
    assert_eq!(first, fs::read_to_string(&path).unwrap());
    app.default_config_target = None;
    app.execute_command("keymap-export").unwrap();
    assert!(app.status.contains("give :keymap-export a path"));
    let nested = directory.join("nested/export.yaml");
    app.execute_command(&format!("keymap-export {}", nested.display()))
        .unwrap();
    assert_eq!(first, fs::read_to_string(nested).unwrap());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn macro_save_load_and_replay_round_trip_without_overwrite() {
    let directory = scratch("macro-save");
    let mut app = editor(&directory, "editor: {scratch_markdown: false}\n");
    app.default_config_target = Some(directory.join("loaded.yaml"));
    app.start_macro_recording('b');
    for key in crate::keymap::macros::parse("ihello<Esc>").unwrap() {
        app.handle_input(InputEvent::Key(key)).unwrap();
    }
    app.stop_macro_recording();
    app.execute_command("macro-save greeting").unwrap();
    let path = directory.join("macros.d/greeting.yaml");
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!app.keymap.macros.contains_key("greeting"));
    app.execute_command("macro-save greeting @b").unwrap();
    assert!(app.status.contains("already exists"), "{}", app.status);
    assert!(app.status.contains(&path.display().to_string()));
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    fs::write(
        directory.join("loaded.yaml"),
        "editor: {scratch_markdown: false}\nkey-tables: {text-normal: {bind: {F6: {macro: greeting}}}}",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.keymap.macros.contains_key("greeting"), "{}", app.status);
    app.execute_command("new").unwrap();
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Function(6))))
        .unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "hello");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn macro_save_refuses_lossy_unfinished_missing_and_invalid_recordings() {
    let directory = scratch("macro-save-refusals");
    let mut app = editor(&directory, "{}");
    app.default_config_target = Some(directory.join("loaded.yaml"));
    app.execute_command("macro-save missing").unwrap();
    assert!(app.status.contains("no completed macro"));
    app.macros
        .insert('a', vec![InputEvent::Text("pasted".into())]);
    app.execute_command("macro-save lossy @a").unwrap();
    assert!(
        app.status.contains("cannot be represented"),
        "{}",
        app.status
    );
    assert!(!directory.join("macros.d").exists());
    app.start_macro_recording('b');
    app.execute_command("macro-save unfinished @b").unwrap();
    assert!(app.status.contains("stop recording"));
    assert!(crate::command::parse_named_command("macro-save", Some("../outside")).is_err());
    assert!(crate::command::parse_named_command("macro-save", Some("okay ab")).is_err());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn macro_save_selects_a_non_last_space_register_explicitly() {
    let directory = scratch("macro-save-space");
    let mut app = editor(&directory, "{}");
    app.macros
        .insert(' ', vec![InputEvent::Key(KeyStroke::char('j'))]);
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('k'))]);
    app.last_recorded_macro = Some('a');
    app.execute_command("macro-save space @<Space>").unwrap();
    let value: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(directory.join("macros.d/space.yaml")).unwrap())
            .unwrap();
    assert_eq!(value["keys"], "j");
    app.macros
        .insert('<', vec![InputEvent::Key(KeyStroke::char('k'))]);
    app.execute_command("macro-save less @<lt>").unwrap();
    assert!(directory.join("macros.d/less.yaml").exists());
    assert!(crate::keymap::macros::save_arguments(r#"quoted @" ""#).is_err());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn copy_macro_selectors_are_explicit_and_round_trip_through_clipboard() {
    let directory = scratch("copy-macro");
    let mut app = editor(
        &directory,
        "keys: {macros: {greeting: {keys: 'ihello<Esc>', description: Hello}}}",
    );
    let clipboard = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    app.set_system_clipboard(Box::new(MemoryClipboard(clipboard.clone())));
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('j'))]);
    app.last_recorded_macro = Some('a');
    for (command, name, keys) in [
        ("copy-macro greeting", "greeting", "ihello<Esc>"),
        ("copy-macro @a custom", "custom", "j"),
        ("copy-macro", "macro-a", "j"),
    ] {
        app.execute_command(command).unwrap();
        let config: Config = serde_yaml::from_str(&clipboard.lock().unwrap()).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            crate::keymap::macros::print(&compiled.keymap.macros[name].keys),
            keys
        );
        if name == "greeting" {
            assert_eq!(
                compiled.keymap.macros[name].description.as_deref(),
                Some("Hello")
            );
        }
    }
    let before = clipboard.lock().unwrap().clone();
    app.execute_command("copy-macro typo").unwrap();
    assert!(app.status.contains("unknown configured macro"));
    assert_eq!(*clipboard.lock().unwrap(), before);
    app.macros.insert('b', vec![InputEvent::ClipboardPaste]);
    app.execute_command("copy-macro @b").unwrap();
    assert!(app.status.contains("cannot be represented"));
    assert_eq!(*clipboard.lock().unwrap(), before);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn macro_list_shows_live_definitions_and_offers_copy_and_save() {
    let directory = scratch("macro-list");
    fs::create_dir_all(directory.join("macros.d")).unwrap();
    fs::write(
        directory.join("macros.d/disk.yaml"),
        "keys: j\ndescription: Disk macro",
    )
    .unwrap();
    let mut app = editor(&directory, "keys: {macros: {inline: 'k'}}");
    app.macros
        .insert('a', vec![InputEvent::Text("paste".into())]);
    app.open_manual(Some("macros"));
    let list = app.list.as_ref().unwrap();
    assert_eq!(list.items.len(), 3);
    assert!(list.items[0].detail.contains("cannot be represented"));
    assert!(list.items.iter().any(|i| i.label == "disk"
        && i.detail.contains("Disk macro")
        && i.detail.contains("macros.d")));
    assert!(
        list.items
            .iter()
            .any(|i| i.label == "inline" && i.detail.contains("config"))
    );
    app.run_list_owned_action(EditorCommand::ListOpenActions)
        .unwrap();
    assert!(
        app.list
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|i| i.label == "Save recording")
    );
    app.run_list_command(EditorCommand::ListNext, 1);
    app.run_list_owned_action(EditorCommand::ListAccept)
        .unwrap();
    assert!(app.command.contains("macro-save macro-a @a"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn help_macros_flow_preserves_the_underlying_editable_view() {
    let directory = scratch("help-macros-flow");
    let source = "editor: {scratch_markdown: false}\nkeys:\n  macros: {sample: j}\nkey-tables:\n  text-normal:\n    bind:\n      F6: {steps: [{action: help, arg: macros}, {action: mode-enter, arg: insert}, {action: insert-text, arg: x}]}\n";
    let config: Config = serde_yaml::from_str(source).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = editor(&directory, source);
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Function(6))))
        .unwrap();
    assert!(app.list.is_some());
    assert_eq!(app.mode, Mode::Insert);
    app.run_list_owned_action(EditorCommand::ListClose).unwrap();
    assert_eq!(text(&app), "x");
    fs::remove_dir_all(directory).unwrap();
}

/// A key table entry naming a plugin command is written as written and
/// loads back, with or without the plugin.
#[test]
fn write_config_keeps_plugin_command_entries_as_written() {
    let directory = scratch("plugin");
    let mut app = editor(
        &directory,
        "key-tables:\n  text-normal:\n    bind:\n      F11:\n        action: plugin.case.upper\n        arg: a b\n      F12: plugin.case.upper\n",
    );
    let target = directory.join("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains(
            "key-tables:\n  text-normal:\n    bind:\n      F11:\n        action: plugin.case.upper\n        arg: a b\n      F12: plugin.case.upper\n"
        ),
        "{text}"
    );
    let reloaded = editor(&directory, &text);
    let program = |app: &App, key: &str| match app.keymap().lookup(
        Mode::Normal,
        &crate::keymap::KeySequence::parse(key).unwrap(),
    ) {
        crate::keymap::Lookup::Exact(binding) => binding.program.clone(),
        _ => panic!("{key} is bound"),
    };
    for key in ["F11", "F12"] {
        assert_eq!(program(&reloaded, key), program(&app, key), "{key}");
    }
}

/// A table under a name renamed in 0.6 is reported and left out, as a
/// removed member is; `:write-config` writes it back as found rather than
/// refusing the file.
#[test]
fn write_config_keeps_a_renamed_table_as_found() {
    let directory = scratch("renamed");
    let mut app = editor(
        &directory,
        "key-tables:\n  normal:\n    bind:\n      F5: save\n  text-normal:\n    bind:\n      F6: save\n",
    );
    let target = directory.join("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains("  normal:\n    bind:\n      F5: save\n"),
        "{text}"
    );
    assert!(
        text.contains("  text-normal:\n    bind:\n      F6: save\n"),
        "{text}"
    );
}
