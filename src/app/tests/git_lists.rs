// SPDX-License-Identifier: MPL-2.0
//! Keys that every Git list shares: `key-tables.git-lists.bind`.

use super::git_merges::MergeFixture;
use super::late_answers::git_app;
use super::late_git_pages::{PAGES, before, changed, reply};
use super::own_presets::{Directory, runs};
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
const EMPTY: &str = "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette}}}";
const PRESETS: [&str; 3] = ["keys: {preset: runyte}", "keys: {preset: vim}", EMPTY];

#[track_caller]
fn compiled(config: &Config, fast: bool) -> std::sync::Arc<Keymap> {
    let compiled = compile_configuration(config, &crate::keymap::keymap_for(fast));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    compiled.keymap
}

#[track_caller]
fn keymap(source: &str) -> std::sync::Arc<Keymap> {
    compiled(&serde_yaml::from_str(source).unwrap(), false)
}

/// Both presets with the same shared keys, for the tests that press them.
static SHARED: std::sync::LazyLock<[(&str, std::sync::Arc<Keymap>); 2]> =
    std::sync::LazyLock::new(|| {
        ["runyte", "vim"].map(|preset| {
            let keymap = keymap(&format!(
                "
keys:
  preset: {preset}
key-tables:
  git-lists:
    bind:
      F6: {{steps: [move-down], description: Shared row}}
      F7 a: yank
      Alt-j: move-down
      Alt-k: move-up
      b: move-down
      Esc: move-down
"
            ));
            (preset, keymap)
        })
    });

