// SPDX-License-Identifier: MPL-2.0
//! What a person sees of a configuration or preset written with `key-tables`:
//! source locations, `:describe-key`, `:describe-mode`, the copy of a key,
//! `:keymap-export` and `:write-config`, and the members removed in 0.6.
use super::own_presets::{Directory, runs};
use super::*;
use crate::keymap::table_section::{
    REMOVED_BIND, REMOVED_LEADER, REMOVED_MODES, REMOVED_POINTER, REMOVED_REBIND, REMOVED_WINDOW,
};

/// The page `:describe-key` shows for `keys`.
fn described(app: &mut App, keys: &str) -> String {
    app.start_describe_key();
    for stroke in crate::keymap::KeySequence::parse(keys).unwrap().as_slice() {
        app.capture_described_input(InputEvent::Key(*stroke));
    }
    app.active_buffer().text().to_string().replace('\\', "/")
}

/// The keymap a configuration document compiles to, as an export writes it.
fn exported(config: &Config) -> String {
    let compiled =
        crate::keymap::configured::compile_configuration(config, &crate::keymap::keymap_for(false));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    crate::keymap::export::yaml(&compiled.keymap).unwrap()
}

#[test]
fn describe_key_and_mode_name_the_table_and_its_line() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("config.yaml");
    fs::write(
        &path,
        "key-tables:\n  # my tables\n  text-normal: # renamed\n    display-name: Edit\n    selection-extent: linewise\n    bind:\n      F6: move-right\neditor: {scratch_markdown: false}\n",
    )
    .unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "F6");
    let source = format!(
        "Source: {}:7 (key-tables.text-normal.bind.F6)",
        path.display()
    )
    .replace('\\', "/");
    assert!(page.contains(&source), "{page}");
    // The copy is written as the file writes its tables.
    let copy = app.described_binding.clone().expect("a copy of the key");
    assert_eq!(
        copy,
        "key-tables:\n  text-normal:\n    bind:\n      F6: move-right\n"
    );
    let copied: Config = serde_yaml::from_str(&copy).unwrap();
    let keymap = crate::keymap::configured::compile_configuration(
        &copied,
        &crate::keymap::keymap_for(false),
    );
    assert!(keymap.errors.is_empty(), "{:?}", keymap.errors);
    assert_eq!(
        runs(&keymap.keymap, "text-normal", "F6").as_deref(),
        Some("move-right")
    );

    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let page = app.active_buffer().text().to_string().replace('\\', "/");
    let display =
        format!("display-name: Edit\n  Source: {}:4\n", path.display()).replace('\\', "/");
    assert!(page.contains(&display), "{page}");
    let extent = format!(
        "selection-extent: linewise\n  Source: {}:5 (key-tables.text-normal.selection-extent)\n",
        path.display()
    )
    .replace('\\', "/");
    assert!(page.contains(&extent), "{page}");
    assert!(!page.contains("configuration modes."), "{page}");
    // The preset's own properties are named as the preset writes them.
    assert!(
        page.contains("inherits: modal\n  Source: preset key-tables.text-normal.inherits"),
        "{page}"
    );
}

#[test]
fn a_configuration_without_lines_names_its_tables() {
    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkeys: {preset: vim}\nkey-tables:\n  vim-normal: {bind: {Z: undo}}\n  text-normal: {leave-on-failure: true}\n",
    )
    .unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "Z");
    assert!(
        page.contains("Source: configuration key-tables.vim-normal.bind.Z (file/line unavailable)"),
        "{page}"
    );
    // The Vim-style preset is written in tables too.
    let page = described(&mut app, "x");
    assert!(
        page.contains("Source: Vim-style preset (key-tables.vim-normal.bind.x)"),
        "{page}"
    );

    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {leave-on-failure: true}\n",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let page = app.active_buffer().text().to_string();
    assert!(
        page.contains(
            "leave-on-failure: true\n  Source: configuration key-tables.text-normal.leave-on-failure"
        ),
        "{page}"
    );
    assert!(
        page.contains("display-name: NOR\n  Source: preset key-tables.text-normal.display-name"),
        "{page}"
    );
}

