// SPDX-License-Identifier: MPL-2.0

//! A mistake in the person's own sections leaves the preset working: the Vim
//! preset, which is merged with them, and Runyte's for comparison.

use super::*;
use crate::{config::Config, input::InputEvent, keymap::KeySequence};

const ENTERS_PENDING: &str = "  vim-normal: {bind: {F6: {action: mode-enter, arg: pending}}}\n";

/// The person's `sections`, `key-tables` among them, and the rest of their `keys`
/// over the Vim preset.
fn config(sections: &str, keys: &str) -> Config {
    serde_yaml::from_str(&format!(
        "editor: {{scratch_markdown: false}}\n{sections}keys:\n  preset: vim\n{keys}"
    ))
    .unwrap()
}

fn press(app: &mut App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

/// What `keys` leave of `one two`, from the start of it.
fn after(app: &mut App, keys: &str) -> String {
    app.insert_text("one two");
    app.active_mut()
        .replace_selection(crate::selection::Selection::point(0));
    press(app, keys);
    app.active_buffer().text().to_string()
}

#[track_caller]
fn assert_vim(config: Config, expected: &str) -> Vec<String> {
    for fast in [false, true] {
        let mut config = config.clone();
        config.editor.fast_pane_keys = fast;
        let mut app = App::new(config, None).unwrap();
        let errors = app.key_configuration_errors().to_vec();
        assert!(
            errors.first().is_some_and(|error| error.contains(expected)),
            "{errors:?}"
        );
        assert!(
            !errors.iter().any(|error| error.contains("Runyte preset")),
            "{errors:?}"
        );
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
        assert_eq!(after(&mut app, "d w"), "two", "fast={fast}: {errors:?}");
    }
    App::new(config, None)
        .unwrap()
        .key_configuration_errors()
        .to_vec()
}

#[test]
fn a_rejected_mode_keeps_the_vim_preset() {
    let keys = format!("{ENTERS_PENDING}  text-normal: {{bind: {{F7: undo}}}}\n");
    for (sections, reason) in [
        (
            format!(
                "key-tables:\n{keys}  pending: {{inherits: operator-pending, after-each: [does-not-exist]}}\n"
            ),
            "unknown command: does-not-exist",
        ),
        (
            format!("key-tables:\n{keys}  pending: {{inherits: operator-pending, motion: extend}}\n"),
            "unknown field `motion`",
        ),
        (
            "key-tables:\n  vim-normal: {after-each: [does-not-exist], bind: {F6: {action: mode-enter, arg: pending}}}\n  text-normal: {bind: {F7: undo}}\n".into(),
            "unknown command: does-not-exist",
        ),
        (
            format!("buffer-types:\n  text: {{normal: missing}}\nkey-tables:\n{keys}"),
            "missing",
        ),
    ] {
        let errors = assert_vim(
            config(&sections, ""),
            "table properties rejected; Vim preset restored: ",
        );
        assert!(errors[0].contains(reason), "{errors:?}");
        // The key that enters a mode which is gone is reported too.
        assert!(
            errors
                .iter()
                .any(|error| error.starts_with("key-tables.vim-normal.bind.F6: ")),
            "{errors:?}"
        );
    }
    // A table that is no mapping is left out alone, with the key that enters it.
    let errors = assert_vim(
        config(&format!("key-tables:\n{keys}  pending: oops\n"), ""),
        "key-tables.pending: expected a mapping of table properties and bind",
    );
    assert_eq!(
        errors[1..],
        ["key-tables.vim-normal.bind.F6: unknown editor mode \"pending\""]
    );
}

#[test]
fn a_hook_that_cannot_run_takes_no_key_from_the_vim_preset() {
    // Nothing can type into the text after entering Normal mode.
    let hook = "[{action: mode-enter, arg: normal}, insert-newline]";
    for (mode, modes) in [
        (
            "pending",
            format!("pending: {{inherits: operator-pending, after-each: {hook}}}"),
        ),
        (
            "delete-pending",
            format!("delete-pending: {{after-each: {hook}}}"),
        ),
    ] {
        // The other modes of the person's have nothing to do with it.
        let tables = format!(
            "key-tables:\n{ENTERS_PENDING}  op-motions: {{bind: {{F8: move-word-end}}}}\n  {modes}\n  visual: {{display-name: MINE}}\n"
        );
        let config = config(&tables, "");
        let errors = assert_vim(config.clone(), &format!("key-tables.{mode} rejected: "));
        // One mistake is one error, however many keys meet it.
        assert!(errors[0].ends_with(" more keys"), "{errors:?}");
        assert!(
            errors[1..]
                .iter()
                .all(|error| error
                    == "key-tables.vim-normal.bind.F6: unknown editor mode \"pending\""),
            "{errors:?}"
        );
        let mut app = App::new(config.clone(), None).unwrap();
        assert_eq!(after(&mut app, "d e"), " two");
        press(&mut app, "v");
        let graph = app.keymap.mode_graph().unwrap();
        let visual = graph.get(graph.id("visual").unwrap()).unwrap();
        assert_eq!(visual.display_name(), "MINE");
        // Nor is the person's key for every operator lost with the mode.
        let mut app = App::new(config, None).unwrap();
        assert_eq!(after(&mut app, "d F8"), " two");
    }
}

#[test]
fn different_mistakes_are_different_errors() {
    let errors = assert_vim(
        config(
            "key-tables:\n  vim-normal:\n    bind:\n      F6: {action: mode-enter, arg: one}\n      F7: {action: mode-enter, arg: two}\n      F8: {action: mode-enter, arg: three}\n  one: {inherits: operator-pending, after-each: [{action: mode-enter, arg: normal}, insert-newline]}\n  two: {inherits: operator-pending, after-each: [yank, {action: mode-enter, arg: insert}, select-line]}\n  three: {inherits: one}\n",
            "",
        ),
        "key-tables.one rejected: ",
    );
    let about = |text: &str| errors.iter().filter(|error| error.contains(text)).count();
    // `three` inherits the mistake in `one`, which is named once.
    assert_eq!(about("insert-newline is unavailable"), 1, "{errors:?}");
    assert_eq!(about("select-line is unavailable"), 1, "{errors:?}");
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("key-tables.two rejected: ")),
        "{errors:?}"
    );
}

