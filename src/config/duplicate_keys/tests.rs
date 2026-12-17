// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::Config;
use crate::test_support::OwnedTempDir;

fn duplicate(path: &[&str], key: &str, count: usize) -> Duplicate {
    Duplicate {
        path: path.iter().map(|part| (*part).to_owned()).collect(),
        key: key.to_owned(),
        count,
    }
}

#[test]
fn a_document_without_repeated_keys_reads_as_serde_yaml_reads_it() {
    // The embedded presets hold every kind of value a key table has.
    for source in [
        crate::keymap::presets::RUNYTE,
        crate::keymap::presets::VIM,
        "a: !tagged {b: [1, -2, 3.5, null, ~, true, 'x']}\nc: &anchor {d: 1}\ne: *anchor\n18446744073709551615: big\n",
    ] {
        let (value, found) = document(source).unwrap();
        assert_eq!(value, serde_yaml::from_str::<Value>(source).unwrap());
        assert_eq!(found, Found::default());
    }
}

#[test]
fn a_repeated_key_is_left_out_with_every_value_and_the_rest_is_kept() {
    let source = "\
key-tables:
  text-normal:
    bind:
      F5: save
      F6: move-right
      F5: reload
      F5: undo
  text-select: {bind: {F7: save}}
  text-select: {bind: {F8: save}}
  mine:
    after-each:
      - {action: yank, action: undo}
";
    let (value, found) = document(source).unwrap();
    assert_eq!(
        found.duplicates,
        [
            duplicate(&["key-tables", "text-normal", "bind"], "F5", 3),
            duplicate(&["key-tables", "mine", "after-each", "0"], "action", 2),
            duplicate(&["key-tables"], "text-select", 2),
        ]
    );
    let tables = &value["key-tables"];
    assert_eq!(
        serde_yaml::to_string(&tables["text-normal"]["bind"]).unwrap(),
        "F6: move-right\n"
    );
    assert!(tables.get("text-select").is_none());
    assert_eq!(
        serde_yaml::to_string(&tables["mine"]["after-each"]).unwrap(),
        "- {}\n"
    );
    assert_eq!(
        reports(&found, source),
        [
            "key-tables.text-normal.bind: F5 is written 3 times, on lines 4, 6 and 7; all 3 were left out",
            "key-tables: text-select is written twice, on lines 8 and 9; both were left out",
            // No line: the scan does not go into sequences.
            "key-tables.mine.after-each.0: action is written twice; both were left out",
        ]
    );
}

#[test]
fn keys_that_differ_only_in_quoting_are_one_key() {
    let (_, found) =
        document("bind: {'F5': save, F5: reload, \"F5\": undo, 1: a, '1': b}\n").unwrap();
    // `1` and `'1'` are a number and a string.
    assert_eq!(found.duplicates, [duplicate(&["bind"], "F5", 3)]);
}

#[test]
fn without_a_scope_a_repeated_key_fails_the_parse() {
    let mut deserializer = serde_yaml::Deserializer::from_str("a: 1\na: 2\n");
    let error = section("keys", deserializer.next().unwrap()).unwrap_err();
    assert!(
        error.to_string().contains("duplicate entry with key \"a\""),
        "{error}"
    );
    // A configuration read for another purpose fails as before.
    let error = serde_yaml::from_str::<Config>("key-tables: {a: {bind: {F5: save, F5: undo}}}\n")
        .unwrap_err();
    assert!(error.to_string().contains("duplicate entry"), "{error}");
}

#[test]
fn scopes_nest_and_each_keeps_its_own() {
    let ((inner, outer_value), outer) = collecting(|| {
        let (_, inner) = document("a: 1\na: 2\n").unwrap();
        let value = serde_yaml::from_str::<Config>("keys: {b: 1, b: 2}\n");
        (inner, value)
    });
    assert_eq!(inner.duplicates, [duplicate(&[], "a", 2)]);
    assert!(outer_value.unwrap().keys.unwrap().get("b").is_none());
    assert_eq!(outer.duplicates, [duplicate(&["keys"], "b", 2)]);
}