#[test]
fn a_preset_file_in_tables_names_its_own_lines() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      F6: yank\n",
        )],
    );
    directory.clean();
    let mut app = directory.app();
    let page = described(&mut app, "F6");
    assert!(
        page.contains("presets.d/mine.yaml:6 (key-tables.vim-normal.bind.F6)"),
        "{page}"
    );
    let page = described(&mut app, "x");
    assert!(
        page.contains("Vim-style preset (key-tables.vim-normal.bind."),
        "{page}"
    );
}

/// A preset file's own `modes` and `keys.bind` are reported with its name
/// and not read. Its `key-tables` and the person's keys still apply.
#[test]
fn a_preset_file_with_removed_members_keeps_its_tables() {
    let directory = Directory::new(
        "keys: {preset: mine}\nkey-tables: {vim-normal: {bind: {F7: undo}}}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F8: undo\nmodes:\n  vim-normal: {display-name: OLD}\nkey-tables:\n  vim-normal:\n    bind:\n      F6: yank\nfoo: 1\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(
        errors,
        [
            format!("presets.d/mine.yaml: {REMOVED_MODES}"),
            format!("presets.d/mine.yaml: {REMOVED_BIND}"),
            "presets.d/mine.yaml: foo is ignored; a preset has keys, key-tables and buffer-types"
                .to_owned(),
        ],
    );
    assert_eq!(runs(&keymap, "vim-normal", "F6").as_deref(), Some("yank"));
    assert_eq!(runs(&keymap, "vim-normal", "F7").as_deref(), Some("undo"));
    assert_ne!(runs(&keymap, "vim-normal", "F8").as_deref(), Some("undo"));
    let graph = keymap.mode_graph().unwrap();
    assert_eq!(
        graph
            .get(graph.id("vim-normal").unwrap())
            .unwrap()
            .display_name(),
        "NORMAL"
    );

    // Each file's mistakes are named with it.
    let directory = Directory::new(
        "keys: {preset: mine}\nkey-tables:\n  vim-normal:\n    bind:\n      F7: no-such-action\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      F6: no-such-action\n",
        )],
    );
    let (_, errors) = directory.compiled();
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("presets.d/mine.yaml: key-tables.vim-normal.bind.F6: ")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("key-tables.vim-normal.bind.F7: ")),
        "{errors:?}"
    );
}

#[test]
fn write_config_keeps_tables_and_reloads_to_the_same_keymap() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    display-name: Edit\n    bind:\n      F5: save\n      g d: null\n  scrolling:\n    inherits: common\n    bind:\n      j: view-scroll-down\n",
        &[],
    );
    let config = directory.config();
    let before = exported(&config);
    let mut app = directory.app();
    let target = directory.path("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains(
            "\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    display-name: Edit\n    bind:\n      F5: save\n"
        ),
        "{text}"
    );
    assert!(
        !text.contains("\nmodes:") && !text.contains("  bind:\n    normal:"),
        "{text}"
    );
    let (written, _) = Config::load(Some(&target)).unwrap();
    assert_eq!(exported(&written), before);

    // `:keymap-export` writes tables, and what it writes loads to the same
    // keymap.
    let export = directory.path("keymap.yaml");
    app.execute_command(&format!("keymap-export {}", export.display()))
        .unwrap();
    let text = fs::read_to_string(&export).unwrap();
    let document: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
    assert!(document.get("modes").is_none(), "{text}");
    assert!(document["keys"].get("bind").is_none(), "{text}");
    assert_eq!(
        document["key-tables"]["text-normal"]["display-name"],
        "Edit"
    );
    assert_eq!(
        document["key-tables"]["text-normal"]["bind"]["F5"]["steps"][0],
        "save"
    );
    let (mut loaded, _) = Config::load(Some(&export)).unwrap();
    loaded.editor.scratch_markdown = false;
    let mut reloaded = App::new(loaded, None).unwrap();
    assert!(reloaded.key_configuration_errors().is_empty());
    let again = directory.path("again.yaml");
    reloaded
        .execute_command(&format!("keymap-export {}", again.display()))
        .unwrap();
    assert_eq!(fs::read_to_string(&again).unwrap(), text);
}

