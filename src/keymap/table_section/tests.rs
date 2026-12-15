// SPDX-License-Identifier: MPL-2.0
//! `tables` read beside `modes` and `keys.bind`: the split, the equivalence
//! of both formats, and the messages a `tables` document gets.
use super::{Format, normalised, normalised_document, rewrite};
use crate::config::Config;
use crate::keymap::{
    configured::{CompiledKeymap, compile_configuration},
    export, keymap_for,
    presets::reference_dump::sections,
};
use serde_yaml::Value;

fn config(source: &str) -> Config {
    serde_yaml::from_str(source).unwrap_or_else(|error| panic!("{error}: {source}"))
}

fn compiled(source: &str, fast: bool) -> CompiledKeymap {
    compile_configuration(&config(source), &keymap_for(fast))
}

fn errors(source: &str) -> Vec<String> {
    let [plain, fast] = [false, true].map(|fast| compiled(source, fast));
    assert_eq!(plain.errors, fast.errors, "{source}");
    plain.errors
}

/// Asserts that `source`, in the old format, and its rewrite into `tables`
/// compile to the same keymap with both fast-pane settings, and returns the
/// errors of each. The messages differ in how they name the tables.
#[track_caller]
fn same_keymap(source: &str) -> (Vec<String>, Vec<String>) {
    same_keymap_in(source, &[false, true])
}

/// [`same_keymap`] with the fast-pane settings `fast`.
#[track_caller]
fn same_keymap_in(source: &str, fast: &[bool]) -> (Vec<String>, Vec<String>) {
    let rewritten = rewrite::text(source).unwrap_or_else(|refusal| panic!("{refusal:?}: {source}"));
    let mut result = None;
    for &fast in fast {
        let old = compiled(source, fast);
        let new = compiled(&rewritten, fast);
        assert_eq!(
            old.errors.len(),
            new.errors.len(),
            "{source}\n{rewritten}\n{:#?}\n{:#?}",
            old.errors,
            new.errors
        );
        if old.keymap.mode_graph().is_some() {
            assert_eq!(
                sections(&old.keymap),
                sections(&new.keymap),
                "{source}\n{rewritten}"
            );
        }
        assert_eq!(
            export::yaml(&old.keymap),
            export::yaml(&new.keymap),
            "{source}\n{rewritten}"
        );
        result.get_or_insert((old.errors, new.errors));
    }
    result.unwrap()
}

#[test]
fn a_table_splits_into_its_mode_properties_and_its_keys() {
    let (document, format, errors) = normalised_document(
        serde_yaml::from_str(
            "keys: {preset: vim}\n\
             tables:\n  \
               both: {inherits: modal, display-name: BOTH, bind: {F9: save}}\n  \
               keys-only: {bind: {F8: save}}\n  \
               properties-only: {inherits: modal}\n  \
               empty: {}\n  \
               nothing:\n",
        )
        .unwrap(),
    );
    assert_eq!(format, Format::Tables);
    assert!(errors.is_empty(), "{errors:?}");
    let expected: Value = serde_yaml::from_str(
        "keys:\n  preset: vim\n  bind: {both: {F9: save}, keys-only: {F8: save}}\n\
         modes:\n  \
           both: {inherits: modal, display-name: BOTH}\n  \
           properties-only: {inherits: modal}\n  \
           empty: {}\n  \
           nothing: {}\n",
    )
    .unwrap();
    assert_eq!(document, expected);
    // A document without tables is left as it is.
    let old: Value = serde_yaml::from_str("modes: {a: {}}\nkeys: {bind: {a: {F9: save}}}").unwrap();
    assert_eq!(
        normalised_document(old.clone()),
        (old, Format::Sections, Vec::new())
    );
}

#[test]
fn a_configuration_keeps_its_own_tables_when_it_is_normalised() {
    let original = config("tables: {normal: {display-name: NAV, bind: {F9: save}}}\n");
    let (normalised, errors) = normalised(&original);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(normalised.tables.is_none());
    assert_eq!(
        normalised.modes,
        Some(serde_yaml::from_str("normal: {display-name: NAV}").unwrap())
    );
    assert_eq!(
        normalised.keys,
        Some(serde_yaml::from_str("bind: {normal: {F9: save}}").unwrap())
    );
    // What is written back is what the person wrote.
    assert!(original.tables.is_some() && original.modes.is_none());
    let written = original.to_yaml().unwrap();
    assert!(written.contains("\ntables:\n  normal:\n"), "{written}");
    assert!(!written.contains("\nmodes:"), "{written}");
}

