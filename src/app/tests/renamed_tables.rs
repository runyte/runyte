// SPDX-License-Identifier: MPL-2.0
//! The tables renamed in 0.6, the shared ones and the modes now named after
//! their buffer type and role: a configuration that still names one has that
//! part left out, and each old name is reported once with its new name.
use super::own_presets::{Directory, runs};
use crate::config::Config;
use crate::keymap::{Keymap, configured::compile_configuration, keymap_for};
use std::sync::Arc;

/// The keymap and errors of `source`, which both fast-pane variants share.
fn compiled(config: &Config) -> (Arc<Keymap>, Vec<String>) {
    let [plain, fast] = [false, true].map(|fast| compile_configuration(config, &keymap_for(fast)));
    assert_eq!(plain.errors, fast.errors);
    (plain.keymap, plain.errors)
}

fn configuration(source: &str) -> Config {
    serde_yaml::from_str(source).unwrap()
}

fn message(old: &str, new: &str, places: &str) -> String {
    format!(
        "{old} was renamed to {new} in 0.6; left out: {places} (see \"Migrating to 0.6\" in the user guide)"
    )
}

#[test]
fn a_table_with_an_old_name_is_left_out_and_reported_with_the_new_one() {
    let (keymap, errors) = compiled(&configuration(
        "tables: {modal-keys: {bind: {F6: undo}}, text-normal: {bind: {F7: redo}}}",
    ));
    assert_eq!(
        errors,
        [message("modal-keys", "modal", "tables.modal-keys")]
    );
    assert_eq!(runs(&keymap, "text-normal", "F6"), None);
    assert_eq!(runs(&keymap, "text-normal", "F7").as_deref(), Some("redo"));

    // The new name is the table the old one was.
    let (keymap, errors) = compiled(&configuration("tables: {modal: {bind: {F6: undo}}}"));
    assert!(errors.is_empty(), "{errors:?}");
    for mode in ["text-normal", "directory-normal", "git-log-normal"] {
        assert_eq!(runs(&keymap, mode, "F6").as_deref(), Some("undo"), "{mode}");
    }
}

#[test]
fn each_old_name_is_reported_once_with_every_place_that_names_it() {
    let config = configuration(
        "tables:\n  insert-keys: {display-name: TYPE, bind: {F6: undo}}\n  scrolling: {inherits: modal-keys, use-bindings: [insert-keys, common], bind: {F7: redo}}\n  text-normal: {use-bindings: [git-browser-keys]}\n",
    );
    let (keymap, errors) = compiled(&config);
    assert_eq!(
        errors,
        [
            message("modal-keys", "modal", "tables.scrolling.inherits"),
            message(
                "insert-keys",
                "typing",
                "tables.insert-keys, tables.scrolling.use-bindings"
            ),
            message(
                "git-browser-keys",
                "git-lists",
                "tables.text-normal.use-bindings"
            ),
        ]
    );
    // What the configuration has besides loads as it would without them.
    assert_eq!(runs(&keymap, "scrolling", "F7").as_deref(), Some("redo"));
    assert_eq!(runs(&keymap, "text-insert", "F6"), None);
    let graph = keymap.mode_graph().unwrap();
    assert_eq!(
        graph
            .get(graph.id("typing").unwrap())
            .unwrap()
            .display_name(),
        "typing"
    );
}

#[test]
fn the_vim_presets_old_visual_table_is_reported_with_its_new_name() {
    let (keymap, errors) = compiled(&configuration(
        "keys: {preset: vim}\ntables: {git-browser-visual: {bind: {F6: undo}}, git-lists-visual: {bind: {F7: redo}}}",
    ));
    assert_eq!(
        errors,
        [message(
            "git-browser-visual",
            "git-lists-visual",
            "tables.git-browser-visual"
        )]
    );
    assert_eq!(runs(&keymap, "git-log-select", "F6"), None);
    assert_eq!(
        runs(&keymap, "git-log-select", "F7").as_deref(),
        Some("redo")
    );
}

