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
pub(super) struct Directory(OwnedTempDir);

impl Directory {
    pub(super) fn new(config: &str, presets: &[(&str, &str)]) -> Self {
        let directory = Self(OwnedTempDir::new().unwrap());
        fs::create_dir(directory.path("presets.d")).unwrap();
        directory.write("config.yaml", config);
        for (name, source) in presets {
            directory.write(&format!("presets.d/{name}.yaml"), source);
        }
        directory
    }

    pub(super) fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn write(&self, relative: &str, source: &str) {
        fs::write(self.path(relative), source).unwrap();
    }

    pub(super) fn config(&self) -> Config {
        Config::load(Some(&self.path("config.yaml"))).unwrap().0
    }

    pub(super) fn app(&self) -> App {
        let mut config = self.config();
        config.editor.scratch_markdown = false;
        let mut app = App::new(config, None).unwrap();
        app.note_loaded_config(&self.path("config.yaml"));
        app
    }

    /// The keymap and its errors, which both fast-pane variants share.
    pub(super) fn compiled(&self) -> (std::sync::Arc<Keymap>, Vec<String>) {
        let config = self.config();
        let [plain, fast] = [false, true]
            .map(|fast| compile_configuration(&config, &crate::keymap::keymap_for(fast)));
        assert_eq!(plain.errors, fast.errors);
        (plain.keymap, plain.errors)
    }

    #[track_caller]
    pub(super) fn clean(&self) -> std::sync::Arc<Keymap> {
        let (keymap, errors) = self.compiled();
        assert!(errors.is_empty(), "{errors:?}");
        keymap
    }
}

/// What a key runs in a mode, by the name of its first action.
pub(super) fn runs(keymap: &Keymap, mode: &str, keys: &str) -> Option<String> {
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
const WAY_OUT: &str = "  text-normal: {bind: {':': open-command-palette, x: move-left}}\n  text-select: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-insert: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-replace: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  terminal-typing: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n";

#[test]
fn a_preset_goes_over_its_base_and_under_the_persons_keys() {
    let directory = Directory::new(
        "keys:\n  preset: mine\nkey-tables:\n  text-normal: {bind: {F7: undo, F8: redo}}\n",
        &[
            (
                "mine",
                "key-tables:\n  text-normal: {bind: {F6: yank, F7: yank, J: null}}\n",
            ),
            ("other", "key-tables: {text-normal: {bind: {F9: yank}}}\n"),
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
        let found = runs(&keymap, "text-normal", key);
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
        "keys:\n  preset: mine\nkey-tables:\n  vim-normal: {bind: {F7: undo}}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal: {bind: {K: save, Leader F6: yank}}\n  delete-pending: {bind: {x: select-lines-for-operator}}\n",
        )],
    );
    directory.clean();
    let mut app = directory.app();
    assert!(app.key_configuration_errors().is_empty());
    assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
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
        "keys:\n  preset: mine\nkey-tables:\n  vim-normal: {bind: {F5: undo, Space F6: redo}}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal: {bind: {Z: save, F5 a: yank, F5 b: yank, Leader F6: yank}}\n",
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
        "keys:\n  preset: mine\nkey-tables:\n  modal: {bind: {F6: undo}}\n",
        &[(
            "mine",
            "key-tables:\n  directory-normal: {bind: {F6: yank}}\n  modal: {bind: {F6: redo}}\n",
        )],
    );
    let keymap = directory.clean();
    assert_eq!(
        runs(&keymap, "directory-normal", "F6").as_deref(),
        Some("yank")
    );
    assert_eq!(runs(&keymap, "text-normal", "F6").as_deref(), Some("undo"));
}

