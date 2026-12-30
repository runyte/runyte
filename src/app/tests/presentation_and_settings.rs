// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn soft_wrap_wheel_scrolls_the_hovered_inactive_pane_in_both_directions() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, &"x".repeat(400));
    app.panes.insert(1, Pane::new(0));
    app.layout = Layout::Split {
        axis: Axis::Vertical,
        ratio: u16::MAX / 2 + 1,
        first: Box::new(Layout::Pane(0)),
        second: Box::new(Layout::Pane(1)),
    };
    let geometry = FrameGeometry {
        screen: Rect {
            width: 60,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 60,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(1).unwrap().body;
    let selection = app.active().selection.clone();
    let wheel = |kind| PointerEvent {
        kind,
        column: body.x,
        row: body.y,
        modifiers: Modifiers::NONE,
    };
    app.handle_pointer(wheel(PointerEventKind::ScrollDown), &view)
        .unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.panes[&0].scroll_wrap, 0);
    assert_eq!(app.panes[&1].scroll_wrap, 3);
    app.handle_pointer(wheel(PointerEventKind::ScrollUp), &view)
        .unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.panes[&0].scroll_wrap, 0);
    assert_eq!(app.panes[&1].scroll_wrap, 0);
    assert_eq!(app.active().selection, selection);
}

#[test]
fn inactive_pane_snapshot_refreshes_after_git_marks_change_without_text_edit() {
    let path = temporary("pane-git-marks.txt");
    fs::write(&path, "new\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.execute(CommandInvocation::split_vertical(None))
        .unwrap();
    app.git
        .apply_staged_content(path.clone(), crate::git::BaseContent::Text("new\n".into()));
    let geometry = FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 12,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 10,
        },
        status: Rect {
            x: 0,
            y: 10,
            width: 80,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: 11,
            width: 80,
            height: 1,
        },
    };
    let view = app.prepare_view(geometry);
    let first = app.snapshot(&view);
    assert_eq!(app.visible_pane_rebuilds.get(), 1);
    let crate::snapshot::SnapshotRow::Text(row) = &first.pane(0).unwrap().rows[0] else {
        panic!("first row is text");
    };
    assert_eq!(row.change, None);

    app.git
        .apply_staged_content(path.clone(), crate::git::BaseContent::Text("old\n".into()));
    let view = app.prepare_view(geometry);
    let second = app.snapshot(&view);
    assert_eq!(app.visible_pane_rebuilds.get(), 2);
    let crate::snapshot::SnapshotRow::Text(row) = &second.pane(0).unwrap().rows[0] else {
        panic!("first row is text");
    };
    assert_eq!(row.change, Some(LineChange::Modified));
    fs::remove_file(path).unwrap();
}

#[test]
fn folds_share_one_projection_across_snapshot_motion_and_panes() {
    let path = temporary("syntax-fold.rs");
    fs::write(&path, "fn outer() {\n    let value = 1;\n}\nlast\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.panes.insert(1, Pane::new(0));
    app.layout = Layout::Split {
        axis: Axis::Horizontal,
        ratio: u16::MAX / 2 + 1,
        first: Box::new(Layout::Pane(0)),
        second: Box::new(Layout::Pane(1)),
    };

    press(&mut app, ' ');
    press(&mut app, 'x');
    press(&mut app, 'f');
    assert!(!app.panes[&0].folds.collapsed.is_empty());
    assert!(app.panes[&1].folds.collapsed.is_empty());

    let geometry = FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 12,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 10,
        },
        status: Rect {
            x: 0,
            y: 10,
            width: 80,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: 11,
            width: 80,
            height: 1,
        },
    };
    let prepared = app.prepare_view(geometry);
    let snapshot = app.snapshot(&prepared);
    let folded = snapshot.pane(0).unwrap();
    assert_eq!(
        folded
            .rows
            .iter()
            .filter_map(|row| match row {
                crate::snapshot::SnapshotRow::Text(row) => Some(row.document_row),
                crate::snapshot::SnapshotRow::Placeholder
                | crate::snapshot::SnapshotRow::Padding
                | crate::snapshot::SnapshotRow::Filler => None,
            })
            .collect::<Vec<_>>(),
        vec![0, 2, 3, 4]
    );
    assert!(folded.rows.iter().any(|row| match row {
        crate::snapshot::SnapshotRow::Text(row) => row.runs.iter().any(|run| {
            run.kind == crate::snapshot::TextRunKind::FoldMarker && run.text.contains("… 1 line")
        }),
        crate::snapshot::SnapshotRow::Placeholder
        | crate::snapshot::SnapshotRow::Padding
        | crate::snapshot::SnapshotRow::Filler => false,
    }));
    assert!(matches!(
        &folded.rows[0],
        crate::snapshot::SnapshotRow::Text(row) if row.folded
    ));
    assert_eq!(snapshot, app.snapshot(&prepared), "snapshot is immutable");

    app.motion(Motion::Down);
    assert_eq!(app.cursor_position().row, 2, "motion skips hidden rows");

    app.active_pane = 1;
    let prepared = app.prepare_view(geometry);
    assert!(
        prepared
            .pane(1)
            .unwrap()
            .rows
            .iter()
            .any(|row| row.document_row == Some(1))
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn markdown_fold_hides_the_final_content_line_at_eof() {
    let path = temporary("syntax-fold-final-content.md");
    fs::write(
        &path,
        "## License\n\nFirst paragraph.\n\nThird-party assets have their own licenses.",
    )
    .unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.fold_all_syntax();

    let prepared = app.prepare_view(FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 10,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 8,
        },
        status: Rect {
            x: 0,
            y: 8,
            width: 80,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: 9,
            width: 80,
            height: 1,
        },
    });
    let rows = &prepared.pane(0).unwrap().rows;
    assert_eq!(
        rows.iter().map(|row| row.document_row).collect::<Vec<_>>(),
        vec![Some(0)]
    );
    assert!(rows[0].folded);
    assert_eq!(rows[0].folded_lines, Some(4));

    let snapshot = app.snapshot(&prepared);
    let crate::snapshot::SnapshotRow::Text(anchor) = &snapshot.pane(0).unwrap().rows[0] else {
        panic!("fold anchor is visible");
    };
    assert!(anchor.folded);
    assert!(anchor.runs.iter().any(|run| {
        run.kind == crate::snapshot::TextRunKind::FoldMarker && run.text.contains("… 4 lines")
    }));
    fs::remove_file(path).unwrap();
}

#[test]
fn fold_closer_detection_does_not_leak_a_python_call_body_line() {
    let path = temporary("syntax-fold-final-call.py");
    fs::write(&path, "def run():\n    first()\n    final()").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.fold_all_syntax();

    let fold = app
        .resolved_folds(0)
        .into_iter()
        .find(|fold| fold.anchor_row == 0)
        .expect("function fold");
    assert!(fold.hides(1));
    assert!(
        fold.hides(2),
        "the final call is body content, not a `)` closer"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn pointer_click_drag_wheel_and_resize_use_the_prepared_projection() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    app.config.editor.soft_wrap = false;
    seed(
        &mut app,
        "a界b\none\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\nthirteen\nfourteen\nfifteen",
    );
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;

    // The second cell inside the double-width glyph maps to its character
    // boundary rather than a byte or terminal-cell offset.
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: body.x + 2,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(0, 1));

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Drag(PointerButton::Left),
            column: body.x + 4,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    // The drag ends past the end of the row, and a selection addresses
    // characters, so its head is the row's last one rather than the place
    // after it that only an Insert caret may occupy.
    assert_eq!(app.active().selection.primary(), Range::new(1, 2));
    assert_eq!(app.mode, Mode::Select);
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Up(PointerButton::Left),
            column: body.x + 4,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::ScrollDown,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active().scroll_row, 3);

    app.handle_pointer_repeated(
        PointerEvent {
            kind: PointerEventKind::ScrollDown,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
        2,
    )
    .unwrap();
    assert_eq!(app.active().scroll_row, 9);

    app.handle_pointer_repeated(
        PointerEvent {
            kind: PointerEventKind::ScrollRight,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
        2,
    )
    .unwrap();
    assert_eq!(app.active().scroll_col, 6);
    assert!(app.active().preserve_scroll);
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::ScrollLeft,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active().scroll_col, 3);

    app.split(Axis::Horizontal, None).unwrap();
    let before = app.prepare_view(geometry);
    let left = before.pane(0).unwrap().area;
    let boundary = left.x + left.width;
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: boundary,
            row: 2,
            modifiers: Modifiers::NONE,
        },
        &before,
    )
    .unwrap();
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Drag(PointerButton::Left),
            column: boundary + 4,
            row: 2,
            modifiers: Modifiers::NONE,
        },
        &before,
    )
    .unwrap();
    let after = app.prepare_view(geometry);
    assert_eq!(after.pane(0).unwrap().area.width, left.width + 4);
}

