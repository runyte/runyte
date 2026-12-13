// SPDX-License-Identifier: MPL-2.0
//! Presets in `presets.d`, chosen by name with `keys.preset`.
use super::*;
use crate::{
    config::Config,
    input::InputEvent,
    keymap::{KeySequence, Keymap, Lookup, configured::compile_configuration},
    settings::{KeyPreset, SettingId, SettingValue, persist_setting, write_config},
    test_support::OwnedTempDir,
};
use std::path::PathBuf;

/// A configuration directory that a test fills.
struct Directory(OwnedTempDir);

impl Directory {
    fn new(config: &str, presets: &[(&str, &str)]) -> Self {
        let directory = Self(OwnedTempDir::new().unwrap());
        fs::create_dir(directory.path("presets.d")).unwrap();
        directory.write("config.yaml", config);
        for (name, source) in presets {
            directory.write(&format!("presets.d/{name}.yaml"), source);
        }
        directory
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn write(&self, relative: &str, source: &str) {
        fs::write(self.path(relative), source).unwrap();
    }

    fn config(&self) -> Config {
        Config::load(Some(&self.path("config.yaml"))).unwrap().0
    }

    fn app(&self) -> App {
        let mut config = self.config();
        config.editor.scratch_markdown = false;
        let mut app = App::new(config, None).unwrap();
        app.note_loaded_config(&self.path("config.yaml"));
        app
    }

    /// The keymap and its errors, which both fast-pane variants share.
    fn compiled(&self) -> (std::sync::Arc<Keymap>, Vec<String>) {
        let config = self.config();
        let [plain, fast] = [false, true]
            .map(|fast| compile_configuration(&config, &crate::keymap::keymap_for(fast)));
        assert_eq!(plain.errors, fast.errors);
        (plain.keymap, plain.errors)
    }

    #[track_caller]
    fn clean(&self) -> std::sync::Arc<Keymap> {
        let (keymap, errors) = self.compiled();
        assert!(errors.is_empty(), "{errors:?}");
        keymap
    }
}

/// What a key runs in a mode, by the name of its first action.
fn runs(keymap: &Keymap, mode: &str, keys: &str) -> Option<String> {
    let graph = keymap.mode_graph().unwrap();
    let id = graph.id(mode).unwrap_or_else(|| panic!("no mode {mode}"));
    match keymap.lookup_named(id, &KeySequence::parse(keys).unwrap()) {
        Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
            Some(binding.target.name().to_owned())
        }
        _ => None,
    }
}

fn press(app: &mut App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

/// A way to the command palette and back to Normal, for a preset over nothing.
const WAY_OUT: &str = "    normal: {':': open-command-palette, x: move-left}\n    select: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}\n    insert: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}\n    replace: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}\n";

#[test]
fn a_preset_goes_over_its_base_and_under_the_persons_keys() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    normal: {F7: undo, F8: redo}\n",
        &[
            (
                "mine",
                "keys:\n  bind:\n    normal: {F6: yank, F7: yank, J: null}\n",
            ),
            ("other", "keys: {bind: {normal: {F9: yank}}}\n"),
        ],
    );
    let keymap = directory.clean();
    for (key, action) in [
        ("F6", Some("yank")),             // the preset
        ("F7", Some("undo")),             // the person, over the preset
        ("F8", Some("redo")),             // the person
        ("J", None),                      // removed by the preset
        ("w", Some("move-word-forward")), // the Runyte preset
        ("F9", None),                     // another file, which is not chosen
    ] {
        let found = runs(&keymap, "normal", key);
        if key == "w" {
            assert!(found.is_some());
        } else {
            assert_eq!(found.as_deref(), action, "{key}");
        }
    }
}

#[test]
fn a_preset_can_build_on_vim() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    vim-normal: {F7: undo}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal: {K: save, Leader x: yank}\n    delete-pending: {x: select-lines-for-operator}\n",
        )],
    );
    directory.clean();
    let mut app = directory.app();
    assert!(app.key_configuration_errors().is_empty());
    assert_eq!(app.binding_mode_name().as_deref(), Some("vim-normal"));
    assert_eq!(
        runs(&app.keymap, "vim-normal", "K").as_deref(),
        Some("save")
    );
    assert_eq!(
        runs(&app.keymap, "vim-normal", "F7").as_deref(),
        Some("undo")
    );
    app.insert_text("one two\nthree\nfour\n");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(&mut app, "d w");
    assert_eq!(app.active_buffer().text().to_string(), "two\nthree\nfour\n");
    press(&mut app, "d x");
    assert_eq!(app.active_buffer().text().to_string(), "three\nfour\n");
}

