// SPDX-License-Identifier: MPL-2.0
//! A longer key of the person's and the shorter key it begins with: what it
//! replaces, what stays a conflict, and what is said about each.
use super::own_presets::{Directory, runs};
use crate::command::Mode;
use crate::config::Config;
use crate::key_hints::KeyHintState;
use crate::keymap::{
    BindingScope, KeySequence, Keymap,
    configured::{CompiledKeymap, compile_configuration},
    keymap_for,
};

fn keymap(source: &str, fast: bool) -> CompiledKeymap {
    let config: Config = serde_yaml::from_str(source).unwrap();
    compile_configuration(&config, &keymap_for(fast))
}

/// What `source` compiles to, with the same reports in both fast-pane
/// variants.
fn compiled(source: &str) -> CompiledKeymap {
    let [plain, fast] = [false, true].map(|fast| keymap(source, fast));
    assert_eq!(plain.errors, fast.errors, "{source}");
    assert_eq!(plain.advice, fast.advice, "{source}");
    plain
}

#[track_caller]
fn clean(source: &str) -> CompiledKeymap {
    let compiled = compiled(source);
    assert_eq!(compiled.errors, [""; 0], "{source}");
    compiled
}

fn preset(name: &str, tables: &str) -> String {
    format!("keys: {{preset: {name}}}\nkey-tables: {{{tables}}}\n")
}

fn app(source: &str, text: &str) -> super::App {
    let mut config: Config = serde_yaml::from_str(source).unwrap();
    config.editor.scratch_markdown = false;
    let mut app = super::App::new(config, None).unwrap();
    super::seed(&mut app, text);
    app
}

fn press(app: &mut super::App, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        app.handle_input(crate::input::InputEvent::Key(*key))
            .unwrap();
    }
}

fn text(app: &super::App) -> String {
    app.active_buffer().text().to_string()
}

#[test]
fn a_longer_key_replaces_an_inherited_action_with_the_vim_preset() {
    for (table, long, short) in [
        ("vim-normal", "x x", "x"),
        ("vim-normal", "d d", "d"),
        ("text-normal", "w w", "w"),
    ] {
        let compiled = clean(&preset(
            "vim",
            &format!("{table}: {{bind: {{{long}: save}}}}"),
        ));
        let keymap = &compiled.keymap;
        for mode in ["text-normal", "markdown-normal"] {
            assert_eq!(runs(keymap, mode, long).as_deref(), Some("save"), "{mode}");
            assert_eq!(runs(keymap, mode, short), None, "{mode} {short}");
        }
        // Visual inherits its keys from elsewhere.
        assert!(runs(keymap, "text-select", short).is_some(), "{short}");
        assert_eq!(runs(keymap, "text-select", long), None, "{long}");
    }
    // A buffer type's own key still wins there, the tree's d here.
    let compiled = clean(&preset("vim", "vim-normal: {bind: {d d: save}}"));
    assert_eq!(
        runs(&compiled.keymap, "directory-tree-normal", "d").as_deref(),
        Some("directory-tree-delete")
    );
}

#[test]
fn a_longer_key_replaces_an_inherited_action_with_the_runyte_preset() {
    let compiled = clean(&preset("runyte", "text-normal: {bind: {x x: save}}"));
    // Select inherits Normal there, and with it the longer key.
    for mode in ["text-normal", "text-select", "markdown-normal"] {
        assert_eq!(
            runs(&compiled.keymap, mode, "x x").as_deref(),
            Some("save"),
            "{mode}"
        );
        assert_eq!(runs(&compiled.keymap, mode, "x"), None, "{mode}");
    }
    // Other buffer types keep the action.
    assert_eq!(
        runs(&compiled.keymap, "directory-normal", "x").as_deref(),
        Some("select-line")
    );
}

