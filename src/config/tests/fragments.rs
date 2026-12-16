// SPDX-License-Identifier: MPL-2.0

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::config::DEFAULT_THEME;

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[test]
fn pointer_and_ui_actions_are_written_inline_and_load_back() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "keys:\n  ui: {completion: {accept: [F8], next: [], previous: [F7]}}\npointer:\n  pane: {Alt-LeftDrag: null, Ctrl-Alt-LeftDrag: pane-extend}\n",
    );
    let config = root.load().unwrap();
    let expected = (
        config.keys.clone().unwrap(),
        config.pointer.clone().unwrap(),
    );
    let files = config.to_files(Path::new("config.yaml")).unwrap();
    assert_eq!(files.len(), 1, "{files:?}");
    let exported = Root::new();
    for (path, contents) in files {
        exported.write(path.to_str().unwrap(), &contents);
    }
    let loaded = exported.load().unwrap();
    let loaded = (loaded.keys.unwrap(), loaded.pointer.unwrap());
    assert_eq!(loaded, expected);
    assert!(loaded.1["pane"]["Alt-LeftDrag"].is_null());
    assert!(
        loaded.0["ui"]["completion"]["next"]
            .as_sequence()
            .unwrap()
            .is_empty()
    );
}

/// A fresh directory holding `config.yaml` and the directories beside it.
struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "runyte-config-fragments-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn config(&self) -> PathBuf {
        self.0.join("config.yaml")
    }

    fn load(&self) -> Result<Config> {
        Config::load(Some(&self.config())).map(|(config, _)| config)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn keys(config: &Config) -> String {
    serde_yaml::to_string(config.keys.as_ref().unwrap()).unwrap()
}

fn tables(config: &Config) -> String {
    serde_yaml::to_string(config.tables.as_ref().unwrap()).unwrap()
}

#[test]
fn directories_beside_the_file_add_to_it_in_name_order() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "theme: mine\nthemes:\n  mine:\n    accent: '#000001'\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n",
    );
    root.write("themes.d/mine.yaml", "accent: '#000002'\n");
    root.write("themes.d/ocean-dark.yaml", "accent: '#000003'\n");
    root.write("themes.d/.swap.yaml", "not: [valid\n");
    root.write("themes.d/notes.txt", "not a theme\n");

    let config = root.load().unwrap();

    assert_eq!(config.themes["mine"].accent, "#000002");
    // A file named after a built-in replaces it, as an inline definition does.
    assert_eq!(config.themes["ocean-dark"].accent, "#000003");
    assert!(config.themes.contains_key(DEFAULT_THEME));
    assert_eq!(keys(&config), "variables:\n  Leader: Ctrl-x\n");
    assert_eq!(tables(&config), "text-normal:\n  bind:\n    F5: save\n");
    assert!(config.fragment_errors.is_empty());
}

#[test]
fn a_keybinds_directory_is_reported_once_and_not_read() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "key-tables:\n  text-normal:\n    bind:\n      F5: save\n",
    );
    // Only YAML files are worth a message, as they were all it read.
    root.write("keybinds.d/.swap.yaml", "bind: {normal: {F5: yank}}\n");
    root.write("keybinds.d/notes.txt", "not keys\n");
    assert!(root.load().unwrap().fragment_errors.is_empty());

    root.write(
        "keybinds.d/10-first.yaml",
        "bind: {normal: {F5: yank, F6: undo}}\n",
    );
    root.write("keybinds.d/20-broken.yaml", "bind: [unclosed\n");
    let config = root.load().unwrap();
    assert_eq!(tables(&config), "text-normal:\n  bind:\n    F5: save\n");
    let directory = root.0.join("keybinds.d");
    assert_eq!(
        config.fragment_errors,
        [format!(
            "keybinds.d was removed in 0.6 and {} is not read; put its keys in the configuration file or in a preset in presets.d (see \"Migrating to 0.6\" in the user guide)",
            directory.display()
        )]
    );
    // The key errors carry it once.
    for fast in [false, true] {
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            &crate::keymap::keymap_for(fast),
        );
        assert_eq!(compiled.errors, config.fragment_errors);
    }

    // A directory too large to list is reported the same way.
    let root = Root::new();
    for n in 0..257 {
        root.write(&format!("keybinds.d/extra-{n:03}.yaml"), "# old\n");
    }
    let config = root.load().unwrap();
    assert_eq!(config.fragment_errors.len(), 1);
    assert!(config.keys.is_none());
}