/// The errors, and which of `keys` the Normal mode of `scope` binds.
fn bound_in(
    preset: &str,
    source: &str,
    scope: crate::keymap::BindingScope,
    keys: &[&str],
) -> (Vec<String>, Vec<bool>) {
    let config: Config =
        serde_yaml::from_str(&source.replace("PRESET", &format!("preset: {preset}"))).unwrap();
    let app = App::new(config, None).unwrap();
    let bound = keys
        .iter()
        .map(|key| {
            let sequence = KeySequence::parse(key).unwrap();
            app.keymap.lookup_in(Mode::Normal, scope, &sequence) != crate::keymap::Lookup::NoMatch
        })
        .collect();
    (app.key_configuration_errors().to_vec(), bound)
}

#[test]
fn a_rejected_mode_goes_with_its_keys_and_the_buffer_types_that_use_it() {
    use crate::keymap::BindingScope;
    for (kind, scope, select) in [
        ("help", BindingScope::Help, "help-select"),
        ("directory", BindingScope::Directory, "directory-select"),
    ] {
        let source = format!(
            "key-tables: {{mine: {{inherits: {kind}-normal, after-each: [yank, insert-newline], bind: {{F7: move-right}}}}, modal: {{bind: {{F6: {{action: mode-enter, arg: mine}}, F9: undo}}}}, other: {{display-name: OTHER}}}}\n\
             buffer-types: {{{kind}: {{normal: mine, select: {select}, insert: text-insert, replace: text-replace}}}}\n\
             keys: {{PRESET}}\n"
        );
        for preset in ["runyte", "vim"] {
            let keys = [":", "j", "q", "Esc", "F9", "F7", "F6"];
            let clean = format!("keys: {{preset: {preset}}}");
            let (_, default) = bound_in(preset, &clean, scope, &keys[..4]);
            let (errors, bound) = bound_in(preset, &source, scope, &keys);
            assert_eq!(bound[..4], default, "{preset}, {kind}: {errors:?}");
            assert!(bound[..2].iter().all(|bound| *bound), "{preset}, {kind}");
            assert_eq!(bound[4..], [true, false, false], "{errors:?}");
            assert!(
                errors[0].starts_with("key-tables.mine rejected: "),
                "{errors:?}"
            );
            for expected in [
                format!("buffer-types.{kind} rejected: table \"mine\" was left out"),
                "key-tables.modal.bind.F6: unknown editor mode \"mine\"".into(),
            ] {
                assert!(errors.contains(&expected), "{expected}: {errors:?}");
            }
        }
    }
}