#[cfg(unix)]
#[test]
fn horizontal_wheel_scrolls_read_only_directory_details_before_buffer_text() {
    let directory = std::env::temp_dir().join(format!(
        "runyte-details-scroll-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("filename.txt"), "text").unwrap();
    let mut config = Config::default();
    config.editor.line_numbers = false;
    config.editor.soft_wrap = true;
    let mut app = App::new(config, Some(directory.clone())).unwrap();
    press(&mut app, '?');
    let prefix_width = app.active_buffer().row_prefix_width();
    let geometry = FrameGeometry {
        screen: Rect {
            width: 28,
            height: 8,
            ..Rect::default()
        },
        editor: Rect {
            width: 28,
            height: 6,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;

    app.handle_pointer_repeated(
        PointerEvent {
            kind: PointerEventKind::ScrollRight,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
        u16::try_from(prefix_width.div_ceil(3)).unwrap(),
    )
    .unwrap();
    assert_eq!(app.active().row_prefix_scroll, prefix_width);
    assert_eq!(app.active().scroll_col, 0, "wrapped text does not scroll");

    let filename_view = app.prepare_view(geometry);
    let pane = filename_view.pane(0).unwrap();
    assert_eq!(pane.row_prefix_width, 0);
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::ScrollLeft,
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &filename_view,
    )
    .unwrap();
    assert_eq!(app.active().row_prefix_scroll, prefix_width - 3);

    let partial = app.prepare_view(geometry);
    let pane = partial.pane(0).unwrap();
    assert_eq!(pane.row_prefix_width, 3);
    assert_eq!(
        app.pointer_text_offset(&partial, 0, pane.body.x + 1, pane.body.y),
        None,
        "a read-only prefix cell is not selectable text"
    );
    assert_eq!(
        app.pointer_text_offset(&partial, 0, pane.body.x + 3 + 2, pane.body.y),
        Some(2),
        "text coordinates begin after the currently visible prefix"
    );

    fs::remove_dir_all(directory).unwrap();
}

/// Presses at `from` and drags to `to`, both as cell columns on the first row
/// of the pane body, and releases there.
fn drag_across(app: &mut App, view: &PreparedView, from: u16, to: u16) {
    let body = view.pane(0).unwrap().body;
    for (kind, column) in [
        (PointerEventKind::Down(PointerButton::Left), from),
        (PointerEventKind::Drag(PointerButton::Left), to),
        (PointerEventKind::Up(PointerButton::Left), to),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: body.x + column,
                row: body.y,
                modifiers: Modifiers::NONE,
            },
            view,
        )
        .unwrap();
    }
}

#[test]
fn a_pointer_drag_selects_through_the_character_it_ends_on() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "Testtest rest");
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);

    // The pointer names a character, not the boundary before it, so the word
    // is covered by pressing on its first letter and releasing on its last.
    drag_across(&mut app, &view, 0, 7);
    assert_eq!(app.active().selection.primary(), Range::new(0, 7));
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, 'y');
    assert_eq!(app.registers[&'"'].text, "Testtest");

    // Dragging the other way covers the same word: the pressed cell is the
    // one the selection ends on rather than the one it starts before.
    drag_across(&mut app, &view, 7, 0);
    assert_eq!(app.active().selection.primary(), Range::new(7, 0));
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, 'y');
    assert_eq!(app.registers[&'"'].text, "Testtest");

    // A press that goes nowhere is still a caret rather than a selection.
    drag_across(&mut app, &view, 4, 4);
    assert_eq!(app.active().selection.primary(), Range::new(4, 4));
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn right_click_on_any_selection_yanks_all_selections_to_the_system_clipboard() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(config, None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    seed(&mut app, "alpha beta gamma");
    let selection = Selection::new([Range::new(0, 4), Range::new(11, 15)].to_vec(), 1);
    app.active_mut().replace_selection(selection.clone());
    app.mode = Mode::Select;

    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Right),
            column: body.x + 13,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();

    assert_eq!(&*shared.lock().unwrap(), "alpha\ngamma");
    assert_eq!(app.active().selection, selection);
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.status, "yanked to system clipboard");
    assert_eq!(
        app.snapshot(&view).status.interaction_line,
        "right mouse click (yanked to system clipboard)"
    );

    *shared.lock().unwrap() = "unchanged".to_owned();
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Right),
            column: body.x + 7,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(&*shared.lock().unwrap(), "unchanged");
}

#[test]
fn right_click_does_not_clamp_gutter_or_trailing_cells_onto_a_selection() {
    let shared = Arc::new(Mutex::new("unchanged".to_owned()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    seed(&mut app, "alpha");
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 4)));
    app.mode = Mode::Select;

    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let pane = view.pane(0).unwrap();
    assert!(pane.gutter_width > 0);

    for column in [pane.body.x, pane.body.x + pane.body.width - 1] {
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Right),
                column,
                row: pane.body.y,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
        assert_eq!(&*shared.lock().unwrap(), "unchanged");
    }
}

#[test]
fn right_click_yanks_the_visible_caret_on_an_empty_row() {
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    seed(&mut app, "one\n\nthree");
    app.active_mut().replace_selection(Selection::point(4));

    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let pane = view.pane(0).unwrap();
    let text_x = pane.body.x + pane.gutter_width as u16;
    let empty_screen_row = pane
        .rows
        .iter()
        .position(|row| row.document_row == Some(1))
        .unwrap() as u16;
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Right),
            column: text_x,
            row: pane.body.y + empty_screen_row,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();

    assert_eq!(&*shared.lock().unwrap(), "\n");
}

#[test]
fn right_click_uses_viewport_relative_tab_stops_after_horizontal_scroll() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    config.editor.tab_width = 4;
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(config, None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    seed(&mut app, "ab\tz");
    app.active_mut().replace_selection(Selection::point(2));
    app.active_mut().scroll_col = 2;
    app.active_mut().preserve_scroll = true;

    let geometry = FrameGeometry {
        screen: Rect {
            width: 10,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 10,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let pane = view.pane(0).unwrap();
    assert_eq!(pane.scroll_col, 2);
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Right),
            column: pane.body.x + 3,
            row: pane.body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();

    assert_eq!(&*shared.lock().unwrap(), "\t");
}

#[cfg(unix)]
#[test]
fn terminal_paste_action_keeps_the_mode_while_default_p_enters_insert() {
    let config = serde_yaml::from_str::<Config>(
        "key-tables:\n  terminal-normal:\n    bind:\n      F5: terminal-paste\n",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.open_terminal(Some("/bin/cat".to_owned()));
    let terminal = app.active_terminal().unwrap();
    app.terminals.get_mut(terminal).unwrap().begin_review();
    app.mode = Mode::Normal;
    app.registers.insert(
        '"',
        Register {
            text: "hi".into(),
            ..Register::default()
        },
    );

    key(&mut app, KeyCode::Function(5), Modifiers::NONE);
    assert_eq!(app.status, "pasted Runyte register to terminal");
    assert_eq!(app.mode, Mode::Normal);

    app.status.clear();
    press(&mut app, '3');
    press(&mut app, 'p');
    assert_eq!(app.status, "pasted Runyte register to terminal");
    assert_eq!(app.mode, Mode::Insert);
}

#[cfg(unix)]
#[test]
fn right_click_yanks_a_wide_terminal_review_caret_from_its_second_cell() {
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    app.open_terminal(Some("/bin/cat".to_owned()));
    let terminal = app.active_terminal().unwrap();
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: "界\r\n".as_bytes().to_vec(),
    });
    app.terminals.get_mut(terminal).unwrap().begin_review();
    app.mode = Mode::Normal;

    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Right),
            column: body.x + 1,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();

    assert_eq!(&*shared.lock().unwrap(), "界");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.status,
        "terminal review selection yanked to system clipboard"
    );
}

/// Presses at a cell column on `row` of the pane body and releases there.
fn press_at(app: &mut App, view: &PreparedView, column: u16, row: u16) {
    let body = view.pane(0).unwrap().body;
    for kind in [
        PointerEventKind::Down(PointerButton::Left),
        PointerEventKind::Up(PointerButton::Left),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: body.x + column,
                row: body.y + row,
                modifiers: Modifiers::NONE,
            },
            view,
        )
        .unwrap();
    }
}

#[test]
fn a_press_past_the_end_of_a_line_lands_where_that_mode_lets_a_caret_sit() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(
        &mut app,
        "abc

longer line",
    );
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);

    // A Normal caret addresses a character, so the blank area past a line
    // names its last one rather than the place after it, exactly where `$`
    // would leave the caret.
    press_at(&mut app, &view, 9, 0);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active().head(), 2);
    press(&mut app, 'y');
    assert_eq!(app.registers[&'"'].text, "c");

    // An empty row has no character to land on, so its own offset is where
    // the caret belongs.
    press_at(&mut app, &view, 5, 1);
    assert_eq!(app.active().head(), 4);

    // An Insert caret may sit past the last character, which is what makes
    // clicking the blank area past a line append to it.
    press(&mut app, 'i');
    assert_eq!(app.mode, Mode::Insert);
    press_at(&mut app, &view, 9, 0);
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(app.active().head(), 3);
    press(&mut app, 'd');
    assert_eq!(
        text(&app),
        "abcd

longer line"
    );
}

#[cfg(unix)]
#[test]
fn a_reported_terminal_click_enters_input_before_forwarding() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_terminal(Some("/bin/cat".to_owned()));
    let id = app.active_terminal().unwrap();
    app.apply_terminal_output(TerminalOutput::Bytes {
        id,
        bytes: b"\x1b[?1000h\x1b[?1006h".to_vec(),
    });
    app.panes.insert(1, Pane::new(0));
    app.layout = Layout::Split {
        axis: Axis::Horizontal,
        ratio: u16::MAX / 2 + 1,
        first: Box::new(Layout::Pane(0)),
        second: Box::new(Layout::Pane(1)),
    };
    app.active_pane = 1;
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: body.x,
            row: body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(app.active_terminal(), Some(id));
    assert_eq!(
        app.handle_pointer_repeated(
            PointerEvent {
                kind: PointerEventKind::ScrollDown,
                column: body.x,
                row: body.y,
                modifiers: Modifiers::NONE,
            },
            &view,
            50,
        )
        .unwrap(),
        PointerOutcome::Unchanged
    );
}

