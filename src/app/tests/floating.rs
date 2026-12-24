// SPDX-License-Identifier: MPL-2.0
use super::*;

fn geometry() -> FrameGeometry {
    crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 100, 32))
}
fn app() -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    app.prepare_view(geometry());
    app
}
fn key(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(KeyStroke::plain(code)))
        .unwrap();
}

#[test]
fn floating_toggle_restores_identity_and_keeps_docked_layout() {
    let mut app = app();
    let layout = app.layout.clone();
    app.execute_command("floating").unwrap();
    let pane = app.active_pane;
    assert!(app.is_floating(pane));
    assert_eq!(app.layout, layout);
    let buffer = app.active().buffer;
    app.buffers[buffer].apply(&Transaction::insert(0, "scratch note"));
    app.execute_command("floating").unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.prepare_view(geometry()).panes.len(), 1);
    app.execute_command("floating").unwrap();
    assert_eq!(app.active_pane, pane);
    assert_eq!(app.active_buffer().text().to_string(), "scratch note");
}

#[test]
fn floating_frames_ignore_compact_and_do_not_change_underlying_maximized_geometry() {
    let mut app = app();
    app.config.editor.pane_style = crate::config::PaneStyle::Compact;
    app.toggle_maximized(MaximizedView::Zen);
    let before = app.prepare_view(geometry()).panes[0].body;
    app.new_float();
    let float = app.active_pane;
    app.toggle_maximized(MaximizedView::Fullscreen);
    let view = app.prepare_view(geometry());
    let docked = view.pane(0).unwrap();
    let floating = view.pane(float).unwrap();
    assert!(docked.compact);
    assert_eq!(docked.body, before);
    assert!(!floating.compact);
    assert!(!floating.left_separator);
    assert_eq!(floating.body.width, floating.area.width - 2);
    assert_eq!(floating.body.height, floating.area.height - 2);
    app.hide_float(float);
    assert_eq!(app.maximized_view(0), Some(MaximizedView::Zen));
}

#[test]
fn floating_cycle_is_stable_despite_raising_and_skips_hidden_panes() {
    let mut app = app();
    app.new_float();
    let first = app.active_pane;
    app.new_float();
    let second = app.active_pane;
    app.focus_placement(0);
    for expected in [first, second, 0, first] {
        app.next_window_from_terminal_insert();
        assert_eq!(app.active_pane, expected);
    }
    app.hide_float(first);
    assert!(!app.cycling_pane_ids().contains(&first));
}

#[test]
fn float_conversion_preserves_content_and_leaves_scratch_docked() {
    let mut app = app();
    seed(&mut app, "keep me");
    let buffer = app.active().buffer;
    app.float_active_pane();
    assert_eq!(app.active().buffer, buffer);
    let mut docked = Vec::new();
    app.layout.panes(&mut docked);
    assert_eq!(docked.len(), 1);
    assert_ne!(app.panes[&docked[0]].buffer, buffer);
    app.dock_active_pane();
    assert!(!app.is_floating(app.active_pane));
    assert_eq!(app.active().buffer, buffer);
    app.layout.panes(&mut docked);
    assert!(docked.contains(&app.active_pane));
}

#[test]
fn float_move_and_resize_are_drafts_and_tab_changes_only_resize_edge() {
    let mut app = app();
    app.new_float();
    let pane = app.active_pane;
    let original = app.prepare_view(geometry()).pane(pane).unwrap().area;
    app.execute_command("move").unwrap();
    assert!(app.placement_preview.is_some());
    key(&mut app, KeyCode::Right);
    assert_eq!(app.floating.panes[0].bounds, original);
    key(&mut app, KeyCode::Enter);
    let moved = app.prepare_view(geometry()).pane(pane).unwrap().area;
    assert_eq!(moved.x, original.x + 1);
    assert_eq!(moved.width, original.width);
    app.execute_command("resize").unwrap();
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Escape);
    assert_eq!(app.floating.panes[0].bounds, moved);
    app.execute_command("resize").unwrap();
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.floating.panes[0].bounds.width, moved.width + 1);
}

#[test]
fn floats_split_above_zen_and_survive_docked_resize() {
    let mut app = app();
    app.toggle_maximized(MaximizedView::Zen);
    app.new_float();
    app.split_window(Axis::Horizontal).unwrap();
    assert_eq!(app.floating.panes.len(), 2);
    assert_eq!(app.maximized_view(0), Some(MaximizedView::Zen));
    app.focus_placement(0);
    app.only_window();
    assert_eq!(app.floating.panes.len(), 2); // refused while docked Zen is active
    app.toggle_maximized(MaximizedView::Zen);
    app.split(Axis::Horizontal, None).unwrap();
    app.prepare_view(geometry());
    app.begin_resize();
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.floating.panes.len(), 2);
}

