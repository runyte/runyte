// SPDX-License-Identifier: MPL-2.0

//! Maximizing a pane is presentation: the editable buffer and split tree below
//! it keep their identities while one pane temporarily fills the UI. `:zen`
//! centres its text at a fixed width, `:zen-left` and `:zen-right` put the same
//! column against one side, and `:fullscreen` gives the pane the whole area
//! and leaves its content laid out exactly as it is in a split.

use runyte::test_support::isolated_startup_config;

use ratatui::layout::Rect;
use runyte::{
    app::{App, CommandOutcome, MaximizedView, PreparedView},
    command::{CommandExecutionContext, CommandInvocation, EditorCommand, parse_colon_command},
    config::Config,
    input::{InputEvent, KeyCode, KeyStroke, Modifiers},
    ui,
};

fn run(app: &mut App, command: EditorCommand) {
    app.execute(CommandInvocation::editor(command, CommandExecutionContext::default()).unwrap())
        .unwrap();
}

fn finish_macro_replay(app: &mut App) {
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
    }
}

fn press(app: &mut App, code: KeyCode, modifiers: Modifiers) {
    app.handle_key(KeyStroke::new(code, modifiers)).unwrap();
}

fn prepare(app: &mut App, width: u16, height: u16) -> PreparedView {
    app.prepare_view(ui::frame_geometry(Rect::new(0, 0, width, height)))
}

#[test]
fn zen_maximizes_the_active_pane_and_the_second_toggle_restores_the_split_tree() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let zen_pane = app.active_pane;
    let layout = format!("{:?}", app.layout);

    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    let focused = prepare(&mut app, 220, 40);

    assert_eq!(focused.panes.len(), 1);
    assert_eq!(focused.panes[0].pane_id, zen_pane);
    assert_eq!(focused.panes[0].area, focused.geometry.editor);
    assert_eq!(focused.panes[0].text_width, 100);
    assert_eq!(focused.panes[0].content_indent, 59);
    assert_eq!(app.panes.len(), 2, "the hidden pane remains alive");
    assert_eq!(format!("{:?}", app.layout), layout);

    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    let restored = prepare(&mut app, 220, 40);

    assert_eq!(restored.panes.len(), 2);
    assert_eq!(app.panes.len(), 2);
    assert_eq!(format!("{:?}", app.layout), layout);
}

#[test]
fn zen_keeps_the_buffer_editable_and_does_not_move_as_text_changes() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    let before = prepare(&mut app, 160, 30).panes[0].clone();

    app.execute(
        CommandInvocation::from_parts(
            runyte::command::CommandId::Editor(EditorCommand::ModeEnter),
            runyte::command::InvocationParameters::OptionalText(Some("insert".into())),
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap();
    app.handle_input(InputEvent::Text(
        "A sentence written in zen mode.".to_owned(),
    ))
    .unwrap();
    let after = prepare(&mut app, 160, 30).panes[0].clone();

    assert_eq!(
        app.active_buffer().text().to_string(),
        "A sentence written in zen mode."
    );
    assert!(app.active_buffer().dirty);
    assert_eq!(after.content_indent, before.content_indent);
    assert_eq!(after.text_width, before.text_width);
}

#[test]
fn zen_width_is_configurable_and_narrow_panes_use_every_available_cell() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    config.editor.zen_width = 72;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    app.execute(parse_colon_command("zen").unwrap()).unwrap();

    let wide = prepare(&mut app, 120, 30).panes[0].clone();
    assert_eq!(wide.text_width, 72);
    assert_eq!(wide.content_indent, 23);

    let narrow = prepare(&mut app, 60, 30).panes[0].clone();
    assert_eq!(narrow.text_width, 58);
    assert_eq!(narrow.content_indent, 0);
}