#[cfg(unix)]
#[test]
fn pointer_focus_uses_insert_for_a_live_terminal_and_preserves_review() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_terminal(Some("/bin/cat".to_owned()));
    let terminal = app.active_terminal().unwrap();
    app.mode = Mode::Normal;
    app.panes.insert(1, Pane::new(0));
    app.layout = Layout::Split {
        axis: Axis::Horizontal,
        ratio: u16::MAX / 2 + 1,
        first: Box::new(Layout::Pane(0)),
        second: Box::new(Layout::Pane(1)),
    };
    app.active_pane = 1;
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let terminal_body = view.pane(0).unwrap().body;
    let document_body = view.pane(1).unwrap().body;

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: terminal_body.x,
            row: terminal_body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.mode, Mode::Insert);
    assert!(!app.terminals.get(terminal).unwrap().reviewing());

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: document_body.x,
            row: document_body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 1);
    assert_eq!(app.mode, Mode::Normal);

    app.terminals.get_mut(terminal).unwrap().begin_review();
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: terminal_body.x,
            row: terminal_body.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 0);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.terminals.get(terminal).unwrap().reviewing());

    app.handle_key(KeyStroke::char('i')).unwrap();
    assert_eq!(app.mode, Mode::Insert);
    assert!(!app.terminals.get(terminal).unwrap().reviewing());
}

#[test]
fn pointer_resize_requires_the_pointer_to_be_on_the_shared_edge_segment() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "top\nbottom\n");
    app.panes.insert(1, Pane::new(0));
    app.panes.insert(2, Pane::new(0));
    app.layout = Layout::Split {
        axis: Axis::Vertical,
        ratio: u16::MAX / 2 + 1,
        first: Box::new(Layout::Split {
            axis: Axis::Horizontal,
            ratio: u16::MAX / 2 + 1,
            first: Box::new(Layout::Pane(0)),
            second: Box::new(Layout::Pane(2)),
        }),
        second: Box::new(Layout::Pane(1)),
    };
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 22,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 20,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let left = view.pane(0).unwrap().area;
    let bottom = view.pane(1).unwrap().area;
    let boundary = left.x + left.width;

    assert_eq!(
        pointer_resize_pair(&view, boundary, left.y + 2),
        Some((0, 2, Axis::Horizontal))
    );
    assert_eq!(pointer_pane(&view, boundary, bottom.y + 2), Some(1));
    assert_eq!(pointer_resize_pair(&view, boundary, bottom.y + 2), None);

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: boundary,
            row: bottom.y + 2,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 1);

    // A frontend may race a pane close with a previously prepared frame;
    // stale pane identities must be ignored rather than indexed.
    let stale_area = view.pane(2).unwrap().area;
    app.panes.remove(&2);
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::ScrollDown,
            column: stale_area.x + 1,
            row: stale_area.y + 1,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
}

#[test]
fn pointer_respects_prompt_and_insert_ownership_and_cancels_modal_state() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abcdef");
    let geometry = FrameGeometry {
        screen: Rect {
            width: 30,
            height: 8,
            ..Rect::default()
        },
        editor: Rect {
            width: 30,
            height: 6,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;
    let click = PointerEvent {
        kind: PointerEventKind::Down(PointerButton::Left),
        column: body.x + 3,
        row: body.y,
        modifiers: Modifiers::NONE,
    };

    app.status = "keep this".to_owned();
    app.status_error = true;
    let before_motion = app.active().selection.clone();
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Moved,
            ..click
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.status, "keep this");
    assert!(app.status_error);
    assert_eq!(app.active().selection, before_motion);

    app.mode = Mode::Command;
    app.command = "write".to_owned();
    let before = app.active().selection.clone();
    app.handle_pointer(click, &view).unwrap();
    assert_eq!(app.mode, Mode::Command);
    assert_eq!(app.command, "write");
    assert_eq!(app.active().selection, before);

    app.mode = Mode::Insert;
    app.handle_pointer(click, &view).unwrap();
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(app.active().head(), 3);

    app.mode = Mode::Normal;
    app.replace_active_selection(Selection::point(0));
    app.handle_key(KeyStroke::char('2')).unwrap();
    app.handle_pointer(
        PointerEvent {
            column: body.x,
            ..click
        },
        &view,
    )
    .unwrap();
    app.handle_key(KeyStroke::char('l')).unwrap();
    assert_eq!(app.active().head(), 1, "pointer press clears modal count");

    app.jump = crate::jump_labels::JumpLabels::new([4]);
    app.handle_pointer(
        PointerEvent {
            column: body.x + 2,
            ..click
        },
        &view,
    )
    .unwrap();
    assert!(
        app.jump.is_none(),
        "pointer press cancels stale jump labels"
    );
    app.handle_key(KeyStroke::char('d')).unwrap();
    assert_eq!(app.buffers[0].text().to_string(), "abdef");

    let mut second = App::new(Config::default(), None).unwrap();
    seed(&mut second, "abcdef");
    let second_view = second.prepare_view(geometry);
    let second_body = second_view.pane(0).unwrap().body;
    second
        .handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column: second_body.x + second_view.pane(0).unwrap().gutter_width as u16 + 4,
                row: second_body.y,
                modifiers: Modifiers::NONE,
            },
            &second_view,
        )
        .unwrap();
    second
        .handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Drag(PointerButton::Left),
                column: second_body.x + second_view.pane(0).unwrap().gutter_width as u16 + 2,
                row: second_body.y,
                modifiers: Modifiers::NONE,
            },
            &second_view,
        )
        .unwrap();
    second
        .handle_key(KeyStroke::plain(KeyCode::Escape))
        .unwrap();
    second.handle_key(KeyStroke::char('d')).unwrap();
    assert_eq!(second.buffers[0].text().to_string(), "abdef");
}

#[test]
fn direct_pointer_input_cannot_interleave_with_macro_replay() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcdef");
    let geometry = FrameGeometry {
        screen: Rect {
            width: 30,
            height: 8,
            ..Rect::default()
        },
        editor: Rect {
            width: 30,
            height: 6,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(0).unwrap().body;
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
    app.replay_macro('a', 1_000).unwrap();
    let selection = app.active().selection.clone();

    let outcome = app
        .handle_pointer_repeated(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column: body.x + 5,
                row: body.y,
                modifiers: Modifiers::NONE,
            },
            &view,
            1,
        )
        .unwrap();

    assert_eq!(outcome, PointerOutcome::Unchanged);
    assert_eq!(app.active().selection, selection);
    assert!(app.macro_replay_pending());
}

#[test]
fn pointer_focus_leaves_insert_and_drag_selection_still_enters_select() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abcdef");
    app.split(Axis::Horizontal, None).unwrap();
    app.activate_pane(0);
    app.mode = Mode::Insert;
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 10,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 8,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let destination = view.pane(1).unwrap().body;

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: destination.x + 1,
            row: destination.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active_pane, 1);
    assert_eq!(app.mode, Mode::Normal);

    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Drag(PointerButton::Left),
            column: destination.x + 4,
            row: destination.y,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(app.active().selection.primary(), Range::new(1, 4));
    assert_eq!(app.mode, Mode::Select);
}