#[test]
fn a_preset_over_nothing_starts_without_the_built_in_keys() {
    let preset = format!("keys:\n  preset: null\nkey-tables:\n{WAY_OUT}");
    let directory = Directory::new(
        "keys:\n  preset: mine\nkey-tables:\n  text-normal: {bind: {F6: yank}}\n",
        &[("mine", &preset)],
    );
    let keymap = directory.clean();
    assert_eq!(
        runs(&keymap, "text-normal", "x").as_deref(),
        Some("move-left")
    );
    assert_eq!(runs(&keymap, "text-normal", "F6").as_deref(), Some("yank"));
    assert_eq!(runs(&keymap, "text-normal", "w"), None);
    // Its export starts from nothing as well, and loads.
    let exported = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(exported.contains("preset: null"));

    // Without a way out, Runyte's keys stay underneath, as for a person.
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: null}\nkey-tables: {text-normal: {bind: {x: yank}}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with(
            "presets.d/mine.yaml: preset: null rejected: no table has open-command-palette"
        ),
        "{errors:?}"
    );
    assert_eq!(runs(&keymap, "text-normal", "x").as_deref(), Some("yank"));
    assert!(runs(&keymap, "text-normal", "w").is_some());
}

#[test]
fn a_preset_can_set_everything_under_keys() {
    let preset = "keys:\n  \
variables: {Leader: Ctrl-x, Window: F2}\n  \
macros: {hello: 'ihello<Esc>', bye: 'ibye<Esc>'}\n\
key-tables:\n  \
completion: {bind: {Any-Down: null, Any-Ctrl-n: null, F3: next, Any-Up: null, Any-Ctrl-p: null, F4: previous}}\n  \
text-normal: {bind: {F6: {macro: hello}, F7: {macro: bye}}}\n  \
mine: {inherits: text-normal, display-name: MINE}\n\
buffer-types:\n  \
text: {normal: mine, select: text-select, insert: text-insert, replace: text-replace}\n";
    let directory = Directory::new("keys: {preset: mine}\n", &[("mine", preset)]);
    let keymap = directory.clean();
    assert!(runs(&keymap, "text-normal", "Ctrl-x g g").is_some());
    assert_eq!(runs(&keymap, "text-normal", "Space g g"), None);
    assert!(runs(&keymap, "text-normal", "F2 v").is_some());
    let ui = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(ui.contains("F3") && ui.contains("F4"), "{ui}");
    assert_eq!(directory.app().binding_mode_name().as_deref(), Some("mine"));

    // The person changes one of each and keeps the rest.
    directory.write(
        "config.yaml",
        "keys:\n  preset: mine\n  variables:\n    Leader: Ctrl-a\n  macros: {bye: 'iciao<Esc>'}\nkey-tables: {completion: {bind: {F3: null, F8: next}}, mine: {display-name: OURS}, modal: {bind: {Leader f: null, Leader F: open-file-picker}}}\n",
    );
    let keymap = directory.clean();
    assert!(runs(&keymap, "text-normal", "Ctrl-a g g").is_some());
    assert!(runs(&keymap, "text-normal", "Ctrl-a F").is_some());
    assert_eq!(runs(&keymap, "text-normal", "Ctrl-a f"), None);
    let ui = keymap.ui();
    let key = |code| KeyStroke::plain(KeyCode::Function(code));
    use crate::keymap::ui::{Action, Owner};
    assert_eq!(ui.lookup(Owner::Completion, key(8)), Some(Action::Next));
    assert_eq!(ui.lookup(Owner::Completion, key(4)), Some(Action::Previous));
    assert_eq!(ui.lookup(Owner::Completion, key(3)), None);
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
        "keys:\n  preset: mine\nkey-tables:\n  vim-normal: {bind: {F8: redo}}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal: {bind: {F6: yank, F7: no-such-action, d: no-such-action}}\n  pending: {inherits: operator-pending, after-each: [no-such-action]}\neditor: {tab_width: 2}\n",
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
        "editor is ignored; a preset has keys, key-tables and buffer-types",
        "table properties rejected; Vim preset restored: ",
        "key-tables.vim-normal.bind.F7: ",
        "key-tables.vim-normal.bind.d: ",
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
        "keys:\n  preset: mine\nkey-tables:\n  vim-normal: {bind: {K: no-such-action}}\n  broken: {inherits: missing}\n",
        &[(
            "mine",
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal: {bind: {K: save}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].starts_with("table properties rejected; mine preset restored: "),
        "{errors:?}"
    );
    assert!(
        errors[1].starts_with("key-tables.vim-normal.bind.K: "),
        "{errors:?}"
    );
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
            &format!(
                "keys:\n  preset: {name}\nkey-tables: {{text-normal: {{bind: {{F6: yank}}}}}}\n"
            ),
            &[],
        );
        if let Some(source) = source {
            directory.write("presets.d/mine.yaml", source);
        }
        let (keymap, errors) = directory.compiled();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with(expected), "{expected}: {errors:?}");
        // The rest of the person's keys still work.
        assert_eq!(runs(&keymap, "text-normal", "F6").as_deref(), Some("yank"));
        assert!(runs(&keymap, "text-normal", "w").is_some());
    }

    // The names of the built-in presets stay theirs.
    let directory = Directory::new(
        "keys: {preset: vim}\n",
        &[("vim", "key-tables: {vim-normal: {bind: {F6: yank}}}\n")],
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
            "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      F6: yank\n",
        )],
    );
    let mut app = directory.app();
    for (key, expected) in [
        (
            "F6",
            "presets.d/mine.yaml:6 (key-tables.vim-normal.bind.F6)".to_owned(),
        ),
        (
            "x",
            "Vim-style preset (key-tables.vim-normal.bind.".to_owned(),
        ),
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
            ("colemak", "key-tables: {text-normal: {bind: {F6: yank}}}\n"),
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
        ["runyte", "vim", "1", "colemak"]
    );

    let mut app = directory.app();
    assert_eq!(runs(&app.keymap, "text-normal", "F6"), None);
    let colemak = SettingValue::KeyPreset(KeyPreset::File("colemak".into()));
    assert!(app.persist_selected_setting(SettingId::KeysPreset, colemak.clone()));
    assert!(!app.status_error, "{}", app.status);
    // The running keys change at once.
    assert_eq!(
        runs(&app.keymap, "text-normal", "F6").as_deref(),
        Some("yank")
    );
    assert_eq!(
        SettingId::KeysPreset.configured_value(&directory.config()),
        colemak
    );

    // A name that is set but has no file is shown, so it can be changed.
    fs::remove_file(directory.path("presets.d/colemak.yaml")).unwrap();
    let config = directory.config();
    assert_eq!(
        SettingId::KeysPreset.allowed_values(&config),
        ["runyte", "vim", "1", "colemak"]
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
        &[("mine", "key-tables: {text-normal: {bind: {F6: yank}}}\n")],
    );
    let mut app = directory.app();
    assert_eq!(
        runs(&app.keymap, "text-normal", "F6").as_deref(),
        Some("yank")
    );
    directory.write(
        "presets.d/mine.yaml",
        "key-tables: {text-normal: {bind: {F6: undo}}}\n",
    );
    app.reload_configuration();
    assert_eq!(
        runs(&app.keymap, "text-normal", "F6").as_deref(),
        Some("undo")
    );
}