#[test]
fn removing_maximized_docked_pane_restores_surviving_focus() {
    let mut app = app();
    app.split(Axis::Horizontal, None).unwrap();
    let closing = app.active_pane;
    app.toggle_maximized(MaximizedView::Fullscreen);
    assert!(app.remove_pane(closing));
    assert!(app.panes.contains_key(&app.active_pane));
    assert_eq!(app.active_pane, 0);
}

#[test]
fn pointer_hits_top_float_and_title_drag_preserves_size() {
    let mut app = app();
    app.new_float();
    let pane = app.active_pane;
    let view = app.prepare_view(geometry());
    let area = view.pane(pane).unwrap().area;
    assert_eq!(pointer_pane(&view, area.x, area.y), Some(pane));
    for (kind, x, y) in [
        (
            PointerEventKind::Down(PointerButton::Left),
            area.x + 3,
            area.y,
        ),
        (
            PointerEventKind::Drag(PointerButton::Left),
            area.x + 5,
            area.y + 1,
        ),
        (
            PointerEventKind::Up(PointerButton::Left),
            area.x + 5,
            area.y + 1,
        ),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: x,
                row: y,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
    }
    let moved = app.floating.panes[0].bounds;
    assert_eq!((moved.width, moved.height), (area.width, area.height));
    assert_eq!((moved.x, moved.y), (area.x + 2, area.y + 1));
}

#[test]
fn terminal_toggle_and_cycle_preserve_identity_review_and_hidden_activity() {
    let mut app = app();
    let first = app.terminals.insert_test_session(80, 24);
    let second = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(first);
    let first_pane = app.active_pane;
    app.restore_floating_terminal(second);
    let second_pane = app.active_pane;
    assert_eq!(app.mode, Mode::Insert);
    app.handle_key(KeyStroke::parse("Ctrl-w").unwrap()).unwrap();
    app.handle_key(KeyStroke::plain(KeyCode::Char('t')))
        .unwrap();
    assert!(
        !app.floating
            .panes
            .iter()
            .find(|f| f.pane == second_pane)
            .unwrap()
            .visible
    );
    app.apply_terminal_output_observed(
        TerminalOutput::Bytes {
            id: second,
            bytes: b"unread\r\n".to_vec(),
        },
        true,
    );
    assert!(app.terminals.get(second).unwrap().unread_activity());
    app.next_floating_terminal();
    assert_eq!(app.active_terminal(), Some(second));
    app.next_floating_terminal();
    assert_eq!(app.active_pane, first_pane);
    app.terminals.get_mut(first).unwrap().begin_review();
    app.hide_float(first_pane);
    app.restore_floating_terminal(first);
    assert!(app.terminals.get(first).unwrap().reviewing());
    assert_ne!(app.mode, Mode::Insert);
}

#[test]
fn floating_terminal_restoration_does_not_replace_an_explorer_and_docking_forgets_float_role() {
    let mut app = app();
    let terminal = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(terminal);
    let original = app.active_pane;
    app.open_scratch_buffer();
    let note = app.active().buffer;
    app.toggle_floating_terminal();
    assert_ne!(app.active_pane, original);
    assert_eq!(app.panes[&original].buffer, note);
    assert_eq!(app.active_terminal(), Some(terminal));
    app.dock_active_pane();
    assert!(!app.floating.terminals.contains(&terminal));
    assert_eq!(
        app.panes
            .values()
            .filter(|p| p.terminal == Some(terminal))
            .count(),
        1
    );
}

#[test]
fn exiting_float_returns_to_live_terminal_input_and_removes_only_its_pane() {
    let mut app = app();
    let docked = app.terminals.insert_test_session(80, 24);
    app.show_terminal(docked);
    let floating = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(floating);
    app.apply_terminal_output_observed(
        TerminalOutput::Exited {
            id: floating,
            code: Some(0),
        },
        true,
    );
    assert_eq!(app.active_terminal(), Some(docked));
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.floating.panes.is_empty());
}

