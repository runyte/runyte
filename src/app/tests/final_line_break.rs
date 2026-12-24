// SPDX-License-Identifier: MPL-2.0

//! The Vim preset's `stop-at-final-line-break`: commands keep carets off the
//! empty row shown after a final line break (#235).

use super::*;

fn config(preset: &str, wrap: bool) -> Config {
    let mut config: Config = serde_yaml::from_str(&format!("keys: {{preset: {preset}}}")).unwrap();
    config.editor.scratch_markdown = false;
    config.editor.line_numbers = false;
    config.editor.soft_wrap = wrap;
    config
}

fn open(config: Config, path: Option<PathBuf>) -> App {
    let app = App::new(config, path).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    app
}

fn editor(initial: &str, start: usize) -> App {
    let mut app = open(config("vim", false), None);
    seed(&mut app, initial);
    app.replace_active_selection(Selection::point(start));
    app
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

fn prepare(app: &mut App) -> PreparedView {
    app.prepare_view(FrameGeometry {
        screen: Rect {
            width: 24,
            height: 10,
            ..Rect::default()
        },
        editor: Rect {
            width: 24,
            height: 8,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    })
}

fn pointer(app: &mut App, kind: PointerEventKind, row: u16, cell: u16) {
    let view = prepare(app);
    let body = view.pane(app.active_pane).unwrap().body;
    app.handle_pointer(
        PointerEvent {
            kind,
            column: body.x + cell,
            row: body.y + row,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
}

#[test]
fn commands_leave_the_caret_on_the_last_row() {
    for (initial, start, source, caret) in [
        // Vertical motions keep the column.
        ("ab\ncd\n", 4, "j", 4),
        ("ab\ncd\n", 4, "Down", 4),
        ("ab\ncd\n", 1, "9 j", 4),
        ("ab\ncd\n", 1, "Ctrl-d", 4),
        ("ab\ncd\n", 1, "Ctrl-f", 4),
        ("ab\ncd\n", 1, "L", 4),
        // M counts only the text's rows.
        ("ab\ncd\n", 3, "M", 0),
        ("ab\ncd\n", 0, "9 g g", 3),
        ("ab\r\ncd\r\n", 5, "j", 5),
        // An empty last row is one of the text's rows.
        ("a\n\n", 0, "9 j", 2),
        ("a\n\n", 2, "j", 2),
        ("\n", 0, "j", 0),
        ("", 0, "j", 0),
        ("", 0, "9 g g", 0),
        ("", 0, "L", 0),
        ("ab\ncd", 1, "9 j", 4),
        // Deleting the last rows.
        ("ab\n  cd\nef\n", 8, "d d", 5),
        ("ab\ncd\nef\n", 6, "d k", 0),
        ("ab\ncd\nef\n", 3, "d G", 0),
        ("ab\ncd\nef\n", 3, "V j d", 0),
        ("ab\n\ncd\n", 4, "d i p", 3),
        ("ab\ncd\n", 3, "o Esc d d", 3),
        ("ab\ncd\n", 0, "d G", 0),
        ("\n", 0, "d d", 0),
        // Rows put into the emptied text.
        ("ab\ncd\n", 0, "d G p", 0),
        ("ab\n", 0, "d d P", 0),
        // Undo and redo.
        ("ab\ncd\n", 3, "y y p j u", 3),
        ("ab\ncd\n", 0, "d G u", 0),
        ("ab\ncd\n", 3, "y y p u j Ctrl-r G u G Ctrl-r", 3),
        // A jump and the last Visual area, both on a deleted last row.
        ("ab\ncd\nef\n", 6, "g g j d j Ctrl-o", 0),
        ("ab\ncd\n", 3, "v Esc d d g v", 0),
    ] {
        let mut app = editor(initial, start);
        prepare(&mut app);
        keys(&mut app, source);
        assert_eq!(app.active().head(), caret, "{initial:?} {start} {source}");
    }
}

/// Vim has a row there when the text had no final line break, so a caret that
/// typing or a characterwise deletion leaves on it stays.
#[test]
fn a_caret_may_stay_after_a_final_line_break_it_made() {
    for (initial, start, source, caret, expected) in [
        ("ab", 1, "A Enter Esc", 3, "ab\nY"),
        ("ab", 1, "o Esc", 3, "ab\nY"),
        ("ab", 1, "A Enter Esc j", 3, "ab\nY"),
        ("ab", 1, "A Enter Esc 9 g g", 3, "ab\nY"),
        ("ab", 1, "A Enter Esc L", 3, "ab\nY"),
        ("ab", 1, "A Enter Esc Ctrl-e", 3, "ab\nY"),
        ("", 0, "i a Enter Esc", 2, "a\nY"),
        ("ab\nc", 3, "x", 3, "ab\nY"),
        ("ab\ncd", 3, "D", 3, "ab\nY"),
        ("ab\ncd", 3, "v l d", 3, "ab\nY"),
        ("ab\n\ncd", 4, "d d", 3, "ab\nY"),
    ] {
        let mut app = editor(initial, start);
        prepare(&mut app);
        keys(&mut app, source);
        assert_eq!(app.active().head(), caret, "{initial:?} {source}");
        keys(&mut app, "i Y Esc");
        assert_eq!(text(&app), expected, "{initial:?} {source}");
    }
}

#[test]
fn each_cursor_stops_on_the_last_row() {
    let mut app = editor("ab\ncd\nef\n", 0);
    app.replace_active_selection(Selection::new([0, 4, 7].map(Range::point).to_vec(), 0));
    keys(&mut app, "j");
    let heads: Vec<_> = app
        .active()
        .selection
        .ranges()
        .iter()
        .map(|range| range.head)
        .collect();
    assert_eq!(heads, [3, 7]);
    keys(&mut app, "d d");
    assert_eq!(text(&app), "ab\n");
    assert_eq!(app.active().selection, Selection::point(0));
}

#[test]
fn an_edit_in_one_pane_keeps_the_other_panes_carets() {
    for (other, expected) in [
        // On the row deleted: it moves as the active pane's caret does.
        (3, 0),
        // Already after the final line break.
        (6, 3),
        (1, 1),
    ] {
        let mut app = editor("ab\ncd\n", 3);
        let first = app.active_pane;
        app.execute(parse_colon_command("vsplit").unwrap()).unwrap();
        let second = app.active_pane;
        app.replace_active_selection(Selection::point(other));
        app.activate_pane(first);
        app.replace_active_selection(Selection::point(3));
        keys(&mut app, "d d");
        assert_eq!(text(&app), "ab\n");
        assert_eq!(app.panes[&first].head(), 0);
        assert_eq!(app.panes[&second].head(), expected, "from {other}");
    }
}

#[test]
fn vertical_motions_stop_in_wrapped_and_folded_text() {
    let mut app = open(config("vim", true), None);
    let last = "word ".repeat(12);
    seed(&mut app, &format!("ab\n{last}\n"));
    prepare(&mut app);
    for source in ["9 j", "Ctrl-d", "j", "Ctrl-f", "L"] {
        keys(&mut app, source);
        prepare(&mut app);
        assert_eq!(app.cursor_position().row, 1, "{source}");
    }
    let end = app.active().head();
    keys(&mut app, "j");
    assert_eq!(app.active().head(), end);
    keys(&mut app, "k");
    assert!(app.active().head() < end);
    assert_eq!(app.cursor_position().row, 1);

    // The fold hides every row down to the final line break.
    let path = temporary("final-break-fold.md");
    fs::write(&path, "top\n\n## License\n\nText.\n\nMore.\n").unwrap();
    let mut app = open(config("vim", false), Some(path.clone()));
    app.fold_all_syntax();
    set_cursor(&mut app, 2, 1);
    prepare(&mut app);
    assert!(!app.resolved_folds(app.active_pane).is_empty());
    for source in ["j", "9 j", "Ctrl-d", "L"] {
        keys(&mut app, source);
        assert_eq!(app.cursor_position(), Position::new(2, 1), "{source}");
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn vertical_motions_stop_in_each_pane_of_a_comparison() {
    let directory = temporary("final-break-diff");
    fs::create_dir_all(&directory).unwrap();
    let (one, two) = (directory.join("one.txt"), directory.join("two.txt"));
    fs::write(&one, "a\nb\n").unwrap();
    fs::write(&two, "a\nx\ny\nb\n").unwrap();
    let mut app = open(config("vim", false), Some(one.clone()));
    prepare(&mut app);
    app.execute_command("diff-this").unwrap();
    app.open_file(two).unwrap();
    app.execute_command("diff-this").unwrap();
    prepare(&mut app);
    let mut panes: Vec<_> = app.panes.keys().copied().collect();
    panes.sort_unstable();
    assert_eq!(panes.len(), 2);
    for pane in panes {
        app.activate_pane(pane);
        let last = super::super::movement::last_document_row(app.active_buffer());
        for source in ["9 j", "g g 9 Ctrl-d", "g g L"] {
            keys(&mut app, source);
            prepare(&mut app);
            assert_eq!(app.cursor_position().row, last, "{source}");
        }
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn scrolling_down_stops_with_the_last_row_at_the_top() {
    for wrap in [false, true] {
        let mut app = open(config("vim", wrap), None);
        seed(&mut app, &"ab\n".repeat(20));
        prepare(&mut app);
        for _ in 0..40 {
            keys(&mut app, "Ctrl-e");
            let view = prepare(&mut app);
            let snapshot = app.snapshot(&view);
            assert!(snapshot.panes[0].cursor_screen_row.is_some());
        }
        assert_eq!(app.active().scroll_row, 19);
        assert_eq!(app.cursor_position().row, 19);
        // The wheel may still show the row alone, and no caret follows it.
        app.scroll_pane(app.active_pane, 1);
        prepare(&mut app);
        assert_eq!(app.active().scroll_row, 20);
        keys(&mut app, "L");
        assert_eq!(app.cursor_position().row, 19);
    }
}

#[test]
fn a_click_after_the_final_line_break_reaches_the_last_row() {
    let down = PointerEventKind::Down(PointerButton::Left);
    let up = PointerEventKind::Up(PointerButton::Left);
    for wrap in [false, true] {
        for (preset, source, expected) in [
            ("vim", "", 4),
            // Insert may start a row there, and the default preset may too.
            ("vim", "i", 6),
            ("runyte", "", 6),
        ] {
            let mut app = open(config(preset, wrap), None);
            seed(&mut app, "ab\ncd\n");
            app.replace_active_selection(Selection::point(0));
            if !source.is_empty() {
                keys(&mut app, source);
            }
            pointer(&mut app, down, 2, 1);
            pointer(&mut app, up, 2, 1);
            assert_eq!(app.active().head(), expected, "{preset} {source:?} {wrap}");
        }
        let mut app = open(config("vim", wrap), None);
        seed(&mut app, "ab\ncd\n");
        app.replace_active_selection(Selection::point(0));
        pointer(&mut app, down, 0, 0);
        pointer(&mut app, PointerEventKind::Drag(PointerButton::Left), 2, 0);
        pointer(&mut app, up, 2, 0);
        assert_eq!(app.active().selection.primary().anchor, 0);
        assert!(app.active().selection.primary().to() < 6, "{wrap}");
    }
}

#[test]
fn the_property_is_off_by_default_and_can_be_turned_off() {
    let reset = "keys: {preset: vim}\nkey-tables: {vim-nav: {stop-at-final-line-break: false}}\n";
    for source in ["keys: {preset: runyte}\n", reset] {
        let mut config: Config = serde_yaml::from_str(source).unwrap();
        config.editor.scratch_markdown = false;
        for (start, source) in [(3, "j"), (3, "Ctrl-d"), (0, "9 g g"), (0, "9 j")] {
            let mut app = open(config.clone(), None);
            seed(&mut app, "ab\ncd\n");
            app.replace_active_selection(Selection::point(start));
            prepare(&mut app);
            keys(&mut app, source);
            assert_eq!(app.active().head(), 6, "{source}");
        }
    }
}

/// Each of these paths is shared with the default preset, which must not stop.
/// The last column, with the property turned on, shows that each one reads it.
#[test]
fn every_shared_path_reads_the_property() {
    const ON: &str = "keys: {preset: runyte}\nkey-tables:\n  text-normal: {stop-at-final-line-break: true}\n  text-select: {stop-at-final-line-break: true}\n";
    for (start, source, off, on) in [
        // Motions, a row number and a window row.
        (3, "j", (6, 6), (3, 3)),
        (0, "9 j", (6, 6), (3, 3)),
        (0, "Ctrl-d", (6, 6), (3, 3)),
        (0, "9 g g", (6, 6), (3, 3)),
        (0, "g b", (6, 6), (3, 3)),
        (3, "v j", (3, 6), (3, 3)),
        // Selecting rows.
        (3, "x x", (3, 6), (3, 4)),
        (3, "x x d", (1, 1), (0, 0)),
        // Deleting the last row, undo and redo.
        (3, "x d", (3, 3), (0, 0)),
        (3, "x y p j u", (6, 6), (3, 3)),
        (3, "x d u 2 g g U", (3, 3), (0, 0)),
        // A jump back, and a put into the emptied text.
        (6, "g g Ctrl-o", (6, 6), (3, 3)),
        (0, "% d p", (6, 6), (3, 3)),
    ] {
        for (configuration, expected) in [("keys: {preset: runyte}\n", off), (ON, on)] {
            let mut config: Config = serde_yaml::from_str(configuration).unwrap();
            config.editor.scratch_markdown = false;
            let mut app = open(config, None);
            seed(&mut app, "ab\ncd\n");
            app.replace_active_selection(Selection::point(start));
            prepare(&mut app);
            keys(&mut app, source);
            let primary = app.active().selection.primary();
            assert_eq!(
                (primary.anchor, primary.head),
                expected,
                "{start} {source} {configuration}"
            );
        }
    }
    for (configuration, offset, row) in [("keys: {preset: runyte}\n", 6, 20), (ON, 4, 19)] {
        let mut config: Config = serde_yaml::from_str(configuration).unwrap();
        config.editor.scratch_markdown = false;
        config.editor.line_numbers = false;
        config.editor.soft_wrap = false;
        // Clicking and dragging.
        let mut app = open(config.clone(), None);
        seed(&mut app, "ab\ncd\n");
        pointer(&mut app, PointerEventKind::Down(PointerButton::Left), 2, 1);
        assert_eq!(app.active().head(), offset, "{configuration}");
        pointer(&mut app, PointerEventKind::Up(PointerButton::Left), 2, 1);
        pointer(&mut app, PointerEventKind::Down(PointerButton::Left), 0, 0);
        pointer(&mut app, PointerEventKind::Drag(PointerButton::Left), 2, 1);
        assert_eq!(app.active().head(), offset, "{configuration}");
        // Scrolling the view.
        let mut app = open(config, None);
        seed(&mut app, &"ab\n".repeat(20));
        prepare(&mut app);
        for _ in 0..40 {
            keys(&mut app, "z j");
            prepare(&mut app);
        }
        assert_eq!(app.active().scroll_row, row, "{configuration}");
        assert_eq!(app.cursor_position().row, row, "{configuration}");
    }
}

#[test]
fn specialized_buffer_types_stop_on_the_last_row() {
    let directory = temporary("final-break-specialized");
    fs::create_dir_all(&directory).unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(directory.join(name), "x\n").unwrap();
    }
    for (preset, stops) in [("vim", true), ("runyte", false)] {
        // An editable listing and a read-only list.
        for (command, scope) in [
            (None, BindingScope::Directory),
            (Some("settings"), BindingScope::Settings),
        ] {
            let mut app = open(config(preset, false), Some(directory.clone()));
            if let Some(command) = command {
                app.execute_command(command).unwrap();
            }
            prepare(&mut app);
            assert_eq!(app.key_binding_scope(), scope);
            assert!(text(&app).ends_with('\n'));
            let last = app.active_buffer().last_row() - usize::from(stops);
            for source in ["9 9 j", "g g 9 9 Ctrl-d", "9 9 g g", "v g g 9 9 j"] {
                keys(&mut app, "g g");
                keys(&mut app, source);
                prepare(&mut app);
                assert_eq!(
                    app.cursor_position().row,
                    last,
                    "{preset} {scope:?} {source}"
                );
            }
        }
    }
    let mut app = open(config("vim", false), Some(directory.clone()));
    prepare(&mut app);
    keys(&mut app, "j d d");
    assert_eq!(text(&app), "a.txt\n");
    assert_eq!(app.active().head(), 0);
    keys(&mut app, "p");
    assert_eq!(text(&app), "a.txt\nb.txt\n");
    keys(&mut app, "9 j");
    assert_eq!(app.cursor_position().row, 1);
    fs::remove_dir_all(directory).unwrap();
}

/// Down in Insert still goes past the final line break. From there the row is
/// an ordinary empty one, as it is in Vim when text has no final line break.
#[test]
fn a_caret_that_insert_left_past_the_end_stays_usable() {
    for (source, expected, caret) in [
        ("j", "ab\ncd\n", 6),
        ("k", "ab\ncd\n", 3),
        ("k j", "ab\ncd\n", 3),
        ("i X Esc", "ab\ncd\nX", 6),
        ("o X Esc", "ab\ncd\n\nX", 7),
        // Vim's dd on an empty last row removes the break before it.
        ("d d", "ab\ncd", 3),
        ("d d u", "ab\ncd\n", 3),
        ("x", "ab\ncd\n", 6),
        ("p", "ab\ncd\n\nab\n", 7),
        ("P", "ab\ncd\nab\n", 6),
    ] {
        let mut app = editor("ab\ncd\n", 0);
        prepare(&mut app);
        keys(&mut app, "y y j i Down Esc");
        assert_eq!((app.mode, app.active().head()), (Mode::Normal, 6));
        keys(&mut app, source);
        assert_eq!(text(&app), expected, "{source}");
        assert_eq!(app.active().head(), caret, "{source}");
    }
}

/// `gv` fails after an edit deletes the area's rows from the end of the text,
/// but only until the next edit (#248).
#[test]
fn gv_forgets_an_area_deleted_from_the_end_until_the_next_edit() {
    let mut app = editor("ab\ncd\n", 3);
    keys(&mut app, "V d g v");
    assert!(app.status_error);
    assert_eq!(app.mode, Mode::Normal);
    keys(&mut app, "u g v");
    assert_eq!(app.mode, Mode::Select);
    keys(&mut app, "d");
    assert_eq!(app.active_buffer().to_string(), "ab\n");
}

/// An area on an emptied last row is selected again after the cursor has left
/// it, until an edit may have moved the end of the text (#248).
#[test]
fn gv_returns_to_an_emptied_last_row_until_the_next_edit() {
    let mut app = editor("ab\ncd", 3);
    keys(&mut app, "D v Esc k g v");
    assert_eq!(app.active().selection, Selection::point(3));
    keys(&mut app, "Esc k x g v");
    assert_eq!(app.active_buffer().to_string(), "b\n");
    assert_eq!(app.active_buffer().offset_to_row(app.active().head()), 0);
}