#[test]
fn at_most_so_many_are_noted_and_all_are_left_out() {
    let source: String = (0..MAX_NOTED + 5)
        .map(|n| format!("k{n}: 1\nk{n}: 2\n"))
        .collect();
    let (value, found) = document(&source).unwrap();
    assert_eq!(found.duplicates.len(), MAX_NOTED);
    assert_eq!(found.more, 5);
    assert_eq!(value.as_mapping().unwrap().len(), 0);
    let reports = reports(&found, &source);
    assert_eq!(reports.len(), MAX_NOTED + 1);
    assert_eq!(
        reports.last().unwrap(),
        "and 5 more keys written more than once in one mapping were left out"
    );
}

#[test]
fn what_is_wrong_inside_a_value_left_out_is_not_reported_as_well() {
    let source = "key-tables:\n  a: {bind: {F5: x, F5: y}}\n  a: {bind: {F6: x, F6: y}}\n  b: {bind: {F7: x, F7: y}}\n";
    let (_, found) = document(source).unwrap();
    assert_eq!(
        found.duplicates,
        [
            duplicate(&["key-tables", "b", "bind"], "F7", 2),
            duplicate(&["key-tables"], "a", 2),
        ]
    );
}

#[test]
fn an_alias_of_a_mapping_that_repeats_a_key_is_reported_once_per_place() {
    let source = "keys:\n  variables: &mine {Git: F5, Git: F6}\n  other: *mine\n";
    let (value, found) = document(source).unwrap();
    assert!(value["keys"]["variables"].as_mapping().unwrap().is_empty());
    assert_eq!(
        reports(&found, source),
        [
            "keys.variables: Git is written twice, on line 2; both were left out",
            "keys.other: Git is written twice; both were left out",
        ]
    );
}

#[test]
fn repeated_keys_are_reported_in_the_order_of_their_first_copies() {
    let (_, found) = document("- {a: 1, b: 1, b: 2, a: 2}\n").unwrap();
    let keys = found
        .duplicates
        .iter()
        .map(|d| d.key.as_str())
        .collect::<Vec<_>>();
    assert_eq!(keys, ["a", "b"]);
}

#[test]
fn many_repeated_keys_cost_little() {
    // Every key of a large table written twice.
    let source: String = (0..50_000).map(|n| format!("k{n}: 1\nk{n}: 2\n")).collect();
    // Counting them once per comparison made this take minutes.
    let (value, found) = document(&source).unwrap();
    assert!(value.as_mapping().unwrap().is_empty());
    assert_eq!(found.duplicates.len() + found.more, 50_000);
}

#[test]
fn a_value_left_out_takes_back_what_it_counted_past_the_limit() {
    let inner: String = (0..MAX_NOTED + 3)
        .map(|n| format!("k{n}: 1, k{n}: 2, "))
        .collect();
    let source = format!("a: {{{inner}}}\na: 1\n");
    let (_, found) = document(&source).unwrap();
    assert_eq!(found.duplicates, [duplicate(&[], "a", 2)]);
    assert_eq!(found.more, 0);
}

#[test]
fn a_panic_inside_a_scope_leaves_no_scope_open() {
    let caught = std::panic::catch_unwind(|| collecting(|| panic!("inside the parse")));
    assert!(caught.is_err());
    assert!(serde_yaml::from_str::<Config>("keys: {a: 1, a: 2}\n").is_err());
}

#[test]
fn a_mapping_used_as_a_key_is_named_plainly() {
    let (_, found) = document("bind: {{a: 1}: x, {a: 1}: y}\n").unwrap();
    assert_eq!(found.duplicates[0].key, "(a key that is not text)");
}