#[test]
fn a_buffer_type_that_names_only_a_rejected_mode_goes_with_it() {
    use crate::keymap::BindingScope;
    let source = "key-tables: {mine: {inherits: help-normal, after-each: [yank, insert-newline], bind: {F7: move-right}}, other: {inherits: settings-normal, display-name: OTHER, bind: {F8: undo}}}\n\
        buffer-types: {help: mine, settings: other}\n\
        keys: {PRESET}\n";
    for preset in ["runyte", "vim"] {
        let (errors, bound) = bound_in(preset, source, BindingScope::Help, &[":", "j", "q", "F7"]);
        assert_eq!(bound, [true, true, true, false], "{errors:?}");
        assert!(
            errors[0].starts_with("key-tables.mine rejected: "),
            "{errors:?}"
        );
        assert_eq!(
            errors[1..],
            ["buffer-types.help rejected: table \"mine\" was left out"]
        );
        // The other mode keeps its keys and its buffer type.
        let (_, bound) = bound_in(preset, source, BindingScope::Settings, &[":", "j", "F8"]);
        assert_eq!(bound, [true; 3], "{preset}");
    }
}

#[test]
fn a_mode_that_inherits_from_a_rejected_one_is_not_left_without_its_keys() {
    use crate::keymap::BindingScope;
    let source = "key-tables: {mine: {inherits: help-normal, after-each: [yank, insert-newline], bind: {F7: move-right}}, modal: {bind: {F6: {action: mode-enter, arg: mine}}}, child: {inherits: mine}}\n\
        buffer-types: {help: {normal: child, select: help-select, insert: text-insert, replace: text-replace}}\n\
        keys: {PRESET}\n";
    for preset in ["runyte", "vim"] {
        let (errors, bound) = bound_in(preset, source, BindingScope::Help, &[":", "j", "q"]);
        assert_eq!(bound, [true; 3], "{errors:?}");
        assert!(
            errors[0].starts_with("key-tables.mine rejected: "),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(|error| error.contains(
                "preset restored: key-tables.child.inherits names missing table \"mine\""
            )),
            "{errors:?}"
        );
    }
}