#[test]
fn a_replaced_action_is_always_reported() {
    for (name, tables, advice) in [
        (
            "runyte",
            "text-normal: {bind: {x x: save}}",
            "key-tables.text-normal.bind.x x: the key x (Select the current line, then extend downward) of table modal is hidden in this table",
        ),
        (
            "vim",
            "text-normal: {bind: {x x: save}}",
            "key-tables.text-normal.bind.x x: the key x (cut-characters) of table vim-normal is hidden in this table",
        ),
        // The Vim preset's own key in the table written, an operator here.
        (
            "vim",
            "vim-normal: {bind: {d d: save}}",
            "key-tables.vim-normal.bind.d d: the preset's own d (mode-enter delete-pending) is hidden in this table",
        ),
    ] {
        assert_eq!(clean(&preset(name, tables)).advice, [advice]);
    }
    // A null of the person's says it already.
    assert_eq!(
        clean(&preset(
            "runyte",
            "text-normal: {bind: {x: null, x x: save}}"
        ))
        .advice,
        [""; 0]
    );
}

/// A table that borrows the written one can lose another action than it does.
#[test]
fn every_action_that_is_lost_is_reported_where_it_is_lost() {
    let compiled = clean(&preset("vim", "git-lists: {bind: {y y: save}}"));
    assert_eq!(runs(&compiled.keymap, "git-log-select", "y"), None);
    assert_eq!(
        compiled.advice,
        [
            "key-tables.git-lists.bind.y y: the key y (mode-enter yank-pending) of table vim-normal is hidden in this table",
            "key-tables.git-lists.bind.y y: the key y (yank → mode-enter normal → selection-collapse-start) of table visual is hidden in git-lists-visual",
        ]
    );
    // The same action, lost in the table and in one that borrows it.
    let compiled = clean(&preset("vim", "git-lists: {bind: {Space f f: save}}"));
    assert_eq!(runs(&compiled.keymap, "git-log-select", "Space f"), None);
    assert_eq!(compiled.advice.len(), 1, "{:?}", compiled.advice);
    assert!(
        compiled.advice[0]
            .ends_with(" of table modal is hidden in this table and in git-lists-visual"),
        "{:?}",
        compiled.advice
    );
    // What one table hides already, a table inheriting it does not hide again.
    let compiled = clean(&preset(
        "runyte",
        "text-normal: {bind: {x x: save}}, text-select: {bind: {x x x: undo}}",
    ));
    assert_eq!(
        compiled.advice,
        [
            "key-tables.text-normal.bind.x x: the key x (Select the current line, then extend downward) of table modal is hidden in this table",
            "key-tables.text-select.bind.x x x: the key x x (save) of table text-normal is hidden in this table",
        ]
    );
}

#[test]
fn a_shorter_key_in_the_same_table_stays_a_conflict() {
    for (name, table, long, short) in [
        ("vim", "modal", "x x", "x"),
        ("runyte", "modal", "x x", "x"),
        ("vim", "directory-tree-normal", "d d", "d"),
    ] {
        let compiled = compiled(&preset(
            name,
            &format!("{table}: {{bind: {{{long}: yank}}}}"),
        ));
        assert_eq!(
            compiled.errors,
            [format!(
                "key-tables.{table}.bind.{long}: {short} is executable and prefixes {long} in table {table}"
            )]
        );
        assert!(runs(&compiled.keymap, table, short).is_some());
    }
    let both = compiled(&preset(
        "runyte",
        "text-normal: {bind: {x: save, x x: undo}}",
    ));
    assert_eq!(both.errors.len(), 2, "{:?}", both.errors);
    assert_eq!(
        runs(&both.keymap, "text-normal", "x").as_deref(),
        Some("select-line")
    );
}

