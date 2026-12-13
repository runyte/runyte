// SPDX-License-Identifier: MPL-2.0
//! Keys that every Git browser shares: `keys.bind.git-browser-keys`.

use super::git_merges::MergeFixture;
use super::late_answers::git_app;
use super::late_git_pages::{PAGES, before, changed, reply, settle};
use super::own_presets::Directory;
use super::*;
use crate::keymap::{
    KeySequence, Keymap, Lookup, configured::compile_configuration, mode_graph::ModeId,
};
use std::collections::{BTreeMap, BTreeSet};

const BROWSERS: [BindingScope; 9] = [
    BindingScope::GitStatus,
    BindingScope::GitBranches,
    BindingScope::GitWorktrees,
    BindingScope::GitLog,
    BindingScope::GitNetwork,
    BindingScope::GitBlame,
    BindingScope::GitStash,
    BindingScope::GitComparison,
    BindingScope::GitConflicts,
];

/// A keymap without built-in keys still has the buffer types' own ones.
const EMPTY: &str = "preset: null, bind: {normal: {':': open-command-palette}}";
const PRESETS: [&str; 3] = ["preset: runyte", "preset: vim", EMPTY];

#[track_caller]
fn compiled(config: &Config, fast: bool) -> std::sync::Arc<Keymap> {
    let compiled = compile_configuration(config, &crate::keymap::keymap_for(fast));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    compiled.keymap
}

/// The keymap without and with fast pane keys.
#[track_caller]
fn keymaps(config: &Config) -> [std::sync::Arc<Keymap>; 2] {
    [false, true].map(|fast| compiled(config, fast))
}

#[track_caller]
fn keymap(source: &str) -> std::sync::Arc<Keymap> {
    compiled(&serde_yaml::from_str(source).unwrap(), false)
}

/// What a key runs in a mode, by the name of its first action.
fn runs(keymap: &Keymap, mode: &str, key: &str) -> Option<&'static str> {
    let id = keymap.mode_graph().unwrap().id(mode).unwrap();
    match keymap.lookup_named(id, &KeySequence::parse(key).unwrap()) {
        Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
            Some(binding.target.name())
        }
        _ => None,
    }
}

/// Everything a key press in a mode depends on: what each key runs and which
/// table has it, and how the mode behaves.
fn behaviour(keymap: &Keymap, id: ModeId) -> Vec<String> {
    let graph = keymap.mode_graph().unwrap();
    let mode = graph.get(id).unwrap();
    let mut lines = keymap
        .bindings_for_named_mode(id)
        .map(|binding| {
            format!(
                "{} in {}: {} {:?} {:?} {:?} {:?}",
                binding.sequence,
                binding.owner_in(graph, id).unwrap(),
                binding.target.name(),
                binding.description,
                binding.program,
                binding.availability,
                binding.alias,
            )
        })
        .collect::<Vec<_>>();
    lines.sort();
    lines.push(format!(
        "{} {:?} {:?} {:?} {:?} {:?}",
        mode.display_name(),
        mode.unbound_keys(),
        graph.motions(id),
        graph.selection_extent(id),
        graph.after_each(id),
        [
            graph.leave_on_failure(id),
            graph.insert_exit_previous(id),
            graph.include_empty_row_break(id),
            graph.stop_at_final_line_break(id),
            graph.collapse_on_prompt_cancel(id),
            graph.escape_runs_after_count(id),
        ]
    ));
    lines
}

fn behaviours(keymap: &Keymap) -> BTreeMap<String, Vec<String>> {
    keymap
        .mode_graph()
        .unwrap()
        .modes()
        .map(|(id, mode)| (mode.name().to_owned(), behaviour(keymap, id)))
        .collect()
}

/// The parents the Git browsers' modes had before they shared a table.
fn former_parents(vim: bool) -> serde_yaml::Value {
    let mut modes = String::new();
    for name in BROWSERS.map(BindingScope::name) {
        modes.push_str(&if vim {
            format!("{name}: {{inherits: vim-normal}}\n{name}-select: {{inherits: visual}}\n")
        } else {
            format!("{name}: {{inherits: modal-keys}}\n")
        });
    }
    serde_yaml::from_str(&modes).unwrap()
}