#[test]
fn the_directories_load_without_a_configuration_file() {
    let root = Root::new();
    root.write("themes.d/mine.yaml", "accent: '#000002'\n");
    root.write("keybinds.d/normal.yaml", "bind:\n  normal:\n    F5: save\n");

    let config = root.load().unwrap();

    assert_eq!(config.themes["mine"].accent, "#000002");
    assert!(config.keys.is_none());
    assert_eq!(config.fragment_errors.len(), 1);
}

#[test]
fn a_broken_theme_file_is_named_in_the_error() {
    let root = Root::new();
    root.write("themes.d/mine.yaml", "accent: [unclosed\n");
    let error = format!("{:#}", root.load().unwrap_err());
    let broken = root.0.join("themes.d").join("mine.yaml");
    assert!(error.contains(&broken.display().to_string()), "{error}");
}

#[test]
fn files_split_themes_out_and_keep_keys_inline() {
    let mut config: Config = serde_yaml::from_str(
        "themes:\n  mine:\n    accent: '#000001'\n  Mine:\n    accent: '#000002'\n  'not/a file':\n    accent: '#000003'\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n  text-insert:\n    bind:\n      Ctrl-s: save\n  visual:\n    bind:\n      F5: save\n",
    )
    .unwrap();
    config.merge_builtin_defaults();

    let files = config.to_files(Path::new("config.yaml")).unwrap();
    let names = files
        .iter()
        .map(|(path, _)| path.as_path())
        .collect::<Vec<_>>();
    assert_eq!(names, ["config.yaml", "themes.d/Mine.yaml"].map(Path::new));
    let main = &files[0].1;
    // Only what a file name cannot carry stays inline: a name that is not a
    // portable file name, and one that differs from another only in case.
    assert!(main.contains("\nthemes:\n  mine:\n"), "{main}");
    assert!(main.contains("\n  not/a file:\n"), "{main}");
    assert!(!main.contains("\n  Mine:\n"), "{main}");
    assert_eq!(
        files[1].1,
        serde_yaml::to_string(&config.themes["Mine"]).unwrap()
    );
    // The keys and tables are written as they are, with a table no preset
    // has, which is still reported when the file is read.
    assert!(
        main.contains(
            "\nkeys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n"
        ),
        "{main}"
    );
    let written: Config = serde_yaml::from_str(main).unwrap();
    assert_eq!(written.keys, config.keys);
    assert_eq!(written.tables, config.tables);
}

#[test]
fn written_files_load_back_to_the_same_configuration() {
    let root = Root::new();
    let mut config: Config = serde_yaml::from_str(
        "editor:\n  tab_width: 3\ntheme: mine\nthemes:\n  mine:\n    accent: '#000001'\nkeys:\n  variables:\n    Git: Leader G\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n      J: null\n",
    )
    .unwrap();
    config.merge_builtin_defaults();
    let files = config.to_files(Path::new("config.yaml")).unwrap();
    for (relative, text) in &files {
        root.write(&relative.to_string_lossy(), text);
    }

    let loaded = root.load().unwrap();

    assert_eq!(loaded.to_files(Path::new("config.yaml")).unwrap(), files);
    assert_eq!(loaded.editor.tab_width, 3);
    assert_eq!(loaded.keys, config.keys);
    assert_eq!(loaded.tables, config.tables);
}

#[test]
fn explicit_null_theme_roles_survive_writing_inline_and_to_a_theme_file() {
    let root = Root::new();
    // Every role whose omission means a default colour rather than null.
    let nulls = [
        "warning",
        "info",
        "change_added",
        "change_modified",
        "change_removed",
        "diff_added",
        "diff_removed",
        "diff_changed",
    ];
    let mut source = String::from("themes:\n  mine:\n    accent: '#000001'\n");
    for role in nulls {
        source.push_str(&format!("    {role}: null\n"));
    }
    let mut config: Config = serde_yaml::from_str(&source).unwrap();
    config.merge_builtin_defaults();
    let theme = &config.themes["mine"];
    assert!(theme.warning.is_none() && theme.diff_added.is_none());
    assert_ne!(*theme, ThemeDefinition::default());

    let inline: Config = serde_yaml::from_str(&config.to_yaml().unwrap()).unwrap();
    assert_eq!(inline.themes["mine"], *theme);

    for (relative, text) in config.to_files(Path::new("config.yaml")).unwrap() {
        root.write(&relative.to_string_lossy(), &text);
    }
    assert_eq!(root.load().unwrap().themes["mine"], *theme);
}