/// The ways out are found in the keymap: the palette, what only goes back to
/// Normal, and what `Esc` does.
#[test]
fn a_longer_key_does_not_take_a_way_out() {
    for (name, table, short, from) in [
        ("vim", "text-insert", "Esc", "text-typing"),
        ("runyte", "text-insert", "Esc", "text-typing"),
        ("vim", "terminal-insert", "Ctrl-\\", "typing"),
        ("runyte", "terminal-insert", "Ctrl-\\", "typing"),
        ("vim", "vim-normal", ":", "vim-normal"),
        ("vim", "text-normal", ":", "vim-normal"),
        ("runyte", "text-normal", ":", "modal"),
        ("runyte", "text-select", "Esc", "modal"),
        ("vim", "text-select", "Esc", "visual"),
        ("vim", "text-select", "v", "visual"),
        // The table's own way out, which the preset gives it.
        ("vim", "visual", "v", "visual"),
        ("vim", "visual", "Esc", "visual"),
        ("vim", "visual-line", "V", "visual-line"),
        ("vim", "visual-block", "Ctrl-v", "visual-block"),
        // vim-normal has a v too, which enters Visual and is no way out.
        ("vim", "git-lists", "v", "visual"),
        (
            "runyte",
            "directory-tree-select",
            "Esc",
            "directory-tree-normal",
        ),
        ("runyte", "session-manager", "Ctrl-c", "list"),
    ] {
        // A letter is filter text in a list.
        let (long, action) = match table {
            "session-manager" => (format!("{short} F5"), "list-next"),
            _ => (format!("{short} x"), "pane-focus-left"),
        };
        let compiled = compiled(&preset(
            name,
            &format!("{table}: {{bind: {{'{long}': {action}}}}}"),
        ));
        let conflict = if table == from {
            format!("{short} is executable and prefixes {long} in table {table}")
        } else {
            format!("{short} is executable in table {from} and prefixes {long} in table {table}")
        };
        // As YAML needs it.
        let written = if short == ":" { "':'" } else { short };
        assert_eq!(
            compiled.errors,
            [format!(
                "key-tables.{table}.bind.{long}: {conflict}; {short} leads out of a mode or to the command palette, so it stays unless you write {written}: null in key-tables.{table}.bind"
            )],
            "{name} {table}"
        );
        assert!(runs(&compiled.keymap, table, short).is_some(), "{table}");
        // The null does what the message says.
        clean(&preset(
            name,
            &format!("{table}: {{bind: {{'{short}': null, '{long}': {action}}}}}"),
        ));
    }
}

/// With both keys the person's, the way out stays and the longer key goes.
#[test]
fn a_way_out_of_the_persons_own_is_kept() {
    let out = "Ctrl-g: {action: mode-enter, arg: normal}";
    let across = compiled(&preset(
        "runyte",
        &format!("modal: {{bind: {{{out}}}}}, text-select: {{bind: {{Ctrl-g x: save}}}}"),
    ));
    assert_eq!(
        across.errors,
        [
            "key-tables.text-select.bind.Ctrl-g x: Ctrl-g is executable in table modal and prefixes Ctrl-g x in table text-select; Ctrl-g leads out of a mode or to the command palette, so it stays unless you write Ctrl-g: null in key-tables.text-select.bind"
        ]
    );
    let within = compiled(&preset(
        "runyte",
        &format!("text-select: {{bind: {{{out}, Ctrl-g x: save}}}}"),
    ));
    assert_eq!(
        within.errors,
        [
            "key-tables.text-select.bind.Ctrl-g x: Ctrl-g is executable and prefixes Ctrl-g x in table text-select; Ctrl-g leads out of a mode or to the command palette, so it stays"
        ]
    );
    for compiled in [across, within] {
        assert_eq!(
            runs(&compiled.keymap, "text-select", "Ctrl-g").as_deref(),
            Some("mode-enter")
        );
    }
    // Without a preset, losing the palette would bring all of Runyte's back.
    let escape = "[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]";
    let compiled = compiled(&preset(
        "null",
        &format!(
            "modal: {{bind: {{':': open-command-palette}}}}, text-normal: {{bind: {{': x': save}}}}, text-select: {{bind: {{Esc: {escape}}}}}, text-insert: {{bind: {{Esc: {escape}}}}}, text-replace: {{bind: {{Esc: {escape}}}}}, terminal-typing: {{bind: {{'Ctrl-\\': {escape}}}}}"
        ),
    ));
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert_eq!(
        runs(&compiled.keymap, "text-normal", ":").as_deref(),
        Some("open-command-palette")
    );
    assert_eq!(runs(&compiled.keymap, "text-normal", "x"), None);
}