#[test]
fn the_presets_keys_are_those_without_the_shared_table() {
    let inline = |source: &str| -> Config { serde_yaml::from_str(source).unwrap() };
    let file = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: vim, bind: {vim-normal: {F6: yank}, visual: {F7: yank}}}\n",
        )],
    );
    for (vim, config) in [
        (false, inline("{}")),
        (
            false,
            inline(
                "editor: {selecting_motions: false}\n\
                 keys: {leader: F9, bind: {modal-keys: {j: null, x: undo}}}",
            ),
        ),
        (false, inline(&format!("keys: {{{EMPTY}}}"))),
        (true, inline("keys: {preset: vim}")),
        (true, file.config()),
    ] {
        let mut former = config.clone();
        former.modes = Some(former_parents(vim));
        for (now, former) in keymaps(&config).iter().zip(keymaps(&former)) {
            // The reference does without the table, so the two differ in
            // nothing but where the modes inherit from.
            let graph = former.mode_graph().unwrap();
            for name in BROWSERS.map(BindingScope::name) {
                for mode in [name.to_owned(), format!("{name}-select")] {
                    assert!(
                        !graph.binding_chain(graph.id(&mode).unwrap()).any(|id| graph
                            .get(id)
                            .unwrap()
                            .name()
                            .starts_with("git-browser")),
                        "{mode}"
                    );
                }
            }
            let (now, former) = (behaviours(now), behaviours(&former));
            assert_eq!(
                now.keys().collect::<Vec<_>>(),
                former.keys().collect::<Vec<_>>()
            );
            for (mode, lines) in &now {
                assert_eq!(lines, &former[mode], "{mode}");
            }
        }
    }
}

#[test]
fn a_shared_key_reaches_the_git_browsers_and_nothing_else() {
    let key = KeySequence::parse("F6").unwrap();
    for preset in PRESETS {
        let mut source: serde_yaml::Value =
            serde_yaml::from_str(&format!("keys: {{{preset}}}")).unwrap();
        source["keys"]["bind"]["git-browser-keys"] =
            serde_yaml::from_str("{F6: move-down}").unwrap();
        for keymap in keymaps(&serde_yaml::from_value(source).unwrap()) {
            for &scope in BindingScope::ALL {
                for mode in [
                    Mode::Normal,
                    Mode::Select,
                    Mode::Insert,
                    Mode::Replace,
                    Mode::List,
                ] {
                    let shared =
                        BROWSERS.contains(&scope) && matches!(mode, Mode::Normal | Mode::Select);
                    assert_eq!(
                        matches!(keymap.lookup_in(mode, scope, &key), Lookup::Exact(_)),
                        shared,
                        "{preset}: {scope:?} {mode:?}"
                    );
                }
            }
            // Nor any mode a key can enter by name, such as an operator's.
            let mut expected = BTreeSet::from(["git-browser-keys".to_owned()]);
            if preset.contains("vim") {
                expected.insert("git-browser-visual".into());
            }
            for name in BROWSERS.map(BindingScope::name) {
                expected.extend([name.to_owned(), format!("{name}-select")]);
            }
            let reached = keymap
                .mode_graph()
                .unwrap()
                .modes()
                .map(|(_, mode)| mode.name().to_owned())
                .filter(|mode| runs(&keymap, mode, "F6").is_some())
                .collect::<BTreeSet<_>>();
            assert_eq!(reached, expected, "{preset}");
            for excluded in [
                "git-conflict-file",
                "git-conflict-markdown",
                "commit-message",
                "diff",
                "git-revision-diff",
                "git-merge-review",
                "git-merge-detail",
                "git-merge-input",
            ] {
                for mode in [excluded.to_owned(), format!("{excluded}-select")] {
                    assert_eq!(runs(&keymap, &mode, "F6"), None, "{preset}: {mode}");
                }
            }
        }
    }
}