#[test]
fn a_written_configuration_takes_the_preset_with_it() {
    let source = "# My preset\nkey-tables: {text-normal: {bind: {F6: yank}}}\n";
    let directory = Directory::new(
        "keys:\n  preset: mine\nkey-tables: {text-normal: {bind: {F7: undo}}}\n",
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
            runs(&compiled.keymap, "text-normal", key).as_deref(),
            Some(action)
        );
    }
}

#[test]
fn the_remembered_verification_depends_on_the_text_of_the_preset() {
    use crate::{keymap::configured::FlowCheck, verified_keymaps::Store};
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "key-tables: {text-normal: {bind: {F6: yank}}}\n")],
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
        "key-tables: {text-normal: {bind: {F6: no-such-action}}}\n",
    );
    let after = directory.config();
    let key = |config| Store::key(config).expect("a build with an identity");
    assert_ne!(key(&before), key(&after));
}

/// A mistake in the preset's `keys` as a whole must not take the person's keys
/// with it, whatever the preset builds on.
#[test]
fn a_rejected_keys_section_in_a_preset_leaves_the_persons_keys() {
    for base in ["runyte", "vim", "null"] {
        for mistake in ["leeder: Space", "1: F2"] {
            let directory = Directory::new(
                "keys:\n  preset: mine\nkey-tables: {text-normal: {bind: {F7: undo}}}\n",
                &[(
                    "mine",
                    &format!(
                        "keys: {{preset: {base}, {mistake}}}\nkey-tables: {{text-normal: {{bind: {{F6: yank}}}}}}\n"
                    ),
                )],
            );
            let (keymap, errors) = directory.compiled();
            assert_eq!(errors.len(), 1, "{base}, {mistake}: {errors:?}");
            assert!(
                errors[0].starts_with("presets.d/mine.yaml: keys section rejected"),
                "{errors:?}"
            );
            assert_eq!(runs(&keymap, "text-normal", "F7").as_deref(), Some("undo"));
            assert_eq!(runs(&keymap, "text-normal", "F6"), None);
            assert!(runs(&keymap, "text-normal", "w").is_some());
        }
    }

    // The person's own mistake leaves the preset alone in the same way.
    for base in ["runyte", "vim"] {
        let directory = Directory::new(
            "keys: {preset: mine, leeder: F2}\n",
            &[(
                "mine",
                &format!(
                    "keys: {{preset: {base}, variables: {{Leader: F9}}}}\nkey-tables: {{modal: {{bind: {{F6: yank}}}}}}\n"
                ),
            )],
        );
        let (keymap, errors) = directory.compiled();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].starts_with(
                "keys section rejected; mine preset restored: unknown member \"leeder\""
            ),
            "{errors:?}"
        );
        let normal = if base == "vim" {
            "vim-normal"
        } else {
            "text-normal"
        };
        assert_eq!(runs(&keymap, normal, "F6").as_deref(), Some("yank"));
        assert!(runs(&keymap, normal, "F9 f").is_some());
    }
}