#[test]
fn default_export_keeps_keys_absent() {
    let root = Root::new();
    let original = Config::default();
    let written = crate::settings::write_config(&root.config(), &original, false).unwrap();
    assert_eq!(written, [root.config()]);
    let main = fs::read_to_string(root.config()).unwrap();
    assert!(!main.contains("\nkeys:"), "{main}");
    let loaded = root.load().unwrap();
    assert!(loaded.keys.is_none());
    assert!(!root.0.join("keybinds.d").exists());
    assert_eq!(
        loaded.to_files(Path::new("config.yaml")).unwrap(),
        original.to_files(Path::new("config.yaml")).unwrap()
    );
}

#[test]
fn a_large_custom_keymap_exports_without_adding_active_defaults() {
    let root = Root::new();
    let mut source = String::from("key-tables:\n  text-normal:\n    bind:\n");
    for n in 0..1400 {
        let letters = format!("{n:04}")
            .bytes()
            .map(|digit| char::from(b'a' + digit - b'0').to_string())
            .collect::<Vec<_>>()
            .join(" ");
        source.push_str(&format!("      F12 {letters}: save\n"));
    }
    let config: Config = serde_yaml::from_str(&source).unwrap();
    crate::settings::write_config(&root.config(), &config, false).unwrap();
    let loaded = root.load().unwrap();
    assert_eq!(loaded.tables, config.tables);
    assert_eq!(
        loaded.tables.as_ref().unwrap()["text-normal"]["bind"]
            .as_mapping()
            .unwrap()
            .len(),
        1400
    );
    for fast in [false, true] {
        let compiled = crate::keymap::configured::compile_configuration(
            &loaded,
            &crate::keymap::keymap_for(fast),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    }
    crate::settings::write_config(&root.config(), &loaded, true).unwrap();
    assert_eq!(root.load().unwrap().tables, config.tables);
}

#[test]
fn invalid_keymaps_are_refused_before_any_generated_file_is_written() {
    for source in [
        "key-tables: {text-normal: {bind: {F5: no-such-action}}}",
        "key-tables: {text-normal: {bind: {F5: save, 'F5 a': yank}}}",
        "key-tables: {text-normal: {bind: {Tab: save}}}",
    ] {
        let root = Root::new();
        root.write("config.yaml", "# original config\n");
        let mut config: Config = serde_yaml::from_str(source).unwrap();
        config
            .themes
            .insert("mine".into(), ThemeDefinition::default());
        let error = crate::settings::write_config(&root.config(), &config, true).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("keys with editor.fast_pane_keys="),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(root.config()).unwrap(),
            "# original config\n"
        );
        assert!(!root.0.join("themes.d").exists());
    }
}

#[test]
fn a_keybinds_directory_at_the_destination_neither_blocks_nor_joins_a_write() {
    let root = Root::new();
    root.write(
        "keybinds.d/normal.yaml",
        "bind: {normal: {F5: no-such-action}}\n",
    );
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {F5: save}}}").unwrap();
    crate::settings::write_config(&root.config(), &config, false).unwrap();
    let loaded = root.load().unwrap();
    assert_eq!(loaded.tables.unwrap()["text-normal"]["bind"]["F5"], "save");
    assert_eq!(loaded.fragment_errors.len(), 1);
    assert_eq!(
        fs::read_to_string(root.0.join("keybinds.d/normal.yaml")).unwrap(),
        "bind: {normal: {F5: no-such-action}}\n"
    );
}

#[test]
fn theme_directory_limits_are_checked_before_writing() {
    let root = Root::new();
    let mut config = Config::default();
    for n in 0..257 {
        config
            .themes
            .insert(format!("custom-{n:03}"), ThemeDefinition::default());
    }
    let error = crate::settings::write_config(&root.config(), &config, false).unwrap_err();
    assert!(
        error.to_string().contains("more than 256 .yaml files"),
        "{error}"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    config.themes.remove("custom-256");
    // An existing file consumes a slot even though it is not being replaced.
    root.write("themes.d/retained.yaml", "accent: '#123456'\n");
    assert!(crate::settings::write_config(&root.config(), &config, true).is_err());
    assert!(!root.config().exists());
    assert_eq!(fs::read_dir(root.0.join("themes.d")).unwrap().count(), 1);
    config.themes.remove("custom-255");
    crate::settings::write_config(&root.config(), &config, true).unwrap();
    assert!(root.load().is_ok());
    // Replacing files does not consume extra slots.
    crate::settings::write_config(&root.config(), &config, true).unwrap();
}

#[test]
fn empty_mode_maps_and_explicit_defaults_are_written_as_configured() {
    let root = Root::new();
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {}}, text-insert: {bind: {}}}")
            .unwrap();
    crate::settings::write_config(&root.config(), &config, false).unwrap();
    assert_eq!(root.load().unwrap().tables, config.tables);
    let config: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {w: move-word-forward, J: null, F5: [select-all, yank]}}}",
    )
    .unwrap();
    crate::settings::write_config(&root.config(), &config, true).unwrap();
    let loaded = root.load().unwrap();
    assert_eq!(loaded.tables, config.tables);
    // No built-in key is written beside the configured ones.
    let main = fs::read_to_string(root.config()).unwrap();
    assert!(!main.contains("move-left"), "{main}");
    assert!(
        crate::keymap::configured::compile_configuration(
            &loaded,
            &crate::keymap::keymap_for(false)
        )
        .errors
        .is_empty()
    );
}