#[test]
fn a_buffer_types_own_keys_win_over_the_shared_ones() {
    const BIND: &str = "
  bind:
    modal-keys: {F8: yank}
    git-browser-keys: {F6: yank, F7: yank, F8: undo, F9 a: yank, Enter: undo, Ctrl-n: undo, Ctrl-d: null, g: undo}
    git-log: {F6: redo, F7: null, F9: redo}
";
    let runyte = keymap(&format!("keys:\n  preset: runyte{BIND}"));
    let vim = keymap(&format!("keys:\n  preset: vim{BIND}"));
    // The key, and what it runs in the log's Normal mode, in its Select or
    // Visual mode with each preset, and in the branch list.
    for (key, normal, select, visual, branches) in [
        ("F6", Some("redo"), Some("redo"), Some("yank"), Some("yank")),
        ("F7", None, None, Some("yank"), Some("yank")),
        ("F9 a", None, None, Some("yank"), Some("yank")),
        // The shared table wins over `modal-keys` and over Vim's keys.
        ("F8", Some("undo"), Some("undo"), Some("undo"), Some("undo")),
        ("Ctrl-d", None, None, None, None),
        ("g g", None, None, None, None),
        ("g", Some("undo"), Some("undo"), Some("undo"), Some("undo")),
        // The preset's own keys for one buffer type win too.
        (
            "Enter",
            Some("git-open-commit"),
            Some("git-open-commit"),
            Some("undo"),
            Some("git-checkout-branch"),
        ),
        (
            "Ctrl-n",
            Some("git-log-next-page"),
            Some("git-log-next-page"),
            Some("undo"),
            Some("undo"),
        ),
    ] {
        for (keymap, select) in [(&runyte, select), (&vim, visual)] {
            assert_eq!(runs(keymap, "git-log", key), normal, "{key}");
            assert_eq!(runs(keymap, "git-log-select", key), select, "{key}");
            assert_eq!(runs(keymap, "git-branches", key), branches, "{key}");
        }
    }
    for (keymap, text) in [(&runyte, "normal"), (&vim, "vim-normal")] {
        // The stash list has no Enter of its own.
        assert_eq!(runs(keymap, "git-stash", "Enter"), Some("undo"));
        assert_eq!(runs(keymap, "git-stash-select", "Enter"), Some("undo"));
        // What the table removes or replaces stays elsewhere.
        for mode in [text, "directory", "git-revision-diff", "git-conflict-file"] {
            assert_eq!(runs(keymap, mode, "F8"), Some("yank"), "{mode}");
            assert!(runs(keymap, mode, "Ctrl-d").is_some(), "{mode}");
            assert!(runs(keymap, mode, "g g").is_some(), "{mode}");
        }
    }
    // Visual can have keys and nulls of its own.
    let vim = keymap(
        "keys: {preset: vim, bind: {git-browser-keys: {F6: yank, F7: yank}, git-log-select: {F6: redo, F7: null}}}",
    );
    assert_eq!(runs(&vim, "git-log-select", "F6"), Some("redo"));
    assert_eq!(runs(&vim, "git-log-select", "F7"), None);
    assert_eq!(runs(&vim, "git-log", "F6"), Some("yank"));
}

#[test]
fn vims_visual_takes_the_shared_keys_and_nothing_else_of_normal() {
    let keymap = keymap(
        "modes: {git-browser-keys: {selection-extent: linewise, display-name: MINE}}\n\
         keys: {preset: vim, bind: {vim-normal: {F5: yank}, git-browser-keys: {F6: yank}, visual: {F7: yank}}}",
    );
    let graph = keymap.mode_graph().unwrap();
    let visual = graph.id("visual").unwrap();
    for name in BROWSERS.map(BindingScope::name) {
        let select = format!("{name}-select");
        let id = graph.id(&select).unwrap();
        assert_eq!(runs(&keymap, &select, "F5"), None, "{select}");
        let mut lines = behaviour(&keymap, id);
        let shared = lines
            .iter()
            .position(|line| line.starts_with("F6 in git-browser-keys: "))
            .unwrap();
        lines.remove(shared);
        assert_eq!(lines, behaviour(&keymap, visual), "{select}");
    }
}