#[test]
fn a_preset_of_your_own_that_names_an_old_table_is_reported_with_its_file() {
    let directory = Directory::new(
        "keys: {preset: mine}\ntables: {text-normal: {bind: {F8: yank}}}\n",
        &[(
            "mine",
            "tables: {modal-keys: {bind: {F6: undo}}, text-normal: {bind: {F7: redo}}}\n",
        )],
    );
    let (keymap, errors) = compiled(&directory.config());
    assert_eq!(
        errors,
        [format!(
            "presets.d/mine.yaml: {}",
            message("modal-keys", "modal", "tables.modal-keys")
        )]
    );
    assert_eq!(runs(&keymap, "text-normal", "F6"), None);
    assert_eq!(runs(&keymap, "text-normal", "F7").as_deref(), Some("redo"));
    assert_eq!(runs(&keymap, "text-normal", "F8").as_deref(), Some("yank"));
}

#[test]
fn an_old_name_in_another_place_is_an_unknown_mode_with_the_new_name() {
    for (source, expected) in [
        (
            "buffer-types: {directory: {normal: modal-keys}}",
            "table properties rejected; Runyte preset restored: buffer-types.directory.normal names missing table \"modal-keys\"; modal-keys was renamed to modal in 0.6",
        ),
        (
            "tables: {text-normal: {bind: {F6: {action: mode-enter, arg: insert-keys}}}}",
            "tables.text-normal.bind.F6: unknown editor mode \"insert-keys\"; insert-keys was renamed to typing in 0.6",
        ),
        (
            "tables: {text-normal: {bind: {F6: [{if: {mode: git-browser-keys}, then: [undo], else: [redo]}]}}}",
            "tables.text-normal.bind.F6: unknown editor mode condition \"git-browser-keys\"; git-browser-keys was renamed to git-lists in 0.6",
        ),
    ] {
        let (_, errors) = compiled(&configuration(source));
        assert_eq!(errors, [expected], "{source}");
    }
    // A preset file's message gets the new name after its file name.
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "tables: {text-normal: {bind: {F6: {action: mode-enter, arg: modal-keys}}}}\n",
        )],
    );
    let (_, errors) = compiled(&directory.config());
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("presets.d/mine.yaml: ")
            && errors[0].ends_with("; modal-keys was renamed to modal in 0.6"),
        "{errors:?}"
    );
}

/// The modes renamed after their buffer type and role are reported as the
/// shared tables are. A table under an old name is no new table of the
/// person's own: it is left out, and so is an `inherits` that names one.
#[test]
fn a_mode_under_its_old_name_is_left_out_and_reported_once() {
    let (keymap, errors) = compiled(&configuration(
        "tables:\n  normal: {bind: {F6: undo}}\n  directory: {bind: {F7: undo}}\n  mine: {inherits: normal, bind: {F8: redo}}\n  text-normal: {bind: {F9: yank}}\n",
    ));
    assert_eq!(
        errors,
        [
            message(
                "normal",
                "text-normal",
                "tables.normal, tables.mine.inherits"
            ),
            message("directory", "directory-normal", "tables.directory"),
        ]
    );
    let graph = keymap.mode_graph().unwrap();
    assert!(graph.id("normal").is_none() && graph.id("directory").is_none());
    assert_eq!(runs(&keymap, "text-normal", "F6"), None);
    assert_eq!(runs(&keymap, "text-normal", "F9").as_deref(), Some("yank"));
    assert_eq!(runs(&keymap, "directory-normal", "F7"), None);
    // `mine` stays, without the parent it named.
    let mine = graph.id("mine").unwrap();
    assert_eq!(graph.get(mine).unwrap().parent(), None);
    assert_eq!(runs(&keymap, "mine", "F8").as_deref(), Some("redo"));
}