#[test]
fn zen_left_and_zen_right_keep_the_zen_width_against_one_side() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let zen_pane = app.active_pane;
    let layout = format!("{:?}", app.layout);

    // A 220-cell frame leaves a 218-cell body, so the 100-cell text column has
    // 118 blank cells to put on one side or to share between both.
    for (command, indent, view, status) in [
        (
            "zen-left",
            0,
            MaximizedView::ZenLeft,
            "zen mode enabled at 100 columns, aligned left",
        ),
        (
            "zen-right",
            118,
            MaximizedView::ZenRight,
            "zen mode enabled at 100 columns, aligned right",
        ),
    ] {
        app.execute(parse_colon_command(command).unwrap()).unwrap();
        assert_eq!(app.status, status);
        let focused = prepare(&mut app, 220, 40);

        assert_eq!(focused.panes.len(), 1, ":{command}");
        assert_eq!(focused.panes[0].pane_id, zen_pane);
        assert_eq!(focused.panes[0].area, focused.geometry.editor);
        assert_eq!(focused.panes[0].text_width, 100, ":{command}");
        assert_eq!(focused.panes[0].content_indent, indent, ":{command}");
        assert_eq!(
            app.snapshot(&focused).panes[0].title.maximized,
            Some(view),
            ":{command}"
        );
        assert_eq!(app.panes.len(), 2, "the hidden pane remains alive");
        assert_eq!(format!("{:?}", app.layout), layout);

        // The same command again is the way back to the untouched split.
        app.execute(parse_colon_command(command).unwrap()).unwrap();
        assert_eq!(app.status, "zen mode disabled");
        let restored = prepare(&mut app, 220, 40);

        assert_eq!(restored.panes.len(), 2, ":{command}");
        assert!(app.snapshot(&restored).panes[0].title.maximized.is_none());
        assert_eq!(format!("{:?}", app.layout), layout);
    }
}

#[test]
fn side_aligned_zen_keeps_the_gutter_at_the_pane_edge() {
    // Line numbers are on by default. The gutter stays where it is in every
    // layout, and the alignment applies to the text column after it.
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();

    app.execute(parse_colon_command("zen-left").unwrap())
        .unwrap();
    let left = prepare(&mut app, 220, 40).panes[0].clone();
    assert!(left.gutter_width > 0);
    assert_eq!(left.text_width, 100);
    assert_eq!(left.content_indent, 0);

    app.execute(parse_colon_command("zen-right").unwrap())
        .unwrap();
    let right = prepare(&mut app, 220, 40).panes[0].clone();
    assert_eq!(right.gutter_width, left.gutter_width);
    assert_eq!(right.text_width, 100);
    assert_eq!(
        right.gutter_width + right.content_indent + right.text_width,
        218,
        "the text column ends at the last cell of the pane body"
    );

    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    let centred = prepare(&mut app, 220, 40).panes[0].clone();
    assert_eq!(centred.text_width, 100);
    assert_eq!(centred.content_indent, right.content_indent / 2);
}

#[test]
fn side_aligned_zen_works_with_one_pane_and_fills_a_narrow_one() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    config.editor.zen_width = 72;
    for (command, wide_indent) in [("zen-left", 0), ("zen-right", 46)] {
        let mut app = App::new(isolated_startup_config(config.clone()), None).unwrap();
        app.execute(parse_colon_command(command).unwrap()).unwrap();

        let wide = prepare(&mut app, 120, 30).panes[0].clone();
        assert_eq!(wide.text_width, 72, ":{command}");
        assert_eq!(wide.content_indent, wide_indent, ":{command}");

        // Narrower than `editor.zen_width`: every cell is text, as in `:zen`.
        let narrow = prepare(&mut app, 60, 30).panes[0].clone();
        assert_eq!(narrow.text_width, 58, ":{command}");
        assert_eq!(narrow.content_indent, 0, ":{command}");
    }
}

#[test]
fn side_aligned_zen_does_not_move_as_text_changes() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    app.execute(parse_colon_command("zen-right").unwrap())
        .unwrap();
    let before = prepare(&mut app, 160, 30).panes[0].clone();

    app.execute(
        CommandInvocation::from_parts(
            runyte::command::CommandId::Editor(EditorCommand::ModeEnter),
            runyte::command::InvocationParameters::OptionalText(Some("insert".into())),
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap();
    app.handle_input(InputEvent::Text("A sentence on the right.".to_owned()))
        .unwrap();
    let after = prepare(&mut app, 160, 30).panes[0].clone();

    assert_eq!(
        app.active_buffer().text().to_string(),
        "A sentence on the right."
    );
    assert_eq!(after.content_indent, before.content_indent);
    assert_eq!(after.text_width, before.text_width);
}

#[test]
fn every_zen_variant_and_fullscreen_switch_to_one_another() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);

    // Each step asks for a view other than the one showing, so none of them
    // toggles off: the pane stays maximized and only its layout changes.
    for (command, text_width, indent, view) in [
        ("zen-left", 100, 0, MaximizedView::ZenLeft),
        ("zen-right", 100, 118, MaximizedView::ZenRight),
        ("zen", 100, 59, MaximizedView::Zen),
        ("zen-right", 100, 118, MaximizedView::ZenRight),
        ("fullscreen", 218, 0, MaximizedView::Fullscreen),
        ("zen-left", 100, 0, MaximizedView::ZenLeft),
        ("zen", 100, 59, MaximizedView::Zen),
        ("zen-left", 100, 0, MaximizedView::ZenLeft),
    ] {
        app.execute(parse_colon_command(command).unwrap()).unwrap();
        let prepared = prepare(&mut app, 220, 40);
        assert_eq!(prepared.panes.len(), 1, ":{command}");
        assert_eq!(prepared.panes[0].text_width, text_width, ":{command}");
        assert_eq!(prepared.panes[0].content_indent, indent, ":{command}");
        assert_eq!(
            app.snapshot(&prepared).panes[0].title.maximized,
            Some(view),
            ":{command}"
        );
    }

    // Only the view that is showing toggles off, so one more `:zen-left`
    // leaves the editor with no maximized pane at all.
    app.execute(parse_colon_command("zen-left").unwrap())
        .unwrap();
    assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);
    run(&mut app, EditorCommand::SplitVertical);
    assert_eq!(app.panes.len(), 3);
}

