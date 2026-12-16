// SPDX-License-Identifier: MPL-2.0
//! `buffer-types.default`: the roles a buffer type leaves out, layered over
//! the preset's role by role, with `null` for a role a buffer type lacks.
use super::own_presets::Directory;
use super::*;
use crate::keymap::mode_graph::EditingRole;

/// A configuration document compiled over the Runyte preset.
fn compile_config(source: &str) -> crate::keymap::configured::CompiledKeymap {
    let config: Config = serde_yaml::from_str(source).unwrap();
    crate::keymap::configured::compile_configuration(&config, &crate::keymap::keymap_for(false))
}

/// The mode each role of `kind` starts in, `-` where it has none.
fn roles(keymap: &crate::keymap::Keymap, kind: &str) -> String {
    let graph = keymap.mode_graph().unwrap();
    EditingRole::ALL
        .into_iter()
        .map(|role| {
            graph
                .role_mode(kind, role)
                .map_or("-", |id| graph.get(id).unwrap().name())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const MY_INSERT: &str = "key-tables: {my-insert: {inherits: text-insert}}\n";

/// A person's `default.insert` reaches every buffer type that names no
/// Insert mode at any layer. A terminal names its own, a merge review has
/// none, and Replace stays the preset's.
#[test]
fn a_persons_default_reaches_every_buffer_type_that_names_no_such_role() {
    for preset in ["", "keys: {preset: vim}\n"] {
        let compiled = compile_config(&format!(
            "{preset}{MY_INSERT}buffer-types: {{default: {{insert: my-insert}}}}\n"
        ));
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let keymap = &compiled.keymap;
        assert_eq!(
            roles(keymap, "text"),
            "text-normal text-select my-insert text-replace",
            "{preset}"
        );
        assert_eq!(
            roles(keymap, "directory"),
            "directory-normal directory-select my-insert text-replace"
        );
        assert_eq!(
            roles(keymap, "terminal"),
            "terminal-normal terminal-select terminal-insert terminal-replace"
        );
        assert_eq!(
            roles(keymap, "git-merge-review"),
            "git-merge-review-normal git-merge-review-select - -"
        );
    }
}

/// A preset of one's own and the person's configuration each give a role
/// of `default`; both apply, over the Runyte preset's.
#[test]
fn defaults_layer_role_by_role_through_a_preset_of_ones_own() {
    let directory = Directory::new(
        &format!(
            "editor: {{scratch_markdown: false}}\nkeys: {{preset: mine}}\n{MY_INSERT}buffer-types: {{default: {{insert: my-insert}}}}\n"
        ),
        &[(
            "mine",
            "key-tables: {my-replace: {inherits: text-replace}}\nbuffer-types: {default: {replace: my-replace}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        roles(&keymap, "markdown"),
        "markdown-normal markdown-select my-insert my-replace"
    );
}

/// A buffer type the person writes replaces the preset's whole, and takes
/// the roles it leaves out from `default`: in 0.5 it had none of them. A
/// merge review written without `null` gains Insert and Replace.
#[test]
fn a_buffer_type_the_person_writes_takes_the_rest_from_default() {
    let compiled = compile_config(
        "buffer-types:\n  commit-message: {normal: commit-message-normal, select: commit-message-select}\n  git-merge-detail: {normal: git-merge-detail-normal, select: git-merge-detail-select}\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        roles(&compiled.keymap, "commit-message"),
        "commit-message-normal commit-message-select text-insert text-replace"
    );
    assert_eq!(
        roles(&compiled.keymap, "git-merge-detail"),
        "git-merge-detail-normal git-merge-detail-select text-insert text-replace"
    );
}

/// `null` takes a role away, and the short form keeps its meaning.
#[test]
fn null_takes_a_role_away_and_the_short_form_ignores_default() {
    let compiled = compile_config(&format!(
        "{MY_INSERT}buffer-types:\n  default: {{insert: my-insert}}\n  git-merge-detail: {{normal: git-merge-detail-normal, select: git-merge-detail-select, insert: null}}\n  markdown: markdown-normal\n"
    ));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        roles(&compiled.keymap, "git-merge-detail"),
        "git-merge-detail-normal git-merge-detail-select - text-replace"
    );
    assert_eq!(
        roles(&compiled.keymap, "markdown"),
        "markdown-normal text-select text-insert text-replace"
    );
}

/// A `null` in the person's `default` keeps the preset's role, as an empty
/// value does in a layered preset.
#[test]
fn an_empty_default_role_keeps_the_presets() {
    let compiled = compile_config("buffer-types: {default: {insert: null}}\n");
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        roles(&compiled.keymap, "text"),
        "text-normal text-select text-insert text-replace"
    );
}

/// A mistake in `default` is reported, and `default` is left out.
#[test]
fn a_mistaken_default_is_reported_and_the_preset_kept() {
    for (source, says) in [
        (
            "buffer-types: {default: text-insert}\n",
            "buffer-types.default rejected: expected a mapping of roles to tables",
        ),
        (
            "buffer-types: {default: {insert: missing}}\n",
            "buffer-types.default rejected: insert names missing table \"missing\"",
        ),
    ] {
        let compiled = compile_config(source);
        assert!(
            compiled.errors.iter().any(|error| error.contains(says)),
            "{source}: {:?}",
            compiled.errors
        );
        assert_eq!(
            roles(&compiled.keymap, "text"),
            "text-normal text-select text-insert text-replace"
        );
    }
}

/// An export writes `default` and, for each buffer type, only the roles it
/// names, and loads back to the same roles.
#[test]
fn an_export_writes_default_and_loads_back() {
    let compiled = compile_config(&format!(
        "{MY_INSERT}buffer-types: {{default: {{insert: my-insert}}}}\n"
    ));
    let exported = crate::keymap::export::yaml(&compiled.keymap).unwrap();
    let document: serde_yaml::Value = serde_yaml::from_str(&exported).unwrap();
    let types = &document["buffer-types"];
    assert_eq!(
        types.as_mapping().unwrap().keys().next(),
        Some(&serde_yaml::Value::from("default"))
    );
    assert_eq!(types["default"]["insert"], "my-insert");
    assert_eq!(types["default"]["replace"], "text-replace");
    assert!(types["text"].get("insert").is_none(), "{exported}");
    assert!(types["git-merge-review"]["insert"].is_null());
    assert!(types["git-merge-review"].get("insert").is_some());
    let loaded = crate::keymap::configured::compile_configuration(
        &serde_yaml::from_str(&exported).unwrap(),
        &crate::keymap::keymap_for(false),
    );
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    for kind in ["text", "directory", "terminal", "git-merge-review"] {
        assert_eq!(roles(&loaded.keymap, kind), roles(&compiled.keymap, kind));
    }
    assert_eq!(
        crate::keymap::export::yaml(&loaded.keymap).unwrap(),
        exported
    );
}

/// A role that a buffer type the person didn't write takes from their own
/// `default` is blamed on `default`, which alone is left out; the rest of
/// what they wrote stays.
#[test]
fn a_mistake_in_default_leaves_out_only_default() {
    for (default, says) in [
        (
            "{insert: terminal-insert}",
            "buffer-types.default rejected: buffer type ",
        ),
        (
            "{insert: text-select}",
            "buffer-types.default rejected: insert gives buffer type ",
        ),
        (
            "null",
            "buffer-types.default rejected: expected a mapping of roles",
        ),
        (
            "{visual: text-select}",
            "buffer-types.default rejected: unknown role \"visual\"",
        ),
    ] {
        let compiled = compile_config(&format!(
            "key-tables: {{text-normal: {{display-name: KEPT}}}}\nbuffer-types: {{default: {default}}}\n"
        ));
        assert!(
            compiled.errors.iter().any(|error| error.starts_with(says)),
            "{default}: {:?}",
            compiled.errors
        );
        assert!(
            compiled
                .errors
                .iter()
                .all(|error| !error.contains("table properties rejected")),
            "{default}: {:?}",
            compiled.errors
        );
        let graph = compiled.keymap.mode_graph().unwrap();
        let normal = graph.id("text-normal").unwrap();
        assert_eq!(
            graph.get(normal).unwrap().display_name(),
            "KEPT",
            "{default}"
        );
        assert_eq!(
            roles(&compiled.keymap, "text"),
            "text-normal text-select text-insert text-replace"
        );
    }
}

/// Under `keys.preset: null` the embedded preset's `default` keeps giving
/// its own buffer types their roles, but not a buffer type written there:
/// that has only the roles it names, as in 0.5, and a key that enters a
/// missing role is reported.
#[test]
fn without_a_preset_a_written_buffer_type_has_only_its_roles() {
    let compiled = compile_config(
        "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, my-normal: {bind: {':': open-command-palette, o: open-line-below}}}\nbuffer-types: {text: {normal: my-normal}}\n",
    );
    assert!(
        compiled
            .errors
            .iter()
            .any(|error| error.contains("role \"insert\" is unavailable")),
        "{:?}",
        compiled.errors
    );
    let compiled = compile_config(
        "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, my-normal: {bind: {':': open-command-palette}}}\nbuffer-types: {text: {normal: my-normal}}\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(roles(&compiled.keymap, "text"), "my-normal - - -");
    assert_eq!(
        roles(&compiled.keymap, "directory"),
        "directory-normal directory-select text-insert text-replace"
    );
    // A `default` written there applies, to the preset's buffer types too.
    let compiled = compile_config(
        "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, my-insert: {inherits: text-insert}, my-normal: {bind: {':': open-command-palette}}}\nbuffer-types: {default: {insert: my-insert}, text: {normal: my-normal}}\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(roles(&compiled.keymap, "text"), "my-normal - my-insert -");
    assert_eq!(
        roles(&compiled.keymap, "directory"),
        "directory-normal directory-select my-insert text-replace"
    );
}

/// The acceptance fixtures start without a preset and name no Replace mode,
/// so text has none, as the 0.5 copy that the readiness benchmark runs
/// meant.
#[test]
fn the_acceptance_fixtures_keep_their_roles() {
    for (source, expected) in [
        (
            include_str!("../../../tests/fixtures/keymap/vim-acceptance.yaml"),
            "vim-normal visual vim-insert -",
        ),
        (
            include_str!("../../../tests/fixtures/keymap/no-select-acceptance.yaml"),
            "kak-normal - kak-insert -",
        ),
    ] {
        let compiled = compile_config(source);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(roles(&compiled.keymap, "text"), expected);
    }
}

/// A `null` role under a buffer type means it has no such role under every
/// preset; only in `default` does `null` keep the preset's.
#[test]
fn a_null_role_survives_every_preset() {
    // Under the Runyte and the Vim preset, text without Select breaks the
    // keys that enter it, and that is reported. The Vim preset's entry for
    // text gives Normal; the Runyte preset's is replaced whole.
    for (preset, text) in [
        ("", "{normal: text-normal, select: null}"),
        ("keys: {preset: vim}\n", "{select: null}"),
    ] {
        let compiled = compile_config(&format!("{preset}buffer-types: {{text: {text}}}\n"));
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.starts_with("buffer-types.text rejected: ")
                    && error.contains("role \"select\" is unavailable")),
            "{preset}: {:?}",
            compiled.errors
        );
    }
    // Over a preset of one's own that names the buffer type.
    let directory = Directory::new(
        "editor: {scratch_markdown: false}\nkeys: {preset: mine}\nbuffer-types: {git-merge-detail: {insert: null}}\n",
        &[(
            "mine",
            "buffer-types: {git-merge-detail: {normal: git-merge-detail-normal, select: git-merge-detail-select}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        roles(&keymap, "git-merge-detail"),
        "git-merge-detail-normal git-merge-detail-select - text-replace"
    );
}

/// Under the Vim preset, a buffer type it names merges role by role with
/// what the person writes; one it doesn't name is replaced whole.
#[test]
fn a_written_buffer_type_merges_with_a_layered_presets_entry() {
    let compiled = compile_config(
        "keys: {preset: vim}\nkey-tables: {mine: {inherits: text-normal}}\nbuffer-types: {text: {normal: mine}}\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        roles(&compiled.keymap, "text"),
        "mine text-select text-insert text-replace"
    );
}

/// One mistake that both the person's `default` and a buffer type they
/// wrote give is blamed on both, and only they are left out.
#[test]
fn a_mistake_from_default_and_a_written_buffer_type_blames_both() {
    let compiled = compile_config(
        "key-tables: {text-normal: {display-name: KEPT}}\nbuffer-types:\n  default: {insert: terminal-insert}\n  text: {normal: text-normal, select: text-select, insert: terminal-insert}\n",
    );
    let named = |path: &str| {
        compiled.errors.iter().any(|error| {
            error
                .split(" rejected: ")
                .next()
                .unwrap_or("")
                .contains(path)
        })
    };
    assert!(
        named("buffer-types.default") && named("buffer-types.text"),
        "{:?}",
        compiled.errors
    );
    assert!(
        compiled
            .errors
            .iter()
            .all(|error| !error.contains("table properties rejected")),
        "{:?}",
        compiled.errors
    );
    let graph = compiled.keymap.mode_graph().unwrap();
    let normal = graph.id("text-normal").unwrap();
    assert_eq!(graph.get(normal).unwrap().display_name(), "KEPT");
    assert_eq!(
        roles(&compiled.keymap, "text"),
        "text-normal text-select text-insert text-replace"
    );
}

/// When another mistake leaves out every table property and buffer type,
/// one in the shape of `default` is named as well.
#[test]
fn a_mistaken_default_behind_another_mistake_is_named() {
    let compiled = compile_config(
        "key-tables: {text-normal: {motions: sideways}}\nbuffer-types: {default: null}\n",
    );
    assert!(
        compiled
            .errors
            .iter()
            .any(|error| error.starts_with("table properties rejected")),
        "{:?}",
        compiled.errors
    );
    assert!(
        compiled
            .errors
            .iter()
            .any(|error| error.starts_with("buffer-types.default: expected a mapping of roles")),
        "{:?}",
        compiled.errors
    );
}