/// A role keyword is a role wherever a role can be written, and an old name
/// that only a table had is an unknown table with its new name.
#[test]
fn a_role_is_still_a_role_and_an_old_mode_elsewhere_is_unknown() {
    for source in [
        "tables: {text-normal: {bind: {F6: {action: mode-enter, arg: normal}}}}",
        "tables: {text-normal: {bind: {F6: [{if: {mode: select}, then: [undo], else: [redo]}]}}}",
        "tables: {text-normal: {bind: {F6: [{if: {buffer-type: directory}, then: [undo], else: [redo]}]}}}",
        "buffer-types: {directory: {normal: directory-normal, select: directory-select, insert: text-insert, replace: text-replace}}",
    ] {
        let (_, errors) = compiled(&configuration(source));
        assert_eq!(errors, [""; 0], "{source}");
    }
    for (source, expected) in [
        (
            "tables: {text-normal: {bind: {F6: {action: mode-enter, arg: directory}}}}",
            "tables.text-normal.bind.F6: unknown editor mode \"directory\"; directory was renamed to directory-normal in 0.6",
        ),
        (
            "tables: {text-normal: {bind: {F6: [{if: {mode: markdown}, then: [undo], else: [redo]}]}}}",
            "tables.text-normal.bind.F6: unknown editor mode condition \"markdown\"; markdown was renamed to markdown-normal in 0.6",
        ),
        (
            "buffer-types: {text: {normal: normal, select: text-select, insert: text-insert, replace: text-replace}}",
            "table properties rejected; Runyte preset restored: buffer-types.text.normal names missing table \"normal\"; normal was renamed to text-normal in 0.6",
        ),
    ] {
        let (_, errors) = compiled(&configuration(source));
        assert_eq!(errors, [expected], "{source}");
    }
    // A message that quotes a role or a buffer type gets no new name.
    let (_, errors) = compiled(&configuration(
        "buffer-types: {text: {normal: text-normal}}",
    ));
    assert!(
        errors.iter().any(|error| error.contains("role \"insert\"")),
        "{errors:?}"
    );
    assert!(
        errors.iter().all(|error| !error.contains("was renamed")),
        "{errors:?}"
    );
}