#[test]
fn keys_that_yaml_1_1_reads_as_booleans_stay_keys() {
    let source = "keys:\n  bind:\n    normal:\n      y: yank\n      n: search-next\n      Y: yank\n      N: search-previous\n";
    let rewritten = rewrite::text(source).unwrap();
    let document: Value = serde_yaml::from_str(&rewritten).unwrap();
    let keys = document["tables"]["normal"]["bind"].as_mapping().unwrap();
    for key in ["y", "n", "Y", "N"] {
        assert!(keys.contains_key(key), "{key}: {rewritten}");
    }
    let (old, new) = same_keymap(source);
    assert!(old.is_empty() && new.is_empty(), "{old:?} {new:?}");
}

#[test]
fn the_acceptance_fixtures_in_tables_give_the_same_keymap() {
    for source in [
        include_str!("../../../tests/fixtures/keymap/vim-acceptance.yaml"),
        include_str!("../../../tests/fixtures/keymap/no-select-acceptance.yaml"),
    ] {
        let rewritten = rewrite::text(source).unwrap();
        assert!(rewritten.contains("\ntables:\n"), "{rewritten}");
        let (old, new) = same_keymap(source);
        assert!(old.is_empty() && new.is_empty(), "{old:?} {new:?}");
    }
}

/// The configurations of the guide and the readable keymap, each with its
/// rewrite. Blocks that are no configuration, or that need no rewrite, are
/// left out; blocks with mistakes are kept, and both formats must find as
/// many.
fn guide_configurations() -> Vec<(&'static str, String)> {
    let chapters = [
        (
            "custom-key-bindings.md",
            include_str!("../../../docs/user-guide/custom-key-bindings.md"),
        ),
        (
            "key-binding-basics.md",
            include_str!("../../../docs/user-guide/key-binding-basics.md"),
        ),
        (
            "key-binding-syntax.md",
            include_str!("../../../docs/user-guide/key-binding-syntax.md"),
        ),
        (
            "key-binding-advanced.md",
            include_str!("../../../docs/user-guide/key-binding-advanced.md"),
        ),
        (
            "key-binding-reference.md",
            include_str!("../../../docs/user-guide/key-binding-reference.md"),
        ),
        (
            "configuration.md",
            include_str!("../../../docs/user-guide/configuration.md"),
        ),
        (
            "terminals.md",
            include_str!("../../../docs/user-guide/terminals.md"),
        ),
        (
            "vim-preset.md",
            include_str!("../../../docs/user-guide/vim-preset.md"),
        ),
    ];
    let mut found = vec![(
        "docs/keymaps/runyte.yaml",
        include_str!("../../../docs/keymaps/runyte.yaml").to_owned(),
    )];
    for (chapter, text) in chapters {
        let mut block = None::<String>;
        for line in text.lines() {
            match &mut block {
                None if line.trim_start().starts_with("```yaml") => block = Some(String::new()),
                Some(source) if line.trim_start().starts_with("```") => {
                    found.push((chapter, std::mem::take(source)));
                    block = None;
                }
                Some(source) => {
                    source.push_str(line);
                    source.push('\n');
                }
                None => {}
            }
        }
    }
    found.retain(|(_, source)| {
        let Ok(document) = serde_yaml::from_str::<Value>(source) else {
            return false;
        };
        serde_yaml::from_str::<Config>(source).is_ok()
            && (document.get("modes").is_some()
                || document
                    .get("keys")
                    .and_then(|keys| keys.get("bind"))
                    .is_some())
            && rewrite::document(&document).is_ok()
    });
    found
}

#[test]
fn every_configuration_of_the_guide_in_tables_gives_the_same_keymap() {
    let configurations = guide_configurations();
    assert!(configurations.len() >= 40, "{}", configurations.len());
    // One fast-pane setting is enough here: the presets are proved with both.
    for (chapter, source) in configurations {
        let (old, new) = same_keymap_in(&source, &[false]);
        assert_eq!(old.len(), new.len(), "{chapter}: {source}");
    }
}