/// Whether the shared F6 works where the person is.
fn bound(app: &App) -> bool {
    matches!(
        app.lookup_active_binding(&KeySequence::parse("F6").unwrap()),
        Lookup::Exact(_)
    )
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
            format!(
                "{name}-normal: {{inherits: vim-normal}}\n{name}-select: {{inherits: visual}}\n"
            )
        } else {
            format!("{name}-normal: {{inherits: modal}}\n")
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
            "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {F6: yank}}, visual: {bind: {F7: yank}}}\n",
        )],
    );
    // Whether the configuration is on the Vim preset, and whether to compare
    // the keymap with fast pane keys too.
    for (vim, both, config) in [
        (false, true, inline("{}")),
        (
            false,
            false,
            inline(
                "editor: {selecting_motions: false}\n\
                 keys: {variables: {Leader: F9}}\n\
                 key-tables: {modal: {bind: {j: null, x: undo}}}",
            ),
        ),
        (false, true, inline(EMPTY)),
        (true, true, inline("keys: {preset: vim}")),
        (true, false, file.config()),
    ] {
        let mut former = config.clone();
        let tables = former
            .tables
            .get_or_insert_with(|| serde_yaml::Mapping::new().into());
        for (name, parents) in former_parents(vim).as_mapping().unwrap() {
            tables[name.as_str().unwrap()]["inherits"] = parents["inherits"].clone();
        }
        for fast in [false, true].into_iter().take(1 + usize::from(both)) {
            let (now, former) = (compiled(&config, fast), compiled(&former, fast));
            // The reference does without the table, so the two differ in
            // nothing but where the modes inherit from.
            let graph = former.mode_graph().unwrap();
            for name in BROWSERS.map(BindingScope::name) {
                for mode in [format!("{name}-normal"), format!("{name}-select")] {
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
            let (now, former) = (behaviours(&now), behaviours(&former));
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
        let mut source: serde_yaml::Value = serde_yaml::from_str(preset).unwrap();
        source["key-tables"]["git-lists"]["bind"] =
            serde_yaml::from_str("{F6: move-down}").unwrap();
        let keymap = compiled(&serde_yaml::from_value(source).unwrap(), false);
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
        let mut expected = BTreeSet::from(["git-lists".to_owned()]);
        if preset.contains("vim") {
            expected.insert("git-lists-visual".into());
        }
        for name in BROWSERS.map(BindingScope::name) {
            expected.extend([format!("{name}-normal"), format!("{name}-select")]);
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
            for mode in [format!("{excluded}-normal"), format!("{excluded}-select")] {
                assert_eq!(runs(&keymap, &mode, "F6"), None, "{preset}: {mode}");
            }
        }
    }
}

#[test]
fn a_buffer_types_own_keys_win_over_the_shared_ones() {
    const BIND: &str = "
key-tables:
  modal: {bind: {F8: yank}}
  git-lists: {bind: {F6: yank, F7: yank, F8: undo, F9 a: yank, Enter: undo, Ctrl-n: undo, Ctrl-d: null, g: undo, d: undo}}
  git-log-normal: {bind: {F6: redo, F7: null, F9: redo}}
";
    // `g` in the shared table hides the Goto menu there, which is said.
    let hiding = |source: String| {
        let config: Config = serde_yaml::from_str(&source).unwrap();
        let compiled = compile_configuration(&config, &crate::keymap::keymap_for(false));
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        // And the keys of the shared table a Git list's own keys hide there.
        assert_eq!(
            compiled.advice[0],
            "key-tables.git-lists.bind.g: the menu g (Goto) of table modal is hidden in this table"
        );
        assert!(
            compiled.advice[1..]
                .iter()
                .all(|line| line.contains("has the preset's") && line.contains("comes first there")),
            "{:?}",
            compiled.advice
        );
        compiled.keymap
    };
    let runyte = hiding(format!("keys:\n  preset: runyte{BIND}"));
    let vim = hiding(format!("keys:\n  preset: vim{BIND}"));
    // The key, and what it runs in the log's Normal mode, in its Select or
    // Visual mode with each preset, and in the branch list.
    for (key, normal, select, visual, branches) in [
        ("F6", Some("redo"), Some("redo"), Some("yank"), Some("yank")),
        ("F7", None, None, Some("yank"), Some("yank")),
        ("F9 a", None, None, Some("yank"), Some("yank")),
        // The shared table wins over `modal` and over Vim's keys.
        ("F8", Some("undo"), Some("undo"), Some("undo"), Some("undo")),
        ("Ctrl-d", None, None, None, None),
        ("g g", None, None, None, None),
        ("g", Some("undo"), Some("undo"), Some("undo"), Some("undo")),
        ("d", Some("undo"), Some("undo"), Some("undo"), Some("undo")),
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
            assert_eq!(
                runs(keymap, "git-log-normal", key).as_deref(),
                normal,
                "{key}"
            );
            assert_eq!(
                runs(keymap, "git-log-select", key).as_deref(),
                select,
                "{key}"
            );
            assert_eq!(
                runs(keymap, "git-branches-normal", key).as_deref(),
                branches,
                "{key}"
            );
        }
    }
    for (keymap, text) in [(&runyte, "text-normal"), (&vim, "vim-normal")] {
        // The stash list has no Enter of its own.
        assert_eq!(
            runs(keymap, "git-stash-normal", "Enter").as_deref(),
            Some("undo")
        );
        assert_eq!(
            runs(keymap, "git-stash-select", "Enter").as_deref(),
            Some("undo")
        );
        // What the table removes or replaces stays elsewhere.
        for mode in [
            text,
            "directory-normal",
            "git-revision-diff-normal",
            "git-conflict-file-normal",
        ] {
            assert_eq!(runs(keymap, mode, "F8").as_deref(), Some("yank"), "{mode}");
            assert!(runs(keymap, mode, "Ctrl-d").is_some(), "{mode}");
            assert!(runs(keymap, mode, "g g").is_some(), "{mode}");
        }
    }
    // Visual can have keys and nulls of its own.
    let vim = keymap(
        "keys: {preset: vim}\nkey-tables: {git-lists: {bind: {F6: yank, F7: yank}}, git-log-select: {bind: {F6: redo, F7: null}}}",
    );
    assert_eq!(runs(&vim, "git-log-select", "F6").as_deref(), Some("redo"));
    assert_eq!(runs(&vim, "git-log-select", "F7"), None);
    assert_eq!(runs(&vim, "git-log-normal", "F6").as_deref(), Some("yank"));
}

#[test]
fn vims_visual_takes_the_shared_keys_and_nothing_else_of_normal() {
    let keymap = keymap(
        "key-tables: {vim-normal: {bind: {F5: yank}}, git-lists: {selection-extent: linewise, display-name: MINE, bind: {F6: yank}}, visual: {bind: {F7: yank}}}\n\
         keys: {preset: vim}",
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
            .position(|line| line.starts_with("F6 in git-lists: "))
            .unwrap();
        lines.remove(shared);
        assert_eq!(lines, behaviour(&keymap, visual), "{select}");
    }
}

#[test]
fn the_shared_keys_work_in_every_open_git_browser() {
    let fixture = changed();
    let mut seen = BTreeSet::new();
    let mut check = |app: &mut App| {
        let scope = app.key_binding_scope();
        seen.insert(scope.name());
        for (preset, map) in SHARED.iter() {
            app.set_keymap(map.clone());
            assert_eq!(bound(app), BROWSERS.contains(&scope), "{preset}: {scope:?}");
        }
    };
    // The search for a commit is a list over the buffer.
    for page in PAGES
        .iter()
        .filter(|page| page.name != "git-search-commits")
    {
        let (mut app, operations) = before(&fixture, page);
        (page.ask)(&mut app);
        reply(&fixture, &mut app, &operations);
        assert!((page.is_open)(&app), "{}: {}", page.name, app.status);
        check(&mut app);
    }
    let (mut app, _operations) = git_app(&fixture);
    check(&mut app);
    app.execute_command("git-status").unwrap();
    check(&mut app);
    for scope in BROWSERS {
        assert!(seen.contains(scope.name()), "{scope:?} in {seen:?}");
    }
    for other in ["global", "diff", "git-revision-diff"] {
        assert!(seen.contains(other), "{other} in {seen:?}");
    }
}

/// A key of the shared table does in the branch list what the preset's key
/// for the same action does, also once a selection is being extended.
#[test]
fn a_shared_motion_moves_and_extends_like_the_presets_own() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, _operations) = fixture.app();
    assert_eq!(app.key_binding_scope(), BindingScope::GitBranches);
    for ((preset, map), mode) in SHARED.iter().zip(["SEL", "VISUAL"]) {
        app.set_keymap(map.clone());
        let mut run = |keys: &str| {
            app.enter_normal_mode();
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
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    assert_eq!(app.key_binding_scope(), BindingScope::GitMergeReview);
    for (preset, map) in SHARED.iter() {
        app.set_keymap(map.clone());
        assert!(!bound(&app), "{preset}");
        for mode in ["git-merge-review-normal", "git-merge-input-normal"] {
            assert_eq!(
                runs(map, mode, "Esc").as_deref(),
                Some("git-review-cancel"),
                "{preset} {mode}"
            );
        }
    }
    // What is typed to acknowledge a merge is text.
    let review = app.merge_ui.review.as_mut().unwrap();
    review.requires_ack = true;
    review.focus = review.rows.len();
    assert_eq!(app.key_binding_scope(), BindingScope::GitMergeInput);
    for ((preset, map), typed) in SHARED.iter().zip(["bcab", "bcabbcab"]) {
        app.set_keymap(map.clone());
        assert!(!bound(&app), "{preset}");
        type_text(&mut app, "bcab");
        assert_eq!(app.merge_ui.review.as_ref().unwrap().acknowledgment, typed);
    }
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.merge_ui.review.is_none());
    assert!(operations.try_recv().is_err());

    let fixture = MergeFixture::new(true, true);
    let (mut app, _operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    for (scope, shared) in [
        (BindingScope::GitConflicts, true),
        (BindingScope::GitConflictFile, false),
    ] {
        if !shared {
            app.open_file(fixture.0.join("file")).unwrap();
        }
        assert_eq!(app.key_binding_scope(), scope);
        for (preset, map) in SHARED.iter() {
            app.set_keymap(map.clone());
            assert_eq!(bound(&app), shared, "{preset}: {scope:?}");
        }
    }
}

#[test]
fn help_hints_and_discovery_show_the_shared_keys() {
    const RUNYTE: [&str; 2] = [
        "git-branches-normal → git-lists → modal → common",
        "git-branches-select → git-branches-normal → git-lists → modal → common",
    ];
    const VIM: [&str; 2] = [
        "git-branches-normal → git-lists → vim-normal → vim-nav → modal → common",
        "git-branches-select → git-lists-visual → visual → vim-visual-objects → vim-visual-base → vim-nav → modal → common",
    ];
    let fixture = MergeFixture::new(true, false);
    let (mut app, _operations) = fixture.app();
    let branches = app.active().buffer;
    for ((preset, map), chains) in SHARED.iter().zip([RUNYTE, VIM]) {
        app.set_keymap(map.clone());
        for (keys, chain) in ["", "v"].into_iter().zip(chains) {
            // The branch list again, in Normal or in Select.
            let mut in_branches = |run: fn(&mut App)| {
                app.active_mut().retarget(branches);
                app.enter_normal_mode();
                type_text(&mut app, keys);
                assert_eq!(app.key_binding_scope(), BindingScope::GitBranches);
                run(&mut app);
                app.active_buffer().text().to_string()
            };
            let text = in_branches(|app| {
                app.execute_command("describe-mode").unwrap();
            });
            assert!(text.contains(&format!("Inheritance: {chain}\n")), "{text}");

            let text = in_branches(|app| {
                app.execute_command(crate::command::discovery::DESCRIBE_KEY)
                    .unwrap();
                key(app, KeyCode::Function(6), Modifiers::NONE);
            });
            assert!(
                text.contains("Supplying mode: git-lists\n"),
                "{preset} {keys:?}: {text}"
            );
            assert!(text.contains("key-tables.git-lists.bind.F6"), "{text}");

            let text = in_branches(|app| app.open_help());
            assert!(
                text.lines()
                    .any(|line| line.contains("F6") && line.contains("Shared row")),
                "{preset} {keys:?}: {text}"
            );

            in_branches(|_| {});
            let mut hints = crate::key_hints::KeyHintState::default();
            let (mode, scope) = (app.mode, app.key_binding_scope());
            let id = app.current_binding_mode();
            let f7 = KeyStroke::plain(KeyCode::Function(7));
            hints.observe_named(f7, mode, scope, id, app.keymap());
            let rows = hints.rows_named(app.keymap(), mode, scope, id);
            assert_eq!(rows.len(), 1, "{preset} {keys:?}: {rows:?}");
        }
    }
    // Outside the Git browsers, none of it is shown.
    for (_, map) in SHARED.iter() {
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
        let mut source: serde_yaml::Value = serde_yaml::from_str(preset).unwrap();
        source["key-tables"]["git-lists"]["bind"] =
            serde_yaml::from_str("{F6: yank, Tab: yank, F7: {action: mode-enter, arg: missing}}")
                .unwrap();
        let config = serde_yaml::from_value(source).unwrap();
        let compiled = compile_configuration(&config, crate::keymap::default_keymap());
        assert_eq!(compiled.errors.len(), 2, "{:?}", compiled.errors);
        for key in ["Tab", "F7"] {
            let start = format!("key-tables.git-lists.bind.{key}: ");
            assert!(
                compiled
                    .errors
                    .iter()
                    .any(|error| error.starts_with(&start)),
                "{:?}",
                compiled.errors
            );
        }
        for mode in ["git-log-normal", "git-log-select"] {
            assert_eq!(
                runs(&compiled.keymap, mode, "F6").as_deref(),
                Some("yank"),
                "{mode}"
            );
            assert_eq!(runs(&compiled.keymap, mode, "F7"), None, "{mode}");
        }
    }
}

#[test]
fn modes_a_configuration_already_has_keep_working() {
    // Modes given another parent leave the shared table.
    let map =
        keymap("key-tables: {git-lists: {bind: {F6: yank}}, git-log-normal: {inherits: modal}}");
    assert_eq!(runs(&map, "git-log-normal", "F6"), None);
    assert_eq!(runs(&map, "git-log-select", "F6"), None);
    assert_eq!(
        runs(&map, "git-status-normal", "F6").as_deref(),
        Some("yank")
    );
    let map = keymap(
        "key-tables: {git-lists: {bind: {F6: yank}}, git-log-normal: {inherits: vim-normal}}\nkeys: {preset: vim}",
    );
    assert_eq!(runs(&map, "git-log-normal", "F6"), None);
    assert_eq!(runs(&map, "git-log-select", "F6").as_deref(), Some("yank"));

    // A mode of that name is now the presets' own, with what it has on top.
    for (preset, declared) in [("runyte", ""), ("vim", "inherits: vim-normal, ")] {
        let map = keymap(&format!(
            "key-tables: {{git-lists: {{{declared}bind: {{F6: yank}}}}, git-log-normal: {{inherits: git-lists}}}}\n\
             keys: {{preset: {preset}}}"
        ));
        for mode in ["git-log-normal", "git-log-select", "git-status-normal"] {
            assert_eq!(
                runs(&map, mode, "F6").as_deref(),
                Some("yank"),
                "{preset} {mode}"
            );
            assert_eq!(
                runs(&map, mode, "Space g l").as_deref(),
                Some("git-log"),
                "{mode}"
            );
        }
    }

    // One below a Git browser can't be its parent too. The keys stay.
    let config: Config = serde_yaml::from_str(
        "key-tables: {git-lists: {inherits: git-log-normal, bind: {F6: yank}}}",
    )
    .unwrap();
    let compiled = compile_configuration(&config, crate::keymap::default_keymap());
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert!(
        compiled.errors[0].contains("cycle"),
        "{:?}",
        compiled.errors
    );
    assert_eq!(
        runs(&compiled.keymap, "git-log-normal", "F6").as_deref(),
        Some("yank")
    );
}

#[test]
fn a_preset_file_and_an_exported_keymap_have_the_shared_table() {
    for (base, normal) in [
        ("runyte", "text-normal"),
        ("vim", "vim-normal"),
        ("null", "text-normal"),
    ] {
        // Without a preset, the way out of the other modes is written too.
        let escape = if base == "null" {
            "  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n"
        } else {
            ""
        };
        let directory = Directory::new(
            "keys: {preset: mine}\nkey-tables: {git-lists: {bind: {F7: undo}}}\n",
            &[(
                "mine",
                &format!(
                    "keys:\n  preset: {base}\nkey-tables:\n  git-lists: {{bind: {{F6: yank, F7: yank}}}}\n  {normal}: {{bind: {{':': open-command-palette}}}}\n{escape}"
                ),
            )],
        );
        let map = compiled(&directory.config(), false);
        for mode in ["git-log-normal", "git-log-select"] {
            assert_eq!(runs(&map, mode, "F6").as_deref(), Some("yank"), "{base}");
            assert_eq!(runs(&map, mode, "F7").as_deref(), Some("undo"), "{base}");
        }
        assert_eq!(runs(&map, "git-revision-diff-normal", "F6"), None, "{base}");
        // The Vim preset has both ways to the table, the parent and the import.
        if base == "vim" {
            let exported = keymap(&crate::keymap::export::yaml(&map).unwrap());
            for mode in [
                "git-log-normal",
                "git-log-select",
                "git-conflict-file-normal",
            ] {
                for key in ["F6", "F7", "Enter", "j"] {
                    assert_eq!(
                        runs(&exported, mode, key),
                        runs(&map, mode, key),
                        "{mode} {key}"
                    );
                }
            }
        }
    }
}

/// Without a preset, the Git browsers keep the built-in keys they inherited.
/// The shared table replaces and removes those as well.
#[test]
fn the_shared_table_changes_the_keys_kept_without_a_preset() {
    let kept = keymap(EMPTY);
    let map = keymap(
        "keys: {preset: null}\n\
         key-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette}}, git-lists: {bind: {j: undo, k: null}}, git-log-normal: {bind: {k: redo}}}",
    );
    for name in BROWSERS.map(BindingScope::name) {
        for mode in [format!("{name}-normal"), format!("{name}-select")] {
            for (key, action) in [("j", "move-down"), ("k", "move-up")] {
                assert_eq!(runs(&kept, &mode, key).as_deref(), Some(action), "{mode}");
            }
            let k = (name == "git-log").then_some("redo");
            assert_eq!(runs(&map, &mode, "j").as_deref(), Some("undo"), "{mode}");
            assert_eq!(runs(&map, &mode, "k").as_deref(), k, "{mode}");
            assert_eq!(
                runs(&map, &mode, "h").as_deref(),
                Some("move-left"),
                "{mode}"
            );
        }
    }
    for mode in [
        "directory-normal",
        "git-revision-diff-normal",
        "git-conflict-file-select",
    ] {
        assert_eq!(
            runs(&map, mode, "j").as_deref(),
            Some("move-down"),
            "{mode}"
        );
        assert_eq!(runs(&map, mode, "k").as_deref(), Some("move-up"), "{mode}");
    }
}