#[test]
fn fullscreen_with_one_pane_leaves_a_side_aligned_zen_unchanged() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    app.execute(parse_colon_command("zen-right").unwrap())
        .unwrap();
    let before = prepare(&mut app, 220, 40).panes[0].clone();

    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();
    assert_eq!(app.status, "only one pane");
    let after = prepare(&mut app, 220, 40).panes[0].clone();
    assert_eq!(after.text_width, before.text_width);
    assert_eq!(after.content_indent, before.content_indent);
}

#[test]
fn side_aligned_zen_draws_the_text_and_the_title_tag_on_its_side() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    app.execute(
        CommandInvocation::from_parts(
            runyte::command::CommandId::Editor(EditorCommand::ModeEnter),
            runyte::command::InvocationParameters::OptionalText(Some("insert".into())),
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap();
    app.handle_input(InputEvent::Text("margin".to_owned()))
        .unwrap();
    assert_eq!(app.active_buffer().text().to_string(), "margin");

    for (command, tag, column) in [
        ("zen-left", "[zen-left]", 1),
        ("zen-right", "[zen-right]", 99),
    ] {
        app.execute(parse_colon_command(command).unwrap()).unwrap();
        let mut display =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(200, 20)).unwrap();
        let hints = runyte::key_hints::KeyHintState::default();
        display
            .draw(|frame| {
                let prepared = app.prepare_view(ui::frame_geometry(frame.area()));
                let snapshot = app.snapshot(&prepared);
                ui::render_exact_colors_for_test(frame, &app, &snapshot, &hints);
            })
            .unwrap();
        let cells = display.backend().buffer();
        let row = |y: u16| {
            (0..200)
                .map(|x| cells[(x, y)].symbol().to_owned())
                .collect::<String>()
        };

        // The body is 198 cells wide and the text column 100, so the right
        // variant starts its text 98 cells further in.
        assert!(row(0).contains(tag), ":{command}: {}", row(0));
        let text = row(1);
        let cells_before = text.chars().take_while(|c| *c != 'm').count();
        assert_eq!(cells_before, column, ":{command}: {text}");
        assert!(text.contains("margin"), ":{command}: {text}");
        app.execute(parse_colon_command(command).unwrap()).unwrap();
    }
}

#[test]
fn window_structure_stays_stable_until_zen_is_toggled_off() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let pane = app.active_pane;
    let panes = app.panes.len();
    app.execute(parse_colon_command("zen").unwrap()).unwrap();

    let split = app
        .execute(
            CommandInvocation::editor(
                EditorCommand::SplitHorizontal,
                CommandExecutionContext::default(),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(
        matches!(split, CommandOutcome::UserError(message) if message.contains("leave zen mode"))
    );

    run(&mut app, EditorCommand::CloseWindow);
    assert_eq!(app.active_pane, pane);
    assert_eq!(app.panes.len(), panes);
}

#[test]
fn fullscreen_maximizes_the_active_pane_without_narrowing_the_text() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let full_pane = app.active_pane;
    let layout = format!("{:?}", app.layout);

    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();
    let focused = prepare(&mut app, 220, 40);

    assert_eq!(focused.panes.len(), 1);
    assert_eq!(focused.panes[0].pane_id, full_pane);
    assert_eq!(focused.panes[0].area, focused.geometry.editor);
    assert_eq!(
        focused.panes[0].text_width, 218,
        "the whole pane body is text: no zen width is enforced"
    );
    assert_eq!(focused.panes[0].content_indent, 0);
    assert_eq!(app.panes.len(), 2, "the hidden pane remains alive");
    assert_eq!(format!("{:?}", app.layout), layout);

    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();
    let restored = prepare(&mut app, 220, 40);

    assert_eq!(restored.panes.len(), 2);
    assert_eq!(format!("{:?}", app.layout), layout);
}