#[test]
fn pointer_rows_skip_folded_document_lines() {
    let path = temporary("pointer-fold.rs");
    fs::write(
        &path,
        "fn folded() {\n    let one = 1;\n    let two = 2;\n}\nafter\n",
    )
    .unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.fold_all_syntax();
    let geometry = FrameGeometry {
        screen: Rect {
            width: 50,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width: 50,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let pane = view.pane(0).unwrap();
    assert_ne!(pane.rows[1].document_row, Some(1));
    let expected_row = pane.rows[1].document_row.expect("a text row");
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: pane.body.x + pane.gutter_width as u16,
            row: pane.body.y + 1,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(cursor(&app).row, expected_row);

    fs::remove_file(path).unwrap();
}

#[test]
fn folds_invalidate_in_every_shared_pane_and_gotos_reveal_hidden_targets() {
    let path = temporary("syntax-fold-invalidation.rs");
    fs::write(&path, "fn outer() {\n    let value = 1;\n}\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let folds = app.syntax[0]
        .as_ref()
        .unwrap()
        .folds(app.buffers[0].text(), &app.registry)
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.range)
        .collect::<Vec<_>>();
    app.panes.get_mut(&0).unwrap().folds.collapsed = folds.clone();
    app.panes.insert(1, Pane::new(0));
    app.panes.get_mut(&1).unwrap().folds.collapsed = folds;

    app.replace_active_selection(Selection::point(app.buffers[0].line_to_offset(1)));
    app.reveal_active_selection_from_folds();
    assert!(app.panes[&0].folds.collapsed.is_empty());
    assert!(!app.panes[&1].folds.collapsed.is_empty());

    app.replace_active_selection(Selection::point(0));
    app.insert_char(' ');
    assert!(
        app.panes
            .values()
            .all(|pane| pane.folds.collapsed.is_empty())
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn folded_soft_wrap_projection_skips_hidden_rows_for_view_and_scroll() {
    let path = temporary("syntax-fold-wrap.rs");
    fs::write(
        &path,
        "fn outer_with_a_deliberately_long_name() {\n    let hidden = 1;\n}\nlast\n",
    )
    .unwrap();
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, Some(path.clone())).unwrap();
    app.fold_all_syntax();
    let geometry = FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width: 24,
            height: 10,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width: 24,
            height: 8,
        },
        status: Rect {
            x: 0,
            y: 8,
            width: 24,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: 9,
            width: 24,
            height: 1,
        },
    };
    let prepared = app.prepare_view(geometry);
    let rows = &prepared.pane(0).unwrap().rows;
    assert!(rows.iter().any(|row| row.continuation));
    assert!(rows.iter().all(|row| row.document_row != Some(1)));

    while app.active().scroll_row == 0 {
        app.scroll_view(1);
    }
    assert_eq!(app.active().scroll_row, 2);
    fs::remove_file(path).unwrap();
}

#[test]
fn toggle_opens_the_effective_outer_fold_when_nested_ranges_share_an_anchor() {
    let path = temporary("syntax-fold-nested-anchor.rs");
    fs::write(&path, "fn outer() { if ready {\n    hidden();\n}\n}\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.fold_all_syntax();
    let before = app.resolved_folds(0);
    assert!(before.iter().filter(|fold| fold.anchor_row == 0).count() >= 2);
    let widest = before
        .iter()
        .filter(|fold| fold.anchor_row == 0)
        .map(|fold| fold.end_hidden_row)
        .max()
        .unwrap();

    app.toggle_syntax_fold();

    let after = app.resolved_folds(0);
    assert!(
        after
            .iter()
            .filter(|fold| fold.anchor_row == 0)
            .all(|fold| fold.end_hidden_row < widest),
        "the visible widest fold must open before a hidden child"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn fold_degradation_status_never_claims_a_partial_projection_is_complete() {
    assert_eq!(fold_degradation_suffix(0, false), "");
    assert!(fold_degradation_suffix(0, true).contains("partial"));
    assert!(fold_degradation_suffix(2, false).contains("degraded"));
    let both = fold_degradation_suffix(2, true);
    assert!(both.contains("partial") && both.contains("2 syntax issue"));
}

#[test]
fn config_commands_and_binding_open_the_registry_backed_buffer() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = true;
    assert!(app.pane_soft_wrap(app.active_pane));
    app.execute_command("config").unwrap();
    assert_eq!(app.active_buffer().display_name(), "[config]");
    assert!(app.active_buffer().is_read_only());
    assert!(app.pane_soft_wrap(app.active_pane));
    let text = app.active_buffer().to_string();
    assert!(text.contains("Setting"));
    assert!(text.contains("Description"));
    assert!(text.contains("Saved value"));
    assert!(text.contains("keys.preset"));
    assert!(text.contains("or a preset in presets.d"));
    assert!(!text.contains("editor.grammar"));
    assert!(text.contains("runyte"));

    app.execute_command("settings").unwrap();
    assert_eq!(app.active_buffer().display_name(), "[config]");
    press(&mut app, ' ');
    press(&mut app, 'o');
    press(&mut app, 'o');
    assert_eq!(app.active_buffer().display_name(), "[config]");
    assert_eq!(
        app.buffers
            .iter()
            .filter(|buffer| buffer.is_settings())
            .count(),
        1
    );
}

#[test]
fn config_column_colours_reach_snapshots_and_refresh_after_value_width_changes() {
    let mut config = Config::default();
    config.editor.soft_wrap = false;
    let mut app = App::new(config, None).unwrap();
    app.open_settings_buffer();
    let buffer = app.active().buffer;
    for theme in ["ocean-dark", "a-very-long-saved-theme-name"] {
        app.persisted_config.theme = Some(theme.to_owned());
        app.refresh_settings_buffers();
        let spans = app.highlights(buffer, 0, app.active_buffer().len_chars());
        let coloured = spans
            .iter()
            .map(|span| {
                (
                    text(&app)
                        .chars()
                        .skip(span.from)
                        .take(span.to - span.from)
                        .collect::<String>(),
                    span.scope.name(),
                )
            })
            .collect::<Vec<_>>();
        assert!(coloured.contains(&("theme".to_owned(), "function")));
        assert!(coloured.contains(&(theme.to_owned(), "constant")));
        assert_eq!(coloured.len(), SettingId::ALL.len() * 2);

        let mut geometry = prompt_test_geometry();
        geometry.screen.width = 180;
        geometry.editor.width = 180;
        let prepared = app.prepare_view(geometry);
        let snapshot = app.snapshot(&prepared);
        let row = snapshot
            .pane(app.active_pane)
            .unwrap()
            .rows
            .iter()
            .find_map(|row| match row {
                crate::snapshot::SnapshotRow::Text(row) if row.document_row == 2 => Some(row),
                _ => None,
            })
            .unwrap();
        for (expected, scope_name) in [
            ("keys.preset", Some("function")),
            ("runyte", Some("constant")),
            (SettingId::KeysPreset.descriptor().description, None),
        ] {
            assert!(
                row.runs.iter().any(|run| {
                    run.text.contains(expected)
                        && matches!(
                            run.kind,
                            crate::snapshot::TextRunKind::Text { scope, .. }
                                if scope.map(|scope| scope.name()) == scope_name
                        )
                }),
                "missing {expected:?} with scope {scope_name:?}: {:?}",
                row.runs
            );
        }
    }
}

#[test]
fn notification_commands_open_one_complete_buffer_and_acknowledge_history() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.error_from(
        "Git",
        "Git operation failed",
        "git failed\nstdout line\nstderr line",
    );
    assert_eq!(app.unread_notification_counts().errors, 1);

    app.execute_command("not").unwrap();

    assert_eq!(app.active_buffer().display_name(), "[notifications]");
    assert!(app.active_buffer().is_read_only());
    assert!(
        app.active_buffer()
            .to_string()
            .contains("stdout line\nstderr line")
    );
    assert_eq!(
        app.unread_notification_counts(),
        NotificationCounts::default()
    );

    app.execute_command("notifications").unwrap();
    assert_eq!(
        app.buffers
            .iter()
            .filter(|buffer| buffer.is_notifications())
            .count(),
        1
    );
}

/// A process with no diagnostic log says so instead of opening an empty page.
///
/// Nothing in the library test binary installs a process-wide logger — the
/// `log` module's own tests drive a `Logger` value directly — so this is the
/// state every in-process editor is in.
#[test]
fn opening_the_log_without_one_installed_reports_it_rather_than_opening_a_page() {
    let mut app = App::new(Config::default(), None).unwrap();
    let before = app.buffers.len();

    app.execute_command("log-open").unwrap();

    assert_eq!(app.buffers.len(), before, "no buffer was opened");
    assert_ne!(app.active_buffer().display_name(), "[log]");
    let reason = CommandId::Colon(ColonCommand::LogOpen)
        .platform_unavailable()
        .unwrap_or("no diagnostic log");
    assert!(app.status.contains(reason), "{}", app.status);
    assert!(app.status_error);
}

/// `acknowledge` in `NotificationCenter` only marks read what already
/// existed when the buffer opened; anything that arrives afterward
/// legitimately raises the count again. This confirms the buffer itself
/// is not a snapshot frozen at open time either: `push_notification`
/// rewrites every open `[notifications]` buffer through
/// `refresh_notification_buffers`, so a notification that arrives while
/// the buffer is still on screen shows up in it without the person
/// having to close and reopen it.
#[test]
fn the_notifications_buffer_refreshes_while_open_and_the_new_entry_counts_as_unread_again() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.error_from("Runyte", "Operation failed", "first failure");
    app.execute_command("not").unwrap();
    assert_eq!(
        app.unread_notification_counts(),
        NotificationCounts::default()
    );
    assert!(!app.active_buffer().to_string().contains("second failure"));

    app.error_from("Runyte", "Operation failed", "second failure");

    assert!(app.active_buffer().to_string().contains("second failure"));
    assert_eq!(app.unread_notification_counts().errors, 1);
}

#[test]
fn delayed_git_failure_never_marks_a_newer_action_echo() {
    let mut app = App::new(Config::default(), None).unwrap();
    let request = GitRequestId::from_raw(99);
    app.git_state.action_origins_mut().insert(request, 1);
    app.action_feedback = Some(ActionFeedback {
        id: 2,
        spelling: "g l".to_owned(),
        text: "g l (Move to line end)".to_owned(),
        is_error: false,
    });

    app.apply_git_service_event(GitServiceEvent::Completed {
        id: request,
        operation: GitOperation::Mutate {
            repository: Repository::new("/repository"),
            mutation: GitMutation::Stage(vec![PathBuf::from("/repository/file")]),
            refresh: RefreshSpec::default(),
        },
        result: Box::new(Err(crate::git::GitError::Failed {
            command: "git add".to_owned(),
            code: Some(1),
            signal: None,
            stderr: "refused".to_owned(),
        })),
        state: GitServiceState::Failed,
        coalesced: false,
    });

    assert_eq!(app.displayed_status_message(), "g l (Move to line end)");
    assert_eq!(app.unread_notification_counts().errors, 1);
}

#[test]
fn asynchronous_git_mutation_failure_echoes_its_message_inline() {
    let mut app = App::new(Config::default(), None).unwrap();
    let request = GitRequestId::from_raw(11);
    app.git_state.action_origins_mut().insert(request, 3);
    app.action_feedback = Some(ActionFeedback {
        id: 3,
        spelling: "Tab s".to_owned(),
        text: "Tab s (Stage selected files)".to_owned(),
        is_error: false,
    });

    app.apply_git_service_event(GitServiceEvent::Completed {
        id: request,
        operation: GitOperation::Mutate {
            repository: Repository::new("/repository"),
            mutation: GitMutation::Stage(vec![PathBuf::from("/repository/file")]),
            refresh: RefreshSpec::default(),
        },
        result: Box::new(Err(crate::git::GitError::Failed {
            command: "git add".to_owned(),
            code: Some(1),
            signal: None,
            stderr: "refused".to_owned(),
        })),
        state: GitServiceState::Failed,
        coalesced: false,
    });

    assert_eq!(
        app.displayed_status_message(),
        "Tab s (Stage selected files · failed: `git add` failed with status 1: \
             refused; showing the last known Git state)"
    );
    assert!(app.displayed_status_message_is_error());
    assert_eq!(app.unread_notification_counts().errors, 1);
}

#[test]
fn asynchronous_git_one_shot_read_failure_has_no_prior_state_to_show() {
    let mut app = App::new(Config::default(), None).unwrap();
    // Attached but never read: a failure of a repository the editor has let
    // go of is not reported at all.
    app.git.attach(Some(Repository::new("/repository")));

    app.apply_git_service_event(GitServiceEvent::Completed {
        id: GitRequestId::from_raw(12),
        operation: GitOperation::CommitDetail {
            repository: Repository::new("/repository"),
            oid: "a".repeat(40),
        },
        result: Box::new(Err(crate::git::GitError::TooLarge {
            command: "git show".to_owned(),
            limit: 16,
        })),
        state: GitServiceState::Failed,
        coalesced: false,
    });

    assert_eq!(
        app.status,
        "`git show` produced more than 16 bytes of output"
    );
    assert!(app.status_error);
    assert!(!app.git_state.snapshot_stale());
}

#[test]
fn asynchronous_git_success_updates_its_echo_and_retains_multiline_output() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.action_feedback = Some(ActionFeedback {
        id: 7,
        spelling: "Tab c".to_owned(),
        text: "Tab c (Commit staged changes)".to_owned(),
        is_error: false,
    });

    app.apply_git_mutation_result(
        GitMutation::Commit {
            message: "summary".to_owned(),
        },
        Vec::new(),
        Some("[main abc123] summary\n 2 files changed".to_owned()),
        None,
        GitServiceState::Completed,
        Some(7),
    );

    assert_eq!(
        app.displayed_status_message(),
        "Tab c ([main abc123] summary)"
    );
    assert_eq!(app.unread_notification_counts().infos, 1);
    assert!(
        app.notifications.entries()[0]
            .body
            .contains("2 files changed")
    );
}

