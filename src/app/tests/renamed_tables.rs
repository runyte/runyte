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