/// A key takes the place of longer ones that start with it, and of a shorter
/// one it starts with, from one layer to the next.
#[test]
fn a_key_replaces_those_it_begins_or_that_begin_it_in_the_layer_below() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    vim-normal: {F5: undo, Space F6: redo}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal: {Z: save, F5 a: yank, F5 b: yank, Leader F6: yank}\n",
        )],
    );
    let keymap = directory.clean();
    let of = |key| runs(&keymap, "vim-normal", key);
    assert_eq!(of("Z").as_deref(), Some("save"));
    assert_eq!(of("Z Z"), None);
    assert_eq!(of("F5").as_deref(), Some("undo"));
    assert_eq!(of("F5 a"), None);
    // `Leader` in the preset is the same key as the person's `Space`.
    assert_eq!(of("Space F6").as_deref(), Some("redo"));
}

/// The layers decide what is in each mode. The mode a key comes from is found
/// when it is pressed, so a shared table of the person's does not win over a
/// mode's own key in the preset.
#[test]
fn the_persons_shared_key_does_not_beat_the_presets_key_in_one_mode() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    modal-keys: {F6: undo}\n",
        &[(
            "mine",
            "keys:\n  bind:\n    directory: {F6: yank}\n    modal-keys: {F6: redo}\n",
        )],
    );
    let keymap = directory.clean();
    assert_eq!(runs(&keymap, "directory", "F6").as_deref(), Some("yank"));
    assert_eq!(runs(&keymap, "normal", "F6").as_deref(), Some("undo"));
}

#[test]
fn a_preset_over_nothing_starts_without_the_built_in_keys() {
    let preset = format!("keys:\n  preset: null\n  bind:\n{WAY_OUT}");
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    normal: {F6: yank}\n",
        &[("mine", &preset)],
    );
    let keymap = directory.clean();
    assert_eq!(runs(&keymap, "normal", "x").as_deref(), Some("move-left"));
    assert_eq!(runs(&keymap, "normal", "F6").as_deref(), Some("yank"));
    assert_eq!(runs(&keymap, "normal", "w"), None);
    // Its export starts from nothing as well, and loads.
    let exported = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(exported.contains("preset: null"));

    // Without a way out, Runyte's keys stay underneath, as for a person.
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "keys: {preset: null, bind: {normal: {x: yank}}}\n")],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with(
            "presets.d/mine.yaml: preset: null rejected: bind has no open-command-palette"
        ),
        "{errors:?}"
    );
    assert_eq!(runs(&keymap, "normal", "x").as_deref(), Some("yank"));
    assert!(runs(&keymap, "normal", "w").is_some());
}

#[test]
fn a_preset_can_set_everything_under_keys() {
    let preset = "\
keys:
  leader: Ctrl-x
  window: F2
  rebind: {Space g: Leader G}
  macros: {hello: 'ihello<Esc>', bye: 'ibye<Esc>'}
  bind: {normal: {F6: {macro: hello}, F7: {macro: bye}}}
  ui: {completion: {next: [F3], previous: [F4]}}
  pointer: {copy: [MiddleClick]}
modes:
  mine: {inherits: normal, display-name: MINE}
buffer-types:
  text: {normal: mine, select: select, insert: insert, replace: replace}
";
    let directory = Directory::new("keys: {preset: mine}\n", &[("mine", preset)]);
    let keymap = directory.clean();
    assert!(runs(&keymap, "normal", "Ctrl-x G g").is_some());
    assert_eq!(runs(&keymap, "normal", "Space g g"), None);
    assert!(runs(&keymap, "normal", "F2 v").is_some());
    let ui = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(ui.contains("F3") && ui.contains("F4"), "{ui}");
    assert_eq!(directory.app().binding_mode_name().as_deref(), Some("mine"));

    // The person changes one of each and keeps the rest.
    directory.write(
        "config.yaml",
        "keys:\n  preset: mine\n  leader: Ctrl-a\n  rebind: {Space f: Leader F}\n  macros: {bye: 'iciao<Esc>'}\n  ui: {completion: {next: [F8]}}\nmodes: {mine: {display-name: OURS}}\n",
    );
    let keymap = directory.clean();
    assert!(runs(&keymap, "normal", "Ctrl-a G g").is_some());
    assert!(runs(&keymap, "normal", "Ctrl-a F").is_some());
    let ui = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(ui.contains("F8") && ui.contains("F4"), "{ui}");
    assert!(!ui.contains("F3"), "{ui}");
    let graph = keymap.mode_graph().unwrap();
    let mode = graph.get(graph.id("mine").unwrap()).unwrap();
    assert_eq!(mode.display_name(), "OURS");
    assert!(mode.parent().is_some());
    let mut app = directory.app();
    for (key, expected) in [("F6", "hello"), ("F7", "hellciaoo")] {
        press(&mut app, key);
        while app.macro_replay.is_some() {
            app.advance_macro_replay().unwrap();
        }
        assert_eq!(app.active_buffer().text().to_string(), expected, "{key}");
    }
}

