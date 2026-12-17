// SPDX-License-Identifier: MPL-2.0
//! `key-tables`: the split the compiler reads, the messages a `key-tables` document
//! gets, and the members removed in 0.6.
use super::{
    REMOVED_BIND, REMOVED_MODES, REMOVED_NAMESPACES, TAGGED_KEYS, normalised, normalised_document,
};
use crate::config::Config;
use crate::keymap::{
    configured::{CompiledKeymap, compile_configuration},
    keymap_for,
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

/// What key `keys` runs in table `table`, if anything.
fn runs(source: &str, table: &str, keys: &str) -> Option<String> {
    let keymap = compiled(source, false).keymap;
    let graph = keymap.mode_graph().unwrap();
    match keymap.lookup_named(
        graph.id(table)?,
        &crate::keymap::KeySequence::parse(keys).unwrap(),
    ) {
        crate::keymap::Lookup::Exact(binding) => Some(binding.target.name().to_owned()),
        _ => None,
    }
}

#[test]
fn a_table_splits_into_its_mode_properties_and_its_keys() {
    let (document, errors, removed) = normalised_document(
        serde_yaml::from_str(
            "keys: {preset: vim}\n\
             key-tables:\n  \
               both: {inherits: modal, display-name: BOTH, bind: {F9: save}}\n  \
               keys-only: {bind: {F8: save}}\n  \
               properties-only: {inherits: modal}\n  \
               empty: {}\n  \
               nothing:\n",
        )
        .unwrap(),
    );
    assert!(
        errors.is_empty() && removed.is_empty(),
        "{errors:?} {removed:?}"
    );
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
    // A preset's own `modes` and `keys.bind` are reported and taken out, and
    // what they hold is not read.
    let (document, errors, removed) = normalised_document(
        serde_yaml::from_str(
            "modes: {a: {}}\nkeys: {preset: vim, bind: {a: {F9: save}}}\nnamespaces: [{key: g}]",
        )
        .unwrap(),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(removed, [REMOVED_MODES, REMOVED_BIND, REMOVED_NAMESPACES]);
    assert_eq!(
        document,
        serde_yaml::from_str::<Value>("keys: {preset: vim}").unwrap()
    );
    // A YAML tag on `keys` leaves all of it out, reported once.
    let (document, errors, removed) = normalised_document(
        serde_yaml::from_str("keys: !t {preset: vim, bind: {a: {F9: save}}}\nkey-tables: {b: {}}")
            .unwrap(),
    );
    assert!(removed.is_empty(), "{removed:?}");
    assert_eq!(errors, [TAGGED_KEYS]);
    assert!(
        document.get("keys").is_none_or(Value::is_null),
        "{document:?}"
    );
}

#[test]
fn a_configuration_keeps_its_own_tables_when_it_is_normalised() {
    let original = config("key-tables: {text-normal: {display-name: NAV, bind: {F9: save}}}\n");
    let (normalised, errors) = normalised(&original);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(normalised.tables.is_none());
    assert_eq!(
        normalised.table_properties,
        Some(serde_yaml::from_str("text-normal: {display-name: NAV}").unwrap())
    );
    assert_eq!(
        normalised.keys,
        Some(serde_yaml::from_str("bind: {text-normal: {F9: save}}").unwrap())
    );
    // What is written back is what the person wrote.
    assert!(original.tables.is_some() && original.table_properties.is_none());
    let written = original.to_yaml().unwrap();
    assert!(
        written.contains("\nkey-tables:\n  text-normal:\n"),
        "{written}"
    );
    assert!(!written.contains("\nmodes:"), "{written}");
}

#[test]
fn keys_that_yaml_1_1_reads_as_booleans_stay_keys() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      y: yank\n      n: search-next\n      Y: yank\n      N: search-previous\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    for (key, action) in [
        ("y", "yank"),
        ("n", "search-next"),
        ("Y", "yank"),
        ("N", "search-previous"),
    ] {
        assert_eq!(
            runs(source, "text-normal", key).as_deref(),
            Some(action),
            "{key}"
        );
    }
}

/// The acceptance fixtures are written in `key-tables`, and load cleanly with
/// both fast-pane settings.
#[test]
fn the_acceptance_fixtures_are_written_in_tables() {
    for source in [
        include_str!("../../../tests/fixtures/keymap/vim-acceptance.yaml"),
        include_str!("../../../tests/fixtures/keymap/no-select-acceptance.yaml"),
    ] {
        let document: Value = serde_yaml::from_str(source).unwrap();
        assert!(document.get("key-tables").is_some() && document.get("modes").is_none());
        assert!(errors(source).is_empty(), "{:?}", errors(source));
    }
}

/// The YAML blocks of `text`, a chapter of the guide.
fn yaml_blocks(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut block = None::<String>;
    for line in text.lines() {
        match &mut block {
            None if line.trim_start().starts_with("```yaml") => block = Some(String::new()),
            Some(source) if line.trim_start().starts_with("```") => {
                found.push(std::mem::take(source));
                block = None;
            }
            Some(source) => {
                source.push_str(line);
                source.push('\n');
            }
            None => {}
        }
    }
    found
}

/// Whether `document` writes its tables in `key-tables` alone.
fn in_tables_alone(document: &Value) -> bool {
    document.get("key-tables").is_some()
        && document.get("modes").is_none()
        && document
            .get("keys")
            .and_then(|keys| keys.get("bind"))
            .is_none()
}

/// The presets the editor embeds, the keymap the guide shows and the
/// configurations in the guide are written in `key-tables`.
#[test]
fn the_presets_the_readable_keymap_and_the_guide_are_written_in_tables() {
    for (name, source) in [
        ("the Runyte preset", crate::keymap::presets::RUNYTE),
        ("the Vim-style preset", crate::keymap::presets::VIM),
        (
            "docs/keymaps/runyte.yaml",
            include_str!("../../../docs/keymaps/runyte.yaml"),
        ),
    ] {
        let document: Value = serde_yaml::from_str(source).unwrap();
        assert!(in_tables_alone(&document), "{name}");
    }
    // Every chapter of the guide and the example configuration, in their YAML
    // and in their prose. Only "Migrating to 0.5", and the parts of "Migrating
    // to 0.6" that move a 0.5 configuration, show the old format: `modes`,
    // `keys.bind`, `keys.leader`, `keys.window` and `keys.rebind`.
    static OLD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"`modes\.|\bmodes\.[a-z-]+\.|keys\.bind|bind table|under `modes`|`modes`|^modes:|^# modes:|^#   bind:|keys\.(leader|window|rebind|pointer)\b|`(leader|window|rebind)`|^#?\s*(leader|window|rebind):").unwrap()
    });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut pages = std::fs::read_dir(root.join("docs/user-guide"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .filter(|path| !path.ends_with("migrating-to-0.5.md"))
        .collect::<Vec<_>>();
    pages.push(root.join("config.example.yaml"));
    assert!(pages.len() > 25, "{pages:?}");
    let mut checked = 0;
    for page in pages {
        let name = page.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&page)
            .unwrap()
            .replace("\r\n", "\n");
        let mut moving = false;
        for line in text.lines() {
            if line.starts_with("### ") {
                moving = line == "### What your 0.5 file has"
                    || line == "### `modes` and `keys.bind` are now `key-tables`"
                    || line == "### `leader`, `window` and `rebind` are now variables"
                    || line == "### `keys.pointer` is now `pointer`";
            }
            // The pointer table of the desktop window's notice, which is no
            // window key.
            let pointer =
                name == "key-binding-reference.md" && line.contains("`input-overflow-dismiss`");
            assert!(moving || pointer || !OLD.is_match(line), "{name}: {line}");
        }
        for source in yaml_blocks(&text) {
            let Ok(Value::Mapping(document)) = serde_yaml::from_str::<Value>(&source) else {
                continue;
            };
            if source.starts_with("# 0.5") {
                continue;
            }
            let document = Value::Mapping(document);
            if document.get("key-tables").is_some() {
                checked += 1;
            }
            assert!(
                document.get("modes").is_none()
                    && ["bind", "leader", "window", "rebind"].iter().all(|member| {
                        document
                            .get("keys")
                            .and_then(|keys| keys.get(member))
                            .is_none()
                    }),
                "{name}: {source}"
            );
        }
    }
    assert!(checked > 40, "only {checked} configurations in tables");
}

