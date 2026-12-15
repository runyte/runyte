// SPDX-License-Identifier: MPL-2.0
//! What a person sees of a configuration or preset written with `tables`:
//! source locations, `:describe-key`, `:describe-mode`, the copy of a key,
//! `:keymap-export` and `:write-config`, and either format on the other.
use super::own_presets::{Directory, runs};
use super::*;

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
        "tables:\n  # my tables\n  normal: # renamed\n    display-name: Edit\n    selection-extent: linewise\n    bind:\n      F6: move-right\neditor: {scratch_markdown: false}\n",
    )
    .unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "F6");
    let source = format!("Source: {}:7 (tables.normal.bind.F6)", path.display()).replace('\\', "/");
    assert!(page.contains(&source), "{page}");
    // The copy is written as the file writes its tables.
    let copy = app.described_binding.clone().expect("a copy of the key");
    assert_eq!(
        copy,
        "tables:\n  normal:\n    bind:\n      F6: move-right\n"
    );
    let copied: Config = serde_yaml::from_str(&copy).unwrap();
    let keymap = crate::keymap::configured::compile_configuration(
        &copied,
        &crate::keymap::keymap_for(false),
    );
    assert!(keymap.errors.is_empty(), "{:?}", keymap.errors);
    assert_eq!(
        runs(&keymap.keymap, "normal", "F6").as_deref(),
        Some("move-right")
    );

    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let page = app.active_buffer().text().to_string().replace('\\', "/");
    let display =
        format!("display-name: Edit\n  Source: {}:4\n", path.display()).replace('\\', "/");
    assert!(page.contains(&display), "{page}");
    let extent = format!(
        "selection-extent: linewise\n  Source: {}:5 (tables.normal.selection-extent)\n",
        path.display()
    )
    .replace('\\', "/");
    assert!(page.contains(&extent), "{page}");
    assert!(!page.contains("configuration modes."), "{page}");
    // The preset's own properties are named as the preset writes them.
    assert!(
        page.contains("inherits: modal\n  Source: preset tables.normal.inherits"),
        "{page}"
    );
}

#[test]
fn a_configuration_without_lines_names_its_tables() {
    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkeys: {preset: vim}\ntables:\n  vim-normal: {bind: {Z: undo}}\n  normal: {leave-on-failure: true}\n",
    )
    .unwrap();
    let mut app = App::new(config.clone(), None).unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "Z");
    assert!(
        page.contains("Source: configuration tables.vim-normal.bind.Z (file/line unavailable)"),
        "{page}"
    );
    // The Vim-style preset is written in tables too.
    let page = described(&mut app, "x");
    assert!(
        page.contains("Source: Vim-style preset (tables.vim-normal.bind.x)"),
        "{page}"
    );

    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\ntables:\n  normal: {leave-on-failure: true}\n",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.execute_command("describe-mode").unwrap();
    let page = app.active_buffer().text().to_string();
    assert!(
        page.contains(
            "leave-on-failure: true\n  Source: configuration tables.normal.leave-on-failure"
        ),
        "{page}"
    );
    assert!(
        page.contains("display-name: NOR\n  Source: preset tables.normal.display-name"),
        "{page}"
    );
}

#[test]
fn a_preset_file_in_tables_names_its_own_lines() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\ntables:\n  vim-normal:\n    bind:\n      F6: yank\n",
        )],
    );
    directory.clean();
    let mut app = directory.app();
    let page = described(&mut app, "F6");
    assert!(
        page.contains("presets.d/mine.yaml:6 (tables.vim-normal.bind.F6)"),
        "{page}"
    );
    let page = described(&mut app, "x");
    assert!(
        page.contains("Vim-style preset (tables.vim-normal.bind."),
        "{page}"
    );
}