#[test]
fn the_shared_keys_work_in_every_open_git_browser() {
    let fixture = changed();
    for preset in ["runyte", "vim"] {
        let map = keymap(&format!(
            "keys: {{preset: {preset}, bind: {{git-browser-keys: {{F6: yank}}}}}}"
        ));
        let mut seen = BTreeSet::new();
        let mut check = |app: &App| {
            if app.list.is_some() {
                return;
            }
            let scope = app.key_binding_scope();
            seen.insert(scope.name());
            assert_eq!(
                matches!(
                    app.lookup_active_binding(&KeySequence::parse("F6").unwrap()),
                    Lookup::Exact(_)
                ),
                BROWSERS.contains(&scope),
                "{preset}: {scope:?}"
            );
        };
        for page in PAGES {
            let (mut app, operations) = before(&fixture, page);
            app.set_keymap(map.clone());
            (page.ask)(&mut app);
            reply(&fixture, &mut app, &operations);
            settle(&mut app, &operations);
            assert!((page.is_open)(&app), "{}: {}", page.name, app.status);
            check(&app);
        }
        let (mut app, _operations) = git_app(&fixture);
        app.set_keymap(map.clone());
        check(&app);
        app.execute_command("git-status").unwrap();
        check(&app);
        for scope in BROWSERS {
            assert!(
                seen.contains(scope.name()),
                "{preset}: {scope:?} in {seen:?}"
            );
        }
        for other in ["global", "diff", "git-revision-diff"] {
            assert!(seen.contains(other), "{preset}: {other} in {seen:?}");
        }
    }
}

/// A key of the shared table does in the branch list what the preset's key
/// for the same action does, also once a selection is being extended.
#[test]
fn a_shared_motion_moves_and_extends_like_the_presets_own() {
    let fixture = MergeFixture::new(true, false);
    for (preset, mode) in [("runyte", "SEL"), ("vim", "VISUAL")] {
        let map = keymap(&format!(
            "keys: {{preset: {preset}, bind: {{git-browser-keys: {{Alt-j: move-down, Alt-k: move-up}}}}}}"
        ));
        let run = |keys: &str| {
            let (mut app, _operations) = fixture.app();
            app.set_keymap(map.clone());
            assert_eq!(app.key_binding_scope(), BindingScope::GitBranches);
            app.active_mut().replace_selection(Selection::point(0));
            for key in KeySequence::parse(keys).unwrap().as_slice() {
                app.handle_key(*key).unwrap();
            }
            (
                app.mode_display_name().to_owned(),
                app.active().selection.clone(),
            )
        };
        for (shared, own) in [("Alt-j", "j"), ("v Alt-j Alt-j Alt-k", "v j j k")] {
            assert_eq!(run(shared), run(own), "{preset}: {shared}");
        }
        let (shown, selection) = run("v Alt-j");
        assert_eq!(shown, mode);
        assert!(!selection.primary().is_empty(), "{preset}");
        assert_ne!(run("Alt-j").1, Selection::point(0), "{preset}");
    }
}

#[test]
fn a_merge_review_and_a_conflict_file_do_not_take_the_shared_keys() {
    let bound = |app: &App| {
        matches!(
            app.lookup_active_binding(&KeySequence::parse("F6").unwrap()),
            Lookup::Exact(_)
        )
    };
    for preset in ["runyte", "vim"] {
        let map = keymap(&format!(
            "keys: {{preset: {preset}, bind: {{git-browser-keys: {{b: move-down, F6: yank, Esc: move-down, Enter: move-down}}}}}}"
        ));
        let fixture = MergeFixture::new(true, false);
        let (mut app, operations) = fixture.app();
        app.set_keymap(map.clone());
        fixture.review(&mut app, &operations);
        assert_eq!(app.key_binding_scope(), BindingScope::GitMergeReview);
        assert!(!bound(&app), "{preset}");
        // What is typed to acknowledge a merge is text.
        let review = app.merge_ui.review.as_mut().unwrap();
        review.requires_ack = true;
        review.focus = review.rows.len();
        assert_eq!(app.key_binding_scope(), BindingScope::GitMergeInput);
        assert!(!bound(&app), "{preset}");
        type_text(&mut app, "bcab");
        assert_eq!(app.merge_ui.review.as_ref().unwrap().acknowledgment, "bcab");
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        assert!(app.merge_ui.review.is_none(), "{preset}");
        assert!(operations.try_recv().is_err());

        let fixture = MergeFixture::new(true, true);
        let (mut app, _operations) = fixture.app();
        app.set_keymap(map.clone());
        fixture.enter_conflicted_merge(&mut app);
        assert_eq!(app.key_binding_scope(), BindingScope::GitConflicts);
        assert!(bound(&app));
        app.open_file(fixture.0.join("file")).unwrap();
        assert_eq!(app.key_binding_scope(), BindingScope::GitConflictFile);
        assert!(!bound(&app));
    }
}