#[test]
fn each_mistake_outside_bind_is_reported_once_with_the_file() {
    let directory = Directory::new(
        "keys:\n  preset: mine\nkey-tables: {text-normal: {bind: {F7: undo}}}\n",
        &[(
            "mine",
            "keys:\n  variables: {Leader: g l}\n  rebind: {g d: F5}\n  macros: {bad: '<NoSuchKey>'}\n  ui: {completion: {next: [F3]}}\n  pointer: {no-such-action: [LeftDrag]}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 5, "{errors:?}");
    for error in &errors {
        assert!(error.starts_with("presets.d/mine.yaml: "), "{errors:?}");
    }
    assert_eq!(runs(&keymap, "text-normal", "F7").as_deref(), Some("undo"));
}

/// The same mistake in both files is two mistakes.
#[test]
fn the_persons_own_copy_of_a_mistake_is_reported_too() {
    let table = "key-tables: {text-normal: {bind: {F6: no-such-action}}}";
    let directory = Directory::new(
        &format!("keys: {{preset: mine}}\n{table}\n"),
        &[("mine", &format!("{table}\n"))],
    );
    let (_, errors) = directory.compiled();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/mine.yaml: key-tables.text-normal.bind.F6: "),
        "{errors:?}"
    );
    assert!(
        errors[1].starts_with("key-tables.text-normal.bind.F6: "),
        "{errors:?}"
    );

    // Without a table of keys at all, the preset's keys stay.
    let directory = Directory::new(
        "keys: {preset: mine}\nkey-tables: oops\n",
        &[("mine", "key-tables: {text-normal: {bind: {F6: yank}}}\n")],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(
        errors,
        ["key-tables rejected: expected a mapping of table names"]
    );
    assert_eq!(runs(&keymap, "text-normal", "F6").as_deref(), Some("yank"));
}

#[test]
fn the_person_can_remove_every_key_of_a_small_preset() {
    for person in ["F6: null", "F6: null, F7: undo"] {
        let directory = Directory::new(
            &format!(
                "keys: {{preset: mine}}\nkey-tables: {{text-normal: {{bind: {{{person}}}}}, extra: {{inherits: text-normal}}}}\n"
            ),
            &[("mine", "key-tables: {text-normal: {bind: {F6: yank}}}\n")],
        );
        let keymap = directory.clean();
        assert_eq!(runs(&keymap, "text-normal", "F6"), None, "{person}");
    }
}

#[test]
fn a_preset_can_bind_the_persons_macros() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n  macros: {inline: 'iin<Esc>', bad: '<NoSuchKey>', 'bad name': x}\n",
        &[(
            "mine",
            "key-tables: {text-normal: {bind: {F6: {macro: recorded}, F7: {macro: inline}}}}\n",
        )],
    );
    fs::create_dir(directory.path("macros.d")).unwrap();
    directory.write("macros.d/recorded.yaml", "keys: 'ihi<Esc>'\n");
    // The mistakes are the person's, and are reported as such.
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors.iter().all(|error| error.starts_with("macro ")),
        "{errors:?}"
    );
    for key in ["F6", "F7"] {
        assert!(runs(&keymap, "text-normal", key).is_some(), "{key}");
    }
}