/// A mistake in `key-tables` is named by its path there.
#[test]
fn a_mistake_in_tables_is_named_by_its_path_in_tables() {
    let restored = "table properties rejected; Runyte preset restored: ";
    let cases: &[(&str, &[&str])] = &[
        // An unknown action, and a key that cannot be read.
        (
            "key-tables: {text-normal: {bind: {F9: no-such-action}}}",
            &["key-tables.text-normal.bind.F9: unknown command: no-such-action"],
        ),
        (
            "key-tables: {text-normal: {bind: {Ctrl-Nope: save}}}",
            &["key-tables.text-normal.bind.Ctrl-Nope: unknown key code \"Nope\""],
        ),
        (
            "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {x: does-not-exist}}}",
            &["key-tables.vim-normal.bind.x: unknown command: does-not-exist"],
        ),
        (
            "key-tables: {mine: {inherits: text-normal, bind: {F9: {action: mode-enter, arg: nowhere}}}}",
            &["key-tables.mine.bind.F9: unknown editor mode \"nowhere\""],
        ),
        // A key and a longer sequence it begins.
        (
            "key-tables: {text-normal: {bind: {F9: save, F9 a: save}}}",
            &[
                "key-tables.text-normal.bind.F9: F9 is executable and prefixes F9 a in table text-normal",
                "key-tables.text-normal.bind.F9 a: F9 is executable and prefixes F9 a in table text-normal",
            ],
        ),
        // Keys that are no mapping.
        (
            "key-tables: {text-normal: {bind: [save]}}",
            &["key-tables.text-normal.bind: expected key mappings"],
        ),
        // Mode properties.
        (
            "key-tables: {mine: {inherits: missing}}",
            &[
                "table properties rejected; Runyte preset restored: key-tables.mine.inherits names missing table \"missing\"",
            ],
        ),
        (
            "keys: {preset: vim}\nkey-tables: {vim-normal: {inherits: missing}}",
            &[
                "table properties rejected; Vim preset restored: key-tables.vim-normal.inherits names missing table \"missing\"",
            ],
        ),
        (
            "key-tables: {one: {inherits: two, bind: {F9: save}}, two: {inherits: one}}",
            &[
                "table properties rejected; Runyte preset restored: inheritance cycle from table \"one\" through \"two\"",
            ],
        ),
        // Every mistake in the tables' properties, check by check and in
        // the order of table names, whatever the order of lines.
        (
            "key-tables: {zeta: {inherits: missing}, text-normal: {display-name: ''}, alpha: {use-bindings: [gone]}, beta: {inherits: gamma}, gamma: {inherits: beta}}",
            &[
                "table properties rejected; Runyte preset restored: key-tables.text-normal.display-name must be 1 through 64 bytes, with a visible character and no control or invisible format characters; key-tables.zeta.inherits names missing table \"missing\"; key-tables.alpha.use-bindings names missing table \"gone\"; inheritance cycle from table \"beta\" through \"gamma\"",
            ],
        ),
        (
            "key-tables: {gamma: {inherits: beta}, alpha: {use-bindings: [gone]}, beta: {inherits: gamma}, text-normal: {display-name: ''}, zeta: {inherits: missing}}",
            &[
                "table properties rejected; Runyte preset restored: key-tables.text-normal.display-name must be 1 through 64 bytes, with a visible character and no control or invisible format characters; key-tables.zeta.inherits names missing table \"missing\"; key-tables.alpha.use-bindings names missing table \"gone\"; inheritance cycle from table \"beta\" through \"gamma\"",
            ],
        ),
        (
            "key-tables: {text-normal: {display-name: ''}}",
            &[
                "table properties rejected; Runyte preset restored: key-tables.text-normal.display-name must be 1 through 64 bytes, with a visible character and no control or invisible format characters",
            ],
        ),
        (
            "editor: {selecting_motions: false}\nkey-tables: {text-normal: {motions: extend}}",
            &[
                "key-tables.text-normal.motions (extend) overrides the conflicting editor.selecting_motions shorthand (move)",
            ],
        ),
        // A key removed that nothing binds is no mistake.
        ("key-tables: {text-normal: {bind: {F12: null}}}", &[]),
        // The way out that `keys.preset: null` needs.
        (
            "keys: {preset: null}\nkey-tables: {text-normal: {bind: {F9: save}}}",
            &[
                "preset: null rejected: no table has open-command-palette in normal, mode-enter normal in select, mode-enter normal in insert, mode-enter normal in replace, mode-enter normal in terminal-insert; the built-in bindings were kept; to leave every mode, add key-tables.text-normal.bind: {':': open-command-palette}; key-tables.text-select.bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}; key-tables.text-insert.bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}; key-tables.text-replace.bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}; key-tables.terminal-typing.bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}",
            ],
        ),
        // Old names of shared tables.
        (
            "key-tables: {modal-keys: {bind: {F9: save}}, mine: {inherits: insert-keys, use-bindings: [git-browser-keys]}}",
            &[
                "modal-keys was renamed to modal in 0.6; left out: key-tables.modal-keys (see \"Migrating to 0.6\" in the user guide)",
                "insert-keys was renamed to typing, or text-typing for its text editing keys, in 0.6; left out: key-tables.mine.inherits (see \"Migrating to 0.6\" in the user guide)",
                "git-browser-keys was renamed to git-lists in 0.6; left out: key-tables.mine.use-bindings (see \"Migrating to 0.6\" in the user guide)",
            ],
        ),
        // The shape of `key-tables` itself.
        (
            "key-tables: {'bad name': {}, 5: {}, ok: 7}",
            &[
                "key-tables.bad name: invalid table name \"bad name\": expected 1 through 64 ASCII letters, digits, '-' or '_'",
                "key-tables.5: table names must be strings",
                "key-tables.ok: expected a mapping of table properties and bind",
            ],
        ),
        (
            "key-tables: [1]",
            &["key-tables rejected: expected a mapping of table names"],
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(&errors(source), expected, "{source}");
    }
    let unknown_property = errors("key-tables: {text-normal: {colour: red}}");
    assert_eq!(unknown_property.len(), 1);
    assert!(
        unknown_property[0].starts_with(&format!(
            "{restored}key-tables.text-normal: unknown field `colour`"
        )),
        "{unknown_property:?}"
    );
}

/// `modes`, `namespaces` and `keys.bind` were removed in 0.6. Each is
/// reported once, what it holds is not read, and the rest of the file loads.
#[test]
fn each_removed_member_is_reported_once_and_not_read() {
    let source = "modes: {normal: {display-name: X}}";
    assert_eq!(errors(source), [REMOVED_MODES]);
    let keymap = compiled(source, false).keymap;
    let graph = keymap.mode_graph().unwrap();
    assert_eq!(
        graph
            .get(graph.id("text-normal").unwrap())
            .unwrap()
            .display_name(),
        "NOR"
    );
    let source = "keys: {bind: {normal: {F8: save}}}";
    assert_eq!(errors(source), [REMOVED_BIND]);
    assert_eq!(runs(source, "text-normal", "F8"), None);
    // The section the Runyte preset had in 0.5; the titles stay the preset's.
    let source =
        "namespaces: [{scope: global, modes: [normal, select], key: g, description: Elsewhere}]";
    assert_eq!(errors(source), [REMOVED_NAMESPACES]);
    let keymap = compiled(source, false).keymap;
    assert_eq!(
        keymap.menu_title(
            crate::command::Mode::Normal,
            crate::keymap::BindingScope::Global,
            None,
            &crate::keymap::KeySequence::parse("g").unwrap()
        ),
        Some("Goto")
    );
    // Beside `key-tables` and every other member that still applies.
    let source = "keys: {variables: {Leader: Ctrl-x}, macros: {hi: ihi}, bind: {normal: {F8: save}}}\n\
                  modes: {normal: {display-name: X}}\n\
                  key-tables: {text-normal: {bind: {F9: save, F7: {macro: hi}}}, mine: {inherits: help-normal}}\n\
                  buffer-types: {help: mine}\n";
    assert_eq!(errors(source), [REMOVED_MODES, REMOVED_BIND]);
    assert_eq!(runs(source, "text-normal", "F9").as_deref(), Some("save"));
    assert!(runs(source, "text-normal", "F7").is_some());
    assert_eq!(runs(source, "text-normal", "F8"), None);
    let keymap = compiled(source, false).keymap;
    assert_eq!(
        keymap.variables().single_key("Leader").unwrap().to_string(),
        "Ctrl-x"
    );
    let graph = keymap.mode_graph().unwrap();
    assert_eq!(
        graph
            .starting_mode("help")
            .map(|id| graph.get(id).unwrap().name()),
        Some("mine")
    );
    // With the Vim preset.
    let source = "keys: {preset: vim, bind: {vim-normal: {F8: save}}}\nmodes: {vim-normal: {display-name: X}}\nkey-tables: {vim-normal: {bind: {F9: save}}}";
    assert_eq!(errors(source), [REMOVED_MODES, REMOVED_BIND]);
    assert_eq!(runs(source, "vim-normal", "F9").as_deref(), Some("save"));
    assert_eq!(runs(source, "vim-normal", "F8"), None);
    assert_eq!(
        runs(source, "vim-normal", "x").as_deref(),
        Some("cut-characters")
    );
}

/// What a removed member holds is not looked at: any amount of it, however
/// deep or wrong, costs no more than its presence, and is reported the same.
#[test]
fn what_a_removed_member_holds_is_never_read() {
    let deep = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
    let wide = (0..20_000)
        .map(|i| format!("t{i}: {{inherits: t{}, F{i}: [{{if: x}}]}}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    for content in [deep(100), format!("{{{wide}}}"), "7".into(), "~".into()] {
        let source =
            format!("modes: {content}\nkeys: {{bind: {content}}}\nnamespaces: {content}\n");
        assert_eq!(
            errors(&source),
            [REMOVED_MODES, REMOVED_BIND, REMOVED_NAMESPACES],
            "{}",
            &source[..40]
        );
    }
    // Behind a YAML tag, which `Value::get` reads through, nothing is read:
    // the tag is reported once, and the keys of `keys.bind` add no table.
    let starts_help = |source: &str| {
        let keymap = compiled(source, false).keymap;
        let graph = keymap.mode_graph().unwrap();
        assert!(graph.id("mine").is_none(), "{source}");
        graph
            .starting_mode("help")
            .map(|id| graph.get(id).unwrap().name().to_owned())
    };
    let source = "keys: !t {bind: {mine: {F8: save}}}\nbuffer-types: {help: mine}\n";
    // The buffer type then names a table that the tagged section held.
    assert_eq!(errors(source)[0], TAGGED_KEYS);
    assert!(!errors(source).iter().any(|error| error == REMOVED_BIND));
    assert_eq!(starts_help(source).as_deref(), Some("help-normal"));
    assert_eq!(
        errors("modes: !t {normal: {display-name: X}}"),
        [REMOVED_MODES]
    );
    // A tagged `key-tables`, or a tagged table, is reported, and nothing of it
    // is read either.
    for source in [
        "key-tables: !t {mine: {bind: {F8: save}}}\nbuffer-types: {help: mine}\n",
        "key-tables: {mine: !t {bind: {F8: save}}}\nbuffer-types: {help: mine}\n",
    ] {
        assert!(!errors(source).is_empty(), "{source}");
        assert_eq!(
            starts_help(source).as_deref(),
            Some("help-normal"),
            "{source}"
        );
    }
}

/// Input of any size costs a bounded amount of work, and is reported.
#[test]
fn too_many_tables_or_keys_are_rejected_whole() {
    let tables = format!(
        "key-tables:\n{}",
        (0..=super::MAX_TABLES)
            .map(|i| format!("  t{i}: {{}}\n"))
            .collect::<String>()
    );
    assert_eq!(errors(&tables), ["key-tables rejected: at most 256 tables"]);
    crate::keymap::actions::with_max_bindings(2, || {
        assert_eq!(
            errors("key-tables: {text-normal: {bind: {F7: save, F8: save, F9: save}}}"),
            ["bindings in key-tables rejected: at most 2 keys and 256 tables"]
        );
    });
}

#[test]
fn a_list_table_cannot_become_an_editing_mode() {
    // `list` and `session-manager` are the built-in list tables. A person
    // binds keys in them; making one inherit an editing table is rejected by
    // what its keys could then do, and named by its path in `key-tables`.
    let errors = errors("key-tables: {list: {inherits: modal}}");
    assert!(!errors.is_empty());
    assert!(
        errors
            .iter()
            .all(|error| error.starts_with("key-tables.list rejected: buffer type ")),
        "{errors:?}"
    );
}

#[test]
fn the_keys_of_tables_stay_when_keys_is_no_mapping() {
    for keys in ["5", "[]", "text"] {
        let source = format!("keys: {keys}\nkey-tables: {{text-normal: {{bind: {{F9: save}}}}}}\n");
        assert_eq!(
            errors(&source),
            ["keys section rejected: expected a mapping"],
            "{source}"
        );
        let keymap = compiled(&source, false).keymap;
        let graph = keymap.mode_graph().unwrap();
        let normal = graph.id("text-normal").unwrap();
        assert!(
            matches!(
                keymap.lookup_named(normal, &crate::keymap::KeySequence::parse("F9").unwrap()),
                crate::keymap::Lookup::Exact(binding) if binding.target.name() == "save"
            ),
            "{source}"
        );
    }
    // An empty `keys:` is nothing to report.
    assert!(errors("keys:\nkey-tables: {text-normal: {bind: {F9: save}}}\n").is_empty());
}

/// A table left out for its mistake takes its keys and the buffer types that
/// use it, and is named once.
#[test]
fn a_rejected_table_is_named_once_with_its_keys() {
    let source = "key-tables:\n  \
           mine: {inherits: help-normal, after-each: [yank, insert-newline], bind: {F7: move-right}}\n  \
           other: {inherits: settings-normal, display-name: OTHER, bind: {F8: undo}}\n\
         buffer-types: {help: mine, settings: other}\n";
    let errors = compiled(source, false).errors;
    assert!(
        errors[0].starts_with("key-tables.mine rejected: "),
        "{errors:?}"
    );
    assert_eq!(
        errors[1..],
        ["buffer-types.help rejected: table \"mine\" was left out"]
    );
    // The other table still works, with its keys and its buffer type.
    assert_eq!(runs(source, "other", "F8").as_deref(), Some("undo"));
    assert_eq!(runs(source, "mine", "F7"), None);
    let keymap = compiled(source, false).keymap;
    let graph = keymap.mode_graph().unwrap();
    assert_eq!(
        graph
            .starting_mode("settings")
            .map(|id| graph.get(id).unwrap().display_name()),
        Some("OTHER")
    );
}

/// A key that enters a role the person's buffer type writes `null` is the
/// buffer type's mistake: the buffer type is left out, and a table of the
/// person's that has such a key, here `R` through `modal`, is kept.
#[test]
fn a_null_role_blames_the_buffer_type_and_keeps_the_table() {
    let config: crate::config::Config = serde_yaml::from_str(
        "buffer-types: {text: {normal: text-normal, select: text-select, insert: text-insert, replace: null}}\nkey-tables:\n  scrolling: {inherits: modal, bind: {j: move-down}}\n  text-normal: {bind: {F5: {action: mode-enter, arg: scrolling}}}\n",
    )
    .unwrap();
    let compiled = crate::keymap::configured::compile_configuration(
        &config,
        &crate::keymap::keymap_for(false),
    );
    assert!(!compiled.errors.is_empty());
    assert!(
        compiled
            .errors
            .iter()
            .all(|error| error.starts_with("buffer-types.text rejected: ")),
        "{:?}",
        compiled.errors
    );
    let sequence = crate::keymap::KeySequence::parse("F5").unwrap();
    assert!(matches!(
        compiled
            .keymap
            .lookup(crate::command::Mode::Normal, &sequence),
        crate::keymap::Lookup::Exact(_)
    ));
}

/// A conflict met in several modes of one table is listed once.
#[test]
fn a_moved_leader_lists_each_conflict_once() {
    let config: crate::config::Config =
        serde_yaml::from_str("keys: {variables: {Leader: Ctrl-n}}").unwrap();
    let compiled = crate::keymap::configured::compile_configuration(
        &config,
        &crate::keymap::keymap_for(false),
    );
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    let error = &compiled.errors[0];
    // The directory tree's `Ctrl-n r` is one conflict, named by its table.
    assert_eq!(
        error
            .matches("Ctrl-n is executable and prefixes Ctrl-n r in ")
            .count(),
        1,
        "{error}"
    );
    assert!(
        error.contains("Ctrl-n is executable and prefixes Ctrl-n r in table directory-tree-normal"),
        "{error}"
    );
    // No mode or buffer type is spelled as the code names it.
    assert!(
        !error.contains("DirectoryTree") && !error.contains(" NOR "),
        "{error}"
    );
}
