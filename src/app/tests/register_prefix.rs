// SPDX-License-Identifier: MPL-2.0

//! How long a register chosen with `"` lasts: until the next command, or until
//! that command is abandoned and its count with it.

use super::*;

struct Preset {
    name: &'static str,
    normal: &'static str,
    /// Deletes into the chosen register.
    delete: &'static str,
}

const RUNYTE: Preset = Preset {
    name: "runyte",
    normal: "text-normal",
    delete: "d",
};

const VIM: Preset = Preset {
    name: "vim",
    normal: "vim-normal",
    delete: "d d",
};

fn editor(preset: &Preset, bindings: &str) -> App {
    let Preset { name, normal, .. } = preset;
    let mut config: Config = serde_yaml::from_str(&format!(
        "keys:\n  preset: {name}\nkey-tables:\n  {normal}: {{bind: {{{bindings}}}}}\n"
    ))
    .unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    start(&mut app);
    app
}

/// Puts the editor back in Normal with no register chosen or written. Building
/// one for every case is slow.
fn start(app: &mut App) {
    app.activate_pane(0);
    app.active_mut().buffer = 0;
    keys(app, "Esc Esc");
    let end = app.active_buffer().len_chars();
    let text = "one two\nthree\nfour\nfive\nsix\n";
    app.apply_to_buffer(0, &Transaction::change(0, end, text));
    app.buffers[0].commit_undo_group();
    app.active_mut().replace_selection(Selection::point(0));
    app.registers.clear();
    app.drop_register_prefix();
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

/// Whether `delete` writes register `a`.
fn deletes_into_a(app: &mut App, delete: &str) -> bool {
    app.registers.clear();
    keys(app, delete);
    assert!(app.registers.contains_key(&'"'), "{}", app.status);
    app.registers.contains_key(&'a')
}

#[test]
fn a_register_goes_with_the_command_it_was_chosen_for() {
    let normal = [
        // The next command uses it, whichever side its count is on.
        ("\" a", true),
        ("\" a 2", true),
        ("2 \" a", true),
        ("\" b \" a", true),
        // Taking back a key is not cancelling.
        ("\" a g Backspace", true),
        ("\" a 2 g Backspace", true),
        // Cancelled.
        ("\" a Esc", false),
        ("\" a 3 Esc", false),
        ("2 \" a 3 Esc", false),
        ("\" a g Esc", false),
        ("\" a 3 g Esc", false),
        ("\" a Space Esc", false),
        ("\" a f Esc", false),
        ("\" a f Left", false),
        ("\" a \" Esc", false),
        ("\" a \" Left", false),
        ("\" a : Esc", false),
        ("\" a / Esc", false),
        ("\" a / q q Enter", false),
        // Unbound.
        ("\" a F12", false),
        ("\" a 3 F12", false),
        ("\" a g F12", false),
        // Refused or failed.
        ("\" a f q", false),
        // Another command ran.
        ("\" a l", false),
        ("\" a 2 l", false),
    ];
    let selecting = [
        ("v \" a", true),
        ("v l \" a", true),
        ("v \" a 2", true),
        ("v \" a 3 Esc", false),
        ("v \" a g Esc", false),
        ("v \" a F12", false),
        ("v \" a g F12", false),
        ("v \" a l", false),
    ];
    let operator = [
        ("\" a d Esc", false),
        ("\" a d F12", false),
        ("\" a d 3 Esc", false),
        ("\" a d g Esc", false),
    ];
    let mut wrong = Vec::new();
    for preset in [RUNYTE, VIM] {
        let mut app = editor(&preset, "");
        let vim = preset.name == "vim";
        let cases = (normal.iter().map(|case| (case, preset.delete)))
            // `d` deletes a selection in both presets. Vim's Escape after a
            // count leaves Visual.
            .chain(selecting.iter().map(|case| {
                let left = case.0 == "v \" a 3 Esc";
                (case, if left { preset.delete } else { "d" })
            }))
            .chain(
                operator
                    .iter()
                    .filter(|_| vim)
                    .map(|case| (case, preset.delete)),
            );
        for (&(input, kept), delete) in cases {
            start(&mut app);
            keys(&mut app, input);
            if deletes_into_a(&mut app, delete) != kept {
                wrong.push(format!("{}: {input}", preset.name));
            }

            // Replayed keys leave what typed ones do.
            start(&mut app);
            let recorded = crate::keymap::KeySequence::parse(input).unwrap();
            let recorded = recorded.as_slice().iter().copied().map(InputEvent::Key);
            app.macros.insert('m', recorded.collect());
            app.replay_macro('m', 1).unwrap();
            finish_macro_replay(&mut app);
            if deletes_into_a(&mut app, delete) != kept {
                wrong.push(format!("{}: {input}, replayed", preset.name));
            }
        }

        // A repeat uses the register its change was given, not a cancelled one.
        let delete = preset.delete;
        for input in ["\" a 3 Esc", "\" a g Esc", "\" a F12"] {
            start(&mut app);
            keys(&mut app, &format!("{delete} {input} ."));
            finish_macro_replay(&mut app);
            if app.registers.contains_key(&'a') {
                wrong.push(format!("{}: {input} .", preset.name));
            }
        }
        for input in ["\" \" 3 Esc", "\" \" F12", "\" b 3 Esc", "\" b \" Esc"] {
            start(&mut app);
            keys(&mut app, &format!("\" a {delete}"));
            app.registers.clear();
            keys(&mut app, &format!("{input} ."));
            finish_macro_replay(&mut app);
            if !app.registers.contains_key(&'a') || app.registers.contains_key(&'b') {
                wrong.push(format!("{}: \" a {delete} {input} .", preset.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_register_stays_behind_when_the_editor_moves_on() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("other.txt");
    fs::write(&path, "other\n".repeat(20)).unwrap();
    let click = |app: &mut App| {
        let area = Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        };
        let view = app.prepare_view(FrameGeometry {
            screen: area,
            editor: area,
            status: Rect::default(),
            message: Rect::default(),
        });
        let body = view.pane(app.active_pane).unwrap().body;
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column: body.x + 8,
                row: body.y + 1,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
    };
    let pane = |app: &mut App| {
        let other = *app.panes.keys().find(|id| **id != app.active_pane).unwrap();
        app.activate_pane(other);
    };
    let buffer = |app: &mut App| app.open_file(path.clone()).unwrap();
    let bindings = |app: &mut App| app.set_keymap(app.keymap.clone());
    let configuration = |app: &mut App| app.sync_keymap();
    type Step<'a> = (&'a str, &'a dyn Fn(&mut App));
    let steps: [Step<'_>; 5] = [
        ("click", &click),
        ("pane", &pane),
        ("buffer", &buffer),
        ("bindings", &bindings),
        ("configuration", &configuration),
    ];
    let mut wrong = Vec::new();
    for preset in [RUNYTE, VIM] {
        let mut app = editor(&preset, "");
        app.split(crate::layout::Axis::Vertical, None).unwrap();
        for (name, step) in steps {
            for input in ["\" a", "\" a 2"] {
                start(&mut app);
                keys(&mut app, input);
                step(&mut app);
                if deletes_into_a(&mut app, preset.delete) {
                    wrong.push(format!("{}: {input}, {name}", preset.name));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_register_chosen_by_a_program_lasts_as_one_chosen_by_hand() {
    let mut wrong = Vec::new();
    for preset in [RUNYTE, VIM] {
        let mut app = editor(
            &preset,
            "F5: [{action: register-select, arg: a}, {action: find-next-char, arg: z}], \
             F6: [{action: register-select, arg: a}, move-right], \
             F7: [{action: register-select, arg: a}, pane-next], \
             F8: [{action: register-select, arg: a}, pane-next, {if: {mode: normal}, then: [yank], else: []}]",
        );
        app.split(crate::layout::Axis::Vertical, None).unwrap();
        for (input, kept) in [
            ("F5", false),
            ("F6", true),
            ("F6 F12", false),
            ("F7", false),
        ] {
            start(&mut app);
            keys(&mut app, input);
            if deletes_into_a(&mut app, preset.delete) != kept {
                wrong.push(format!("{}: {input}", preset.name));
            }
        }
        // The program's own steps use it in the pane they moved to.
        start(&mut app);
        keys(&mut app, "F8");
        if !app.registers.contains_key(&'a') {
            wrong.push(format!("{}: F8", preset.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn one_command_mode_waits_for_a_chosen_register() {
    let mut wrong = Vec::new();
    let mut app = editor(&VIM, "");
    for (input, waits) in [
        ("\" a", true),
        ("\" a 2", true),
        ("\" a g Backspace", true),
        ("\" a 3 Esc", false),
        ("\" a g Esc", false),
        ("\" a F12", false),
        ("\" a \" Esc", false),
    ] {
        start(&mut app);
        keys(&mut app, &format!("i Ctrl-o {input}"));
        if (app.mode == Mode::Normal) != waits || (app.selected_register == 'a') != waits {
            wrong.push(input);
        }
        if waits && !(deletes_into_a(&mut app, "d d") && app.mode == Mode::Insert) {
            wrong.push(input);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