#[test]
#[cfg(not(windows))]
fn successful_worktree_creation_attaches_only_in_persistent_mode() {
    let fixture = super::git_merges::MergeFixture::new(false, false);
    for persistent in [false, true] {
        let (mut app, operations) = fixture.app();
        if persistent {
            app.enable_persistent_session();
        }
        while operations.try_recv().is_ok() {}
        app.git_state.action_origins_mut().clear();
        context_action(&mut app, 'w');
        type_text(&mut app, "linked");
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        let GitOperation::Mutate {
            repository,
            mutation,
            ..
        } = &operation
        else {
            panic!("expected a new worktree, got {operation:?}")
        };
        let response = GitResponse::Mutation {
            mutation: mutation.clone(),
            applied_paths: Vec::new(),
            summary: None,
            failure: None,
            snapshot: Box::new(Ok(super::git_discovery::empty_snapshot(repository, 1))),
        };
        let id = *app.git_state.action_origins_mut().keys().next().unwrap();
        app.apply_git_service_event(GitServiceEvent::Completed {
            id,
            operation,
            result: Box::new(Ok(response)),
            state: GitServiceState::Completed,
            coalesced: false,
        });
        assert!(app.status.contains("created worktree"), "{}", app.status);
        assert_eq!(app.should_quit, persistent);
        assert_eq!(
            app.take_workspace_switch()
                .map(|request| switch_target_path(&request).to_path_buf()),
            persistent.then(|| fixture.0.join("linked"))
        );
    }
}

#[test]
fn uncertain_worktree_creation_never_requests_attachment() {
    let destination = PathBuf::from("/repository/uncertain");
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();

    app.apply_git_mutation_result(
        GitMutation::CreateWorktree(WorktreeCreate {
            destination,
            start: "main".to_owned(),
            new_branch: None,
            upstream: None,
        }),
        Vec::new(),
        None,
        Some(crate::git::GitError::Failed {
            command: "git worktree add".to_owned(),
            code: None,
            signal: None,
            stderr: "outcome unknown".to_owned(),
        }),
        GitServiceState::CompletedWithUncertainState,
        None,
    );

    assert!(app.take_workspace_switch().is_none());
    assert!(!app.should_quit);
    assert!(app.status_error);
}

#[test]
fn notifications_remain_bounded_without_materializing_a_hidden_buffer() {
    let mut app = App::new(Config::default(), None).unwrap();
    let buffers = app.buffers.len();
    for index in 0..10 {
        app.push_notification(NotificationDraft::new(
            NotificationSeverity::Error,
            "Git",
            format!("failure {index}"),
            "x".repeat(crate::notification::MAX_NOTIFICATION_BYTES + 1),
        ));
    }

    assert_eq!(app.buffers.len(), buffers);
    assert!(app.notifications.retained_bytes() <= crate::notification::MAX_HISTORY_BYTES);
}

#[test]
fn config_navigation_follows_soft_wrap_without_rewriting_shared_text() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, None).unwrap();
    app.open_settings_buffer();
    let original = text(&app);
    let buffer = app.active().buffer;
    app.panes.insert(1, Pane::new(buffer));
    app.active_mut().wrap_width = 20;
    app.panes.get_mut(&1).unwrap().wrap_width = 160;
    set_cursor(&mut app, 2, 0);

    press(&mut app, 'j');
    assert_eq!(cursor(&app).row, 2);
    assert!(cursor(&app).col > 0);
    press(&mut app, 'k');
    assert_eq!(cursor(&app), Position::new(2, 0));

    for ch in [' ', 'p', 's'] {
        press(&mut app, ch);
    }
    assert!(!app.pane_soft_wrap(app.active_pane));
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(3, 0));
    assert_eq!(text(&app), original);
    app.active_pane = 1;
    for ch in [' ', 'p', 's'] {
        press(&mut app, ch);
    }
    let offset = app.active_buffer().line_to_offset(2);
    app.active_mut().replace_selection(Selection::point(offset));
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(3, 0));
    assert_eq!(text(&app), original);
}

#[test]
fn enter_on_a_wrapped_config_continuation_opens_that_settings_choices() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, None).unwrap();
    app.open_settings_buffer();
    app.active_mut().wrap_width = 20;
    let rows = (0..app.active_buffer().len_lines())
        .filter(|row| {
            app.active_buffer().setting_at(*row) == Some(SettingId::EditorShowHiddenFiles)
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1);
    set_cursor(&mut app, rows[0], 0);
    press(&mut app, 'j');
    assert_eq!(cursor(&app).row, rows[0]);
    assert!(cursor(&app).col > 0);

    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(matches!(app.settings_view, Some(SettingsView::Values(_))));
    assert!(app.list_actions.iter().all(|action| matches!(
        action,
        ListAction::SettingValue {
            setting: SettingId::EditorShowHiddenFiles,
            ..
        }
    )));
    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::ResultList)
        .unwrap();
    assert_eq!(
        overlay.layout,
        crate::snapshot::OverlayLayout::SettingChoice
    );
    assert_eq!(overlay.purpose, crate::snapshot::OverlayPurpose::Choice);
}

#[test]
fn setting_value_rows_label_selected_and_saved_without_generic_choice_text() {
    let mut config = Config::default();
    config.editor.smart_newline = false;
    config.editor.explorer_sort = crate::config::ExplorerSort::Name;
    let mut app = App::new(config, None).unwrap();
    app.persisted_config.editor.smart_newline = true;
    app.persisted_config.editor.explorer_sort = crate::config::ExplorerSort::Size;

    app.open_setting_values(SettingId::EditorSmartNewline);
    let picker = app.list.as_ref().unwrap();
    assert_eq!(picker.items.len(), 2);
    assert!(
        picker
            .items
            .iter()
            .any(|item| item.label == "false" && item.detail == "selected")
    );
    assert!(
        picker
            .items
            .iter()
            .any(|item| item.label == "true" && item.detail == "saved")
    );
    assert_eq!(picker.items[picker.selected].detail, "selected");
    let saved_row = picker
        .items
        .iter()
        .position(|item| item.detail == "saved")
        .unwrap();
    app.list.as_mut().unwrap().selected = saved_row;
    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::ResultList)
        .unwrap();
    assert_eq!(overlay.selected, Some(saved_row));
    assert_eq!(overlay.rows[saved_row].detail, "saved");
    assert!(overlay.rows.iter().any(|row| row.detail == "selected"));

    app.open_setting_values(SettingId::EditorExplorerSort);
    let picker = app.list.as_mut().unwrap();
    assert!(picker.items.iter().any(|item| item.detail == "selected"));
    assert!(picker.items.iter().any(|item| item.detail == "saved"));
    assert!(picker.items.iter().any(|item| item.detail.is_empty()));
    for character in "choice".chars() {
        picker.push_filter(character);
    }
    assert!(
        picker.visible_indices().is_empty(),
        "removed row labels must not match the filter"
    );
}

