// SPDX-License-Identifier: MPL-2.0

//! `:config-reload` against an edited configuration file.
//!
//! These drive the editor directly rather than a host, because every effect a
//! reload has on editor state — settings, theme, bindings, and the language
//! server definitions the editor forwards — belongs to `App`. Configured
//! plugin lifecycle is the host's half and is covered beside it.

use super::*;
use crate::config::{IndentStyle, RunMode};
use crate::keymap::{Key, KeySequence, Lookup};
use crate::lsp::LspCommand;

/// A unique temporary configuration path per test.
fn config_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    temporary_directory().join(format!(
        "runyte-config-reload-{}-{nanos}-{name}",
        std::process::id()
    ))
}

/// An editor started from `source`, with that file as its loaded config.
fn editor(name: &str, source: &str) -> (App, PathBuf) {
    let path = config_path(name);
    fs::write(&path, source).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    (app, path)
}

#[test]
fn an_edited_setting_takes_effect_without_restarting() {
    let (mut app, path) = editor("tab-width.yaml", "editor:\n  tab_width: 4\n");
    assert_eq!(app.config.editor.tab_width, 4);

    fs::write(&path, "editor:\n  tab_width: 8\n  soft_wrap: true\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.config.editor.tab_width, 8);
    assert!(app.config.editor.soft_wrap);
    assert_eq!(app.persisted_config.editor.tab_width, 8);
    assert!(!app.status_error, "{}", app.status);
    assert!(app.status.contains("reloaded config"), "{}", app.status);
    fs::remove_file(path).unwrap();
}

#[test]
fn indent_style_reload_updates_the_live_key_registry_and_rejects_unknown_values() {
    let (mut app, path) = editor("indent.yaml", "editor:\n  indent: spaces\n");
    let description = |app: &App, key: Key| {
        let Lookup::Exact(binding) = app.keymap().lookup(Mode::Insert, &KeySequence::from(key))
        else {
            panic!("insert binding is missing");
        };
        binding.description.to_string()
    };
    let tab = Key::plain(KeyCode::Tab);
    let other = Key::new(KeyCode::BackTab, Modifiers::SHIFT);
    assert!(description(&app, tab).contains("spaces to the next tab stop (indent: spaces)"));
    assert!(description(&app, other).contains("a tab (indent: spaces)"));

    fs::write(&path, "editor:\n  indent: tabs\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.config.editor.indent, IndentStyle::Tabs);
    assert!(description(&app, tab).contains("a tab (indent: tabs)"));
    assert!(description(&app, other).contains("spaces to the next tab stop (indent: tabs)"));

    app.open_setting_values(SettingId::EditorIndent);
    assert_eq!(
        app.list_actions
            .iter()
            .filter_map(|action| match action {
                ListAction::SettingValue {
                    setting: SettingId::EditorIndent,
                    value: SettingValue::Indent(value),
                } => Some(*value),
                _ => None,
            })
            .collect::<Vec<_>>(),
        IndentStyle::ALL
    );
    let spaces = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Indent(IndentStyle::Spaces),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = spaces;
    app.preview_selected_setting_value();
    assert_eq!(app.config.editor.indent, IndentStyle::Spaces);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.config.editor.indent, IndentStyle::Tabs);

    fs::write(&path, "editor:\n  indent: mixed\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.status_error);
    assert_eq!(app.config.editor.indent, IndentStyle::Tabs);
    fs::remove_file(path).unwrap();
}

#[test]
fn an_invalid_replacement_leaves_the_running_configuration_untouched() {
    let (mut app, path) = editor("invalid.yaml", "editor:\n  tab_width: 4\n");

    fs::write(&path, "editor:\n  tab_width: 99\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.config.editor.tab_width, 4);
    assert_eq!(app.persisted_config.editor.tab_width, 4);
    assert!(app.status_error);
    assert!(
        app.status.contains("tab_width must be between 1 and 16"),
        "{}",
        app.status
    );
    assert!(
        app.status.contains("running configuration is unchanged"),
        "{}",
        app.status
    );

    fs::write(&path, "editor:\n  tab_width: [not, a, number]\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.config.editor.tab_width, 4);
    assert!(app.status_error);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_theme_that_cannot_be_resolved_keeps_the_one_on_screen() {
    let (mut app, path) = editor("theme.yaml", "theme: gruvbox\neditor:\n  tab_width: 4\n");
    assert_eq!(app.theme_name, "gruvbox");

    fs::write(&path, "theme: no-such-theme\neditor:\n  tab_width: 8\n").unwrap();
    app.execute_command("config-reload").unwrap();

    // The unrelated setting still lands; only the theme is held back, and the
    // name that could not be built remains what the file says is saved.
    assert_eq!(app.theme_name, "gruvbox");
    assert_eq!(app.config.editor.tab_width, 8);
    assert_eq!(app.persisted_config.theme.as_deref(), Some("no-such-theme"));
    assert!(
        app.status.contains("theme unavailable; keeping gruvbox"),
        "{}",
        app.status
    );
    assert!(
        app.notifications()
            .entries()
            .iter()
            .any(|entry| entry.title == "Theme unavailable")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_resolvable_theme_is_adopted_by_the_editor_and_its_terminals() {
    let (mut app, path) = editor("theme-ok.yaml", "theme: gruvbox\n");
    assert_eq!(app.theme_name, "gruvbox");

    fs::write(&path, "theme: matrix\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.theme_name, "matrix");
    assert_eq!(
        app.theme.background,
        app.config.resolve_theme("matrix").unwrap().background
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_reload_reports_a_deprecated_mode_spelling_and_names_its_replacement() {
    let (mut app, path) = editor("deprecated-mode.yaml", "mode: ide\n");
    let deprecated = |app: &App| {
        app.notifications()
            .entries()
            .iter()
            .filter(|entry| entry.title == "Deprecated setting")
            .map(|entry| entry.body.clone())
            .collect::<Vec<_>>()
    };
    assert!(deprecated(&app).is_empty());

    fs::write(&path, "workspace:\n  mode: persistent\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(
        deprecated(&app),
        ["workspace.mode is deprecated; replace it with mode: mux"]
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_setting_read_at_startup_stays_effective_and_is_reported_as_saved() {
    let (mut app, path) = editor("startup-bound.yaml", "workspace:\n  mode: standalone\n");
    assert_eq!(app.config.mode(), RunMode::Ide);

    fs::write(
        &path,
        "workspace:\n  mode: persistent\neditor:\n  mouse: false\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();

    // Effective values are what this process is actually doing.
    assert_eq!(app.config.mode(), RunMode::Ide);
    assert!(app.config.editor.mouse);
    // Saved values are what the file now says, so the settings page offers them.
    assert_eq!(app.persisted_config.mode(), RunMode::Mux);
    assert!(!app.persisted_config.editor.mouse);
    assert!(!app.status_error, "{}", app.status);
    assert!(
        app.status
            .contains("restart required for editor.mouse, mode"),
        "{}",
        app.status
    );
    assert!(
        app.notifications()
            .entries()
            .iter()
            .any(|entry| entry.title == "Restart required"),
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_changed_keys_section_reaches_dispatch_help_and_hints_together() {
    let (mut app, path) = editor("keys.yaml", "editor:\n  tab_width: 4\n");
    assert_eq!(
        app.keymap().variables().single_key("Leader").unwrap(),
        Key::char(' ')
    );

    fs::write(&path, "keys:\n  variables:\n    Leader: Ctrl-x\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(
        app.keymap().variables().single_key("Leader").unwrap(),
        Key::ctrl('x')
    );
    // Help and key hints read the same keymap dispatch does, so an actionable
    // message spells the reloaded binding rather than the built-in one.
    assert!(
        app.key_text(crate::key_spelling::actionable::HELP)
            .contains("Ctrl-x"),
        "{}",
        app.key_text(crate::key_spelling::actionable::HELP)
    );

    // Removing the section returns dispatch to the built-in registry.
    fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(
        app.keymap().variables().single_key("Leader").unwrap(),
        Key::char(' ')
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn rejected_key_entries_are_counted_without_failing_the_reload() {
    let (mut app, path) = editor("keys-bad.yaml", "editor:\n  tab_width: 4\n");

    fs::write(&path, "keys:\n  variables:\n    Leader: q\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert!(!app.status_error, "{}", app.status);
    assert!(
        app.status.contains("key binding entries rejected"),
        "{}",
        app.status
    );
    fs::remove_file(path).unwrap();
}

/// Every reload hands the manager the definitions the file now holds.
///
/// It is sent unconditionally rather than only when the editor thinks they
/// changed: the manager is the side that compares them and restarts only what
/// differs (`tests/lsp_client.rs` covers that), and an unconditional send means
/// running the command again is all it takes to recover from a dropped one.
#[test]
fn every_reload_hands_the_language_server_manager_the_saved_definitions() {
    let (mut app, path) = editor(
        "lsp.yaml",
        "lsp:\n  markdown:\n    command: marksman\n    args: [\"server\"]\n",
    );
    let (handle, mut queue) = crate::lsp::command_channel();
    app.attach_lsp(handle);

    fs::write(
        &path,
        "editor:\n  tab_width: 8\nlsp:\n  markdown:\n    command: other-server\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();

    let command = queue.try_recv().expect("reconfiguration is forwarded");
    let LspCommand::Reconfigure(config) = command else {
        panic!("expected a reconfiguration");
    };
    assert_eq!(
        config.servers["markdown"].command,
        PathBuf::from("other-server")
    );
    assert!(config.servers["markdown"].args.is_empty());
    // The built-in servers a load merges in travel with it.
    assert!(config.servers.contains_key("rust"));
    assert!(!app.status_error, "{}", app.status);
    fs::remove_file(path).unwrap();
}

/// A manager that cannot take the message says so rather than leaving the
/// editor and the servers quietly describing different configurations.
#[test]
fn a_refused_reconfiguration_is_reported_instead_of_being_dropped() {
    let (mut app, path) = editor("lsp-full.yaml", "editor:\n  tab_width: 4\n");
    let (handle, queue) = crate::lsp::command_channel();
    app.attach_lsp(handle);
    drop(queue);

    fs::write(&path, "editor:\n  tab_width: 8\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.config.editor.tab_width, 8, "the reload still lands");
    assert!(
        app.status.contains("language servers not reconfigured"),
        "{}",
        app.status
    );
    assert!(
        app.notifications()
            .entries()
            .iter()
            .any(|entry| entry.title == "Language servers not reconfigured")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_deleted_configuration_file_is_refused_rather_than_reset_to_defaults() {
    let (mut app, path) = editor("deleted.yaml", "editor:\n  tab_width: 4\n");

    fs::remove_file(&path).unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.config.editor.tab_width, 4);
    assert!(app.status_error);
    assert!(app.status.contains("no longer exists"), "{}", app.status);
}

#[test]
fn a_configuration_file_created_after_startup_reloads_from_it() {
    let path = config_path("created.yaml");
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);

    app.execute_command("config-reload").unwrap();
    assert!(!app.status_error, "{}", app.status);
    assert!(app.status.contains("reloaded config"), "{}", app.status);

    fs::write(&path, "editor:\n  tab_width: 7\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.config.editor.tab_width, 7);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_theme_file_edited_after_startup_reloads_without_a_configuration_file() {
    // A directory of its own, so no other test's files beside a
    // configuration are read here.
    let root = config_path("fragments-only");
    fs::create_dir_all(root.join("themes.d")).unwrap();
    let path = root.join("config.yaml");
    let theme = root.join("themes.d").join("mine.yaml");
    fs::write(&theme, "accent: '#000001'\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    assert_eq!(app.config.themes["mine"].accent, "#000001");

    fs::write(&theme, "accent: '#000002'\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.config.themes["mine"].accent, "#000002");
    assert!(!path.exists());

    // Once a configuration file has been read, losing it is still refused
    // rather than falling back to the files beside it alone.
    fs::write(&path, "editor:\n  tab_width: 7\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.config.editor.tab_width, 7);
    fs::remove_file(&path).unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.status.contains("no longer exists"), "{}", app.status);
    assert_eq!(app.config.editor.tab_width, 7);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_keybinds_directory_is_reported_at_load_and_reload_and_not_read() {
    let root = config_path("keybinds");
    fs::create_dir_all(root.join("keybinds.d")).unwrap();
    let path = root.join("config.yaml");
    fs::write(
        &path,
        "key-tables:\n  text-normal:\n    bind:\n      F6: undo\n",
    )
    .unwrap();
    fs::write(
        root.join("keybinds.d").join("normal.yaml"),
        "bind:\n  normal:\n    F5: save\n    F6: redo\n",
    )
    .unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    // It rejects no entry of the keys, and the status does not say so.
    assert!(
        app.status.contains("key binding configuration reported")
            && !app.status.contains("entries rejected"),
        "{}",
        app.status
    );
    app.note_loaded_config(&path);
    let lookup = |app: &App, key: u8| match app.keymap().lookup(
        Mode::Normal,
        &KeySequence::from(Key::plain(KeyCode::Function(key))),
    ) {
        Lookup::Exact(binding) => Some(binding.target.name()),
        _ => None,
    };
    let reported = |app: &App| {
        app.key_configuration_errors()
            .iter()
            .filter(|error| error.starts_with("keybinds.d was removed in 0.6"))
            .count()
    };
    assert_eq!(reported(&app), 1, "{:?}", app.key_configuration_errors());
    assert_eq!(app.key_configuration_errors().len(), 1);
    assert_eq!(lookup(&app, 5), None);
    assert_eq!(lookup(&app, 6), Some("undo"));

    app.execute_command("config-reload").unwrap();
    assert_eq!(reported(&app), 1, "{:?}", app.key_configuration_errors());
    assert_eq!(lookup(&app, 6), Some("undo"));

    fs::remove_dir_all(root.join("keybinds.d")).unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reloading_without_a_loaded_configuration_path_reports_why() {
    let mut app = App::new(Config::default(), None).unwrap();

    app.execute_command("config-reload").unwrap();

    assert!(app.status_error);
    assert!(
        app.status.contains("no configuration file is loaded"),
        "{}",
        app.status
    );
}

#[test]
fn a_reloaded_notification_limit_reaches_the_retained_history() {
    let (mut app, path) = editor(
        "notifications.yaml",
        "notifications:\n  history_limit: 50\n",
    );

    fs::write(&path, "notifications:\n  history_limit: 10\n").unwrap();
    app.execute_command("config-reload").unwrap();

    assert_eq!(app.config.notifications.history_limit, 10);
    for index in 0..14 {
        app.push_notification(crate::notification::NotificationDraft::new(
            crate::notification::NotificationSeverity::Info,
            "Test",
            format!("Entry {index}"),
            "body",
        ));
    }
    assert_eq!(app.notifications().entries().len(), 10);
    fs::remove_file(path).unwrap();
}

#[test]
fn every_startup_bound_setting_is_kept_and_named_on_its_own() {
    /// The key, a file asking for a different value, and what proves the
    /// running value survived the reload.
    struct Kept {
        key: &'static str,
        source: &'static str,
        effective: fn(&App) -> bool,
    }
    let kept = [
        Kept {
            key: "lsp.enable",
            source: "lsp:\n  enable: false\n",
            effective: |app| app.config.lsp.enable,
        },
        Kept {
            key: "workspace.state",
            source: "workspace:\n  state: .elsewhere\n",
            effective: |app| app.config.workspace.state.as_os_str() == ".runyte",
        },
        Kept {
            key: "mcp.default_grants",
            source: "mcp:\n  default_grants:\n    agent: [terminal_read]\n",
            effective: |app| app.config.mcp.default_grants.is_empty(),
        },
        Kept {
            key: "workspace.state_anchor",
            source: "workspace:\n  state_anchor: profile\n",
            effective: |app| app.config.workspace.state_anchor.is_none(),
        },
    ];
    for Kept {
        key,
        source,
        effective,
    } in kept
    {
        let (mut app, path) = editor("startup-bound-one.yaml", "editor:\n  tab_width: 4\n");
        fs::write(&path, source).unwrap();
        app.execute_command("config-reload").unwrap();

        assert!(effective(&app), "{key} was adopted instead of held back");
        assert!(!app.status_error, "{}", app.status);
        assert!(
            app.status.contains(&format!("restart required for {key}")),
            "{key}: {}",
            app.status
        );
        // One key reads as one key, not as a list of one.
        let restart = app
            .notifications()
            .entries()
            .iter()
            .find(|entry| entry.title == "Restart required")
            .expect("the retained report names it too");
        assert!(
            restart.body.contains(&format!("{key} is read at startup")),
            "{key}: {}",
            restart.body
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn an_explorer_setting_reaches_open_explorers_and_nothing_else_disturbs_them() {
    let directory = config_path("explorer-root");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("visible.txt"), "").unwrap();
    fs::write(directory.join(".hidden"), "").unwrap();

    let (mut app, path) = editor("explorer.yaml", "editor:\n  tab_width: 4\n");
    app.project_root.clone_from(&directory);
    app.working_directory.clone_from(&directory);
    app.execute_command("explorer").unwrap();
    assert!(app.active_buffer().is_directory());
    let listing = |app: &App| app.active_buffer().to_string();
    assert!(!listing(&app).contains(".hidden"));
    let before = listing(&app);

    // An edit that says nothing about explorers leaves the listing untouched.
    fs::write(&path, "editor:\n  tab_width: 8\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(listing(&app), before);

    fs::write(
        &path,
        "editor:\n  tab_width: 8\n  show_hidden_files: true\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(listing(&app).contains(".hidden"), "{}", listing(&app));

    fs::remove_file(path).unwrap();
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_unchanged_plugins_section_asks_the_host_for_nothing() {
    let entry = "plugins:\n  - id: demo\n    enabled: false\n    executable: /opt/demo\n";
    let (mut app, path) = editor("plugins.yaml", entry);
    assert!(!app.plugins.configuration_reload);

    fs::write(&path, format!("editor:\n  tab_width: 8\n{entry}")).unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(
        !app.plugins.configuration_reload,
        "an unrelated edit must not put every configured plugin through reconciliation"
    );

    fs::write(
        &path,
        "plugins:\n  - id: demo\n    enabled: true\n    executable: /opt/demo\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.plugins.configuration_reload);
    fs::remove_file(path).unwrap();
}

#[test]
fn auto_close_setting_previews_rolls_back_persists_and_reloads() {
    let (mut app, path) = editor("pairs.yaml", "# kept\neditor:\n  auto_close: false\n");
    assert!(!app.config.editor.auto_close);
    for commit in [false, true] {
        app.open_setting_values(SettingId::EditorAutoClose);
        let yes = app
            .list_actions
            .iter()
            .position(|action| {
                matches!(
                    action,
                    ListAction::SettingValue {
                        setting: SettingId::EditorAutoClose,
                        value: SettingValue::Boolean(true)
                    }
                )
            })
            .unwrap();
        app.list.as_mut().unwrap().selected = yes;
        app.preview_selected_setting_value();
        assert!(app.config.editor.auto_close);
        key(
            &mut app,
            if commit {
                KeyCode::Enter
            } else {
                KeyCode::Escape
            },
            Modifiers::NONE,
        );
        assert_eq!(app.config.editor.auto_close, commit);
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# kept\neditor:\n  auto_close: true\n"
    );
    fs::write(&path, "editor:\n  auto_close: false\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(!app.config.editor.auto_close);
    fs::remove_file(path).unwrap();
}

#[test]
fn action_bindings_reload_and_cancel_pending_sequences() {
    let (mut app, path) = editor(
        "actions.yaml",
        "key-tables:\n  text-normal:\n    bind:\n      F1 x: move-right\n",
    );
    seed(&mut app, "abc");
    key(&mut app, KeyCode::Function(1), Modifiers::NONE);
    fs::write(
        &path,
        "key-tables:\n  text-normal:\n    bind:\n      F1: [move-right, move-right]\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    key(&mut app, KeyCode::Function(1), Modifiers::NONE);
    assert_eq!(cursor(&app).col, 2);
    fs::remove_file(path).unwrap();
}

#[test]
fn auto_close_terminal_setting_previews_rolls_back_persists_and_reloads() {
    let (mut app, path) = editor(
        "terminal-retention.yaml",
        "# kept\neditor:\n  auto_close_terminal: false\n",
    );
    assert!(!app.config.editor.auto_close_terminal);
    for commit in [false, true] {
        app.open_setting_values(SettingId::EditorAutoCloseTerminal);
        let yes = app
            .list_actions
            .iter()
            .position(|action| {
                matches!(
                    action,
                    ListAction::SettingValue {
                        setting: SettingId::EditorAutoCloseTerminal,
                        value: SettingValue::Boolean(true)
                    }
                )
            })
            .unwrap();
        app.list.as_mut().unwrap().selected = yes;
        app.preview_selected_setting_value();
        assert!(app.config.editor.auto_close_terminal);
        key(
            &mut app,
            if commit {
                KeyCode::Enter
            } else {
                KeyCode::Escape
            },
            Modifiers::NONE,
        );
        assert_eq!(app.config.editor.auto_close_terminal, commit);
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# kept\neditor:\n  auto_close_terminal: true\n"
    );
    fs::write(&path, "editor:\n  auto_close_terminal: false\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(!app.config.editor.auto_close_terminal);
    fs::remove_file(path).unwrap();
}

#[test]
fn native_cursor_setting_is_off_by_default_persists_and_reloads() {
    let (mut app, path) = editor("native-cursor.yaml", "# kept\n");
    assert!(!app.config.editor.native_cursor);
    app.open_setting_values(SettingId::EditorNativeCursor);
    let yes = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    setting: SettingId::EditorNativeCursor,
                    value: SettingValue::Boolean(true)
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = yes;
    app.preview_selected_setting_value();
    assert!(app.config.editor.native_cursor);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# kept\neditor:\n  native_cursor: true\n"
    );
    fs::write(&path, "# kept\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(!app.config.editor.native_cursor);
    fs::remove_file(path).unwrap();
}

#[test]
fn font_size_reload_preserves_running_value_and_records_next_window_default() {
    let (mut app, path) = editor("font-size.yaml", "editor:\n  font_size: 15\n");
    fs::write(&path, "editor:\n  font_size: 21\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.config.editor.font_size, 15);
    assert_eq!(app.persisted_config.editor.font_size, 21);
    assert!(
        app.status.contains("restart required for editor.font_size"),
        "{}",
        app.status
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn terminal_scrollback_applies_at_start_reload_and_persist_without_replacing_review() {
    let (mut app, path) = editor(
        "terminal-history.yaml",
        "terminal:\n  scrollback_lines: 3\n",
    );
    let id = app.terminals.insert_test_session(10, 2);
    app.apply_terminal_output(TerminalOutput::Bytes {
        id,
        bytes: b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix".to_vec(),
    });
    assert_eq!(app.terminals.get(id).unwrap().scrollback_rows(), 3);
    app.terminals
        .get_mut(id)
        .unwrap()
        .search_review("three", false)
        .unwrap();
    fs::write(&path, "terminal:\n  scrollback_lines: 1\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.terminals.get(id).unwrap().scrollback_rows(), 1);
    assert_eq!(
        app.terminals.get_mut(id).unwrap().review_selection_text(),
        "three"
    );
    assert!(
        app.persist_selected_setting(SettingId::TerminalScrollbackLines, SettingValue::Integer(0))
    );
    assert_eq!(app.terminals.get(id).unwrap().scrollback_rows(), 0);
    assert_eq!(
        app.terminals.get_mut(id).unwrap().review_selection_text(),
        "three"
    );
    assert_eq!(
        Config::load(Some(&path))
            .unwrap()
            .0
            .terminal
            .scrollback_lines,
        0
    );
    let next = app.terminals.insert_test_session(10, 2);
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: next,
        bytes: b"a\r\nb\r\nc".to_vec(),
    });
    assert_eq!(app.terminals.get(next).unwrap().scrollback_rows(), 0);
    fs::write(&path, "terminal:\n  scrollback_lines: 100001\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.status_error);
    assert_eq!(app.config.terminal.scrollback_lines, 0);
    fs::remove_file(path).unwrap();
}

#[test]
fn focus_enabled_sets_the_startup_state_that_the_toggle_flips() {
    let (mut app, path) = editor("focus-enabled.yaml", "focus:\n  enabled: true\n");
    assert!(app.config.focus.enabled);
    app.execute_command("focus").unwrap();
    assert!(!app.config.focus.enabled);
    assert!(app.status.contains("focus mode disabled"), "{}", app.status);
    // The toggle is session state, like `Space p s`: the saved value is untouched.
    assert!(app.persisted_config.focus.enabled);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "focus:\n  enabled: true\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn focus_reload_adopts_the_file_toggle_and_tuning_and_rejects_invalid_values() {
    let (mut app, path) = editor("focus.yaml", "focus:\n  radius: 3\n");
    app.execute_command("focus").unwrap();
    assert!(app.config.focus.enabled);
    fs::write(&path, "focus:\n  radius: 3\n").unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(
        !app.config.focus.enabled,
        "a reload replaces the toggle with the file's value"
    );
    fs::write(
        &path,
        "focus:\n  enabled: true\n  fade_distance: 8\n  minimum_opacity: 40\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.config.focus.enabled);
    assert_eq!(app.config.focus.fade_distance, 8);
    assert_eq!(app.config.focus.minimum_opacity, 40);
    for invalid in [
        "fade_distance: 0",
        "minimum_opacity: 101",
        "inactive_opacity: 101",
    ] {
        fs::write(&path, format!("focus:\n  {invalid}\n")).unwrap();
        app.execute_command("config-reload").unwrap();
        assert!(app.status_error);
        assert_eq!(app.config.focus.minimum_opacity, 40);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn unrelated_reload_reuses_compilation_and_key_edits_invalidate_it() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      F6: move-left\n";
    let (mut app, path) = editor("cached-keymap.yaml", source);
    let previous = app.keymap_compilation.1.keymaps.as_ref().unwrap()[0].clone();
    fs::write(
        &path,
        format!("{source}editor:\n  preview_theme_colors: false\n"),
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(!app.config.editor.preview_theme_colors);
    assert!(Arc::ptr_eq(
        &previous,
        &app.keymap_compilation.1.keymaps.as_ref().unwrap()[0]
    ));
    fs::write(&path, source.replace("move-left", "move-right")).unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(!Arc::ptr_eq(
        &previous,
        &app.keymap_compilation.1.keymaps.as_ref().unwrap()[0]
    ));
    let Lookup::Exact(binding) = app
        .keymap
        .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap())
    else {
        panic!("updated binding missing");
    };
    assert_eq!(binding.target, EditorCommand::MoveRight.into());
    fs::remove_file(path).unwrap();
}

#[test]
fn cached_rejected_entries_keep_reload_diagnostics() {
    let source =
        "key-tables:\n  text-normal:\n    bind:\n      F6: no-such-action\n      F7: yank\n";
    let (mut app, path) = editor("cached-rejection.yaml", source);
    let errors = app.keymap_compilation.1.errors.clone();
    assert!(!errors.is_empty());
    for _ in 0..2 {
        app.execute_command("config-reload").unwrap();
        assert_eq!(app.keymap_compilation.1.errors, errors);
        assert!(
            app.status.contains("1 key binding entries rejected"),
            "{}",
            app.status
        );
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn mode_property_sources_follow_unchanged_declarations_on_reload() {
    let source =
        "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {display-name: Custom}\n";
    let (mut app, path) = editor("mode-sources.yaml", source);
    let location = |app: &App| {
        app.keymap
            .mode_graph()
            .unwrap()
            .property_source("text-normal", "display-name")
            .unwrap()
            .line
    };
    assert_eq!(location(&app), Some(3));
    fs::write(&path, format!("# moved\n# down\n{source}")).unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(location(&app), Some(5));
    fs::remove_file(path).unwrap();
}

#[test]
fn saving_the_key_preset_switches_the_running_keys_without_a_preview() {
    use crate::settings::KeyPreset;
    // A directory of its own, so no other test's preset files are read.
    let root = config_path("key-preset");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("config.yaml");
    fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    let vim = SettingValue::KeyPreset(KeyPreset::Vim);
    let runyte = SettingValue::KeyPreset(KeyPreset::Runyte);

    // Moving to a preset in the list changes nothing until it is saved.
    app.open_setting_values(SettingId::KeysPreset);
    app.list.as_mut().unwrap().selected = 1;
    app.preview_selected_setting_value();
    assert!(
        app.status.contains("vim · Enter saves and applies"),
        "{}",
        app.status
    );
    assert_eq!(SettingId::KeysPreset.configured_value(&app.config), runyte);
    app.cancel_settings_picker();

    seed(&mut app, "one\ntwo\n");
    assert!(app.persist_selected_setting(SettingId::KeysPreset, vim.clone()));
    assert!(!app.status_error, "{}", app.status);
    assert!(
        app.status.contains("saved keys.preset: vim"),
        "{}",
        app.status
    );
    assert_eq!(SettingId::KeysPreset.configured_value(&app.config), vim);
    // `dd` deletes the whole line only with the Vim-style keys.
    press(&mut app, 'd');
    press(&mut app, 'd');
    assert_eq!(text(&app), "two\n");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "editor:\n  tab_width: 4\nkeys:\n  preset: vim\n"
    );

    assert!(app.persist_selected_setting(SettingId::KeysPreset, runyte.clone()));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(
        SettingId::KeysPreset.configured_value(&app.persisted_config),
        runyte
    );
    seed(&mut app, "one\n");
    press(&mut app, 'd');
    assert_eq!(text(&app), "ne\ntwo\n");
    fs::remove_dir_all(root).unwrap();
}