#[test]
fn fullscreen_with_one_pane_leaves_both_split_bindings_available() {
    for spelling in ["Ctrl-w f", "Space w f", ":fullscreen"] {
        for split in ['v', 's'] {
            for repeats in [1, 2] {
                let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
                for _ in 0..repeats {
                    match spelling {
                        "Ctrl-w f" => {
                            press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
                            press(&mut app, KeyCode::Char('f'), Modifiers::NONE);
                        }
                        "Space w f" => {
                            for key in [' ', 'w', 'f'] {
                                press(&mut app, KeyCode::Char(key), Modifiers::NONE);
                            }
                        }
                        _ => {
                            app.execute(parse_colon_command("fullscreen").unwrap())
                                .unwrap();
                        }
                    }
                    assert_eq!(app.status, "only one pane");
                    let prepared = prepare(&mut app, 120, 40);
                    assert!(app.snapshot(&prepared).panes[0].title.maximized.is_none());
                }
                press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
                press(&mut app, KeyCode::Char(split), Modifiers::NONE);
                assert_eq!(app.panes.len(), 2, "{spelling} blocked Ctrl-w {split}");
                assert_eq!(prepare(&mut app, 120, 40).panes.len(), 2);
            }
        }
    }
}

#[test]
fn fullscreen_with_one_pane_leaves_zen_unchanged() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    let before = prepare(&mut app, 220, 40).panes[0].text_width;
    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();
    assert_eq!(prepare(&mut app, 220, 40).panes[0].text_width, before);
    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    assert_eq!(app.panes.len(), 2);
}

#[test]
fn asking_for_the_other_maximized_view_switches_to_it_rather_than_stacking() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);

    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    assert_eq!(prepare(&mut app, 220, 40).panes[0].text_width, 100);

    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();
    let full = prepare(&mut app, 220, 40).panes[0].clone();
    assert_eq!(full.text_width, 218);
    assert_eq!(full.content_indent, 0);

    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    assert_eq!(prepare(&mut app, 220, 40).panes[0].text_width, 100);

    // Only the view that is showing toggles off, so one more `:zen` leaves the
    // editor with no maximized pane at all.
    app.execute(parse_colon_command("zen").unwrap()).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    assert_eq!(app.panes.len(), 3);
}

#[test]
fn window_structure_stays_stable_until_fullscreen_is_toggled_off() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let pane = app.active_pane;
    let panes = app.panes.len();
    app.execute(parse_colon_command("fullscreen").unwrap())
        .unwrap();

    let split = app
        .execute(
            CommandInvocation::editor(
                EditorCommand::SplitHorizontal,
                CommandExecutionContext::default(),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(
        matches!(split, CommandOutcome::UserError(message) if message.contains("leave the full-screen view"))
    );

    run(&mut app, EditorCommand::CloseWindow);
    assert_eq!(app.active_pane, pane);
    assert_eq!(app.panes.len(), panes);
}

#[test]
fn ctrl_w_toggles_both_maximized_views() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);

    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('f'), Modifiers::NONE);
    let full = prepare(&mut app, 220, 40);
    assert_eq!(full.panes.len(), 1);
    assert_eq!(full.panes[0].text_width, 218);

    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('z'), Modifiers::NONE);
    let zen = prepare(&mut app, 220, 40);
    assert_eq!(zen.panes.len(), 1);
    assert_eq!(zen.panes[0].text_width, 100);

    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('z'), Modifiers::NONE);
    assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);
}

