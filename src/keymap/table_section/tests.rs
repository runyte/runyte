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

/// `error`, from a document in `tables`, as the same document in the old
/// format words it.
fn old_spelling(error: &str) -> String {
    let mut error = error.to_owned();
    for (new, old) in [
        ("bindings in tables rejected; ", "keys.bind rejected; "),
        ("bindings in tables rejected: ", "bind rejected: "),
        ("no table has ", "bind has no "),
        (
            ": table names must be strings",
            ": bind mode names must be strings",
        ),
    ] {
        error = error.replace(new, old);
    }
    // `tables.NAME.bind…` names keys and `tables.NAME…` mode properties.
    static PATH: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"tables\.([A-Za-z0-9_-]+)(\.bind)?([.: ]|$)").unwrap()
    });
    PATH.replace_all(&error, |found: &regex::Captures| {
        let section = if found.get(2).is_some() {
            "bind"
        } else {
            "modes"
        };
        format!("{section}.{}{}", &found[1], &found[3])
    })
    .into_owned()
}

/// The errors of a document in the old format, without the lines that the
/// same document in `tables` has no need for: a rejected mode's keys are
/// part of the table already named as rejected.
fn without_dependent_keys(errors: &[String]) -> Vec<String> {
    errors
        .iter()
        .filter(|error| {
            !(error.starts_with("bind.")
                && error.contains(" rejected: mode \"")
                && error.ends_with("\" was left out"))
        })
        .cloned()
        .collect()
}

/// Asserts that `source`, in the old format, and its rewrite into `tables`
/// compile to the same keymap with both fast-pane settings, and to the same
/// errors once [`old_spelling`] names the tables as the old format does.
/// Returns the errors of each.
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
            without_dependent_keys(&old.errors),
            new.errors
                .iter()
                .map(|error| old_spelling(error))
                .collect::<Vec<_>>(),
            "{source}\n{rewritten}\n{:#?}",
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