#[test]
fn a_null_in_the_preset_removes_a_key_of_its_base() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {K: null, x: null}}, modal: {bind: {Ctrl-s: null}}}\n",
        )],
    );
    let keymap = directory.clean();
    for key in ["x", "Ctrl-s"] {
        assert_eq!(runs(&keymap, "vim-normal", key), None, "{key}");
    }
    assert!(runs(&keymap, "vim-normal", "d").is_some());
}

#[test]
fn the_presets_leader_keys_follow_the_persons_leader() {
    let directory = Directory::new(
        "keys: {preset: mine, variables: {Leader: Ctrl-a}}\n",
        &[(
            "mine",
            "keys: {variables: {Leader: Ctrl-x}}\nkey-tables: {text-normal: {bind: {Leader F6: yank, Window F6: undo}}}\n",
        )],
    );
    let keymap = directory.clean();
    assert_eq!(
        runs(&keymap, "text-normal", "Ctrl-a F6").as_deref(),
        Some("yank")
    );
    assert_eq!(runs(&keymap, "text-normal", "Ctrl-x F6"), None);
    assert_eq!(
        runs(&keymap, "text-normal", "Ctrl-w F6").as_deref(),
        Some("undo")
    );
}

/// Saving the configuration over itself must not undo an edit to the preset
/// that was not loaded yet.
#[test]
fn writing_in_place_leaves_the_preset_file_alone() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "key-tables: {text-normal: {bind: {F6: yank}}}\n")],
    );
    let config = directory.config();
    let edited = "# edited since\nkey-tables: {text-normal: {bind: {F6: undo}}}\n";
    directory.write("presets.d/mine.yaml", edited);
    let path = directory.path("config.yaml");
    let written = write_config(&path, &config, true).unwrap();
    assert!(!written.contains(&directory.path("presets.d/mine.yaml")));
    assert_eq!(
        fs::read_to_string(directory.path("presets.d/mine.yaml")).unwrap(),
        edited
    );
    assert_eq!(
        runs(&directory.clean(), "text-normal", "F6").as_deref(),
        Some("undo")
    );
}

#[test]
fn names_and_empty_files() {
    // A name that looks like a number needs quotes, as any text does.
    let directory = Directory::new(
        "keys: {preset: '2'}\n",
        &[
            ("2", "key-tables: {text-normal: {bind: {F6: yank}}}\n"),
            ("my keys", ""),
        ],
    );
    assert!(runs(&directory.clean(), "text-normal", "F6").is_some());

    directory.write("config.yaml", "keys: {preset: my keys}\n");
    let (_, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/my keys.yaml is not used: the name of a preset has"),
        "{errors:?}"
    );

    for empty in ["", "# nothing yet\n"] {
        directory.write("presets.d/2.yaml", empty);
        directory.write("config.yaml", "keys: {preset: '2'}\n");
        assert!(runs(&directory.clean(), "text-normal", "w").is_some());
    }
    fs::write(directory.path("presets.d/2.yaml"), [0xff, 0xfe, 0x00]).unwrap();
    let (_, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/2.yaml rejected; Runyte preset used: "),
        "{errors:?}"
    );
}