#[test]
fn space_w_reaches_the_same_two_maximized_views() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(isolated_startup_config(config), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);

    for key in [' ', 'w', 'z'] {
        press(&mut app, KeyCode::Char(key), Modifiers::NONE);
    }
    let zen = prepare(&mut app, 220, 40);
    assert_eq!(zen.panes.len(), 1);
    assert_eq!(zen.panes[0].text_width, 100);

    for key in [' ', 'w', 'f'] {
        press(&mut app, KeyCode::Char(key), Modifiers::NONE);
    }
    let full = prepare(&mut app, 220, 40);
    assert_eq!(full.panes.len(), 1);
    assert_eq!(full.panes[0].text_width, 218);

    // The Ctrl-w spelling toggles off the view the Space sequence turned on:
    // both reach one command and one state.
    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('f'), Modifiers::NONE);
    assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);
}

/// Focus is asked to move with the pane rectangles of the *previous* frame
/// still in hand, which is the state a replayed macro leaves the editor in:
/// nothing has rendered since the view was maximized, so those rectangles
/// still describe the split. A refusal that depended on the geometry rather
/// than on the state would move focus to a pane nobody can see.
#[test]
fn a_maximized_pane_refuses_directional_focus_in_every_spelling() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let maximized = app.active_pane;

    for view in ["zen", "zen-left", "zen-right", "fullscreen"] {
        assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);
        app.execute(parse_colon_command(view).unwrap()).unwrap();

        for (code, modifiers) in [
            (KeyCode::Char('h'), Modifiers::NONE),
            (KeyCode::Char('h'), Modifiers::CONTROL),
            (KeyCode::Left, Modifiers::NONE),
        ] {
            press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
            press(&mut app, code, modifiers);
            assert_eq!(
                app.active_pane, maximized,
                "Ctrl-w moved focus under :{view}"
            );
        }

        for step in [' ', 'w', 'h'] {
            press(&mut app, KeyCode::Char(step), Modifiers::NONE);
        }
        assert_eq!(
            app.active_pane, maximized,
            "Space w moved focus under :{view}"
        );

        app.execute(parse_colon_command(view).unwrap()).unwrap();
    }

    // The refusal is the maximized view's alone: the same key still moves once
    // the split is back on screen.
    assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);
    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('h'), Modifiers::NONE);
    assert_ne!(app.active_pane, maximized);
}

#[test]
fn a_maximized_pane_refuses_content_swapping_in_every_view() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let active = app.active_pane;
    let buffers = app
        .panes
        .iter()
        .map(|(pane, state)| (*pane, state.buffer))
        .collect::<std::collections::HashMap<_, _>>();

    for view in ["zen", "zen-left", "zen-right", "fullscreen"] {
        app.execute(parse_colon_command(view).unwrap()).unwrap();
        let outcome = app
            .execute(
                CommandInvocation::editor(
                    EditorCommand::SwapWindow,
                    CommandExecutionContext::default(),
                )
                .unwrap(),
            )
            .unwrap();
        assert!(matches!(
            outcome,
            CommandOutcome::UserError(message) if message.contains("keeps the current pane maximized")
        ));
        assert_eq!(app.active_pane, active);
        assert!(
            app.panes
                .iter()
                .all(|(pane, state)| buffers.get(pane) == Some(&state.buffer))
        );
        app.execute(parse_colon_command(view).unwrap()).unwrap();
    }
}

#[test]
fn a_macro_cannot_focus_a_hidden_pane_by_maximizing_before_the_next_frame() {
    let mut app = App::new(isolated_startup_config(Config::default()), None).unwrap();
    run(&mut app, EditorCommand::SplitVertical);
    let maximized = app.active_pane;
    // One rendered frame, so the rectangles the focus search consults are the
    // ordinary split ones rather than empty.
    assert_eq!(prepare(&mut app, 220, 40).panes.len(), 2);

    // Recorded and replayed as one run, the maximizing key and the focus key
    // are handled with no frame between them.
    run(&mut app, EditorCommand::RecordDefaultMacro);
    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('f'), Modifiers::NONE);
    press(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, KeyCode::Char('h'), Modifiers::NONE);
    run(&mut app, EditorCommand::RecordDefaultMacro);
    assert_eq!(app.active_pane, maximized);
    let frame = prepare(&mut app, 220, 40);
    assert_eq!(frame.panes.len(), 1);
    assert_eq!(frame.panes[0].pane_id, maximized);

    // Replaying it turns the view back off and must still never leave focus on
    // a pane the frame is not showing.
    run(&mut app, EditorCommand::ReplayDefaultMacro);
    finish_macro_replay(&mut app);
    assert_eq!(app.active_pane, maximized);
    let frame = prepare(&mut app, 220, 40);
    assert!(
        frame.pane(app.active_pane).is_some(),
        "focus left the visible panes"
    );
}