#[test]
fn every_entry_that_is_left_out_is_named() {
    // Ten modes, each with a mistake of its own.
    let names = (0..10).map(|index| format!("m{index}")).collect::<Vec<_>>();
    let modes = names
        .iter()
        .map(|name| {
            format!("  {name}: {{inherits: operator-pending, after-each: [{{action: mode-enter, arg: insert}}, select-line]}}\n")
        })
        .collect::<String>();
    let keys = names
        .iter()
        .enumerate()
        .map(|(index, name)| format!("      g {index}: {{action: mode-enter, arg: {name}}}\n"))
        .collect::<String>();
    let errors = assert_vim(
        config(
            &format!("key-tables:\n  vim-normal:\n    bind:\n{keys}{modes}"),
            "",
        ),
        "key-tables.m0 rejected: ",
    );
    for name in names {
        let line = format!("key-tables.{name} rejected: ");
        assert!(
            errors.iter().any(|error| error.starts_with(&line)),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn a_rejected_key_of_a_valid_mode_is_still_rejected_alone() {
    let app = App::new(
        config(
            &format!("key-tables:\n{ENTERS_PENDING}  pending: {{display-name: PENDING, inherits: operator-pending, bind: {{F8: [{{action: mode-enter, arg: normal}}, insert-newline]}}}}\n"),
            "",
        ),
        None,
    )
    .unwrap();
    let errors = app.key_configuration_errors();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("key-tables.pending.bind.F8: "),
        "{errors:?}"
    );
    let graph = app.keymap.mode_graph().unwrap();
    let pending = graph.get(graph.id("pending").unwrap()).unwrap();
    assert_eq!(pending.display_name(), "PENDING");
}

#[test]
fn a_rejected_section_of_the_keys_is_the_only_one_left_out() {
    let pending = "  pending: {inherits: operator-pending, display-name: PENDING";
    for (tables, keys, expected) in [
        (
            format!("key-tables:\n{pending}, bind: oops}}\n"),
            "  variables:\n    Leader: F12\n",
            "key-tables.pending.bind: expected key mappings",
        ),
        (
            format!("key-tables:\n  vim-normal: {{bind: {{F6: undo}}}}\n{pending}}}\n"),
            "  mystery: 1\n",
            "keys section rejected; Vim preset restored: unknown member \"mystery\"",
        ),
        (
            format!("key-tables:\n  vim-normal: {{bind: {{F6: undo}}}}\n{pending}}}\n"),
            "  1: F5\n",
            "keys section rejected; Vim preset restored: member names must be strings",
        ),
    ] {
        let config = config(&tables, keys);
        let errors = assert_vim(config.clone(), expected);
        assert_eq!(errors.len(), 1, "{errors:?}");
        let app = App::new(config, None).unwrap();
        let graph = app.keymap.mode_graph().unwrap();
        let pending = graph.get(graph.id("pending").unwrap()).unwrap();
        assert_eq!(pending.display_name(), "PENDING");
        if keys.contains("Leader") {
            assert_eq!(
                app.keymap.variables().single_key("Leader").unwrap(),
                KeySequence::parse("F12").unwrap().as_slice()[0]
            );
        }
    }
}

#[test]
fn tables_that_are_no_mapping_are_the_only_section_left_out() {
    let config = config("key-tables: oops\n", "  variables:\n    Leader: F12\n");
    let errors = assert_vim(config.clone(), "key-tables rejected: ");
    assert_eq!(
        errors,
        ["key-tables rejected: expected a mapping of table names"]
    );
    let app = App::new(config, None).unwrap();
    assert_eq!(
        app.keymap.variables().single_key("Leader").unwrap(),
        KeySequence::parse("F12").unwrap().as_slice()[0]
    );
}

#[test]
fn a_mistake_in_a_preset_mode_is_one_error_for_both_pane_key_layouts() {
    // The layouts differ in how many keys of Normal there are to fail.
    for (preset, mode) in [("vim", "vim-normal"), ("runyte", "text-normal")] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  \
             {mode}: {{after-each: [{{action: mode-enter, arg: insert}}, select-line], bind: {{F6: undo}}}}\n  \
             mine: {{display-name: MINE, bind: {{F7: undo}}}}\n\
             keys: {{preset: {preset}}}\n"
        ))
        .unwrap();
        let app = App::new(config, None).unwrap();
        let errors = app.key_configuration_errors();
        assert!(
            errors[0].starts_with(&format!("key-tables.{mode} rejected: ")),
            "{errors:?}"
        );
        assert!(
            !errors.iter().any(|error| error.contains("fast_pane_keys")),
            "{errors:?}"
        );
        let graph = app.keymap.mode_graph().unwrap();
        let mine = graph.get(graph.id("mine").unwrap()).unwrap();
        assert_eq!(mine.display_name(), "MINE");
    }
}

#[test]
fn an_invalid_mode_name_in_bind_loses_only_its_own_table() {
    for preset in ["vim", "runyte"] {
        for (name, expected) in [
            (
                "my mode",
                "key-tables.my mode: invalid table name \"my mode\"",
            ),
            ("1", "key-tables.1: table names must be strings"),
        ] {
            let name = if name == "1" {
                name.into()
            } else {
                format!("{name:?}")
            };
            let config: Config = serde_yaml::from_str(&format!(
                "key-tables: {{{name}: {{bind: {{F5: undo}}}}, modal: {{bind: {{F6: undo, F7: yank}}}}, mine: {{display-name: MINE, bind: {{F8: undo}}}}}}\n\
                 keys: {{preset: {preset}}}\n"
            ))
            .unwrap();
            let app = App::new(config, None).unwrap();
            let errors = app.key_configuration_errors();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].starts_with(expected), "{errors:?}");
            for key in ["F6", "F7"] {
                assert!(
                    matches!(
                        app.lookup_active_binding(&KeySequence::parse(key).unwrap()),
                        crate::keymap::Lookup::Exact(_)
                    ),
                    "{preset}: {key}"
                );
            }
            let graph = app.keymap.mode_graph().unwrap();
            let mine = graph.get(graph.id("mine").unwrap()).unwrap();
            assert_eq!(mine.display_name(), "MINE");
        }
    }
}