#[test]
fn help_hints_and_discovery_show_the_shared_keys() {
    let fixture = MergeFixture::new(true, false);
    for (preset, normal, select) in [
        (
            "runyte",
            "git-branches → git-browser-keys → modal-keys → common",
            "git-branches-select → git-branches → git-browser-keys → modal-keys → common",
        ),
        (
            "vim",
            "git-branches → git-browser-keys → vim-normal → vim-nav → modal-keys → common",
            "git-branches-select → git-browser-visual → visual → vim-visual-objects → vim-visual-base → vim-nav → modal-keys → common",
        ),
    ] {
        let map = keymap(&format!(
            "keys: {{preset: {preset}, bind: {{git-browser-keys: {{F6: {{steps: [move-down], description: Shared row}}, F7 a: yank}}}}}}"
        ));
        for (keys, chain) in [("", normal), ("v", select)] {
            let app = || {
                let (mut app, _operations) = fixture.app();
                app.set_keymap(map.clone());
                type_text(&mut app, keys);
                app
            };
            let page = |app: &App| app.active_buffer().text().to_string();

            let mut described = app();
            described.execute_command("describe-mode").unwrap();
            let text = page(&described);
            assert!(text.contains(&format!("Inheritance: {chain}\n")), "{text}");

            let mut described = app();
            described
                .execute_command(crate::command::discovery::DESCRIBE_KEY)
                .unwrap();
            key(&mut described, KeyCode::Function(6), Modifiers::NONE);
            let text = page(&described);
            assert!(
                text.contains("Supplying mode: git-browser-keys\n"),
                "{preset} {keys:?}: {text}"
            );
            assert!(text.contains("keys.bind.git-browser-keys.F6"), "{text}");

            let mut helped = app();
            helped.open_help();
            let text = page(&helped);
            assert!(
                text.lines()
                    .any(|line| line.contains("F6") && line.contains("Shared row")),
                "{preset} {keys:?}: {text}"
            );

            let hinted = app();
            let mut hints = crate::key_hints::KeyHintState::default();
            let (mode, scope) = (hinted.mode, hinted.key_binding_scope());
            let id = hinted.current_binding_mode();
            let f7 = KeyStroke::plain(KeyCode::Function(7));
            hints.observe_named(f7, mode, scope, id, hinted.keymap());
            let rows = hints.rows_named(hinted.keymap(), mode, scope, id);
            assert_eq!(rows.len(), 1, "{preset} {keys:?}: {rows:?}");
        }
        // Outside the Git browsers, none of it is shown.
        let (mut app, _operations) = git_app(&fixture);
        app.set_keymap(map.clone());
        app.open_help();
        let text = app.active_buffer().text().to_string();
        assert!(!text.contains("Shared row"), "{text}");
    }
}

#[test]
fn a_mistake_in_the_shared_table_leaves_out_that_key_alone() {
    for preset in PRESETS {
        let mut source: serde_yaml::Value =
            serde_yaml::from_str(&format!("keys: {{{preset}}}")).unwrap();
        source["keys"]["bind"]["git-browser-keys"] =
            serde_yaml::from_str("{F6: yank, Tab: yank, F7: {action: mode-enter, arg: missing}}")
                .unwrap();
        let config = serde_yaml::from_value(source).unwrap();
        let compiled = compile_configuration(&config, crate::keymap::default_keymap());
        assert_eq!(compiled.errors.len(), 2, "{:?}", compiled.errors);
        for key in ["Tab", "F7"] {
            let start = format!("bind.git-browser-keys.{key}: ");
            assert!(
                compiled
                    .errors
                    .iter()
                    .any(|error| error.starts_with(&start)),
                "{:?}",
                compiled.errors
            );
        }
        for mode in ["git-log", "git-log-select"] {
            assert_eq!(runs(&compiled.keymap, mode, "F6"), Some("yank"), "{mode}");
            assert_eq!(runs(&compiled.keymap, mode, "F7"), None, "{mode}");
        }
    }
}