/// A way out in one of the modes that read the longer key is enough.
#[test]
fn a_way_out_of_one_mode_is_kept_in_all() {
    // F5 does what Esc does in Visual alone, which borrows git-lists.
    let compiled = compiled(&preset(
        "vim",
        "modal: {bind: {F5: selection-collapse}}, visual: {bind: {Esc: selection-collapse}}, git-lists: {bind: {F5 x: save}}",
    ));
    assert_eq!(
        compiled.errors,
        [
            "key-tables.git-lists.bind.F5 x: F5 is executable in table modal and prefixes F5 x in table git-lists; F5 leads out of a mode or to the command palette, so it stays unless you write F5: null in key-tables.git-lists.bind"
        ]
    );
    for mode in ["text-normal", "git-log-normal", "git-log-select"] {
        assert_eq!(
            runs(&compiled.keymap, mode, "F5").as_deref(),
            Some("selection-collapse"),
            "{mode}"
        );
    }
}

/// The person can null a way out that a preset file has in the same table.
#[test]
fn a_preset_files_way_out_can_be_removed_by_the_person() {
    let directory = |bind: &str| {
        Directory::new(
            &format!("keys: {{preset: mine}}\nkey-tables: {{vim-normal: {{bind: {{{bind}}}}}}}\n"),
            &[(
                "mine",
                "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {F5: {action: mode-enter, arg: normal}}}}\n",
            )],
        )
    };
    assert_eq!(
        directory("F5 x: undo").compiled().1,
        [
            "key-tables.vim-normal.bind.F5 x: F5 is executable and prefixes F5 x in table vim-normal; F5 leads out of a mode or to the command palette, so it stays unless you write F5: null in key-tables.vim-normal.bind"
        ]
    );
    let keymap = directory("F5: null, F5 x: undo").clean();
    assert_eq!(
        runs(&keymap, "text-normal", "F5 x").as_deref(),
        Some("undo")
    );
}

/// What a key does besides leaving, or a macro whose keys nobody reads, is
/// replaced like any action, and said.
#[test]
fn a_key_that_does_more_than_leave_is_replaced() {
    for (macros, short) in [
        ("", "[yank, {action: mode-enter, arg: normal}]"),
        ("macros: {out: Esc}, ", "{macro: out}"),
    ] {
        let compiled = clean(&format!(
            "keys: {{{macros}preset: runyte}}\nkey-tables: {{modal: {{bind: {{F5: {short}}}}}, text-normal: {{bind: {{F5 x: save}}}}}}\n"
        ));
        assert_eq!(compiled.advice.len(), 1, "{short}: {:?}", compiled.advice);
        assert_eq!(runs(&compiled.keymap, "text-normal", "F5"), None);
    }
}

/// A key that edits and then goes to Normal is no way out: Runyte's d.
#[test]
fn an_edit_that_ends_in_normal_can_be_replaced() {
    let compiled = clean(&preset("runyte", "text-normal: {bind: {d d: save}}"));
    assert_eq!(runs(&compiled.keymap, "text-select", "d"), None);
}

#[test]
fn a_shorter_key_names_every_table_that_needs_a_null() {
    let refused = compiled(&preset("vim", "vim-normal: {bind: {g: undo}}"));
    assert_eq!(
        refused.errors,
        [
            "key-tables.vim-normal.bind.g: g is executable in table vim-normal and prefixes g g in table changes-tree-normal; to bind g here, write g: null in key-tables.changes-tree-normal.bind and key-tables.directory-tree-normal.bind"
        ]
    );
    assert!(runs(&refused.keymap, "text-normal", "g d").is_some());
}