#[test]
fn remapped_float_toggle_owns_terminal_input_and_original_terminal_action_stays_bindable() {
    let config: Config = serde_yaml::from_str("key-tables:\n  terminal-insert:\n    bind:\n      F6: terminal-floating-toggle\n      Ctrl-w t: terminal-open\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    app.prepare_view(geometry());
    let terminal = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(terminal);
    app.handle_key(KeyStroke::parse("F6").unwrap()).unwrap();
    assert_eq!(app.active_pane, 0);
    let binding = app.keymap.lookup_in(
        Mode::Insert,
        crate::keymap::BindingScope::Terminal,
        &crate::keymap::KeySequence::parse("Ctrl-w t").unwrap(),
    );
    assert!(matches!(binding, crate::keymap::Lookup::Exact(_)));
}

#[test]
fn geometry_previews_cancel_across_attachment_and_screen_changes() {
    let mut app = app();
    app.new_float();
    app.prepare_view(geometry());
    app.begin_placement_preview(true);
    app.plugins.attachment_generation += 1;
    key(&mut app, KeyCode::Enter);
    assert!(app.placement_preview.is_none());
    app.begin_placement_preview(false);
    let small = crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 12, 8));
    let view = app.prepare_view(small);
    assert!(app.placement_preview.is_none());
    for pane in &view.panes {
        assert!(pane.area.x + pane.area.width <= small.editor.width);
    }
}

#[test]
fn keyboard_move_docked_destinations_support_undo_and_cancel() {
    let mut app = app();
    app.split(Axis::Horizontal, None).unwrap();
    app.prepare_view(geometry());
    let layout = app.layout.clone();
    app.begin_placement_preview(true);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Char('u'));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.layout, layout);
    app.begin_placement_preview(true);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Escape);
    assert_eq!(app.layout, layout);
    app.begin_placement_preview(true);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Enter);
    assert_ne!(app.layout, layout);
}

#[test]
fn keyboard_move_cycles_back_to_the_original_docked_placement() {
    let mut app = app();
    app.split(Axis::Horizontal, None).unwrap();
    app.prepare_view(geometry());
    let layout = app.layout.clone();
    let original = app.areas[&app.active_pane];
    // The previewed area of the moving pane and the preview's detail line.
    let preview = |app: &mut App| {
        let view = app.prepare_view(geometry());
        let resize = app.snapshot(&view).resize.expect("placement preview");
        let area = resize.panes.iter().find(|pane| pane.active).unwrap().area;
        (area, resize.detail)
    };
    app.begin_placement_preview(true);
    let (area, detail) = preview(&mut app);
    assert_eq!(area, original);
    assert!(detail.starts_with("Original placement"), "{detail}");
    // Forward through every destination, and once more to the original.
    let mut destinations = 0;
    loop {
        key(&mut app, KeyCode::Right);
        let (area, detail) = preview(&mut app);
        if detail.starts_with("Original placement") {
            assert_eq!(area, original);
            break;
        }
        assert!(detail.starts_with("Move pane"), "{detail}");
        destinations += 1;
        assert!(destinations < 64, "the cycle never returned");
    }
    assert!(destinations > 1);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.layout, layout);
    assert!(app.status.contains("original placement"), "{}", app.status);
    // Backward takes the same number of steps.
    app.begin_placement_preview(true);
    for _ in 0..destinations {
        key(&mut app, KeyCode::Left);
        assert!(preview(&mut app).1.starts_with("Move pane"));
    }
    key(&mut app, KeyCode::Left);
    assert!(preview(&mut app).1.starts_with("Original placement"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.layout, layout);
}

#[test]
fn cancelled_float_drag_retains_release_ownership() {
    let mut app = app();
    app.new_float();
    let view = app.prepare_view(geometry());
    let area = view.pane(app.active_pane).unwrap().area;
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: area.x + 2,
            row: area.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert!(app.floating.drag.is_some());
    app.cancel_pointer_drag_preserving_pane_release();
    assert!(app.floating.drag.is_none());
    assert!(app.consume_cancelled_pane_pointer(PointerEvent {
        kind: PointerEventKind::Drag(PointerButton::Left),
        column: 0,
        row: 0,
        modifiers: Modifiers::NONE
    }));
    assert!(app.consume_cancelled_pane_pointer(PointerEvent {
        kind: PointerEventKind::Up(PointerButton::Left),
        column: 0,
        row: 0,
        modifiers: Modifiers::NONE
    }));
    assert!(!app.pane_pointer_owned);
}