#[test]
fn either_format_works_on_a_preset_file_in_the_other() {
    let old_preset = "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F6: yank\nmodes:\n  vim-normal: {display-name: OLD}\n";
    let new_preset = "keys:\n  preset: vim\ntables:\n  vim-normal:\n    display-name: OLD\n    bind:\n      F6: yank\n";
    let old_person = "keys:\n  preset: mine\n  bind:\n    vim-normal:\n      F7: undo\n";
    let new_person = "keys: {preset: mine}\ntables: {vim-normal: {bind: {F7: undo}}}\n";
    let mut exports = Vec::new();
    for person in [old_person, new_person] {
        for preset in [old_preset, new_preset] {
            let directory = Directory::new(person, &[("mine", preset)]);
            let keymap = directory.clean();
            assert_eq!(runs(&keymap, "vim-normal", "F6").as_deref(), Some("yank"));
            assert_eq!(runs(&keymap, "vim-normal", "F7").as_deref(), Some("undo"));
            assert_eq!(
                keymap
                    .mode_graph()
                    .unwrap()
                    .get(keymap.mode_graph().unwrap().id("vim-normal").unwrap())
                    .unwrap()
                    .display_name(),
                "OLD"
            );
            exports.push(crate::keymap::export::yaml(&keymap).unwrap());
        }
    }
    assert!(exports.windows(2).all(|pair| pair[0] == pair[1]));

    // Each file's mistakes are named as that file writes them.
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    vim-normal:\n      F7: no-such-action\n",
        &[(
            "mine",
            "keys:\n  preset: vim\ntables:\n  vim-normal:\n    bind:\n      F6: no-such-action\n",
        )],
    );
    let (_, errors) = directory.compiled();
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("presets.d/mine.yaml: tables.vim-normal.bind.F6: ")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("bind.vim-normal.F7: ")),
        "{errors:?}"
    );
    let directory = Directory::new(
        "keys: {preset: mine}\ntables:\n  vim-normal:\n    bind:\n      F7: no-such-action\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F6: no-such-action\n",
        )],
    );
    let (_, errors) = directory.compiled();
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("presets.d/mine.yaml: bind.vim-normal.F6: ")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("tables.vim-normal.bind.F7: ")),
        "{errors:?}"
    );
}

#[test]
fn a_preset_file_that_mixes_the_formats_keeps_its_tables() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F7: undo\ntables:\n  vim-normal:\n    bind:\n      F6: yank\nfoo: 1\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(
        errors,
        [
            "presets.d/mine.yaml: keys.bind left out: tables replaces modes and keys.bind, and a file has one or the other; move them into tables (see \"Migrating to 0.6\" in the user guide)",
            "presets.d/mine.yaml: foo is ignored; a preset has keys, tables and buffer-types",
        ],
    );
    assert_eq!(runs(&keymap, "vim-normal", "F6").as_deref(), Some("yank"));
    assert_ne!(runs(&keymap, "vim-normal", "F7").as_deref(), Some("undo"));
}

#[test]
fn write_config_keeps_tables_and_reloads_to_the_same_keymap() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys:\n  leader: Ctrl-x\ntables:\n  normal:\n    display-name: Edit\n    bind:\n      F5: save\n      g d: null\n  scrolling:\n    inherits: common\n    bind:\n      j: view-scroll-down\n",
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
            "\nkeys:\n  leader: Ctrl-x\ntables:\n  normal:\n    display-name: Edit\n    bind:\n      F5: save\n"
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
    assert_eq!(document["tables"]["normal"]["display-name"], "Edit");
    assert_eq!(
        document["tables"]["normal"]["bind"]["F5"]["steps"][0],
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

/// Until sub-step 2g removes the old format, a configuration written in it
/// exports `tables` too.
#[test]
fn an_old_format_configuration_exports_tables() {
    let config: Config = serde_yaml::from_str(
        "keys:\n  bind:\n    normal:\n      F5: save\nmodes:\n  normal: {display-name: Edit}\n",
    )
    .unwrap();
    let text = exported(&config);
    let document: serde_yaml::Value = serde_yaml::from_str(&text).unwrap();
    assert!(document.get("modes").is_none(), "{text}");
    assert!(document["keys"].get("bind").is_none(), "{text}");
    assert_eq!(document["tables"]["normal"]["display-name"], "Edit");
    assert_eq!(
        document["tables"]["normal"]["bind"]["F5"]["steps"][0],
        "save"
    );
    let reloaded: Config = serde_yaml::from_str(&text).unwrap();
    assert_eq!(exported(&reloaded), text);
}

#[test]
fn describe_key_names_the_line_of_a_tables_entry_again_after_a_reload() {
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\ntables: {normal: {bind: {F6: move-right}}}\n",
        &[],
    );
    let mut app = directory.app();
    let source = |line: usize| {
        format!(
            "{}:{line} (tables.normal.bind.F6)",
            directory.path("config.yaml").display()
        )
        .replace('\\', "/")
    };
    let page = described(&mut app, "F6");
    assert!(page.contains(&source(2)), "{page}");
    fs::write(
        directory.path("config.yaml"),
        "editor: {scratch_markdown: false}\ntables:\n  normal:\n    bind:\n      F6: move-left\n",
    )
    .unwrap();
    app.execute_command("config-reload").unwrap();
    assert!(app.key_configuration_errors().is_empty());
    let page = described(&mut app, "F6");
    assert!(page.contains(&source(5)), "{page}");
    assert!(page.contains("Binding: move-left"), "{page}");
}