#[test]
fn a_normal_mode_without_the_palette_is_rejected_even_if_the_presets_has_none() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let store = Arc::new(crate::verified_keymaps::Store::in_directory(
        root.path().join("keymaps"),
    ));
    let mut config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkey-tables: {bare: {bind: {F6: undo}}, vim-normal: {bind: {':': null}}}\nbuffer-types: {text: {normal: bare}}\nkeys: {preset: vim}\n",
    )
    .unwrap();
    let errors = assert_vim(
        config.clone(),
        "table properties rejected; Vim preset restored: the text buffer type's Normal-role mode has no open-command-palette",
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    config.verified_keymaps = Some(store.clone());
    super::super::compile_configured_keymaps_uncached(&config);
    assert!(!store.contains(&crate::verified_keymaps::Store::key(&config).unwrap()));
}

#[test]
fn removing_the_palette_key_keeps_the_vim_preset_and_the_persons_keys() {
    for pending in ["", "  pending: {inherits: operator-pending}\n"] {
        let mut app = App::new(
            config(
                &format!("key-tables:\n  vim-normal: {{bind: {{':': null, F6: undo}}}}\n{pending}"),
                "",
            ),
            None,
        )
        .unwrap();
        assert!(
            app.key_configuration_errors().is_empty(),
            "{:?}",
            app.key_configuration_errors()
        );
        assert_eq!(after(&mut app, "d w"), "two");
        press(&mut app, "F6");
        assert_eq!(app.active_buffer().text().to_string(), "one two");
    }
}

#[test]
fn reloading_a_rejected_mode_keeps_the_vim_preset() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("config.yaml");
    let clean = "editor: {scratch_markdown: false}\nkeys: {preset: vim}\n";
    std::fs::write(&path, clean).unwrap();
    let mut app = App::new(serde_yaml::from_str(clean).unwrap(), None).unwrap();
    app.note_loaded_config(&path);
    std::fs::write(
        &path,
        format!("{clean}key-tables:\n  pending: {{inherits: operator-pending, motion: extend}}\n"),
    )
    .unwrap();
    app.execute(crate::command::parse_colon_command("config-reload").unwrap())
        .unwrap();
    assert!(
        app.key_configuration_errors()[0]
            .starts_with("table properties rejected; Vim preset restored: "),
        "{:?}",
        app.key_configuration_errors()
    );
    assert_eq!(after(&mut app, "d w"), "two");
}

#[test]
fn a_rejected_mode_records_no_verification_marker() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let store = Arc::new(crate::verified_keymaps::Store::in_directory(
        root.path().join("keymaps"),
    ));
    for mut config in [
        config("key-tables: {pending: {motion: extend}}\n", ""),
        serde_yaml::from_str(
            "key-tables: {text-normal: {bind: {F6: undo}}, pending: {motion: extend}}\n",
        )
        .unwrap(),
    ] {
        config.verified_keymaps = Some(store.clone());
        let compiled = super::super::compile_configured_keymaps_uncached(&config);
        assert!(compiled.errors[0].contains("preset restored"));
        assert!(!store.contains(&crate::verified_keymaps::Store::key(&config).unwrap()));
    }
}

/// The presets with the mode a text buffer starts in.
const NORMAL: [(&str, &str); 2] = [("vim", "vim-normal"), ("runyte", "text-normal")];

/// `key-tables` over a preset. The analysis that a verification marker spares
/// must not matter.
#[track_caller]
fn bind(preset: &str, tables: &str) -> (Vec<String>, Arc<crate::keymap::Keymap>) {
    use crate::keymap::configured::{FlowCheck, compile_configuration_checked};
    let config: Config =
        serde_yaml::from_str(&format!("keys: {{preset: {preset}}}\nkey-tables: {tables}")).unwrap();
    let built_in = crate::keymap::default_keymap();
    let mut flow = FlowCheck::verifying();
    let compiled = compile_configuration_checked(&config, built_in, &mut flow);
    if flow.recordable() {
        let trusted = compile_configuration_checked(&config, built_in, &mut FlowCheck::Trusted);
        assert_eq!(trusted.errors, compiled.errors);
        assert_eq!(trusted.keymap.bindings(), compiled.keymap.bindings());
    }
    (compiled.errors, compiled.keymap)
}