/// The acceptance fixtures are written in `tables`, and load cleanly with
/// both fast-pane settings. Sub-step 2e proved them equal to their 0.5 form.
#[test]
fn the_acceptance_fixtures_are_written_in_tables() {
    for source in [
        include_str!("../../../tests/fixtures/keymap/vim-acceptance.yaml"),
        include_str!("../../../tests/fixtures/keymap/no-select-acceptance.yaml"),
    ] {
        let document: Value = serde_yaml::from_str(source).unwrap();
        assert!(document.get("tables").is_some() && document.get("modes").is_none());
        assert_eq!(
            rewrite::document(&document),
            Err(rewrite::Refusal::HasTables)
        );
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

/// Whether `source` is a configuration that the rewrite changes. Blocks that
/// are no configuration, or need no rewrite, are left out; blocks with
/// mistakes are kept, and both formats must find the same ones.
fn rewritable(source: &str) -> bool {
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
}

/// Every configuration in `text`, of those numbered `part` modulo `parts`,
/// gives the same keymap and errors in both formats, with one fast-pane
/// setting: the presets are proved with both. Returns how many there were.
#[track_caller]
fn check_chapter(chapter: &str, text: &str, part: usize, parts: usize) -> usize {
    let configurations = yaml_blocks(text)
        .into_iter()
        .filter(|source| rewritable(source))
        .enumerate()
        .filter(|(index, _)| index % parts == part)
        .map(|(_, source)| source)
        .collect::<Vec<_>>();
    for source in &configurations {
        let (old, new) = same_keymap_in(source, &[false]);
        assert_eq!(old.len(), new.len(), "{chapter}: {source}");
    }
    configurations.len()
}

/// One test per chapter, or per part of a long one, so that the test
/// threads share them.
macro_rules! chapter_tests {
    ($($test:ident: $chapter:literal, part $part:literal of $parts:literal, at least $least:literal;)*) => {$(
        #[test]
        fn $test() {
            let found = check_chapter(
                $chapter,
                include_str!(concat!("../../../docs/user-guide/", $chapter)),
                $part,
                $parts,
            );
            assert!(found >= $least, "{}: {found}", $chapter);
        }
    )*};
}

chapter_tests! {
    the_custom_key_bindings_chapter_reads_alike_in_tables: "custom-key-bindings.md", part 0 of 1, at least 1;
    the_key_binding_basics_read_alike_in_tables_1: "key-binding-basics.md", part 0 of 2, at least 7;
    the_key_binding_basics_read_alike_in_tables_2: "key-binding-basics.md", part 1 of 2, at least 7;
    the_key_binding_syntax_reads_alike_in_tables: "key-binding-syntax.md", part 0 of 1, at least 6;
    the_advanced_key_bindings_read_alike_in_tables_1: "key-binding-advanced.md", part 0 of 4, at least 5;
    the_advanced_key_bindings_read_alike_in_tables_2: "key-binding-advanced.md", part 1 of 4, at least 5;
    the_advanced_key_bindings_read_alike_in_tables_3: "key-binding-advanced.md", part 2 of 4, at least 5;
    the_advanced_key_bindings_read_alike_in_tables_4: "key-binding-advanced.md", part 3 of 4, at least 5;
    the_key_binding_reference_reads_alike_in_tables: "key-binding-reference.md", part 0 of 1, at least 3;
    the_terminals_chapter_reads_alike_in_tables: "terminals.md", part 0 of 1, at least 1;
}

/// Whether `document` writes its tables in `tables` alone.
fn in_tables_alone(document: &Value) -> bool {
    document.get("tables").is_some()
        && document.get("modes").is_none()
        && document
            .get("keys")
            .and_then(|keys| keys.get("bind"))
            .is_none()
}

/// The presets the editor embeds and the keymap the guide shows are written
/// in `tables`.
#[test]
fn the_presets_and_the_readable_keymap_are_written_in_tables() {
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
                "tables.5: table names must be strings",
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

/// Two mistakes only the old format can make. Sub-step 2g removes them with
/// it.
#[test]
fn the_old_format_reports_sections_that_are_no_mappings() {
    assert_eq!(
        errors("modes: oops"),
        ["mode graph rejected; Runyte preset restored: modes must be a mapping"]
    );
    assert_eq!(
        errors("keys: {bind: oops}"),
        ["bind rejected: expected named-mode mappings"]
    );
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

#[test]
fn the_keys_of_tables_stay_when_keys_is_no_mapping() {
    for keys in ["5", "[]", "text"] {
        let source = format!("keys: {keys}\ntables: {{normal: {{bind: {{F9: save}}}}}}\n");
        assert_eq!(
            errors(&source),
            ["keys section rejected: expected a mapping"],
            "{source}"
        );
        let keymap = compiled(&source, false).keymap;
        let graph = keymap.mode_graph().unwrap();
        let normal = graph.id("normal").unwrap();
        assert!(
            matches!(
                keymap.lookup_named(normal, &crate::keymap::KeySequence::parse("F9").unwrap()),
                crate::keymap::Lookup::Exact(binding) if binding.target.name() == "save"
            ),
            "{source}"
        );
    }
    // An empty `keys:` is nothing to report.
    assert!(errors("keys:\ntables: {normal: {bind: {F9: save}}}\n").is_empty());
}

#[test]
fn a_table_name_that_is_no_string_is_named_in_the_old_format_too() {
    let errors = errors("keys: {bind: {~: {F9: save}}}");
    assert!(
        errors.contains(&"bind: mode names must be strings".to_owned()),
        "{errors:?}"
    );
    let errors = super::super::configured::compile_configuration(
        &config("keys: {bind: {5: {F9: save}}}"),
        &keymap_for(false),
    )
    .errors;
    assert!(
        errors.contains(&"bind.5: mode names must be strings".to_owned()),
        "{errors:?}"
    );
}

/// A mode left out for its mistake takes its keys and the buffer types that
/// use it. In `tables` its keys are part of the table already named.
#[test]
fn a_rejected_table_is_named_once_with_its_keys() {
    let source = "modes: {mine: {inherits: help, after-each: [yank, insert-newline]}, other: {inherits: settings, display-name: OTHER}}\n\
        buffer-types: {help: mine, settings: other}\n\
        keys: {bind: {mine: {F7: move-right}, other: {F8: undo}}}\n";
    let (old, new) = same_keymap(source);
    assert!(old[0].starts_with("modes.mine rejected: "), "{old:?}");
    assert_eq!(
        old[1..],
        [
            "buffer-types.help rejected: mode \"mine\" was left out",
            "bind.mine rejected: mode \"mine\" was left out",
        ]
    );
    assert!(new[0].starts_with("tables.mine rejected: "), "{new:?}");
    assert_eq!(
        new[1..],
        ["buffer-types.help rejected: mode \"mine\" was left out"]
    );
}