/// A mistake in `tables` is named by its path there; the same mistake in the
/// old format keeps its old message.
#[test]
fn a_mistake_in_tables_is_named_by_its_path_in_tables() {
    let restored = "mode graph rejected; Runyte preset restored: ";
    let cases: &[(&str, &[&str])] = &[
        // An unknown action, and a key that cannot be read.
        (
            "tables: {normal: {bind: {F9: no-such-action}}}",
            &["tables.normal.bind.F9: unknown command: no-such-action"],
        ),
        (
            "tables: {normal: {bind: {Ctrl-Nope: save}}}",
            &["tables.normal.bind.Ctrl-Nope: unknown key code \"Nope\""],
        ),
        (
            "keys: {preset: vim}\ntables: {vim-normal: {bind: {x: does-not-exist}}}",
            &["tables.vim-normal.bind.x: unknown command: does-not-exist"],
        ),
        (
            "tables: {mine: {inherits: normal, bind: {F9: {action: mode-enter, arg: nowhere}}}}",
            &["tables.mine.bind.F9: unknown editor mode \"nowhere\""],
        ),
        // A key and a longer sequence it begins.
        (
            "tables: {normal: {bind: {F9: save, F9 a: save}}}",
            &[
                "tables.normal.bind.F9: F9 is executable and prefixes F9 a in mode git-conflict-markdown",
                "tables.normal.bind.F9 a: F9 is executable and prefixes F9 a in mode git-conflict-markdown",
            ],
        ),
        // Keys that are no mapping.
        (
            "tables: {normal: {bind: [save]}}",
            &["tables.normal.bind: expected key mappings"],
        ),
        // Mode properties.
        (
            "tables: {mine: {inherits: missing}}",
            &[
                "mode graph rejected; Runyte preset restored: tables.mine.inherits names missing mode \"missing\"",
            ],
        ),
        (
            "keys: {preset: vim}\ntables: {vim-normal: {inherits: missing}}",
            &[
                "mode graph rejected; Vim preset restored: tables.vim-normal.inherits names missing mode \"missing\"",
            ],
        ),
        (
            "tables: {one: {inherits: two, bind: {F9: save}}, two: {inherits: one}}",
            &[
                "mode graph rejected; Runyte preset restored: mode inheritance cycle from \"one\" through \"one\"",
            ],
        ),
        (
            "tables: {normal: {display-name: ''}}",
            &[
                "mode graph rejected; Runyte preset restored: tables.normal.display-name must be 1 through 64 bytes without control characters",
            ],
        ),
        (
            "editor: {selecting_motions: false}\ntables: {normal: {motions: extend}}",
            &[
                "tables.normal.motions (extend) overrides the conflicting editor.selecting_motions shorthand (move)",
            ],
        ),
        // A key removed that nothing binds is no mistake, in either format.
        ("tables: {normal: {bind: {F12: null}}}", &[]),
        // The way out that `keys.preset: null` needs.
        (
            "keys: {preset: null}\ntables: {normal: {bind: {F9: save}}}",
            &[
                "preset: null rejected: no table has open-command-palette in normal; the built-in bindings were kept",
            ],
        ),
        // Old names of shared tables.
        (
            "tables: {modal-keys: {bind: {F9: save}}, mine: {inherits: insert-keys, use-bindings: [git-browser-keys]}}",
            &[
                "modal-keys was renamed to modal in 0.6; left out: tables.modal-keys (see \"Migrating to 0.6\" in the user guide)",
                "insert-keys was renamed to typing in 0.6; left out: tables.mine.inherits (see \"Migrating to 0.6\" in the user guide)",
                "git-browser-keys was renamed to git-lists in 0.6; left out: tables.mine.use-bindings (see \"Migrating to 0.6\" in the user guide)",
            ],
        ),
        // The shape of `tables` itself.
        (
            "tables: {'bad name': {}, 5: {}, ok: 7}",
            &[
                "tables.bad name: invalid mode name \"bad name\": expected 1 through 64 ASCII letters, digits, '-' or '_'",
                "tables: table names must be strings",
                "tables.ok: expected a mapping of mode properties and bind",
            ],
        ),
        (
            "tables: [1]",
            &["tables rejected: expected a mapping of table names"],
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(&errors(source), expected, "{source}");
    }
    let unknown_property = errors("tables: {normal: {colour: red}}");
    assert_eq!(unknown_property.len(), 1);
    assert!(
        unknown_property[0]
            .starts_with(&format!("{restored}tables.normal: unknown field `colour`")),
        "{unknown_property:?}"
    );
    // The old format says what it said.
    for (source, expected) in [
        (
            "keys: {bind: {normal: {F9: no-such-action}}}",
            "bind.normal.F9: unknown command: no-such-action",
        ),
        (
            "modes: {mine: {inherits: missing}}",
            "mode graph rejected; Runyte preset restored: modes.mine.inherits names missing mode \"missing\"",
        ),
        (
            "keys: {preset: null, bind: {normal: {F9: save}}}",
            "preset: null rejected: bind has no open-command-palette in normal; the built-in bindings were kept",
        ),
    ] {
        assert_eq!(errors(source), [expected], "{source}");
    }
}

#[test]
fn a_file_that_mixes_the_formats_keeps_its_tables() {
    let source = "tables: {normal: {bind: {F9: save}}}\nmodes: {normal: {display-name: X}}\nkeys: {bind: {normal: {F8: save}}}";
    assert_eq!(
        errors(source),
        [
            "modes and keys.bind left out: tables replaces modes and keys.bind, and a file has one or the other; move them into tables (see \"Migrating to 0.6\" in the user guide)"
        ]
    );
    let keymap = compiled(source, false).keymap;
    let graph = keymap.mode_graph().unwrap();
    let normal = graph.id("normal").unwrap();
    assert_ne!(graph.get(normal).unwrap().display_name(), "X");
    let runs = |keys: &str| match keymap
        .lookup_named(normal, &crate::keymap::KeySequence::parse(keys).unwrap())
    {
        crate::keymap::Lookup::Exact(binding) => Some(binding.target.name().to_owned()),
        _ => None,
    };
    assert_eq!(runs("F9").as_deref(), Some("save"));
    assert_eq!(runs("F8"), None);
    for (source, left_out) in [
        (
            "tables: {}\nmodes: {normal: {display-name: X}}",
            "modes left out: ",
        ),
        (
            "tables: {}\nkeys: {bind: {normal: {F8: save}}}",
            "keys.bind left out: ",
        ),
    ] {
        let errors = errors(source);
        assert!(
            errors.len() == 1 && errors[0].starts_with(left_out),
            "{errors:?}"
        );
    }
}

/// Input of any size costs a bounded amount of work, and is reported.
#[test]
fn too_many_tables_or_keys_are_rejected_whole() {
    let tables = format!(
        "tables:\n{}",
        (0..=super::MAX_TABLES)
            .map(|i| format!("  t{i}: {{}}\n"))
            .collect::<String>()
    );
    assert_eq!(errors(&tables), ["tables rejected: at most 256 tables"]);
    crate::keymap::actions::with_max_bindings(2, || {
        assert_eq!(
            errors("tables: {normal: {bind: {F7: save, F8: save, F9: save}}}"),
            ["bindings in tables rejected: at most 2 assignments and 256 modes"]
        );
        assert_eq!(
            errors("keys: {bind: {normal: {F7: save, F8: save, F9: save}}}"),
            ["bind rejected: at most 2 assignments and 256 modes"]
        );
    });
}

#[test]
fn a_list_table_cannot_become_an_editing_mode() {
    // `list` and `session-manager` are the built-in list tables. A person
    // binds keys in them; making one inherit an editing table is rejected by
    // what its keys could then do, and named by its path in `tables`.
    let errors = errors("tables: {list: {inherits: modal}}");
    assert!(!errors.is_empty());
    assert!(
        errors
            .iter()
            .all(|error| error.starts_with("tables.list rejected: buffer type ")),
        "{errors:?}"
    );
}

#[test]
fn a_bare_keys_section_becomes_a_whole_document() {
    let section: Value =
        serde_yaml::from_str("preset: vim\nbind: {vim-normal: {F6: yank}}\nleader: Ctrl-x\n")
            .unwrap();
    let document = rewrite::keys_section(&section).unwrap();
    let expected: Value = serde_yaml::from_str(
        "tables: {vim-normal: {bind: {F6: yank}}}\nkeys: {preset: vim, leader: Ctrl-x}\n",
    )
    .unwrap();
    assert_eq!(document, expected);
    // What the rewriter does not decide for a person.
    assert_eq!(
        rewrite::document(&serde_yaml::from_str("tables: {}\nmodes: {}").unwrap()),
        Err(rewrite::Refusal::HasTables)
    );
    assert_eq!(
        rewrite::document(&serde_yaml::from_str("modes: {a: 5}").unwrap()),
        Err(rewrite::Refusal::NotMapping("modes.a".into()))
    );
    assert_eq!(
        rewrite::document(&serde_yaml::from_str("keys: {bind: [1]}").unwrap()),
        Err(rewrite::Refusal::NotMapping("keys.bind".into()))
    );
}