/// The errors of `bind`, which must leave every key of the preset as it is and
/// add only the person's `keys`.
#[track_caller]
fn assert_preset_keys(preset: &str, source: &str, keys: &[&str]) -> Vec<String> {
    let (errors, map) = bind(preset, source);
    let (none, clean) = bind(preset, "{}");
    assert!(none.is_empty(), "{none:?}");
    let keys = keys
        .iter()
        .map(|key| KeySequence::parse(key).unwrap())
        .collect::<Vec<_>>();
    let (own, rest): (Vec<_>, Vec<_>) = map
        .bindings()
        .iter()
        .cloned()
        .partition(|binding| keys.contains(&binding.sequence) && binding.configured_actions);
    assert_eq!(own.len(), keys.len(), "{preset} {source}: {errors:?}");
    let missing = clean
        .bindings()
        .iter()
        .filter(|binding| !rest.contains(binding))
        .map(|binding| (&binding.binding_mode, binding.sequence.to_string()))
        .collect::<Vec<_>>();
    assert!(missing.is_empty(), "{preset} {source}: {missing:?}");
    assert_eq!(rest.len(), clean.bindings().len(), "{preset} {source}");
    errors
}

#[test]
fn a_table_that_is_no_mapping_leaves_the_presets_keys() {
    for (preset, mode) in NORMAL {
        for value in ["oops", "3", "true", "[undo, redo]"] {
            let errors = assert_preset_keys(
                preset,
                &format!(
                    "{{{mode}: {{bind: {value}}}, text-insert: {{bind: {{F6: move-right}}}}}}"
                ),
                &["F6"],
            );
            assert_eq!(
                errors,
                [format!("key-tables.{mode}.bind: expected key mappings")]
            );
        }
    }
    // An empty table is no mistake with the Vim preset.
    assert_eq!(
        assert_preset_keys("vim", "{vim-normal: {bind: ~}}", &[]),
        [""; 0]
    );
    let config = config("key-tables: {vim-normal: {bind: oops}}\n", "");
    assert_eq!(
        assert_vim(config, "key-tables.vim-normal.bind: expected key mappings").len(),
        1
    );
}

#[test]
fn an_invalid_value_leaves_the_presets_binding_for_the_key() {
    let cannot_run = "[{action: mode-enter, arg: insert}, select-line]";
    for (preset, mode) in NORMAL {
        for mistakes in [
            &[
                ("d", "does-not-exist", "unknown command"),
                ("x", "5", ""),
                ("y", "[]", ""),
                ("i", "{action: mode-enter, arg: nowhere}", "nowhere"),
                ("w", "[undo, does-not-exist]", "unknown command"),
                ("p", "{macro: nothing}", "unknown macro"),
                // Another spelling of a key that has two strokes.
                ("g  g", "does-not-exist", "unknown command"),
                // A valid program that cannot run to its end.
                ("u", cannot_run, "select-line is unavailable"),
            ][..],
            // A key that begins some of the preset's.
            &[("g", "does-not-exist", "unknown command")],
            &[("g", cannot_run, "")],
        ] {
            let entries = mistakes
                .iter()
                .map(|(key, value, _)| format!("'{key}': {value}, "))
                .collect::<String>();
            let errors = assert_preset_keys(
                preset,
                &format!("{{{mode}: {{bind: {{{entries}F6: undo}}}}}}"),
                &["F6"],
            );
            assert_eq!(errors.len(), mistakes.len(), "{errors:?}");
            for (error, (key, _, reason)) in errors.iter().zip(mistakes) {
                assert!(
                    error.starts_with(&format!("key-tables.{mode}.bind.{key}: "))
                        && error.contains(reason),
                    "{key}: {errors:?}"
                );
            }
        }
    }
    let config = config(
        "key-tables: {vim-normal: {bind: {d: does-not-exist}}}\n",
        "",
    );
    assert_eq!(
        assert_vim(config, "key-tables.vim-normal.bind.d: ").len(),
        1
    );
}