/// No production code, preset, guide chapter or example names an old table
/// where a table is named. The old names are still role keywords and buffer
/// type names, so only table positions are checked. The deliberate exceptions
/// are `renamed.rs`, which lists them, these tests, and the parts of the
/// migration pages that show a configuration before 0.6.
#[test]
fn nothing_names_an_old_table_where_a_table_is_named() {
    use serde_yaml::Value;
    let old = |name: &str| {
        crate::keymap::renamed::RENAMED
            .iter()
            .any(|(old, _)| *old == name)
    };
    // An old name that is not also a role keyword.
    let only_a_table =
        |name: &str| old(name) && crate::keymap::mode_graph::EditingRole::named(name).is_none();
    fn program(value: &Value, found: &mut Vec<String>, only_a_table: &dyn Fn(&str) -> bool) {
        match value {
            Value::Mapping(mapping) => {
                if mapping.get("action").and_then(Value::as_str) == Some("mode-enter")
                    && let Some(arg) = mapping.get("arg").and_then(Value::as_str)
                    && only_a_table(arg)
                {
                    found.push(format!("mode-enter {arg}"));
                }
                if mapping.len() == 1
                    && let Some(mode) = mapping.get("mode").and_then(Value::as_str)
                    && only_a_table(mode)
                {
                    found.push(format!("if mode {mode}"));
                }
                for value in mapping.values() {
                    program(value, found, only_a_table);
                }
            }
            Value::Sequence(values) => {
                for value in values {
                    program(value, found, only_a_table);
                }
            }
            _ => {}
        }
    }
    let names = |document: &Value| -> Vec<String> {
        let mut found = Vec::new();
        let tables = [
            document.get("tables"),
            document
                .get("fast-pane")
                .and_then(|fast| fast.get("tables")),
        ];
        for (name, table) in tables
            .into_iter()
            .flatten()
            .filter_map(Value::as_mapping)
            .flatten()
        {
            let name = name.as_str().unwrap_or_default();
            if old(name) {
                found.push(format!("tables.{name}"));
            }
            if let Some(parent) = table.get("inherits").and_then(Value::as_str)
                && old(parent)
            {
                found.push(format!("tables.{name}.inherits: {parent}"));
            }
            for import in table
                .get("use-bindings")
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if old(import) {
                    found.push(format!("tables.{name}.use-bindings: {import}"));
                }
            }
            for member in ["bind", "after-each"] {
                if let Some(value) = table.get(member) {
                    program(value, &mut found, &only_a_table);
                }
            }
        }
        for (kind, modes) in document
            .get("buffer-types")
            .and_then(Value::as_mapping)
            .into_iter()
            .flatten()
        {
            let modes = match modes {
                Value::Mapping(roles) => roles.values().collect(),
                mode => vec![mode],
            };
            for mode in modes.into_iter().filter_map(Value::as_str) {
                if old(mode) {
                    found.push(format!(
                        "buffer-types.{}: {mode}",
                        kind.as_str().unwrap_or_default()
                    ));
                }
            }
        }
        found
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read =
        |path: &std::path::Path| std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");

    // The presets, the readable keymap and the example configuration, whose
    // tables are a commented-out block.
    let example = read(&root.join("config.example.yaml"))
        .lines()
        .skip_while(|line| *line != "# tables:")
        .take_while(|line| *line == "# tables:" || line.starts_with("#   "))
        .map(|line| &line[2..])
        .collect::<Vec<_>>()
        .join("\n");
    assert!(example.lines().count() > 5, "{example}");
    for (name, source) in [
        (
            "the Runyte preset",
            crate::keymap::presets::RUNYTE.to_owned(),
        ),
        (
            "the Vim-style preset",
            crate::keymap::presets::VIM.to_owned(),
        ),
        (
            "docs/keymaps/runyte.yaml",
            read(&root.join("docs/keymaps/runyte.yaml")),
        ),
        ("config.example.yaml", example),
    ] {
        let document: Value = serde_yaml::from_str(&source).unwrap();
        assert_eq!(names(&document), [""; 0], "{name}");
    }

    // The guide: its YAML, and where its prose names a table.
    static PROSE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let names = crate::keymap::renamed::RENAMED
            .iter()
            .map(|(old, _)| regex::escape(old))
            .collect::<Vec<_>>()
            .join("|");
        regex::Regex::new(&format!(
            r"(?:tables\.|inherits: |use-bindings: \[)({names})(?:[^\w-]|$)"
        ))
        .unwrap()
    });
    let pages = std::fs::read_dir(root.join("docs/user-guide"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .filter(|path| !path.ends_with("migrating-to-0.5.md"))
        .map(|path| {
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                read(&path),
            )
        })
        .collect::<Vec<_>>();
    assert!(pages.len() > 25);
    let mut checked = 0;
    for (name, text) in &pages {
        // The sections of "Migrating to 0.6" that list the old names.
        let mut renaming = false;
        let mut block: Option<String> = None;
        for line in text.lines() {
            if line.starts_with("### ") {
                renaming = name == "migrating-to-0.6.md"
                    && [
                        "### Shared tables have new names",
                        "### Modes are named after their buffer type and role",
                    ]
                    .contains(&line);
            }
            match &mut block {
                None if line.trim_start().starts_with("```yaml") => block = Some(String::new()),
                None => assert!(renaming || !PROSE.is_match(line), "{name}: {line}"),
                Some(source) if line.trim_start().starts_with("```") => {
                    let indent = line.len() - line.trim_start().len();
                    let source = source
                        .lines()
                        .map(|line| line.get(indent..).unwrap_or(line.trim_start()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    block = None;
                    if source.starts_with("# 0.5") || (renaming && source.starts_with("# Before")) {
                        continue;
                    }
                    let Ok(document) = serde_yaml::from_str::<Value>(&source) else {
                        continue;
                    };
                    checked += 1;
                    assert_eq!(names(&document), [""; 0], "{name}: {source}");
                }
                Some(source) => {
                    source.push_str(line);
                    source.push('\n');
                }
            }
        }
    }
    assert!(checked > 60, "only {checked} YAML blocks");

    // Production code, without its tests.
    static CODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        let names = |only_tables: bool| {
            crate::keymap::renamed::RENAMED
                .iter()
                .filter(|(old, _)| {
                    !only_tables || crate::keymap::mode_graph::EditingRole::named(old).is_none()
                })
                .map(|(old, _)| regex::escape(old))
                .collect::<Vec<_>>()
                .join("|")
        };
        let (all, tables) = (names(false), names(true));
        regex::Regex::new(&format!(
            r#"(?:tables\.|inherits: |graph\.id\("|binding_mode(?:_name\(\))?\.as_deref\(\) == Some\(")({all})(?:[^\w-]|$)|(?:arg: |\{{ ?mode: )({tables})(?:[^\w-]|$)"#
        ))
        .unwrap()
    });
    fn sources(directory: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "tests") {
                    sources(&path, found);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    for crate_root in std::fs::read_dir(root.join("crates")).unwrap() {
        sources(&crate_root.unwrap().path().join("src"), &mut files);
    }
    assert!(files.len() > 200, "{}", files.len());
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy();
        if ["renamed.rs", "tests.rs", "reference_dump.rs"].contains(&name.as_ref()) {
            continue;
        }
        let text = read(&path);
        let production = text
            .find("#[cfg(test)]\nmod ")
            .map_or(text.as_str(), |end| &text[..end]);
        for line in production.lines() {
            assert!(!CODE.is_match(line), "{}: {line}", path.display());
        }
    }
}
