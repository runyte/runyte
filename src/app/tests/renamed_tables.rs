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
        "key-tables: {modal-keys: {bind: {F6: undo}}, text-normal: {bind: {F7: redo}}}",
    ));
    assert_eq!(
        errors,
        [message("modal-keys", "modal", "key-tables.modal-keys")]
    );
    assert_eq!(runs(&keymap, "text-normal", "F6"), None);
    assert_eq!(runs(&keymap, "text-normal", "F7").as_deref(), Some("redo"));

    // The new name is the table the old one was.
    let (keymap, errors) = compiled(&configuration("key-tables: {modal: {bind: {F6: undo}}}"));
    assert!(errors.is_empty(), "{errors:?}");
    for mode in ["text-normal", "directory-normal", "git-log-normal"] {
        assert_eq!(runs(&keymap, mode, "F6").as_deref(), Some("undo"), "{mode}");
    }
}

#[test]
fn each_old_name_is_reported_once_with_every_place_that_names_it() {
    let config = configuration(
        "key-tables:\n  insert-keys: {display-name: TYPE, bind: {F6: undo}}\n  scrolling: {inherits: modal-keys, use-bindings: [insert-keys, common], bind: {F7: redo}}\n  text-normal: {use-bindings: [git-browser-keys]}\n",
    );
    let (keymap, errors) = compiled(&config);
    assert_eq!(
        errors,
        [
            message("modal-keys", "modal", "key-tables.scrolling.inherits"),
            message(
                "insert-keys",
                "typing, or text-typing for its text editing keys,",
                "key-tables.insert-keys, key-tables.scrolling.use-bindings"
            ),
            message(
                "git-browser-keys",
                "git-lists",
                "key-tables.text-normal.use-bindings"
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
        "keys: {preset: vim}\nkey-tables: {git-browser-visual: {bind: {F6: undo}}, git-lists-visual: {bind: {F7: redo}}}",
    ));
    assert_eq!(
        errors,
        [message(
            "git-browser-visual",
            "git-lists-visual",
            "key-tables.git-browser-visual"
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
        "keys: {preset: mine}\nkey-tables: {text-normal: {bind: {F8: yank}}}\n",
        &[(
            "mine",
            "key-tables: {modal-keys: {bind: {F6: undo}}, text-normal: {bind: {F7: redo}}}\n",
        )],
    );
    let (keymap, errors) = compiled(&directory.config());
    assert_eq!(
        errors,
        [format!(
            "presets.d/mine.yaml: {}",
            message("modal-keys", "modal", "key-tables.modal-keys")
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
            message("modal-keys", "modal", "buffer-types.directory"),
        ),
        (
            "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: insert-keys}}}}",
            "key-tables.text-normal.bind.F6: unknown editor mode \"insert-keys\"; insert-keys was renamed to typing, or text-typing for its text editing keys, in 0.6".into(),
        ),
        (
            "key-tables: {text-normal: {bind: {F6: [{if: {mode: git-browser-keys}, then: [undo], else: [redo]}]}}}",
            "key-tables.text-normal.bind.F6: unknown editor mode condition \"git-browser-keys\"; git-browser-keys was renamed to git-lists in 0.6".into(),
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
            "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: modal-keys}}}}\n",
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
        "key-tables:\n  normal: {bind: {F6: undo}}\n  directory: {bind: {F7: undo}}\n  mine: {inherits: normal, bind: {F8: redo}}\n  text-normal: {bind: {F9: yank}}\n",
    ));
    assert_eq!(
        errors,
        [
            message(
                "normal",
                "text-normal",
                "key-tables.normal, key-tables.mine.inherits"
            ),
            message("directory", "directory-normal", "key-tables.directory"),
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
        "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: normal}}}}",
        "key-tables: {text-normal: {bind: {F6: [{if: {mode: select}, then: [undo], else: [redo]}]}}}",
        "key-tables: {text-normal: {bind: {F6: [{if: {buffer-type: directory}, then: [undo], else: [redo]}]}}}",
        "buffer-types: {directory: {normal: directory-normal, select: directory-select, insert: text-insert, replace: text-replace}}",
    ] {
        let (_, errors) = compiled(&configuration(source));
        assert_eq!(errors, [""; 0], "{source}");
    }
    for (source, expected) in [
        (
            "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: directory}}}}",
            "key-tables.text-normal.bind.F6: unknown editor mode \"directory\"; directory was renamed to directory-normal in 0.6",
        ),
        (
            "key-tables: {text-normal: {bind: {F6: [{if: {mode: markdown}, then: [undo], else: [redo]}]}}}",
            "key-tables.text-normal.bind.F6: unknown editor mode condition \"markdown\"; markdown was renamed to markdown-normal in 0.6",
        ),
    ] {
        let (_, errors) = compiled(&configuration(source));
        assert_eq!(errors, [expected], "{source}");
    }
    // A message that quotes a role or a buffer type gets no new name. Insert
    // and Replace come from `default`; Select does not.
    let (_, errors) = compiled(&configuration(
        "buffer-types: {text: {normal: text-normal}}",
    ));
    assert!(
        errors.iter().any(|error| error.contains("role \"select\"")),
        "{errors:?}"
    );
    assert!(
        errors.iter().all(|error| !error.contains("was renamed")),
        "{errors:?}"
    );
}

/// A buffer type whose modes include an old name keeps the preset's modes,
/// and each old name is reported once with every buffer type that used it.
/// The rest of the person's tables load. These lines are what "Migrating to
/// 0.5" taught and what the Vim preset had for text.
#[test]
fn a_buffer_type_with_an_old_mode_keeps_the_presets_and_the_rest_loads() {
    let source = "key-tables:\n  my-dir: {inherits: directory-normal, display-name: MYDIR, bind: {F6: undo}}\n  text-normal: {display-name: XX}\n\
                  buffer-types:\n  directory: {normal: my-dir, select: directory-select, insert: insert, replace: replace}\n  \
                  text: {normal: vim-normal, select: visual, insert: insert, replace: replace}\n  help: settings\n\
                  keys: {preset: vim}\n";
    let (keymap, errors) = compiled(&configuration(source));
    assert_eq!(
        errors,
        [
            message(
                "insert",
                "text-insert",
                "buffer-types.directory, buffer-types.text"
            ),
            message(
                "replace",
                "text-replace",
                "buffer-types.directory, buffer-types.text"
            ),
            message("settings", "settings-normal", "buffer-types.help"),
        ]
    );
    let graph = keymap.mode_graph().unwrap();
    let name = |id| graph.get(id).unwrap().name().to_owned();
    for (kind, mode) in [
        ("directory", "directory-normal"),
        ("text", "text-normal"),
        ("help", "help-normal"),
    ] {
        assert_eq!(graph.starting_mode(kind).map(name).as_deref(), Some(mode));
    }
    // The person's tables are still read.
    let mine = graph.id("my-dir").unwrap();
    assert_eq!(graph.get(mine).unwrap().display_name(), "MYDIR");
    assert_eq!(
        graph.get(mine).unwrap().parent().map(name).as_deref(),
        Some("directory-normal")
    );
    assert_eq!(runs(&keymap, "my-dir", "F6").as_deref(), Some("undo"));
    let text = graph.id("text-normal").unwrap();
    assert_eq!(graph.get(text).unwrap().display_name(), "XX");
}

/// A key in `text-normal` works in text and in Markdown with either preset:
/// Markdown's modes inherit the text modes in both.
#[test]
fn a_key_in_text_normal_reaches_text_and_markdown_with_either_preset() {
    use crate::command::Mode;
    use crate::keymap::{BindingScope, KeySequence, Lookup};
    let key = KeySequence::parse("F6").unwrap();
    for preset in ["runyte", "vim"] {
        let (keymap, errors) = compiled(&configuration(&format!(
            "keys: {{preset: {preset}}}\nkey-tables: {{text-normal: {{bind: {{F6: undo}}}}}}"
        )));
        assert!(errors.is_empty(), "{errors:?}");
        for scope in [
            BindingScope::Global,
            BindingScope::Markdown,
            BindingScope::GitConflictMarkdown,
        ] {
            assert!(
                matches!(
                    keymap.lookup_in(Mode::Normal, scope, &key),
                    Lookup::Exact(_)
                ),
                "{preset} {scope:?}"
            );
        }
        assert!(
            !matches!(
                keymap.lookup_in(Mode::Normal, BindingScope::Directory, &key),
                Lookup::Exact(_)
            ),
            "{preset}"
        );
        // A key in `text-select` works in Select in text. Markdown's Select
        // inherits it in the Vim preset; in the Runyte preset it inherits
        // `markdown-normal`, as Select inherits Normal there.
        let (keymap, _) = compiled(&configuration(&format!(
            "keys: {{preset: {preset}}}\nkey-tables: {{text-select: {{bind: {{F6: undo}}}}}}"
        )));
        for (scope, bound) in [
            (BindingScope::Global, true),
            (BindingScope::Markdown, preset == "vim"),
        ] {
            assert_eq!(
                matches!(
                    keymap.lookup_in(Mode::Select, scope, &key),
                    Lookup::Exact(_)
                ),
                bound,
                "{preset} {scope:?}"
            );
        }
    }
}

/// The Vim preset's `text-normal` and `text-select` are layered over the
/// Runyte preset's tables of the same name, so those must stay without keys:
/// a key there would reach text with the Vim preset too.
#[test]
fn the_runyte_presets_text_normal_and_text_select_have_no_keys() {
    let preset: serde_yaml::Value = serde_yaml::from_str(crate::keymap::presets::RUNYTE).unwrap();
    for name in ["text-normal", "text-select"] {
        assert!(preset["key-tables"][name].get("bind").is_none(), "{name}");
        assert!(
            crate::keymap::default_keymap()
                .bindings()
                .iter()
                .all(|binding| binding.binding_mode.as_deref() != Some(name)),
            "{name}"
        );
    }
}

/// With the Vim preset, a mode of the person's own has the role of the text
/// mode it inherits. In 0.5 text started in `visual`, so inheriting it gave
/// Select; now text starts in `text-select`, which a mode inherits for that.
#[test]
fn a_mode_of_your_own_takes_its_role_from_the_text_mode_it_inherits() {
    use crate::keymap::mode_graph::EditingRole;
    let (keymap, errors) = compiled(&configuration(
        "keys: {preset: vim}\n\
         key-tables:\n  \
         old-select: {inherits: visual}\n  \
         new-select: {inherits: text-select}\n  \
         old-normal: {inherits: vim-normal}\n  \
         new-normal: {inherits: text-normal}\n  \
         modal: {bind: {F5: {action: mode-enter, arg: old-select}, F6: {action: mode-enter, arg: new-select}, F7: {action: mode-enter, arg: old-normal}, F8: {action: mode-enter, arg: new-normal}}}\n",
    ));
    assert!(errors.is_empty(), "{errors:?}");
    let graph = keymap.mode_graph().unwrap();
    let role = |name: &str| graph.editing_role("text", graph.id(name).unwrap());
    // Without a text mode in its chain, a mode edits as Normal.
    assert_eq!(role("old-select"), Some(EditingRole::Normal));
    assert_eq!(role("new-select"), Some(EditingRole::Select));
    assert_eq!(role("old-normal"), Some(EditingRole::Normal));
    assert_eq!(role("new-normal"), Some(EditingRole::Normal));
}

/// The short form of a buffer type takes the text buffer type's modes for
/// Select, Insert and Replace, which with the Vim preset is Visual.
#[test]
fn the_short_form_takes_the_text_modes_with_the_vim_preset() {
    use crate::keymap::mode_graph::EditingRole;
    let (keymap, errors) = compiled(&configuration(
        "keys: {preset: vim}\nkey-tables: {plain: {inherits: commit-message-normal}}\nbuffer-types: {commit-message: plain}\n",
    ));
    assert!(errors.is_empty(), "{errors:?}");
    let graph = keymap.mode_graph().unwrap();
    let mode = |role| {
        graph
            .get(graph.role_mode("commit-message", role).unwrap())
            .unwrap()
    };
    assert_eq!(mode(EditingRole::Normal).name(), "plain");
    assert_eq!(mode(EditingRole::Select).name(), "text-select");
    assert_eq!(mode(EditingRole::Select).display_name(), "VISUAL");
    assert_eq!(mode(EditingRole::Insert).name(), "text-insert");
    assert_eq!(mode(EditingRole::Replace).name(), "text-replace");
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
            document.get("key-tables"),
            document
                .get("fast-pane")
                .and_then(|fast| fast.get("key-tables")),
        ];
        for (name, table) in tables
            .into_iter()
            .flatten()
            .filter_map(Value::as_mapping)
            .flatten()
        {
            let name = name.as_str().unwrap_or_default();
            if old(name) {
                found.push(format!("key-tables.{name}"));
            }
            if let Some(parent) = table.get("inherits").and_then(Value::as_str)
                && old(parent)
            {
                found.push(format!("key-tables.{name}.inherits: {parent}"));
            }
            for import in table
                .get("use-bindings")
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if old(import) {
                    found.push(format!("key-tables.{name}.use-bindings: {import}"));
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
        .skip_while(|line| *line != "# key-tables:")
        .take_while(|line| *line == "# key-tables:" || line.starts_with("#   "))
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
            r"(?:tables\.|inherits: |use-bindings: \[|\bin `|\bunder `|\btable `)({names})(?:[^\w-]|$)"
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
                // A theme's `terminal` section is no table.
                None if name == "themes.md" && line.contains("under `terminal`:") => {}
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
            r#"(?:tables\.|inherits: |graph\.id\("|binding_mode(?:_name\(\))?\.as_deref\(\) == Some\(")({all})(?:[^\w-]|$)|(?:arg: |\{{ ?mode: |enter_named_binding_mode\("|restore_binding_mode\([^,]*, Some\("|entry_mode\([^,]*, ")({tables})(?:[^\w-]|$)"#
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