fn write(root: &OwnedTempDir, relative: &str, text: &str) -> std::path::PathBuf {
    let path = root.path().join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_repeated_key_in_the_file_is_a_key_error_and_the_rest_loads() {
    let root = OwnedTempDir::new().unwrap();
    let path = write(
        &root,
        "config.yaml",
        "\
editor:
  scroll_offset: 7
key-tables:
  text-normal:
    bind:
      F5: save
      F5: reload
      F6: move-right
pointer:
  text: {Ctrl-LeftClick: open-link, Ctrl-LeftClick: select}
",
    );
    let (config, _) = Config::load(Some(&path)).unwrap();
    assert_eq!(config.editor.scroll_offset, 7);
    assert_eq!(
        config.duplicate_key_errors,
        [
            "key-tables.text-normal.bind: F5 is written twice, on lines 6 and 7; both were left out",
            "pointer.text: Ctrl-LeftClick is written twice, on line 10; both were left out",
        ]
    );
    // The entries around them still have their lines.
    let location = config
        .key_sources
        .location(&["bind".into(), "text-normal".into(), "F6".into()])
        .unwrap();
    assert_eq!(location.line, Some(8));
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    for report in &config.duplicate_key_errors {
        assert!(compiled.errors.contains(report), "{:?}", compiled.errors);
    }
    let f6 = crate::keymap::KeySequence::parse("F6").unwrap();
    assert!(matches!(
        compiled.keymap.lookup(crate::command::Mode::Normal, &f6),
        crate::keymap::Lookup::Exact(_) | crate::keymap::Lookup::ExactAndPrefix { .. }
    ));
}

#[test]
fn a_repeated_key_outside_the_key_binding_sections_still_stops_the_load() {
    let root = OwnedTempDir::new().unwrap();
    // A setting, and a whole section written twice at the top.
    for source in [
        "editor:\n  scroll_offset: 1\n  scroll_offset: 2\n",
        "key-tables: {}\nkey-tables: {}\n",
    ] {
        let path = write(&root, "config.yaml", source);
        let error = Config::load(Some(&path)).unwrap_err();
        assert!(format!("{error:#}").contains("invalid YAML"), "{error:#}");
    }
}

#[test]
fn write_config_refuses_a_configuration_that_left_out_a_repeated_key() {
    let root = OwnedTempDir::new().unwrap();
    let source = "key-tables:\n  text-normal:\n    bind:\n      F5: save\n      F5: undo\n      F6: save\n      F6: undo\n";
    let path = write(&root, "config.yaml", source);
    let (config, _) = Config::load(Some(&path)).unwrap();
    let error = crate::settings::write_config(&path, &config, true).unwrap_err();
    assert_eq!(
        error.to_string(),
        crate::settings::SettingError::InvalidConfig(
            "key-tables.text-normal.bind: F5 is written twice, on lines 4 and 5; both were left out (1 more key error); remove one copy before writing the configuration"
                .to_owned()
        )
        .to_string()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
}

#[test]
fn a_repeated_key_in_a_preset_file_is_reported_with_its_path_and_the_preset_is_used() {
    let root = OwnedTempDir::new().unwrap();
    let path = write(&root, "config.yaml", "keys: {preset: mine}\n");
    write(
        &root,
        "presets.d/mine.yaml",
        "keys: {preset: runyte}\nkey-tables:\n  text-normal:\n    bind:\n      F5: save\n      F5: undo\n      F6: move-right\n",
    );
    let (config, _) = Config::load(Some(&path)).unwrap();
    let preset = config.preset_file.as_ref().expect("the preset is used");
    let document = serde_yaml::to_string(&preset.document).unwrap();
    assert!(
        !document.contains("F5") && document.contains("F6"),
        "{document}"
    );
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(
        compiled.errors.contains(
            &"presets.d/mine.yaml: key-tables.text-normal.bind: F5 is written twice, on lines 5 and 6; both were left out"
                .to_owned()
        ),
        "{:?}",
        compiled.errors
    );
}