#[test]
fn over_limit_assignments_refuse_forced_export_without_touching_files() {
    let root = Root::new();
    root.write("config.yaml", "# keep main\n");
    // The boundary is the same at any limit, and the real one took seconds
    // to write out and compile in a debug build.
    let limit = 64;
    let mut source = String::from("key-tables:\n  text-normal:\n    bind:\n");
    for n in 0..=limit {
        let letters = format!("{n:05}")
            .bytes()
            .map(|digit| char::from(b'a' + digit - b'0').to_string())
            .collect::<Vec<_>>()
            .join(" ");
        source.push_str(&format!("      F12 {letters}: save\n"));
    }
    let mut config: Config = serde_yaml::from_str(&source).unwrap();
    config
        .themes
        .insert("mine".into(), ThemeDefinition::default());
    let error = crate::keymap::actions::with_max_bindings(limit, || {
        crate::settings::write_config(&root.config(), &config, true).unwrap_err()
    });
    assert!(
        error.to_string().contains(&format!("{limit} keys")),
        "{error}"
    );
    assert_eq!(fs::read_to_string(root.config()).unwrap(), "# keep main\n");
    assert!(!root.0.join("themes.d").exists());
}

#[test]
fn macro_fragments_accept_identical_definitions_and_reject_conflicts() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "keys: {macros: {hello: 'ihello<Esc>'}}\nkey-tables: {text-normal: {bind: {F6: {macro: hello}}}}\n",
    );
    root.write("macros.d/hello.yaml", "keys: 'ihello<Esc>'\n");
    let compile = |config: &Config| {
        crate::keymap::configured::compile_configuration(config, crate::keymap::default_keymap())
    };
    let initial = compile(&root.load().unwrap());
    assert!(initial.errors.is_empty(), "{:?}", initial.errors);
    let exported = crate::keymap::export::yaml(&initial.keymap).unwrap();
    root.write("config.yaml", &exported);
    let reloaded = compile(&root.load().unwrap());
    assert!(reloaded.errors.is_empty(), "{:?}", reloaded.errors);
    assert_eq!(
        exported,
        crate::keymap::export::yaml(&reloaded.keymap).unwrap()
    );
    root.write("macros.d/hello.yaml", "keys: 'different'\n");
    root.write("macros.d/good.yaml", "keys: 'j'\n");
    root.write("macros.d/bad.yaml", "keys: [\n");
    let bad = compile(&root.load().unwrap());
    assert!(!bad.keymap.macros.contains_key("hello"));
    assert!(bad.keymap.macros.contains_key("good"));
    assert!(
        bad.errors
            .iter()
            .any(|e| e.contains("conflicting definitions"))
    );
    assert!(bad.errors.iter().any(|e| e.contains("bad.yaml")));
    assert!(bad.errors.iter().any(|e| e.contains("unknown macro")
        && e.contains("config.yaml")
        && e.contains("macros.d")));
}

#[test]
fn oversized_macro_files_are_nonfatal_before_parsing() {
    let root = Root::new();
    root.write("config.yaml", "{}");
    root.write("macros.d/good.yaml", "keys: j");
    let oversized = format!("keys: j\n#{}", "x".repeat(1024 * 1024));
    root.write("macros.d/large.yaml", &oversized);
    let config = root.load().unwrap();
    assert!(config.macro_errors.iter().any(|e| e.contains("1 MiB")));
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.keymap.macros.contains_key("good"));
    assert!(!compiled.keymap.macros.contains_key("large"));
    let mut prospective = Config::default();
    prospective
        .merge_prospective_fragments(
            &root.config(),
            &[(PathBuf::from("macros.d/large.yaml"), oversized)],
        )
        .unwrap();
    assert!(prospective.macro_errors.iter().any(|e| e.contains("1 MiB")));
}