#[test]
fn floating_body_over_sidebar_owns_clicks_and_scrolling() {
    let mut app = app();
    app.directory_tree.visible = true;
    app.new_float();
    let pane = app.active_pane;
    app.floating.panes[0].bounds = Rect {
        x: 0,
        y: 0,
        width: 40,
        height: 20,
    };
    app.focus_placement(0);
    let view = app.prepare_view(geometry());
    assert!(view.tree_area.is_some());
    for kind in [
        PointerEventKind::Down(PointerButton::Left),
        PointerEventKind::Up(PointerButton::Left),
        PointerEventKind::ScrollDown,
        PointerEventKind::Moved,
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: 3,
                row: 3,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
        assert_eq!(app.active_pane, pane);
        assert!(!app.directory_tree.focused);
    }
}

#[test]
fn comparisons_do_not_reuse_hidden_float_and_float_quit_preserves_zen() {
    let mut app = app();
    app.new_float();
    let hidden = app.active_pane;
    let marked = app.active().buffer;
    app.hide_float(hidden);
    let active = app.active().buffer;
    let (left, right) = app.diff_sides(marked, active).unwrap();
    assert_ne!(left.pane, hidden);
    assert_ne!(right.pane, hidden);
    assert!(app.visible_pane_ids().contains(&left.pane));
    assert!(app.visible_pane_ids().contains(&right.pane));
    app.toggle_maximized(MaximizedView::Zen);
    let docked = app.active_pane;
    app.new_float();
    app.execute_command("q").unwrap();
    assert_eq!(app.active_pane, docked);
    assert_eq!(app.maximized_view(docked), Some(MaximizedView::Zen));
}

#[test]
fn swapping_terminal_content_across_placements_updates_floating_cycle() {
    let mut app = app();
    let terminal = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(terminal);
    let float = app.active_pane;
    app.swap_pane_contents(0);
    assert_eq!(app.active_terminal(), Some(terminal));
    assert!(!app.floating.terminals.contains(&terminal));
    app.swap_pane_contents(float);
    assert_eq!(app.active_terminal(), Some(terminal));
    assert_eq!(app.floating.terminal_panes.get(&terminal), Some(&float));
    app.hide_float(float);
    app.next_floating_terminal();
    assert_eq!(app.active_pane, float);
}

#[test]
fn quitting_the_last_docked_pane_ignores_floating_panes() {
    // A hidden float, then a visible one with focus back in the docked pane.
    for show in [false, true] {
        let mut app = app();
        let docked = app.active().buffer;
        app.execute_command("floating").unwrap();
        if show {
            app.focus_placement(0);
        } else {
            app.execute_command("floating").unwrap();
        }
        assert_eq!(app.active_pane, 0);
        assert_eq!(app.panes.len(), 2);
        app.execute_command("q").unwrap();
        assert!(app.should_quit, "show={show}: {}", app.status);
        // The docked buffer was not closed on the way out.
        assert!(app.buffers.get(docked).is_some(), "show={show}");
    }
}

#[test]
fn unsaved_text_in_a_hidden_float_still_needs_the_force_spelling() {
    let mut app = app();
    app.execute_command("floating").unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].apply(&Transaction::insert(0, "draft"));
    assert!(app.buffers[buffer].dirty);
    app.execute_command("floating").unwrap();
    app.execute_command("q").unwrap();
    assert!(!app.should_quit);
    assert!(app.status.contains("unsaved changes"), "{}", app.status);
    app.execute_command("q!").unwrap();
    assert!(app.should_quit, "{}", app.status);
}

#[test]
fn quitting_a_float_hides_it_and_closing_the_last_docked_pane_says_why() {
    let mut app = app();
    app.execute_command("floating").unwrap();
    let float = app.active_pane;
    app.execute_command("q").unwrap();
    assert!(!app.should_quit);
    assert!(app.is_floating(float));
    assert_eq!(app.active_pane, 0);
    let _ = app.execute_editor_command(EditorCommand::CloseWindow);
    assert!(app.panes.contains_key(&0));
    assert!(app.status.contains("last pane"), "{}", app.status);
    // The pane-close path itself reports rather than failing silently.
    app.status.clear();
    app.close_pane();
    assert!(app.panes.contains_key(&0));
    assert!(
        app.status.contains("Cannot close the last pane"),
        "{}",
        app.status
    );
}