/// The members removed in 0.6 are reported and not read, but `:write-config`
/// writes them back as the person wrote them, and refuses nothing for them.
/// `:keymap-export` leaves them out, as the keymap has none of them.
#[test]
fn removed_members_are_written_back_and_not_exported() {
    let source = "editor: {scratch_markdown: false}\nkeys:\n  variables:\n    Leader: Ctrl-x\n  bind:\n    normal:\n      F8: save\nmodes:\n  normal: {display-name: OLD}\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n";
    let directory = Directory::new(source, &[]);
    let mut app = directory.app();
    assert_eq!(
        app.key_configuration_errors(),
        [REMOVED_MODES, REMOVED_BIND]
    );
    assert_eq!(
        runs(&app.keymap, "text-normal", "F5").as_deref(),
        Some("save")
    );
    assert_eq!(runs(&app.keymap, "text-normal", "F8"), None);

    let target = directory.path("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains(
            "\nkeys:\n  variables:\n    Leader: Ctrl-x\n  bind:\n    normal:\n      F8: save\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("\nmodes:\n  normal:\n    display-name: OLD\n"),
        "{text}"
    );
    let (written, _) = Config::load(Some(&target)).unwrap();
    let compiled = crate::keymap::configured::compile_configuration(
        &written,
        &crate::keymap::keymap_for(false),
    );
    assert_eq!(compiled.errors, [REMOVED_MODES, REMOVED_BIND]);

    let export = directory.path("keymap.yaml");
    app.execute_command(&format!("keymap-export {}", export.display()))
        .unwrap();
    let text = fs::read_to_string(&export).unwrap();
    let document: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
    assert!(document.get("modes").is_none(), "{text}");
    assert!(document["keys"].get("bind").is_none(), "{text}");
    assert_eq!(
        document["key-tables"]["text-normal"]["bind"]["F5"]["steps"][0],
        "save"
    );
    assert!(
        document["key-tables"]["text-normal"]["bind"]
            .get("F8")
            .is_none(),
        "{text}"
    );
    assert_ne!(document["key-tables"]["text-normal"]["display-name"], "OLD");
}

/// A removed member rejects no entry that was read, so a reload counts none,
/// for the person's own or a preset file's.
#[test]
fn removed_members_are_not_counted_as_rejected_entries() {
    let directory = Directory::new(
        "keys: {preset: mine, bind: {normal: {F8: save}}}\nmodes: {normal: {}}\n",
        &[(
            "mine",
            "keys: {bind: {normal: {F7: save}}}\nmodes: {normal: {}}\n",
        )],
    );
    let keymaps = crate::app::compile_configured_keymaps(&directory.config());
    assert_eq!(
        keymaps.errors,
        [
            REMOVED_MODES.to_owned(),
            REMOVED_BIND.to_owned(),
            format!("presets.d/mine.yaml: {REMOVED_MODES}"),
            format!("presets.d/mine.yaml: {REMOVED_BIND}"),
        ]
    );
    assert_eq!(keymaps.rejected, 0);
}

/// The settings page changes the preset of a file with removed members, and
/// leaves them as they are.
#[test]
fn the_settings_page_keeps_the_removed_members_of_a_file() {
    use crate::settings::{KeyPreset, SettingId, SettingValue};
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys:\n  bind:\n    normal:\n      F8: save\nmodes:\n  normal: {display-name: OLD}\n",
        &[],
    );
    let mut app = directory.app();
    let vim = SettingValue::KeyPreset(KeyPreset::Vim);
    assert!(app.persist_selected_setting(SettingId::KeysPreset, vim));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    assert_eq!(
        app.key_configuration_errors(),
        [REMOVED_MODES, REMOVED_BIND]
    );
    let text = fs::read_to_string(directory.path("config.yaml")).unwrap();
    assert!(text.contains("preset: vim"), "{text}");
    assert!(
        text.contains("  bind:\n    normal:\n      F8: save\n"),
        "{text}"
    );
    assert!(
        text.contains("\nmodes:\n  normal: {display-name: OLD}\n"),
        "{text}"
    );
}