/// The preset's own entry was rejected, so the key is Vim's, and so is its
/// source.
#[test]
fn describe_key_does_not_name_the_file_for_a_key_of_its_base() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {x: no-such-action}}}\n",
        )],
    );
    let mut app = directory.app();
    let graph = app.keymap.mode_graph().unwrap();
    let id = graph.id("vim-normal").unwrap();
    let found = match app
        .keymap
        .lookup_named(id, &KeySequence::parse("x").unwrap())
    {
        Lookup::Exact(binding) => binding.clone(),
        other => panic!("{other:?}"),
    };
    assert!(found.from_preset && !found.from_preset_file, "{found:?}");
    app.start_describe_key();
    app.capture_described_input(InputEvent::Key(
        KeySequence::parse("x").unwrap().as_slice()[0],
    ));
    let page = app.active_buffer().text().to_string();
    assert!(page.contains("Source: Vim-style preset"), "{page}");
    assert!(!page.contains("no-such-action"), "{page}");
}

/// A variable moved onto a key a preset file binds is left out for it, as it
/// is for a key of the Runyte preset, and the file's key stays.
#[test]
fn a_moved_variable_that_meets_a_preset_files_key_is_left_out() {
    let directory = Directory::new(
        "keys: {preset: mine, variables: {Goto: F5}}\n",
        &[("mine", "key-tables: {text-normal: {bind: {F5: save}}}\n")],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with(
            "keys.variables.Goto rejected; the preset's g was restored: F5 in table text-normal of the mine preset meets F5 "
        ),
        "{errors:?}"
    );
    assert_eq!(runs(&keymap, "text-normal", "F5").as_deref(), Some("save"));
    assert!(runs(&keymap, "text-normal", "g g").is_some());
}

/// A key in a preset file that hides a menu is said with the file's name.
#[test]
fn a_preset_files_key_that_hides_a_menu_is_said_with_the_file() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[("mine", "key-tables: {text-normal: {bind: {g: save}}}\n")],
    );
    let (keymap, errors) = directory.compiled();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        compile_configuration(&directory.config(), &crate::keymap::keymap_for(false)).advice,
        [
            "presets.d/mine.yaml: key-tables.text-normal.bind.g: the menu g (Goto) of table modal is hidden in this table"
        ]
    );
    assert_eq!(runs(&keymap, "text-normal", "g").as_deref(), Some("save"));
    // Advice, at the lowest level of the notifications.
    let app = directory.app();
    let entry = app
        .notifications()
        .entries()
        .iter()
        .find(|entry| entry.title == "Key bindings")
        .unwrap();
    assert_eq!(
        entry.severity,
        crate::notification::NotificationSeverity::Info
    );
}

/// A `keys` with a YAML tag is reported once, and nothing in it is read:
/// not the preset it names, nor a member removed in 0.6.
#[test]
fn a_tagged_keys_section_is_reported_once_and_read_nowhere() {
    for source in [
        "keys: !t {preset: nosuch}\n",
        "keys: !t {preset: mine}\n",
        "keys: !t {leader: x}\n",
    ] {
        let directory = Directory::new(source, &[("mine", "keys: {preset: vim}\n")]);
        let (keymap, errors) = directory.compiled();
        assert_eq!(
            errors,
            [crate::keymap::table_section::TAGGED_KEYS],
            "{source}"
        );
        assert!(
            keymap.mode_graph().unwrap().id("vim-normal").is_none(),
            "{source}"
        );
    }
}