#[test]
fn modes_a_configuration_already_has_keep_working() {
    // Modes given another parent leave the shared table.
    let map = keymap(
        "modes: {git-log: {inherits: modal-keys}}\nkeys: {bind: {git-browser-keys: {F6: yank}}}",
    );
    assert_eq!(runs(&map, "git-log", "F6"), None);
    assert_eq!(runs(&map, "git-log-select", "F6"), None);
    assert_eq!(runs(&map, "git-status", "F6"), Some("yank"));
    let map = keymap(
        "modes: {git-log: {inherits: vim-normal}}\nkeys: {preset: vim, bind: {git-browser-keys: {F6: yank}}}",
    );
    assert_eq!(runs(&map, "git-log", "F6"), None);
    assert_eq!(runs(&map, "git-log-select", "F6"), Some("yank"));

    // A mode of that name is now the presets' own, with what it has on top.
    for (preset, parent) in [("runyte", "modal-keys"), ("vim", "vim-normal")] {
        for declared in ["{}".to_owned(), format!("{{inherits: {parent}}}")] {
            let map = keymap(&format!(
                "modes: {{git-browser-keys: {declared}, git-log: {{inherits: git-browser-keys}}}}\n\
                 keys: {{preset: {preset}, bind: {{git-browser-keys: {{F6: yank}}}}}}"
            ));
            for mode in ["git-log", "git-log-select", "git-status"] {
                assert_eq!(runs(&map, mode, "F6"), Some("yank"), "{preset} {mode}");
                assert_eq!(runs(&map, mode, "Space g l"), Some("git-log"), "{mode}");
            }
        }
    }

    // One below a Git browser can't be its parent too. The keys stay.
    let config: Config = serde_yaml::from_str(
        "modes: {git-browser-keys: {inherits: git-log}}\nkeys: {bind: {git-browser-keys: {F6: yank}}}",
    )
    .unwrap();
    let compiled = compile_configuration(&config, crate::keymap::default_keymap());
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert!(
        compiled.errors[0].contains("cycle"),
        "{:?}",
        compiled.errors
    );
    assert_eq!(runs(&compiled.keymap, "git-log", "F6"), Some("yank"));
}

#[test]
fn a_preset_file_and_an_exported_keymap_have_the_shared_table() {
    for base in ["runyte", "vim", "null"] {
        let directory = Directory::new(
            "keys: {preset: mine, bind: {git-browser-keys: {F7: undo}}}\n",
            &[(
                "mine",
                &format!(
                    "keys:\n  preset: {base}\n  bind:\n    git-browser-keys: {{F6: yank, F7: yank}}\n    {}: {{':': open-command-palette}}\n",
                    if base == "vim" {
                        "vim-normal"
                    } else {
                        "normal"
                    }
                ),
            )],
        );
        let map = directory.clean();
        for mode in ["git-log", "git-log-select"] {
            assert_eq!(runs(&map, mode, "F6"), Some("yank"), "{base} {mode}");
            assert_eq!(runs(&map, mode, "F7"), Some("undo"), "{base} {mode}");
        }
        assert_eq!(runs(&map, "git-revision-diff", "F6"), None, "{base}");
        let exported = keymap(&crate::keymap::export::yaml(&map).unwrap());
        for mode in ["git-log", "git-log-select", "git-conflict-file"] {
            for key in ["F6", "F7", "Enter", "j"] {
                assert_eq!(
                    runs(&exported, mode, key),
                    runs(&map, mode, key),
                    "{base} {mode} {key}"
                );
            }
        }
    }
}