#[test]
fn mistakes_in_a_preset_name_its_file_and_leave_out_only_themselves() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    vim-normal: {F8: redo}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal: {F6: yank, F7: no-such-action, d: no-such-action}\nmodes:\n  pending: {inherits: operator-pending, after-each: [no-such-action]}\neditor: {tab_width: 2}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert!(
        errors
            .iter()
            .all(|error| error.starts_with("presets.d/mine.yaml: ")),
        "{errors:?}"
    );
    for expected in [
        "editor is ignored; a preset has keys, modes and buffer-types",
        "mode graph rejected; Vim preset restored: ",
        "bind.vim-normal.F7: ",
        "bind.vim-normal.d: ",
    ] {
        assert_eq!(
            errors
                .iter()
                .filter(|error| error["presets.d/mine.yaml: ".len()..].starts_with(expected))
                .count(),
            1,
            "{expected}: {errors:?}"
        );
    }
    let of = |key| runs(&keymap, "vim-normal", key);
    assert_eq!(of("F6").as_deref(), Some("yank"));
    assert_eq!(of("F8").as_deref(), Some("redo"));
    // Vim's own `d` is still there.
    assert_eq!(of("d").as_deref(), Some("mode-enter"));
    // The setting outside the preset's sections has no effect.
    assert_eq!(directory.config().editor.tab_width, 4);
}

#[test]
fn the_persons_mistakes_leave_the_preset_as_it_is() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind:\n    vim-normal: {K: no-such-action}\nmodes:\n  broken: {inherits: missing}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal: {K: save}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].starts_with("mode graph rejected; mine preset restored: "),
        "{errors:?}"
    );
    assert!(errors[1].starts_with("bind.vim-normal.K: "), "{errors:?}");
    assert_eq!(runs(&keymap, "vim-normal", "K").as_deref(), Some("save"));
}

#[test]
fn a_preset_that_cannot_be_used_gives_the_runyte_preset() {
    let large = format!("# {}\nkeys: {{}}\n", "x".repeat(1024 * 1024));
    for (name, source, expected) in [
        (
            "mine",
            None,
            "keys.preset: there is no preset \"mine\"; Runyte preset used",
        ),
        (
            "mine",
            Some("keys: [\n"),
            "presets.d/mine.yaml rejected; Runyte preset used: ",
        ),
        (
            "mine",
            Some("just text\n"),
            "presets.d/mine.yaml rejected; Runyte preset used: a preset is a mapping",
        ),
        (
            "mine",
            Some(large.as_str()),
            "presets.d/mine.yaml rejected; Runyte preset used: a preset file exceeds 1 MiB",
        ),
        (
            "mine",
            Some("keys: {preset: other}\n"),
            "presets.d/mine.yaml: keys.preset can be runyte, vim or null in a preset of your own",
        ),
        (
            "../mine",
            None,
            "keys.preset: there is no preset \"../mine\"; Runyte preset used",
        ),
    ] {
        let directory = Directory::new(
            &format!("keys:\n  preset: {name}\n  bind: {{normal: {{F6: yank}}}}\n"),
            &[],
        );
        if let Some(source) = source {
            directory.write("presets.d/mine.yaml", source);
        }
        let (keymap, errors) = directory.compiled();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with(expected), "{expected}: {errors:?}");
        // The rest of the person's keys still work.
        assert_eq!(runs(&keymap, "normal", "F6").as_deref(), Some("yank"));
        assert!(runs(&keymap, "normal", "w").is_some());
    }

    // The names of the built-in presets stay theirs.
    let directory = Directory::new(
        "keys: {preset: vim}\n",
        &[("vim", "keys: {bind: {vim-normal: {F6: yank}}}\n")],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/vim.yaml is not used: vim is a built-in preset"),
        "{errors:?}"
    );
    assert_eq!(runs(&keymap, "vim-normal", "F6"), None);
    assert!(runs(&keymap, "vim-normal", "d").is_some());
}

#[test]
fn describe_key_names_the_file_that_supplies_a_key() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      F6: yank\n",
        )],
    );
    let mut app = directory.app();
    for (key, expected) in [
        (
            "F6",
            "presets.d/mine.yaml:5 (keys.bind.vim-normal.F6)".to_owned(),
        ),
        ("x", "Vim-style preset (keys.bind.".to_owned()),
    ] {
        app.start_describe_key();
        for stroke in KeySequence::parse(key).unwrap().as_slice() {
            app.capture_described_input(InputEvent::Key(*stroke));
        }
        let page = app.active_buffer().text().to_string().replace('\\', "/");
        assert!(page.contains(&expected), "{key}: {page}");
        if key == "F6" {
            assert!(page.contains("F6: yank"), "{page}");
        }
    }
}