/// A preset file's key written with the file's own variables meets a moved
/// variable as a key written out would.
#[test]
fn a_preset_files_key_with_its_own_variables_meets_a_moved_variable() {
    let directory = Directory::new(
        "keys: {preset: mine, variables: {Goto: F5}}\n",
        &[(
            "mine",
            "keys: {variables: {Mine: F5}}\nkey-tables: {text-normal: {bind: {Mine: save}}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("keys.variables.Goto rejected; the preset's g was restored: "),
        "{errors:?}"
    );
    assert_eq!(runs(&keymap, "text-normal", "F5").as_deref(), Some("save"));
    assert!(runs(&keymap, "text-normal", "g e").is_some());
}

/// A mistake in a preset's control table is reported once, under the
/// preset file's name, and the rest of the table stands.
#[test]
fn a_mistake_in_a_preset_s_control_table_is_reported_once() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "key-tables: {completion: {bind: {F5 F6: next, F7: accept}}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/mine.yaml: key-tables.completion.bind.F5 F6: "),
        "{errors:?}"
    );
    assert_eq!(
        keymap.ui().lookup(
            crate::keymap::ui::Owner::Completion,
            KeyStroke::plain(KeyCode::Function(7))
        ),
        Some(crate::keymap::ui::Action::Accept)
    );
}

/// A preset's own variables decide nothing about which built-in entries the
/// person's variables leave out: with the preset's leader of two keys and
/// the person's `F9`, `F9` cancels the plugin manager's actions and keeps
/// the document preview open.
#[test]
fn the_entries_a_preset_s_leader_leaves_out_come_back_under_the_person_s() {
    let directory = Directory::new(
        "keys: {preset: mine, variables: {Leader: F9}}\n",
        &[(
            "mine",
            "keys: {variables: {Leader: F12 F11}}\nkey-tables: {completion: {bind: {F7: accept}}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert!(errors.is_empty(), "{errors:?}");
    use crate::keymap::ui::{Action, Owner};
    let f9 = KeyStroke::plain(KeyCode::Function(9));
    let ui = keymap.ui();
    assert_eq!(
        ui.lookup(Owner::PluginManagerActions, f9),
        Some(Action::Cancel)
    );
    assert_eq!(
        ui.lookup(Owner::NativePreview, f9),
        Some(Action::KeepOpenAndContinue)
    );
    assert_eq!(
        ui.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(7))),
        Some(Action::Accept)
    );
}

/// An export made under a preset of `presets.d` reloads on top of it, in
/// both fast-pane variants, with no errors and no advice.
#[test]
fn an_export_under_a_preset_file_reloads_without_errors_or_advice() {
    let directory = Directory::new(
        "keys:\n  preset: mine\n",
        &[(
            "mine",
            "keys: {preset: vim}\nkey-tables:\n  vim-normal: {bind: {F6: yank, K: null, F5: {menu: Mine}, F5 a: select-all}}\n",
        )],
    );
    let config = directory.config();
    for fast in [false, true] {
        let base = crate::keymap::keymap_for(fast);
        let original = compile_configuration(&config, &base);
        assert!(original.errors.is_empty(), "{:?}", original.errors);
        let exported = crate::keymap::export::yaml(&original.keymap).unwrap();
        let mut document: serde_yaml::Value = serde_yaml::from_str(&exported).unwrap();
        document["keys"]["preset"] = serde_yaml::Value::from("mine");
        fs::write(
            directory.path("config.yaml"),
            serde_yaml::to_string(&document).unwrap(),
        )
        .unwrap();
        let loaded = compile_configuration(&directory.config(), &base);
        assert!(loaded.errors.is_empty(), "{fast}: {:?}", loaded.errors);
        assert!(loaded.advice.is_empty(), "{fast}: {:?}", loaded.advice);
        for keys in ["F6", "F5 a"] {
            assert_eq!(
                runs(&loaded.keymap, "vim-normal", keys),
                runs(&original.keymap, "vim-normal", keys),
                "{keys}"
            );
        }
    }
}