/// Every key of every mode, with what it runs, and the menu titles.
fn everything(keymap: &Keymap) -> Vec<String> {
    let graph = keymap.mode_graph().unwrap();
    let mut rows = Vec::new();
    for (id, mode) in graph.modes() {
        for binding in keymap.bindings_for_named_mode(id) {
            rows.push(format!(
                "{} {} {:?}",
                mode.name(),
                binding.sequence,
                binding.program
            ));
        }
    }
    for menu in keymap.namespaces() {
        rows.push(format!(
            "{:?} {:?} {:?} {} {}",
            menu.table, menu.modes, menu.scope, menu.sequence, menu.description
        ));
    }
    rows.sort();
    rows
}

#[test]
fn an_export_with_a_longer_key_loads_as_the_same_keymap() {
    for (name, tables) in [
        ("runyte", "text-normal: {bind: {x x: save, d d: undo}}"),
        ("vim", "vim-normal: {bind: {x x: save, d d: undo}}"),
        ("vim", "text-normal: {bind: {w w: save}}"),
        ("vim", "git-lists: {bind: {y y: save}}"),
        // A title on the key, which a null written out would take away.
        (
            "runyte",
            "text-normal: {bind: {x: {menu: Mine}, x x: save}}",
        ),
    ] {
        let source = preset(name, tables);
        for fast in [false, true] {
            let first = keymap(&source, fast);
            assert_eq!(first.errors, [""; 0], "{source}");
            let exported = crate::keymap::export::yaml(&first.keymap).unwrap();
            // The guide has the person name the Vim preset in the file.
            let mut document: serde_yaml::Value = serde_yaml::from_str(&exported).unwrap();
            document["keys"]["preset"] = name.into();
            let again = keymap(&serde_yaml::to_string(&document).unwrap(), fast);
            assert_eq!(again.errors, first.errors, "{source}");
            assert_eq!(again.advice, first.advice, "{source}");
            assert_eq!(everything(&again.keymap), everything(&first.keymap));
            // Nothing of the person's says null, so nothing written does.
            if name == "runyte" {
                let x = document["key-tables"]["text-normal"]["bind"].get("x");
                assert_eq!(x.is_some(), tables.contains("menu"), "{exported}");
            }
        }
    }
}

/// A preset file's keys follow the same rule, and are reported with its name.
#[test]
fn a_preset_files_longer_key_replaces_an_inherited_action() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: runyte}\nkey-tables: {text-normal: {bind: {x x: save}}}\n",
        )],
    );
    let keymap = directory.clean();
    assert_eq!(runs(&keymap, "text-normal", "x x").as_deref(), Some("save"));
    assert_eq!(runs(&keymap, "text-normal", "x"), None);
    let advice = compile_configuration(&directory.config(), &keymap_for(false)).advice;
    assert_eq!(advice.len(), 1, "{advice:?}");
    assert!(
        advice[0].starts_with("presets.d/mine.yaml: key-tables.text-normal.bind.x x: the key x "),
        "{advice:?}"
    );
}