#[test]
fn the_settings_page_lists_and_chooses_presets() {
    let directory = Directory::new(
        "keys: {}\n",
        &[
            ("colemak", "keys: {bind: {normal: {F6: yank}}}\n"),
            ("1", "keys: {}\n"),
            ("no spaces", "keys: {}\n"),
            ("null", "keys: {}\n"),
            ("vim", "keys: {}\n"),
        ],
    );
    directory.write("config.yaml", "editor: {tab_width: 4}\n");
    let config = directory.config();
    assert_eq!(
        SettingId::KeysPreset.allowed_values(&config),
        ["runyte", "vim", "colemak"]
    );

    let mut app = directory.app();
    assert_eq!(runs(&app.keymap, "normal", "F6"), None);
    let colemak = SettingValue::KeyPreset(KeyPreset::File("colemak".into()));
    assert!(app.persist_selected_setting(SettingId::KeysPreset, colemak.clone()));
    assert!(!app.status_error, "{}", app.status);
    // The running keys change at once.
    assert_eq!(runs(&app.keymap, "normal", "F6").as_deref(), Some("yank"));
    assert_eq!(
        SettingId::KeysPreset.configured_value(&directory.config()),
        colemak
    );

    // A name that is set but has no file is shown, so it can be changed.
    fs::remove_file(directory.path("presets.d/colemak.yaml")).unwrap();
    let config = directory.config();
    assert_eq!(
        SettingId::KeysPreset.allowed_values(&config),
        ["runyte", "vim", "colemak"]
    );
    let runyte = SettingValue::KeyPreset(KeyPreset::Runyte);
    let path = directory.path("config.yaml");
    let saved = persist_setting(&path, SettingId::KeysPreset, &runyte).unwrap();
    assert!(saved.preset_errors.is_empty(), "{:?}", saved.preset_errors);
}

#[test]
fn reloading_reads_the_preset_again() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "keys: {bind: {normal: {F6: yank}}}\n")],
    );
    let mut app = directory.app();
    assert_eq!(runs(&app.keymap, "normal", "F6").as_deref(), Some("yank"));
    directory.write(
        "presets.d/mine.yaml",
        "keys: {bind: {normal: {F6: undo}}}\n",
    );
    app.reload_configuration();
    assert_eq!(runs(&app.keymap, "normal", "F6").as_deref(), Some("undo"));
}

#[test]
fn a_written_configuration_takes_the_preset_with_it() {
    let source = "# My preset\nkeys:\n  bind: {normal: {F6: yank}}\n";
    let directory = Directory::new(
        "keys:\n  preset: mine\n  bind: {normal: {F7: undo}}\n",
        &[("mine", source), ("other", "keys: {}\n")],
    );
    let target = OwnedTempDir::new().unwrap();
    let path = target.path().join("config.yaml");
    let written = write_config(&path, &directory.config(), false).unwrap();
    assert!(written.contains(&target.path().join("presets.d/mine.yaml")));
    // Unchanged, with its comments, and only the one in use.
    assert_eq!(
        fs::read_to_string(target.path().join("presets.d/mine.yaml")).unwrap(),
        source
    );
    assert!(!target.path().join("presets.d/other.yaml").exists());
    let (config, _) = Config::load(Some(&path)).unwrap();
    let compiled = compile_configuration(&config, &crate::keymap::keymap_for(false));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    for (key, action) in [("F6", "yank"), ("F7", "undo")] {
        assert_eq!(
            runs(&compiled.keymap, "normal", key).as_deref(),
            Some(action)
        );
    }
}

#[test]
fn the_remembered_verification_depends_on_the_text_of_the_preset() {
    use crate::{keymap::configured::FlowCheck, verified_keymaps::Store};
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "keys: {bind: {normal: {F6: yank}}}\n")],
    );
    let check = |config: &Config| {
        let mut flow = FlowCheck::verifying();
        crate::keymap::configured::compile_configuration_checked(
            config,
            &crate::keymap::keymap_for(false),
            &mut flow,
        );
        flow.recordable()
    };
    let before = directory.config();
    assert!(check(&before));
    directory.write(
        "presets.d/mine.yaml",
        "keys: {bind: {normal: {F6: no-such-action}}}\n",
    );
    let after = directory.config();
    if let Some(key) = Store::key(&before) {
        assert_ne!(Some(key), Store::key(&after));
    }
}