#[test]
fn explorer_order_rows_use_the_same_labels_as_setting_values() {
    let directory = temporary("order-choice-labels");
    fs::create_dir(&directory).unwrap();
    let mut config = Config::default();
    config.editor.explorer_sort = crate::config::ExplorerSort::Name;
    let mut app = App::new(config, Some(directory.clone())).unwrap();
    app.persisted_config.editor.explorer_sort = crate::config::ExplorerSort::Size;

    app.choose_explorer_order().unwrap();
    let picker = app.list.as_ref().unwrap();
    assert_eq!(picker.items.len(), crate::config::ExplorerSort::ALL.len());
    assert_eq!(picker.items[picker.selected].detail, "selected");
    assert!(picker.items.iter().any(|item| item.detail == "saved"));
    assert!(picker.items.iter().any(|item| item.detail.is_empty()));
    assert!(
        picker
            .items
            .iter()
            .all(|item| item.detail != "choice" && item.detail != "in use")
    );
    fs::remove_dir(directory).unwrap();
}

#[test]
fn hard_wrap_width_setting_uses_a_typed_prompt_and_persists_on_enter() {
    let path = temporary("settings-hard-wrap-width.yaml");
    fs::write(&path, "editor:\n  hard_wrap_width: 80\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    app.open_settings_buffer();
    let width = (0..app.active_buffer().len_lines())
        .find(|row| app.active_buffer().setting_at(*row) == Some(SettingId::EditorHardWrapWidth))
        .unwrap();
    let offset = app.active_buffer().line_to_offset(width);
    app.active_mut().replace_selection(Selection::point(offset));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(app.list.is_none());
    assert_eq!(
        app.prompt_kind,
        PromptKind::SettingValue(SettingId::EditorHardWrapWidth)
    );
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    press(&mut app, '0');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        app.prompt_kind,
        PromptKind::SettingValue(SettingId::EditorHardWrapWidth)
    );
    assert_eq!(app.config.editor.hard_wrap_width, 80);
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    for digit in ['9', '6'] {
        press(&mut app, digit);
    }
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(app.config.editor.hard_wrap_width, 96);
    assert_eq!(app.persisted_config.editor.hard_wrap_width, 96);
    assert_eq!(app.prompt_kind, PromptKind::Command);
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("hard_wrap_width: 96")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn git_refresh_interval_uses_a_typed_seconds_prompt_and_accepts_zero() {
    let path = temporary("settings-git-refresh-interval.yaml");
    fs::write(&path, "git:\n  refresh_interval_seconds: 5\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    app.open_settings_buffer();
    let interval = (0..app.active_buffer().len_lines())
        .find(|row| {
            app.active_buffer().setting_at(*row) == Some(SettingId::GitRefreshIntervalSeconds)
        })
        .unwrap();
    let offset = app.active_buffer().line_to_offset(interval);
    app.active_mut().replace_selection(Selection::point(offset));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(app.list.is_none(), "the integer choice list was reopened");
    assert_eq!(
        app.prompt_kind,
        PromptKind::SettingValue(SettingId::GitRefreshIntervalSeconds)
    );
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    press(&mut app, 'x');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        app.prompt_kind,
        PromptKind::SettingValue(SettingId::GitRefreshIntervalSeconds)
    );
    assert!(app.status.contains("integer from 0 through 3600"));

    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    press(&mut app, '0');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(app.config.git.refresh_interval_seconds, 0);
    assert_eq!(app.persisted_config.git.refresh_interval_seconds, 0);
    assert_eq!(app.prompt_kind, PromptKind::Command);
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("refresh_interval_seconds: 0")
    );
    fs::remove_file(path).unwrap();
}

/// The keymap is a reading of configuration, so toggling the option has to
/// move key execution, help, and the hint popup together — which it only
/// does if the registry itself changes.
#[test]
fn toggling_fast_pane_keys_swaps_the_registry_the_editor_answers_from() {
    use crate::keymap::{Key, KeySequence, Lookup};

    let path = temporary("settings-fast-pane-keys.yaml");
    fs::write(&path, "editor:\n  fast_pane_keys: false\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);

    let moves_panes = |app: &App| {
        matches!(
            app.keymap()
                .lookup(Mode::Normal, &KeySequence::from(Key::ctrl('l'))),
            Lookup::Exact(binding)
                if binding.target
                    == BindingTarget::Editor(EditorCommand::FocusWindowRight)
        )
    };
    assert!(!moves_panes(&app));

    app.open_setting_values(SettingId::EditorFastPaneKeys);
    let enabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(true),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = enabled;

    // A preview is live, and a cancelled preview leaves nothing behind.
    app.preview_selected_setting_value();
    assert!(moves_panes(&app));
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(!moves_panes(&app));

    app.open_setting_values(SettingId::EditorFastPaneKeys);
    app.list.as_mut().unwrap().selected = enabled;
    app.preview_selected_setting_value();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.config.editor.fast_pane_keys);
    assert!(moves_panes(&app));
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("fast_pane_keys: true")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn immediate_setting_preview_rolls_back_and_enter_persists_losslessly() {
    let path = temporary("settings-preview.yaml");
    let original = "# keep this comment\nunknown: kept\neditor:\n  line_numbers: true\n";
    fs::write(&path, original).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);

    app.open_setting_values(SettingId::EditorLineNumbers);
    let disabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(false),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = disabled;
    app.preview_selected_setting_value();
    assert!(!app.config.editor.line_numbers);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.config.editor.line_numbers);

    app.open_setting_values(SettingId::EditorLineNumbers);
    app.list.as_mut().unwrap().selected = disabled;
    app.preview_selected_setting_value();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("# keep this comment"));
    assert!(saved.contains("unknown: kept"));
    assert!(saved.contains("line_numbers: false"));
    assert!(!app.config.editor.line_numbers);
    assert!(app.list.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn focused_theme_setting_previews_without_remembering_and_saves_on_enter() {
    let path = temporary("theme-settings.yaml");
    let source = "theme: light\neditor: {tab_width: 2} # keep compact\n";
    fs::write(&path, source).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);

    app.open_setting_values(SettingId::Theme);
    let dark = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Text(value),
                    ..
                } if value == "dark"
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = dark;
    app.preview_selected_setting_value();
    assert_eq!(app.theme_name, "dark");
    assert_eq!(
        app.terminals.default_colors(),
        DefaultColors::new(Some((0xd6, 0xda, 0xe0)), Some((0x16, 0x18, 0x1d)))
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    key(&mut app, KeyCode::Char(' '), Modifiers::NONE);
    assert_eq!(app.theme_name, "light");
    assert_eq!(
        app.terminals.default_colors(),
        DefaultColors::new(Some((0x24, 0x29, 0x2f)), Some((0xfb, 0xfb, 0xfa)))
    );

    app.open_setting_values(SettingId::Theme);
    app.list.as_mut().unwrap().selected = dark;
    app.preview_selected_setting_value();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.theme_name, "dark");
    assert_eq!(
        app.terminals.default_colors(),
        DefaultColors::new(Some((0xd6, 0xda, 0xe0)), Some((0x16, 0x18, 0x1d)))
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        source.replace("theme: light", "theme: 'dark'")
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn focus_setting_previews_fading_live_and_saves_the_startup_state() {
    let path = temporary("focus-settings.yaml");
    let source = "focus:\n  radius: 3\n";
    fs::write(&path, source).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    let fading = |app: &mut App| {
        let prepared = app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
            0, 0, 60, 20,
        )));
        app.snapshot(&prepared).focus
    };
    let select_enabled = |app: &mut App| {
        app.open_setting_values(SettingId::FocusEnabled);
        let enabled = app
            .list_actions
            .iter()
            .position(|action| {
                matches!(
                    action,
                    ListAction::SettingValue {
                        value: SettingValue::Boolean(true),
                        ..
                    }
                )
            })
            .unwrap();
        app.list.as_mut().unwrap().selected = enabled;
        app.preview_selected_setting_value();
    };
    assert_eq!(fading(&mut app), None);

    select_enabled(&mut app);
    assert!(app.config.focus.enabled, "the preview fades immediately");
    assert_eq!(fading(&mut app).map(|focus| focus.radius), Some(3));
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(
        !app.config.focus.enabled,
        "cancelling rolls the preview back"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), source);

    select_enabled(&mut app);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.config.focus.enabled);
    assert!(app.persisted_config.focus.enabled);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "focus:\n  radius: 3\n  enabled: true\n"
    );

    // `:focus` still only changes this session.
    app.execute_command("focus").unwrap();
    assert_eq!(fading(&mut app), None);
    assert!(app.persisted_config.focus.enabled);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "focus:\n  radius: 3\n  enabled: true\n"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn restart_required_setting_is_saved_without_claiming_a_live_transition() {
    let mut disabled_config = Config::default();
    disabled_config.lsp.enable = false;
    let mut disabled = App::new(disabled_config, None).unwrap();
    let (disabled_handle, _disabled_commands) = crate::lsp::command_channel();
    disabled.lsp_workspace_allowed = true;
    disabled.attach_lsp(disabled_handle);
    assert_eq!(
        disabled.effective_setting_value(SettingId::LspEnable),
        SettingValue::Boolean(false),
        "an attached manager does not enable a disabled runtime policy"
    );

    let path = temporary("settings-lsp.yaml");
    fs::write(&path, "lsp:\n  enable: true\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    assert!(!app.ports.has_lsp());
    assert_eq!(
        app.effective_setting_value(SettingId::LspEnable),
        SettingValue::Boolean(true),
        "startup policy is effective before the manager attaches"
    );

    app.open_setting_values(SettingId::LspEnable);
    let disabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(false),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = disabled;
    app.preview_selected_setting_value();
    assert!(
        app.config.lsp.enable,
        "restart-required preview is not live"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(!app.ports.has_lsp());
    assert!(
        app.config.lsp.enable,
        "runtime LSP policy changes on restart"
    );
    assert!(!app.persisted_config.lsp.enable);
    assert!(app.status.contains("restart Runyte to apply"));
    assert!(fs::read_to_string(&path).unwrap().contains("enable: false"));
    app.open_settings_buffer();
    let lsp_row = (0..app.active_buffer().len_lines())
        .find(|row| app.active_buffer().setting_at(*row) == Some(SettingId::LspEnable))
        .unwrap();
    assert!(app.active_buffer().line_string(lsp_row).contains("false"));
    fs::remove_file(path).unwrap();
}

#[test]
fn run_mode_is_visible_and_saved_for_future_launches_only() {
    // A file still using the deprecated key shows the mode it selects, and
    // saving writes the current key, which takes precedence from then on.
    let path = temporary("settings-workspace-mode.yaml");
    fs::write(&path, "workspace:\n  mode: standalone\n").unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    app.open_settings_buffer();

    let row = (0..app.active_buffer().len_lines())
        .find(|row| app.active_buffer().setting_at(*row) == Some(SettingId::RunMode))
        .unwrap();
    assert!(app.active_buffer().line_string(row).contains("ide"));

    app.open_setting_values(SettingId::RunMode);
    let persistent = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::RunMode(RunMode::Mux),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = persistent;
    app.preview_selected_setting_value();
    assert_eq!(
        app.config.mode(),
        RunMode::Ide,
        "the launch mode was already selected before App construction"
    );

    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(app.config.mode(), RunMode::Ide);
    assert_eq!(app.persisted_config.mode(), RunMode::Mux);
    assert!(app.status.contains("restart Runyte to apply"));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "workspace:\n  mode: standalone\nmode: mux\n"
    );
    app.open_settings_buffer();
    let row = (0..app.active_buffer().len_lines())
        .find(|row| app.active_buffer().setting_at(*row) == Some(SettingId::RunMode))
        .unwrap();
    assert!(app.active_buffer().line_string(row).contains("mux"));
    let (saved, _) = Config::load(Some(&path)).unwrap();
    assert_eq!(saved.mode(), RunMode::Mux);
    fs::remove_file(path).unwrap();
}

#[test]
fn failed_setting_write_keeps_the_picker_but_rolls_back_its_live_preview() {
    let path = temporary("settings-unsafe.yaml");
    let original = "shared: &defaults true\neditor:\n  line_numbers: true\n";
    fs::write(&path, original).unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    app.note_loaded_config(&path);
    app.open_setting_values(SettingId::EditorLineNumbers);
    let disabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(false),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = disabled;
    app.preview_selected_setting_value();
    assert!(!app.config.editor.line_numbers);

    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status_error);
    assert!(app.status.contains("preview rolled back"));
    assert!(app.list.is_some());
    assert!(app.config.editor.line_numbers);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.config.editor.line_numbers);
    fs::remove_file(path).unwrap();
}