/// The advice about a preset file's key follows what the person writes over it.
#[test]
fn a_preset_files_advice_is_about_the_final_keymap() {
    let check = |base: &str, table: &str, person: &str, x: Option<&str>, advice: &[&str]| {
        let bind = if person.is_empty() {
            String::new()
        } else {
            format!("key-tables: {{{table}: {{bind: {{{person}}}}}}}\n")
        };
        let directory = Directory::new(
            &format!("keys: {{preset: mine}}\n{bind}"),
            &[(
                "mine",
                &format!(
                    "keys: {{preset: {base}}}\nkey-tables: {{{table}: {{bind: {{x x: undo}}}}}}\n"
                ),
            )],
        );
        assert_eq!(
            runs(&directory.clean(), "text-normal", "x").as_deref(),
            x,
            "{person}"
        );
        assert_eq!(
            compile_configuration(&directory.config(), &keymap_for(false)).advice,
            advice,
            "{base} {person}"
        );
    };
    let modal = "presets.d/mine.yaml: key-tables.text-normal.bind.x x: the key x (Select the current line, then extend downward) of table modal is hidden in this table";
    check("runyte", "text-normal", "", None, &[modal]);
    check("runyte", "text-normal", "F9: save", None, &[modal]);
    check(
        "runyte",
        "text-normal",
        "x x: null",
        Some("select-line"),
        &[],
    );
    check("runyte", "text-normal", "x: save", Some("save"), &[]);
    // The file's key is hidden itself, so the person's is what hides x.
    check(
        "runyte",
        "text-normal",
        "x x x: save",
        None,
        &[
            "key-tables.text-normal.bind.x x x: the key x (Select the current line, then extend downward) of table modal is hidden in this table",
            "key-tables.text-normal.bind.x x x: the preset's own x x (undo) is hidden in this table",
        ],
    );
    let own = "presets.d/mine.yaml: key-tables.vim-normal.bind.x x: the preset's own x (cut-characters) is hidden in this table";
    check("vim", "vim-normal", "", None, &[own]);
    check(
        "vim",
        "vim-normal",
        "x x: null",
        Some("cut-characters"),
        &[],
    );
}

#[test]
fn the_longer_key_runs_and_its_first_key_waits() {
    // Vim: x x undoes, x alone waits, and Visual keeps its x.
    let mut app = app(
        &preset("vim", "vim-normal: {bind: {x x: undo}}"),
        "alpha beta\n",
    );
    press(&mut app, "i Z Esc");
    assert_eq!(text(&app), "Zalpha beta\n");
    press(&mut app, "x");
    assert_eq!(text(&app), "Zalpha beta\n");
    press(&mut app, "x");
    assert_eq!(text(&app), "alpha beta\n");
    press(&mut app, "0 v x");
    assert_eq!(text(&app), "lpha beta\n");

    // Runyte.
    let mut app = self::app(
        &preset("runyte", "text-normal: {bind: {x x: undo}}"),
        "alpha\n",
    );
    press(&mut app, "i Z Esc");
    let before = app.active().selection.clone();
    press(&mut app, "x");
    assert_eq!(text(&app), "Zalpha\n");
    assert_eq!(app.active().selection, before, "x selected the line");
    press(&mut app, "x");
    assert_eq!(text(&app), "alpha\n");
}

/// Help, the hints and `:describe-key` say what the key does.
#[test]
fn discovery_shows_the_prefix_and_not_the_replaced_action() {
    for (name, table, replaced) in [
        ("runyte", "text-normal", "Select the current line"),
        ("vim", "vim-normal", "cut-characters"),
    ] {
        let mut app = app(
            &preset(name, &format!("{table}: {{bind: {{x x: save}}}}")),
            "alpha\n",
        );
        let help = crate::help::render(
            crate::help::HelpTopic::Text,
            crate::command::GrammarKind::Runyte,
            BindingScope::Global,
            app.keymap(),
            false,
        );
        let row = |key: &str| {
            help.lines()
                .filter(|line| line.trim_start().starts_with(&format!("{key} ")))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        // One row for the prefix, as for any menu.
        let rows = row("x");
        assert!(rows.iter().any(|line| line.contains("x …")), "{help}");
        assert!(!rows.iter().any(|line| line.contains(replaced)), "{rows:?}");

        let mut hints = KeyHintState::default();
        hints.observe(
            KeySequence::parse("x").unwrap().as_slice()[0],
            Mode::Normal,
            app.keymap(),
        );
        let rows = hints
            .rows(app.keymap(), Mode::Normal)
            .into_iter()
            .map(|row| row.sequence.to_string())
            .collect::<Vec<_>>();
        assert_eq!(rows, ["x x"]);

        app.execute_command(crate::command::discovery::DESCRIBE_KEY)
            .unwrap();
        press(&mut app, "x");
        assert_eq!(app.status, "Describe key: x … · Esc cancels");
        press(&mut app, "x");
        assert!(app.describe_key.is_none());
        assert!(text(&app).contains("save"), "{}", text(&app));
    }
}