/// `:describe-key` shows the keys pressed and the keys as written with
/// variables, names the variable that moved a preset key, and copies a key
/// with its variables.
#[test]
fn describe_key_shows_and_copies_the_keys_as_written_with_variables() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys:\n  variables:\n    Leader: Ctrl-x\n    Git: Leader G\n    Tools: Leader F5\nkey-tables:\n  text-normal:\n    bind:\n      Tools q: move-left\n",
        &[],
    );
    let mut app = directory.app();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "Ctrl-x G g");
    assert!(page.contains("Describe key: Ctrl-x G g"), "{page}");
    assert!(page.contains("Written as: Git g"), "{page}");
    for (line, name) in [(4, "Leader"), (5, "Git")] {
        let source = format!(
            "{}:{line} (keys.variables.{name})",
            directory.path("config.yaml").display()
        )
        .replace('\\', "/");
        assert!(page.contains(&source), "{page}");
    }
    let copied = app.described_binding.clone().unwrap();
    assert!(copied.contains("Git g:"), "{copied}");
    assert!(copied.starts_with("key-tables:\n  modal:\n"), "{copied}");

    let page = described(&mut app, "Ctrl-x F5 q");
    assert!(page.contains("Written as: Tools q"), "{page}");
    let copied = app.described_binding.clone().unwrap();
    assert_eq!(
        copied,
        "key-tables:\n  text-normal:\n    bind:\n      Tools q: move-left\n"
    );

    // A key written without variables has no second spelling.
    let page = described(&mut app, "w");
    assert!(!page.contains("Written as:"), "{page}");
}

/// A configuration with a removed member records no verified keymap, as
/// what was verified is not what the file says.
#[test]
fn a_removed_member_leaves_nothing_to_record_as_verified() {
    use crate::keymap::configured::{FlowCheck, compile_configuration_checked};
    let checked = |source: &str| {
        let config: Config = serde_yaml::from_str(source).unwrap();
        let mut flow = FlowCheck::verifying();
        compile_configuration_checked(&config, &crate::keymap::keymap_for(false), &mut flow);
        flow.recordable()
    };
    let tables = "key-tables: {text-normal: {bind: {F9: save}}}\n";
    assert!(checked(tables));
    assert!(!checked(&format!("{tables}modes: {{normal: {{}}}}\n")));
    assert!(!checked(&format!(
        "{tables}keys: {{bind: {{normal: {{F8: save}}}}}}\n"
    )));
    for member in [
        "leader: F12",
        "window: Ctrl-a",
        "rebind: {Space g: Leader G}",
    ] {
        assert!(
            !checked(&format!("{tables}keys: {{{member}}}\n")),
            "{member}"
        );
    }
}