#[test]
fn missing_config_path_refuses_the_save_and_rolls_back_its_live_preview() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_setting_values(SettingId::EditorLineNumbers);
    let disabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(false),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = disabled;
    app.preview_selected_setting_value();
    assert!(!app.config.editor.line_numbers);

    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(app.status_error);
    assert!(app.status.contains("no config path"));
    assert!(app.status.contains("preview rolled back"));
    assert!(app.config.editor.line_numbers);
    assert!(app.list.is_some());
}

/// Every prompt says what it is asking for before the reader types into it.
/// They share one editing model and one line at the foot of the screen, so a
/// missing or duplicated prefix is the only thing that would leave someone
/// unable to tell a workspace search from a rename.
#[test]
fn every_prompt_names_what_it_collects_and_no_two_name_the_same_thing() {
    use crate::app::{PromptKind, SearchMode};

    let kinds = [
        PromptKind::Command,
        PromptKind::Search(SearchMode::Insensitive),
        PromptKind::Search(SearchMode::Sensitive),
        PromptKind::Search(SearchMode::Regex),
        PromptKind::TerminalSearch(SearchMode::Insensitive),
        PromptKind::TerminalSearch(SearchMode::Sensitive),
        PromptKind::TerminalSearch(SearchMode::Regex),
        PromptKind::GlobalSearch(SearchMode::Insensitive),
        PromptKind::GlobalSearch(SearchMode::Sensitive),
        PromptKind::GlobalSearch(SearchMode::Regex),
        PromptKind::FilterSelections { keep: true },
        PromptKind::FilterSelections { keep: false },
        PromptKind::Rename,
        PromptKind::SessionRename,
        PromptKind::SessionNumber,
        PromptKind::TerminalRename,
        PromptKind::ExternalProgram,
        PromptKind::NewBranch,
        PromptKind::NewWorktreeBranch,
        PromptKind::WorktreeDestination,
        PromptKind::JoinDelimiter,
        PromptKind::FinderPath,
    ];

    let mut app = App::new(Config::default(), None).unwrap();
    let mut seen: Vec<(String, PromptKind)> = Vec::new();
    for kind in kinds {
        app.open_prompt(kind);
        let prepared = app.prepare_view(prompt_test_geometry());
        let prefix = app.snapshot(&prepared).status.interaction_line;
        assert!(
            !prefix.is_empty(),
            "{kind:?} asks for something without saying what"
        );
        if let Some((_, other)) = seen.iter().find(|(seen, _)| *seen == prefix) {
            panic!("{kind:?} and {other:?} both read {prefix:?}");
        }
        seen.push((prefix, kind));
    }

    // The prompt line is the prefix and what has been typed so far, and the
    // caret sits past both.
    app.open_prompt_with_value(PromptKind::Rename, "renamed".to_owned());
    let prepared = app.prepare_view(prompt_test_geometry());
    let snapshot = app.snapshot(&prepared);
    assert_eq!(snapshot.status.interaction_line, "rename to: renamed");
    assert_eq!(
        snapshot.status.prompt_cursor_column,
        Some("rename to: renamed".chars().count())
    );
}

fn prompt_test_geometry() -> FrameGeometry {
    FrameGeometry {
        screen: Rect {
            width: 80,
            height: 24,
            ..Rect::default()
        },
        editor: Rect {
            width: 80,
            height: 22,
            ..Rect::default()
        },
        status: Rect {
            y: 22,
            width: 80,
            height: 1,
            ..Rect::default()
        },
        message: Rect {
            y: 23,
            width: 80,
            height: 1,
            ..Rect::default()
        },
    }
}