#[test]
fn macro_file_provenance_survives_removal_after_load() {
    let root = Root::new();
    root.write("config.yaml", "{}");
    root.write("macros.d/greeting.yaml", "keys: j");
    let config = root.load().unwrap();
    fs::remove_file(root.0.join("macros.d/greeting.yaml")).unwrap();
    let location = config
        .key_sources
        .location(&["macros".into(), "greeting".into()])
        .unwrap();
    assert_eq!(location.file, root.0.join("macros.d/greeting.yaml"));
}

#[test]
fn mode_property_provenance_is_captured_without_a_keys_section() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "key-tables:\n  text-normal:\n    display-name: Edit\n",
    );
    let config = root.load().unwrap();
    fs::remove_file(root.0.join("config.yaml")).unwrap();
    let location = config
        .key_sources
        .location(&["modes".into(), "text-normal".into(), "display-name".into()])
        .unwrap();
    assert_eq!(location.file, root.0.join("config.yaml"));
    assert_eq!(location.line, Some(3));
}

#[test]
fn written_configuration_leaves_the_macros_of_macros_d_in_their_files() {
    let root = Root::new();
    root.write(
        "config.yaml",
        "editor:\n  tab_width: 3\nkeys: {macros: {mine: 'j'}}\n",
    );
    root.write("macros.d/greeting.yaml", "keys: 'ihello<Esc>'\n");
    let config = root.load().unwrap();
    crate::settings::write_config(&root.config(), &config, true).unwrap();
    let main = fs::read_to_string(root.config()).unwrap();
    assert!(!main.contains("greeting"), "{main}");
    assert!(main.contains("mine"), "{main}");
    let loaded = root.load().unwrap();
    assert!(loaded.macro_errors.is_empty(), "{:?}", loaded.macro_errors);
    // The file stays the one place the macro is defined.
    root.write("macros.d/greeting.yaml", "keys: 'ibye<Esc>'\n");
    let loaded = root.load().unwrap();
    assert!(loaded.macro_errors.is_empty(), "{:?}", loaded.macro_errors);

    // Without a keys section of your own, none is written.
    let root = Root::new();
    root.write("config.yaml", "editor:\n  tab_width: 3\n");
    root.write("macros.d/greeting.yaml", "keys: 'ihello<Esc>'\n");
    let config = root.load().unwrap();
    assert!(config.keys.is_some());
    crate::settings::write_config(&root.config(), &config, true).unwrap();
    let main = fs::read_to_string(root.config()).unwrap();
    assert!(!main.contains("\nkeys:"), "{main}");
    assert!(root.load().unwrap().macro_errors.is_empty());
}

#[test]
fn a_malformed_theme_file_being_replaced_does_not_poison_the_preview() {
    let root = Root::new();
    let mut config = Config::default();
    config
        .themes
        .insert("mine".into(), ThemeDefinition::default());
    root.write("themes.d/mine.yaml", "accent: [\n");
    assert!(root.load().is_err());
    crate::settings::write_config(&root.config(), &config, true).unwrap();
    assert!(root.load().unwrap().themes.contains_key("mine"));
}

/// `config.example.yaml` loads as it is, and with every optional block
/// uncommented as a person would: a `# name:` line that starts a top-level
/// section, with the indented lines under it.
#[test]
fn the_example_configuration_loads_with_its_optional_blocks_uncommented() {
    let example = include_str!("../../../config.example.yaml").replace("\r\n", "\n");
    let mut uncommented = String::new();
    let (mut in_block, mut blocks) = (false, 0);
    for line in example.lines() {
        let body = line.strip_prefix("# ");
        let starts = body
            .and_then(|body| body.split_once(':'))
            .is_some_and(|(name, rest)| {
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '_' || c == '-')
                    && rest.trim().is_empty()
            });
        if starts {
            in_block = true;
            blocks += 1;
        } else if !(in_block && body.is_some_and(|body| body.starts_with("  "))) {
            in_block = false;
        }
        uncommented.push_str(if in_block { body.unwrap() } else { line });
        uncommented.push('\n');
    }
    assert_eq!(blocks, 5, "{uncommented}");
    for source in [example.as_str(), uncommented.as_str()] {
        let root = Root::new();
        root.write("config.yaml", source);
        let config = root
            .load()
            .unwrap_or_else(|error| panic!("{error:#}\n{source}"));
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(
            compiled.errors.is_empty(),
            "{:?}\n{source}",
            compiled.errors
        );
    }
}