/// `keys.leader`, `keys.window` and `keys.rebind` are reported once each with
/// what to write instead, never read, written back as found, and not counted
/// as rejected entries, in the person's file and in a preset file.
#[test]
fn the_removed_leader_window_and_rebind_are_reported_and_not_read() {
    let source = "editor: {scratch_markdown: false}\nkeys:\n  preset: mine\n  leader: Ctrl-x\n  window: Ctrl-a\n  rebind:\n    Space g: Leader G\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n";
    let directory = Directory::new(source, &[("mine", "keys: {leader: F12}\n")]);
    let mut app = directory.app();
    assert_eq!(
        app.key_configuration_errors(),
        [
            REMOVED_LEADER.to_owned(),
            REMOVED_WINDOW.to_owned(),
            REMOVED_REBIND.to_owned(),
            format!("presets.d/mine.yaml: {REMOVED_LEADER}"),
        ]
    );
    assert_eq!(
        app.keymap.variables().single_key("Leader").unwrap(),
        crate::keymap::Key::char(' ')
    );
    assert_eq!(
        app.keymap.variables().single_key("Window").unwrap(),
        crate::keymap::Key::ctrl('w')
    );
    assert!(runs(&app.keymap, "modal", "Space g g").is_some());
    assert_eq!(runs(&app.keymap, "modal", "Ctrl-x G g"), None);
    assert_eq!(
        runs(&app.keymap, "text-normal", "F5").as_deref(),
        Some("save")
    );
    let keymaps = crate::app::compile_configured_keymaps(&directory.config());
    assert_eq!(keymaps.rejected, 0);

    let target = directory.path("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains("  leader: Ctrl-x\n  window: Ctrl-a\n  rebind:\n    Space g: Leader G\n"),
        "{text}"
    );
    let export = directory.path("keymap.yaml");
    app.execute_command(&format!("keymap-export {}", export.display()))
        .unwrap();
    let document: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(&export).unwrap()).unwrap();
    for member in ["leader", "window", "rebind"] {
        assert!(document["keys"].get(member).is_none(), "{member}");
    }
    assert_eq!(document["keys"]["variables"]["Leader"], "Space");
}

#[test]
fn describe_key_names_the_line_of_a_tables_entry_again_after_a_reload() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkey-tables: {text-normal: {bind: {F6: move-right}}}\n",
        &[],
    );
    let mut app = directory.app();
    let source = |line: usize| {
        format!(
            "{}:{line} (key-tables.text-normal.bind.F6)",
            directory.path("config.yaml").display()
        )
        .replace('\\', "/")
    };
    let page = described(&mut app, "F6");
    assert!(page.contains(&source(2)), "{page}");
    fs::write(
        directory.path("config.yaml"),
        "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal:\n    bind:\n      F6: move-left\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "F6");
    assert!(page.contains(&source(5)), "{page}");
    assert!(page.contains("Binding: move-left"), "{page}");
}

/// `keys.pointer` is reported once with what to write instead, never read,
/// written back as found, and not counted as a rejected entry, in the
/// person's file and in a preset file; the top-level `pointer` beside it
/// applies, and an export writes only that.
#[test]
fn the_removed_keys_pointer_is_reported_and_not_read() {
    use crate::keymap::pointer_actions::{Action, Trigger};
    let source = "editor: {scratch_markdown: false}\nkeys:\n  preset: mine\n  pointer:\n    pane-move: [RightDrag]\npointer:\n  text: {MiddleClick: copy}\n";
    let directory = Directory::new(
        source,
        &[("mine", "keys: {pointer: {copy: [MiddleClick]}}\n")],
    );
    let mut app = directory.app();
    assert_eq!(
        app.key_configuration_errors(),
        [
            REMOVED_POINTER.to_owned(),
            format!("presets.d/mine.yaml: {REMOVED_POINTER}"),
        ]
    );
    let pointer = app.keymap.pointer().clone();
    assert!(pointer.matches(
        Action::Copy,
        Trigger::MiddleClick,
        crate::input::Modifiers::NONE
    ));
    assert!(pointer.is_default(Action::PaneMove));
    let keymaps = crate::app::compile_configured_keymaps(&directory.config());
    assert_eq!(keymaps.rejected, 0);

    let target = directory.path("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let text = fs::read_to_string(&target).unwrap();
    assert!(
        text.contains("  pointer:\n    pane-move:\n    - RightDrag\n"),
        "{text}"
    );
    assert!(
        text.contains("\npointer:\n  text:\n    MiddleClick: copy\n"),
        "{text}"
    );

    let export = directory.path("keymap.yaml");
    app.execute_command(&format!("keymap-export {}", export.display()))
        .unwrap();
    let document: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(&export).unwrap()).unwrap();
    assert!(document["keys"].get("pointer").is_none());
    assert_eq!(document["pointer"]["text"]["MiddleClick"], "copy");
    assert_eq!(document["pointer"]["pane"]["Alt-LeftDrag"], "pane-move");

    // What was verified is not what the file says.
    use crate::keymap::configured::{FlowCheck, compile_configuration_checked};
    let config: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {F9: save}}}\nkeys: {pointer: {copy: []}}\n",
    )
    .unwrap();
    let mut flow = FlowCheck::verifying();
    compile_configuration_checked(&config, &crate::keymap::keymap_for(false), &mut flow);
    assert!(!flow.recordable());
}