#[test]
fn question_mark_renders_a_markdown_document_and_returns_to_its_source() {
    let path = temporary("notes.md");
    let source = "# Title\n\nA **strong** word and a `call()`.\n";
    fs::write(&path, source).unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let document = app.active().buffer;
    assert_eq!(app.key_binding_scope(), BindingScope::Markdown);

    press(&mut app, '?');

    let rendered = app.active().buffer;
    assert_ne!(rendered, document);
    assert!(app.active_buffer().is_read_only());
    assert_eq!(text(&app), "Title\n─────\n\nA strong word and a call().\n");
    assert_eq!(app.key_binding_scope(), BindingScope::Markdown);
    assert_eq!(
        app.buffers[rendered].markdown_render_source(),
        Some(document)
    );

    // The page is themed through the same scopes as a highlighted document,
    // so the frontend needs nothing markdown-specific to colour it.
    let spans = app.highlights(rendered, 0, app.buffers[rendered].len_chars());
    assert!(
        spans.iter().any(|span| span.scope.name() == "markup.bold"),
        "the rendered page names its emphasis"
    );

    press(&mut app, '?');

    assert_eq!(app.active().buffer, document);
    assert_eq!(text(&app), source);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_rendered_page_shows_unsaved_work_rather_than_the_file_on_disk() {
    let path = temporary("draft.md");
    fs::write(&path, "written\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let document = app.active().buffer;
    app.apply_to_buffer(document, &Transaction::insert(0, "**unsaved** and "));

    press(&mut app, '?');

    assert_eq!(text(&app), "unsaved and written\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn rendering_the_same_document_twice_reuses_one_page() {
    let path = temporary("reused.md");
    fs::write(&path, "first\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let document = app.active().buffer;

    press(&mut app, '?');
    let rendered = app.active().buffer;
    press(&mut app, '?');
    app.apply_to_buffer(document, &Transaction::insert(0, "second and "));
    press(&mut app, '?');

    assert_eq!(app.active().buffer, rendered, "one page per document");
    assert_eq!(text(&app), "second and first\n");
    assert_eq!(
        app.buffers
            .iter()
            .enumerate()
            .filter(|(index, buffer)| !app.closed_buffers.contains(index)
                && buffer.markdown_render_source().is_some())
            .count(),
        1
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn question_mark_is_free_outside_a_markdown_document() {
    let path = temporary("notes.txt");
    fs::write(&path, "plain\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let document = app.active().buffer;
    assert_eq!(app.key_binding_scope(), BindingScope::Global);

    press(&mut app, '?');

    assert_eq!(app.active().buffer, document);
    assert!(
        app.buffers
            .iter()
            .all(|buffer| buffer.markdown_render_source().is_none())
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn a_rendered_page_refuses_to_return_to_a_document_that_was_closed() {
    let path = temporary("closed.md");
    fs::write(&path, "body\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let document = app.active().buffer;

    press(&mut app, '?');
    app.closed_buffers.insert(document);
    press(&mut app, '?');

    assert!(app.active_buffer().is_read_only());
    assert!(
        app.status.contains("no longer open"),
        "status was {:?}",
        app.status
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn the_scratchpad_renders_as_markdown_unless_the_option_is_off() {
    let mut app = App::new(Config::default(), None).unwrap();
    assert!(matches!(app.active_buffer().kind, BufferKind::Scratch));
    assert!(app.config.editor.scratch_markdown);
    seed(&mut app, "# Notes\n\n- a **strong** item\n");
    let scratch = app.active().buffer;
    assert_eq!(app.key_binding_scope(), BindingScope::Markdown);

    press(&mut app, '?');

    let rendered = app.active().buffer;
    assert_ne!(rendered, scratch);
    assert_eq!(text(&app), "Notes\n─────\n\n• a strong item\n");
    // A pathless buffer's page is named without nesting one bracketed name
    // inside another.
    assert_eq!(app.buffers[rendered].display_name(), "[rendered scratch]");
    assert_eq!(
        app.buffers[rendered].markdown_render_source(),
        Some(scratch)
    );

    press(&mut app, '?');

    assert_eq!(app.active().buffer, scratch);
}

#[test]
fn a_plain_scratchpad_has_no_render_key() {
    let mut config = Config::default();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "# Notes\n");

    assert_eq!(app.key_binding_scope(), BindingScope::Global);

    // The command line reaches it regardless of the binding, and refuses for
    // the same reason the key is absent.
    super::commands::type_command(&mut app, "render");

    assert!(matches!(app.active_buffer().kind, BufferKind::Scratch));
    assert!(
        app.status.contains("not a Markdown document"),
        "status was {:?}",
        app.status
    );
}

#[test]
fn scratch_text_naming_its_own_language_is_not_rendered_as_markdown() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "#!/bin/sh\necho **not bold**\n");

    assert_eq!(app.key_binding_scope(), BindingScope::Global);
}

#[test]
fn relative_line_numbers_preview_cancel_and_save() {
    let path = temporary("relative-settings-preview.yaml");
    let original = "# keep this comment\nunknown: kept\neditor:\n  relative_line_numbers: false\n";
    fs::write(&path, original).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);

    app.open_setting_values(SettingId::EditorRelativeLineNumbers);
    let enabled = app
        .list_actions
        .iter()
        .position(|action| {
            matches!(
                action,
                ListAction::SettingValue {
                    value: SettingValue::Boolean(true),
                    ..
                }
            )
        })
        .unwrap();
    app.list.as_mut().unwrap().selected = enabled;
    app.preview_selected_setting_value();
    assert!(app.config.editor.relative_line_numbers);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(!app.config.editor.relative_line_numbers);

    app.open_setting_values(SettingId::EditorRelativeLineNumbers);
    app.list.as_mut().unwrap().selected = enabled;
    app.preview_selected_setting_value();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("# keep this comment"));
    assert!(saved.contains("unknown: kept"));
    assert!(saved.contains("relative_line_numbers: true"));
    assert!(app.config.editor.relative_line_numbers);
    assert!(app.list.is_none());
    fs::remove_file(path).unwrap();
}

#[test]
fn remapped_pointer_copy_preserves_selection_and_removes_old_alias() {
    let mut config = Config::default();
    config.editor.line_numbers = false;
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(config, None).unwrap();
    app.set_system_clipboard(Box::new(super::editing_and_buffers::MemoryClipboard(
        shared.clone(),
    )));
    seed(&mut app, "alpha beta");
    let selection = Selection::single(Range::new(0, 4));
    app.active_mut().replace_selection(selection.clone());
    let compiled = crate::keymap::Keymap::with_pointer_tables(
        "pointer: {text: {Any-RightClick: null, MiddleClick: copy}}",
    );
    assert!(compiled.errors.is_empty());
    app.set_keymap(compiled.keymap);
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(app.active_pane).unwrap().body;
    let event = PointerEvent {
        kind: PointerEventKind::Down(PointerButton::Right),
        column: body.x + 2,
        row: body.y,
        modifiers: Modifiers::NONE,
    };
    app.handle_pointer(event, &view).unwrap();
    assert!(shared.lock().unwrap().is_empty());
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Middle),
            ..event
        },
        &view,
    )
    .unwrap();
    assert_eq!(&*shared.lock().unwrap(), "alpha");
    assert_eq!(app.active().selection, selection);
    assert!(
        app.snapshot(&view)
            .status
            .interaction_line
            .contains("MiddleClick")
    );
    for kind in [
        PointerEventKind::Up(PointerButton::Right),
        PointerEventKind::Drag(PointerButton::Middle),
        PointerEventKind::Up(PointerButton::Middle),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: body.x + 8,
                ..event
            },
            &view,
        )
        .unwrap();
    }
    assert_eq!(app.active().selection, selection);
    assert!(!app.pane_pointer_owned);
}

#[test]
fn inactive_theme_picker_previews_cancels_and_saves_null_without_changing_main_theme() {
    let directory = temporary("inactive-theme-picker");
    fs::create_dir(&directory).unwrap();
    let path = directory.join("config.yaml");
    fs::create_dir(directory.join("themes.d")).unwrap();
    fs::write(
        directory.join("themes.d/custom.yaml"),
        "background: '#123456'\n",
    )
    .unwrap();
    let source = "theme: light\nfocus:\n  enabled: false\n  inactive_theme: custom\n";
    fs::write(&path, source).unwrap();
    let (config, _) = Config::load(Some(&path)).unwrap();
    let mut app = App::new(config, None).unwrap();
    app.note_loaded_config(&path);
    let original = app.inactive_theme.clone();
    let choose = |app: &mut App, value: SettingValue| {
        app.open_setting_values(SettingId::FocusInactiveTheme);
        let index = app.list_actions.iter().position(|action| matches!(action, ListAction::SettingValue { value: candidate, .. } if *candidate == value)).unwrap();
        app.list.as_mut().unwrap().selected = index;
        app.preview_selected_setting_value();
    };
    choose(&mut app, SettingValue::Text("dark".into()));
    assert_eq!(
        app.inactive_theme,
        Some(app.config.resolve_theme("dark").unwrap())
    );
    assert_eq!(app.theme_name, "light");
    assert!(!app.config.focus.enabled);
    assert!(app.list.as_ref().unwrap().has_tags());
    let prepared = app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 60, 20,
    )));
    assert!(app.snapshot(&prepared).inactive_theme.is_none());
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.inactive_theme, original);
    assert_eq!(fs::read_to_string(&path).unwrap(), source);

    choose(&mut app, SettingValue::Text("dark".into()));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        Config::load(Some(&path))
            .unwrap()
            .0
            .focus
            .inactive_theme
            .as_deref(),
        Some("dark")
    );
    app.execute_command("focus").unwrap();
    let prepared = app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 60, 20,
    )));
    assert_eq!(app.snapshot(&prepared).inactive_theme, app.inactive_theme);
    choose(&mut app, SettingValue::SameAsMainTheme);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.inactive_theme.is_none());
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("inactive_theme: null")
    );
    assert_eq!(app.theme_name, "light");

    fs::write(&path, source).unwrap();
    app.execute_command("config-reload").unwrap();
    assert_eq!(app.inactive_theme, original);
    fs::write(&path, "focus: {inactive_theme: missing-theme}\n").unwrap();
    assert!(Config::load(Some(&path)).is_err());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn terminal_paste_missing_insert_role_is_rejected_at_load() {
    let config: Config = serde_yaml::from_str(
        "buffer-types:\n  terminal: {normal: terminal-normal, select: terminal-select, insert: null, replace: null}\n",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(
        compiled
            .errors
            .iter()
            // Every key that only enters Insert there. `p` and `P` do so
            // in a later step and have an error of their own.
            .any(|error| error
                .starts_with("buffer-types.terminal rejected: buffer type \"terminal\"")
                && error.ends_with("mode-enter role \"insert\" is unavailable; and 5 more keys")),
        "{:?}",
        compiled.errors
    );
    assert!(
        compiled
            .keymap
            .named_mode_for(Mode::Insert, BindingScope::Terminal)
            .is_some()
    );
}

#[cfg(unix)]
#[test]
fn standalone_terminal_paste_does_not_require_insert_role() {
    let config: Config = serde_yaml::from_str(
        "buffer-types:\n  terminal: {normal: terminal-normal, insert: null, replace: null}\nkeys:\n  preset: null\nkey-tables:\n  text-normal: {bind: {F6: open-command-palette}}\n  text-select: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  text-insert: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  text-replace: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  terminal-normal:\n    bind: {F5: terminal-paste, p: null, P: null, i: null, a: null, I: null, A: null, o: null, O: null}\n",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    app.open_terminal(Some("/bin/cat".to_owned()));
    let terminal = app.active_terminal().unwrap();
    app.terminals.get_mut(terminal).unwrap().begin_review();
    app.set_editing_role(Mode::Normal);
    assert!(!app.role_available(Mode::Insert));
    app.registers.insert(
        '"',
        Register {
            text: "send".into(),
            ..Register::default()
        },
    );
    app.execute_editor_command(EditorCommand::TerminalPaste)
        .unwrap();
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
    assert!(!matches!(
        app.terminals.get_mut(terminal).unwrap().undo_sent_text(),
        crate::terminal::SentTextUndo::NothingSent
    ));
}