fn keys(app: &mut App, sequence: &str) {
    for key in KeySequence::parse(sequence).unwrap().as_slice() {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

fn shown_floats(app: &App) -> Vec<usize> {
    let mut shown: Vec<_> = app
        .floating
        .panes
        .iter()
        .filter(|f| f.visible)
        .map(|f| f.pane)
        .collect();
    shown.sort_unstable();
    shown
}

#[test]
fn toggling_all_floats_restores_the_set_hidden_together_and_its_focus() {
    let mut app = app();
    app.new_float();
    let first = app.active_pane;
    app.new_float();
    let second = app.active_pane;
    app.new_float();
    let third = app.active_pane;
    // Hidden on its own, so it stays hidden when the others come back.
    app.hide_float(third);
    app.focus_placement(first);
    keys(&mut app, "Ctrl-w p");
    assert!(shown_floats(&app).is_empty());
    assert_eq!(app.active_pane, 0);
    keys(&mut app, "Ctrl-w p");
    assert_eq!(shown_floats(&app), vec![first, second]);
    assert_eq!(app.active_pane, first);
    // Every float shown has its bounds at once, not only the focused one.
    assert!(app.areas.contains_key(&second));
    // The stacking order among the restored floats is kept.
    let order: Vec<_> = app.floating.panes.iter().map(|f| f.pane).collect();
    assert_eq!(order, vec![third, second, first]);
}

#[test]
fn hiding_all_again_after_showing_one_float_keeps_the_hidden_group() {
    let mut app = app();
    app.new_float();
    let first = app.active_pane;
    app.new_float();
    let second = app.active_pane;
    keys(&mut app, "Ctrl-w p");
    assert!(shown_floats(&app).is_empty());
    // A third float appears while the group is hidden, then all hide again.
    keys(&mut app, "Ctrl-w P");
    let third = app.active_pane;
    keys(&mut app, "Ctrl-w p");
    keys(&mut app, "Ctrl-w p");
    assert_eq!(shown_floats(&app), vec![first, second, third]);
    assert_eq!(app.active_pane, third);
    // Hiding one on its own takes it out of the group.
    keys(&mut app, "Ctrl-w c");
    keys(&mut app, "Ctrl-w p");
    keys(&mut app, "Ctrl-w p");
    assert_eq!(shown_floats(&app), vec![first, second]);
}

#[test]
fn shifted_window_p_opens_a_scratch_float_from_insert_and_terminal_insert() {
    let mut editor = app();
    editor.enter_named_binding_mode("insert");
    keys(&mut editor, "Ctrl-w P");
    assert!(editor.is_floating(editor.active_pane));
    assert_eq!(editor.active_buffer().kind, BufferKind::Scratch);
    assert_ne!(editor.active().buffer, editor.panes[&0].buffer);
    // One action, not a program: Insert continues in the new scratch.
    assert_eq!(editor.mode, Mode::Insert);
    keys(&mut editor, "x");
    assert_eq!(editor.active_buffer().text().to_string(), "x");

    let mut app = app();
    let id = app.terminals.insert_test_session(80, 24);
    app.show_terminal(id);
    assert_eq!(app.mode, Mode::Insert);
    keys(&mut app, "Ctrl-w P");
    assert!(app.is_floating(app.active_pane));
    assert_eq!(app.active_terminal(), None);
    assert_eq!(app.active_buffer().kind, BufferKind::Scratch);
    // Leaving a terminal for a text pane returns to Normal.
    assert_eq!(app.mode, Mode::Normal);
    // The docked terminal is untouched.
    assert_eq!(app.panes[&0].terminal, Some(id));
}

#[test]
fn merging_docked_panes_never_lists_a_visible_float_as_closing() {
    let mut app = app();
    app.split(Axis::Horizontal, None).unwrap();
    app.new_float();
    app.focus_placement(0);
    app.prepare_view(geometry());
    app.execute_command("merge").unwrap();
    let view = app.prepare_view(geometry());
    let detail = app.snapshot(&view).resize.unwrap().detail;
    assert!(detail.starts_with("Choose a direction"), "{detail}");
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.floating.panes.len(), 1);
    assert_eq!(shown_floats(&app).len(), 1);
}

#[test]
fn toggling_all_floats_creates_a_scratch_float_or_shows_every_hidden_one() {
    let mut app = app();
    let docked_buffer = app.active().buffer;
    app.execute_command("floating-toggle-all").unwrap();
    let first = app.active_pane;
    assert!(app.is_floating(first));
    assert_ne!(app.active().buffer, docked_buffer);
    assert_eq!(app.active_buffer().kind, BufferKind::Scratch);
    app.new_float();
    let second = app.active_pane;
    app.hide_float(second);
    app.hide_float(first);
    // Nothing was hidden together, so every float comes back.
    app.execute_command("floating-toggle-all").unwrap();
    assert_eq!(shown_floats(&app), vec![first, second]);
    assert_eq!(app.floating.panes.len(), 2);
}

#[test]
fn shifted_window_p_always_opens_a_new_scratch_float() {
    let mut app = app();
    seed(&mut app, "docked text");
    let docked_buffer = app.active().buffer;
    keys(&mut app, "Ctrl-w P");
    let first = app.active_pane;
    let first_buffer = app.active().buffer;
    assert!(app.is_floating(first));
    assert_ne!(first_buffer, docked_buffer);
    assert_eq!(app.active_buffer().kind, BufferKind::Scratch);
    keys(&mut app, "Ctrl-w P");
    assert_ne!(app.active_pane, first);
    assert!(app.is_floating(app.active_pane));
    assert_ne!(app.active().buffer, first_buffer);
    assert_eq!(shown_floats(&app).len(), 2);
    // The primitive alone shows what the active pane showed.
    app.focus_placement(0);
    app.execute_command("floating-open").unwrap();
    assert!(app.is_floating(app.active_pane));
    assert_eq!(app.active().buffer, docked_buffer);
}

#[test]
fn pane_floating_open_composes_in_a_configured_program() {
    let config: Config = serde_yaml::from_str(
        "key-tables:\n  text-normal:\n    bind:\n      F6:\n        steps: [pane-floating-open, open-navigator]\n",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.prepare_view(geometry());
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    seed(&mut app, "docked text");
    let docked_buffer = app.active().buffer;
    keys(&mut app, "F6");
    assert!(app.is_floating(app.active_pane));
    assert_eq!(app.active().buffer, docked_buffer);
    assert!(app.navigator_open());
}

#[test]
fn a_step_after_pane_floating_open_must_be_available_in_every_mode() {
    // Opening a float can change the mode (from a terminal, for one), so a
    // following step limited to Normal and Select is refused, not run late.
    let config: Config = serde_yaml::from_str(
        "key-tables:\n  text-normal:\n    bind:\n      F6:\n        steps: [pane-floating-open, open-file-picker]\n",
    )
    .unwrap();
    let app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors()
            .iter()
            .any(|error| error.contains("open-file-picker is unavailable")),
        "{:?}",
        app.key_configuration_errors()
    );
}

#[test]
fn a_floating_terminal_leaves_no_scratch_buffer_behind() {
    let mut app = app();
    let buffers = app.buffers.len();
    let id = app.terminals.insert_test_session(80, 24);
    app.restore_floating_terminal(id);
    assert!(app.is_floating(app.active_pane));
    assert_eq!(app.active_terminal(), Some(id));
    assert_eq!(app.buffers.len(), buffers);
}

#[test]
fn window_w_no_longer_cycles_panes() {
    let mut app = app();
    app.new_float();
    let float = app.active_pane;
    keys(&mut app, "Ctrl-w w");
    assert_eq!(app.active_pane, float);
    app.set_editing_role(Mode::Normal);
    keys(&mut app, "Space w w");
    assert_eq!(app.active_pane, 0);
}

#[test]
fn destination_marker_separates_docked_and_floating_presentations() {
    let mut app = app();
    let docked = app.active().buffer;
    app.new_float();
    let floating = app.active().buffer;
    let float = app.active_pane;
    app.hide_float(float);
    let marker = |app: &mut App, buffer: usize| {
        app.open_destination_list(DestinationScope::Buffers);
        let list = app.list.take().unwrap();
        list.items
            .iter()
            .find(|item| {
                matches!(
                    app.list_actions[item.index],
                    ListAction::Destination(OpenDestination::Buffer(id)) if id == buffer
                )
            })
            .unwrap()
            .label
            .chars()
            .next()
            .unwrap()
    };
    assert_eq!(marker(&mut app, docked), '*');
    // A hidden float still holds its buffer, so it is marked, but as `f`.
    assert_eq!(marker(&mut app, floating), 'f');
    app.focus_placement(float);
    app.switch_buffer(docked);
    // A docked presentation wins over a floating one.
    assert_eq!(marker(&mut app, docked), '*');
    app.focus_placement(0);
    app.switch_buffer(floating);
    assert_eq!(marker(&mut app, floating), '*');
    assert_eq!(marker(&mut app, docked), 'f');
}