#[test]
fn a_valid_spelling_replaces_the_presets_key_beside_an_invalid_one() {
    for (preset, mode) in NORMAL {
        for entries in [
            "'g  g': does-not-exist, g g: undo",
            "g g: undo, 'g  g': does-not-exist",
        ] {
            let (errors, map) = bind(preset, &format!("{{{mode}: {{bind: {{{entries}}}}}}}"));
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].starts_with(&format!("key-tables.{mode}.bind.g  g: ")));
            let rows = map
                .bindings()
                .iter()
                .filter(|binding| {
                    binding.binding_mode.as_deref() == Some(mode)
                        && binding.sequence.to_string() == "g g"
                })
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 1, "{preset}");
            assert_eq!(rows[0].target.name(), "undo", "{preset}");
            assert!(!rows[0].from_preset);
        }
    }
}

#[test]
fn null_still_removes_the_presets_key() {
    for (preset, mode) in NORMAL {
        let (errors, map) = bind(
            preset,
            &format!("{{{mode}: {{bind: {{d: null, i: nothing}}}}}}"),
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        let bound = |key: &str| {
            map.lookup(Mode::Normal, &KeySequence::parse(key).unwrap())
                != crate::keymap::Lookup::NoMatch
        };
        assert!(!bound("d") && bound("i"), "{preset}: {errors:?}");
    }
}

#[test]
fn a_rejected_variable_leaves_the_vim_presets_keys() {
    let (_, clean) = bind("vim", "{}");
    for keys in [
        "variables: {Leader: Ctrl-w}",
        "variables: {Window: Space}",
        "variables: {Tools: Nowhere}",
        "variables: {Leader: h}",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "keys: {{preset: vim, {keys}}}\nkey-tables: {{vim-normal: {{bind: {{d: does-not-exist}}}}}}"
        ))
        .unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors.len(), 2, "{keys}: {:?}", compiled.errors);
        assert!(compiled.errors[1].starts_with("key-tables.vim-normal.bind.d: "));
        for binding in clean.bindings().iter().filter(|row| row.from_preset) {
            assert!(
                compiled.keymap.bindings().contains(binding),
                "{keys}: {}",
                binding.sequence
            );
        }
    }
}

#[test]
fn a_mistake_in_the_file_leaves_the_presets_key_at_load_and_reload() {
    for (preset, mode) in NORMAL {
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let path = root.path().join("config.yaml");
        let write = |bind: &str| {
            std::fs::write(
                &path,
                format!(
                    "editor: {{scratch_markdown: false}}\nkeys: {{preset: {preset}}}\nkey-tables: {{{mode}: {{bind: {bind}}}}}\n"
                ),
            )
            .unwrap();
        };
        write("{x: nothing, F6: undo, F7: redo}");
        let mut app = App::new(Config::load(Some(&path)).unwrap().0, None).unwrap();
        app.note_loaded_config(&path);
        let target = |app: &App, key: &str| match app
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse(key).unwrap())
        {
            crate::keymap::Lookup::Exact(binding) => binding.program.clone(),
            other => panic!("{key}: {other:?}"),
        };
        let (_, clean) = bind(preset, "{}");
        let crate::keymap::Lookup::Exact(default) =
            clean.lookup(Mode::Normal, &KeySequence::parse("x").unwrap())
        else {
            panic!("{preset} binds x");
        };
        let check = |app: &App| {
            let errors = app.key_configuration_errors();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].starts_with(&format!("key-tables.{mode}.bind.x: ")));
            assert_eq!(target(app, "x"), default.program, "{preset}");
            assert_ne!(target(app, "F6"), target(app, "F7"));
        };
        check(&app);
        write("{x: undo, F6: undo, F7: redo}");
        app.execute_command("config-reload").unwrap();
        assert!(app.key_configuration_errors().is_empty());
        assert_eq!(target(&app, "x"), target(&app, "F6"), "{preset}");
        write("{x: nothing, F6: undo, F7: redo}");
        app.execute_command("config-reload").unwrap();
        check(&app);
    }
}