/// The top-level `pointer` is compiled apart from `keys`: a mistake that
/// rejects `keys`, a YAML tag on it included, leaves the pointer tables as
/// they are written.
#[test]
fn a_mistake_in_keys_leaves_the_pointer_tables_alone() {
    use crate::keymap::pointer_actions::{Action, Trigger};
    for (keys, rejected) in [
        (
            "keys: {typo: 1}",
            "keys section rejected: unknown member \"typo\"",
        ),
        (
            "keys: {preset: 5}",
            "keys section rejected: preset must be the name of a preset or null",
        ),
        ("keys: !t {preset: vim}", "keys section rejected"),
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "{keys}\npointer: {{text: {{MiddleClick: copy}}}}\n"
        ))
        .unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            &crate::keymap::keymap_for(false),
        );
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.starts_with(rejected)),
            "{keys}: {:?}",
            compiled.errors
        );
        assert!(
            compiled.keymap.pointer().matches(
                Action::Copy,
                Trigger::MiddleClick,
                crate::input::Modifiers::NONE
            ),
            "{keys}"
        );
    }
}

/// A preset of one's own can't have pointer tables: a top-level `pointer`
/// there is reported and not read.
#[test]
fn a_presets_pointer_is_reported_and_not_read() {
    use crate::keymap::pointer_actions::{Action, Trigger};
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys: {preset: mine}\n",
        &[("mine", "pointer: {text: {MiddleClick: copy}}\n")],
    );
    let app = directory.app();
    assert_eq!(
        app.key_configuration_errors(),
        ["presets.d/mine.yaml: pointer is ignored; a preset has keys, key-tables and buffer-types"]
    );
    assert!(!app.keymap.pointer().matches(
        Action::Copy,
        Trigger::MiddleClick,
        crate::input::Modifiers::NONE
    ));
}

/// A top-level `tables`, the name the member had before 0.6 was released,
/// is not read, and `:write-config` writes it back as it was. A note names
/// `key-tables`, and no entry is rejected.
#[test]
fn a_top_level_tables_is_not_read_and_names_key_tables() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\ntables: {text-normal: {bind: {F9: save}}}\n",
        &[],
    );
    let config = directory.config();
    assert!(config.tables.is_none());
    assert!(config.unread_tables.is_some());
    let configured = compile_configured_keymaps(&config);
    assert!(configured.errors.is_empty(), "{:?}", configured.errors);
    assert_eq!(configured.advice, ["tables is not read; write key-tables"]);
    assert_eq!(configured.rejected, 0);
    let mut app = directory.app();
    assert_eq!(runs(&app.keymap, "text-normal", "F9"), None);
    let target = directory.path("written.yaml");
    app.execute_command(&format!("write-config {}", target.display()))
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    let written: serde_yaml::Value =
        serde_yaml::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
    assert_eq!(
        written["tables"],
        serde_yaml::from_str::<serde_yaml::Value>("{text-normal: {bind: {F9: save}}}").unwrap()
    );
    assert!(written.get("key-tables").is_none());
    // In a preset of one's own, it is reported as other unknown members are,
    // with the member's name.
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys: {preset: mine}\n",
        &[("mine", "tables: {text-normal: {bind: {F9: save}}}\n")],
    );
    assert_eq!(
        directory.app().key_configuration_errors(),
        ["presets.d/mine.yaml: tables is not read; write key-tables"]
    );
}
