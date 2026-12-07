// SPDX-License-Identifier: MPL-2.0
use super::*;

fn editor_with(initial: &str, start: usize, extra: &str) -> App {
    let mut config: Config =
        serde_yaml::from_str(&format!("{extra}keys:\n  preset: vim\n")).unwrap();
    config.editor.scratch_markdown = false;
    config.editor.tab_width = 2;
    let mut app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    seed(&mut app, initial);
    app.replace_active_selection(Selection::point(start));
    let screen = crate::layout::Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    app.prepare_view(FrameGeometry {
        screen,
        editor: screen,
        status: Default::default(),
        message: Default::default(),
    });
    app
}

fn editor(initial: &str, start: usize) -> App {
    editor_with(initial, start, "")
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

fn ranges(app: &App) -> Vec<(usize, usize)> {
    app.active()
        .selection
        .ranges()
        .iter()
        .map(|range| (range.anchor, range.head))
        .collect()
}

#[test]
fn block_mode_projects_one_half_open_range_per_row_with_the_head_primary() {
    let mut app = editor("abcd\nab\nabcd\n", 1);
    keys(&mut app, "Ctrl-v j j l");
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.mode_display_name(), "V-BLOCK");
    assert_eq!(ranges(&app), [(1, 3), (6, 7), (9, 11)]);
    assert_eq!(app.active().selection.primary_index(), 2);
    assert!(app.active().selection_semantics().is_half_open());
    // Moving left of the anchor reverses every range so the caret is drawn
    // on the active (left) edge.
    keys(&mut app, "h h");
    assert_eq!(ranges(&app), [(2, 0), (7, 5), (10, 8)]);
    keys(&mut app, "Esc");
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.visual_block.is_none());
    assert_eq!(app.active().selection.primary().head, 8);
}

#[test]
fn extending_to_line_ends_starts_at_the_left_edge_and_keeps_it() {
    let mut app = editor("abcdef\nabcdef\nabcd\n", 3);
    keys(&mut app, "Ctrl-v j h");
    assert_eq!(ranges(&app), [(4, 2), (11, 9)]);
    app.execute_editor_command(EditorCommand::BlockExtendLineEnd)
        .unwrap();
    assert_eq!(app.mode_display_name(), "V-BLOCK");
    assert_eq!(ranges(&app), [(2, 6), (9, 13)]);
    // The edge follows each row's end from here, as after `$`.
    keys(&mut app, "j");
    assert_eq!(ranges(&app), [(2, 6), (9, 13), (16, 18)]);
    keys(&mut app, "k k");
    assert_eq!(ranges(&app), [(2, 6)]);
}

#[test]
fn a_foreign_selection_change_starts_a_new_rectangle_from_the_primary_range() {
    let mut app = editor("abcdef\nabcdef\nabcdef\n", 0);
    keys(&mut app, "Ctrl-v j l");
    assert_eq!(app.active().selection.len(), 2);
    app.replace_active_selection(Selection::single(Range::new(15, 17)));
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(ranges(&app), [(15, 18)]);
    keys(&mut app, "k d");
    assert_eq!(text(&app), "abcdef\naef\naef\n", "{}", app.status);
}

#[test]
fn an_edit_from_elsewhere_discards_the_rectangle_instead_of_using_stale_offsets() {
    let mut app = editor("abcdef\nabcdef\n", 1);
    keys(&mut app, "Ctrl-v j l");
    app.edit(Transaction::insert(0, "xy\n"));
    assert!(app.valid_block().is_none());
    // The next motion begins again from the (mapped) primary range.
    keys(&mut app, "k");
    assert!(app.valid_block().is_some());
    assert_eq!(app.active().selection.len(), 2);
    keys(&mut app, "d");
    assert_eq!(text(&app), "xy\nadef\nadef\n", "{}", app.status);
}

#[test]
fn block_edits_fail_outside_a_block_without_changing_text_or_registers() {
    let mut app = editor("abcd\nabcd\n", 1);
    for command in [
        EditorCommand::BlockCut,
        EditorCommand::BlockYank,
        EditorCommand::BlockInsert,
        EditorCommand::BlockSwitchCorner,
        EditorCommand::BlockExtendLineEnd,
        EditorCommand::BlockIndent,
    ] {
        app.execute_editor_command(command).unwrap();
        assert!(
            app.status.contains("needs a visual block"),
            "{command:?}: {}",
            app.status
        );
        assert_eq!(text(&app), "abcd\nabcd\n");
        assert!(!app.registers.contains_key(&'"'));
        assert_eq!(app.mode, Mode::Normal);
    }
}

#[test]
fn extending_to_line_ends_past_a_limit_keeps_the_previous_block() {
    let mut app = editor(&format!("x{}\n", "\t".repeat(8_000)).repeat(20), 0);
    app.config.editor.tab_width = 8;
    keys(&mut app, "Ctrl-v G");
    assert_eq!(app.active().selection.len(), 20, "{}", app.status);
    let before = app.active().selection.clone();
    keys(&mut app, "D");
    assert!(app.status_error, "{}", app.status);
    assert_eq!(app.active().selection, before);
    assert!(app.valid_block().is_some());
}

#[test]
fn oversized_rectangles_are_refused_and_keep_the_previous_block() {
    let initial = "x\n".repeat(crate::block_selection::MAX_ROWS + 10);
    let mut app = editor(&initial, 0);
    keys(&mut app, "Ctrl-v j G");
    assert!(app.status.contains("4096 rows"), "{}", app.status);
    assert_eq!(app.active().selection.len(), 2);
    keys(&mut app, "d");
    assert_eq!(
        text(&app),
        format!("\n\n{}", "x\n".repeat(crate::block_selection::MAX_ROWS + 8))
    );
}

#[test]
fn block_change_and_its_copies_undo_as_one_step() {
    let mut app = editor("abcd\nabcd\nabcd\n", 1);
    keys(&mut app, "Ctrl-v j j l c X Y Esc");
    assert_eq!(text(&app), "aXYd\naXYd\naXYd\n");
    keys(&mut app, "u");
    assert_eq!(text(&app), "abcd\nabcd\nabcd\n", "{}", app.status);
}

#[test]
fn leaving_insert_on_another_row_or_buffer_drops_the_copies() {
    let mut app = editor("abcd\nabcd\nabcd\n", 0);
    keys(&mut app, "Ctrl-v j j I X Down Y Esc");
    assert_eq!(text(&app), "Xabcd\naYbcd\nabcd\n", "{}", app.status);
    assert!(app.block_insert.is_none());
}

#[test]
fn appending_to_a_named_register_makes_it_characterwise() {
    let mut app = editor("abcd\nabcd\nxyz\n", 1);
    keys(&mut app, "Ctrl-v j l \" a y");
    assert_eq!(app.registers[&'a'].block, Some(2));
    keys(&mut app, "Ctrl-v j l \" A y");
    assert_eq!(app.registers[&'a'].block, None);
    assert_eq!(app.registers[&'a'].text, "bc\nbcbc\nbc");
}

#[test]
fn a_block_register_pastes_characterwise_beside_several_carets() {
    let mut app = editor("abcd\nabcd\nxy\nxy\n", 1);
    keys(&mut app, "Ctrl-v j l y");
    app.replace_active_selection(Selection::new(vec![Range::point(10), Range::point(13)], 0));
    keys(&mut app, "P");
    assert_eq!(
        text(&app),
        "abcd\nabcd\nbc\nbcxy\nbc\nbcxy\n",
        "{}",
        app.status
    );
}

#[test]
fn block_shift_rewrites_whitespace_with_tabs_when_the_buffer_indents_with_tabs() {
    let mut app = editor_with("ab cd\nab cd\n", 2, "editor: {indent: tabs}\n");
    keys(&mut app, "Ctrl-v j 2 >");
    assert_eq!(text(&app), "ab\t\t cd\nab\t\t cd\n", "{}", app.status);
    keys(&mut app, "Ctrl-v j <");
    assert_eq!(text(&app), "ab\t cd\nab\t cd\n", "{}", app.status);
}

#[test]
fn block_replace_refuses_invisible_characters_and_wide_replacements_fill_cells() {
    let mut app = editor("abcd\nabcd\n", 0);
    keys(&mut app, "Ctrl-v j l l r 界");
    assert_eq!(text(&app), "界 d\n界 d\n", "{}", app.status);
}

#[test]
fn a_cancelled_search_prompt_returns_to_the_same_block() {
    let mut app = editor("abcd\nabcd\nabxd\n", 0);
    keys(&mut app, "Ctrl-v j l / z z Esc");
    assert_eq!(app.mode, Mode::Select, "{}", app.status);
    assert_eq!(ranges(&app), [(0, 2), (5, 7)]);
    keys(&mut app, "d");
    assert_eq!(text(&app), "cd\ncd\nabxd\n", "{}", app.status);
}

#[test]
fn an_insert_left_without_finishing_does_not_copy_later_typing() {
    let mut app = editor("abcd\nabcd\nabcd\n", 1);
    keys(&mut app, "Ctrl-v j j I");
    assert!(app.block_insert.is_some());
    // A workflow that changes the role directly skips the Insert exit.
    app.set_editing_role(Mode::Normal);
    assert!(app.block_insert.is_none());
    keys(&mut app, "i Z Esc");
    assert_eq!(text(&app), "aZbcd\nabcd\nabcd\n", "{}", app.status);
}

#[test]
fn block_append_padding_counts_toward_the_replication_bound() {
    // About a million selected cells fit the projection, but appending 100
    // bytes pads 999 empty rows by 1000 columns each: over 1 MiB of copies.
    let initial = format!("{}{}", "x".repeat(1_000), "\n".repeat(999));
    let mut app = editor(&initial, 999);
    keys(&mut app, "Ctrl-v G A");
    assert_eq!(app.mode, Mode::Insert, "{}", app.status);
    app.edit(Transaction::insert(1_000, "y".repeat(100)));
    keys(&mut app, "Esc");
    assert!(app.status.contains("replication bound"), "{}", app.status);
    assert_eq!(
        text(&app),
        format!(
            "{}{}{}",
            "x".repeat(1_000),
            "y".repeat(100),
            "\n".repeat(999)
        )
    );
}

#[test]
fn a_large_block_shift_count_is_refused_before_building_text() {
    let mut app = editor("ab\nab\n", 1);
    keys(&mut app, "Ctrl-v j 9 9 9 9 9 9 >");
    assert!(app.status.contains("output bound"), "{}", app.status);
    assert_eq!(text(&app), "ab\nab\n");
}

#[test]
fn rows_a_block_paste_appends_use_the_buffers_line_ending() {
    let mut app = editor("ab\r\nab\r\nxy", 0);
    keys(&mut app, "Ctrl-v j y j j l p");
    assert_eq!(text(&app), "ab\r\nab\r\nxya\r\n  a", "{}", app.status);
}

#[test]
fn reselecting_and_inserting_need_a_remembered_position() {
    let mut app = editor("abcd\n", 0);
    keys(&mut app, "g v");
    assert!(app.status.contains("no previous visual"), "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
    keys(&mut app, "g i");
    assert!(app.status.contains("no previous insert"), "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn remembered_positions_follow_undo_and_redo() {
    let mut app = editor("abcd\nabcd\n", 5);
    keys(&mut app, "v l Esc g g O Z Esc");
    assert_eq!(app.active_buffer().visual_mark().unwrap().anchor, 7);
    keys(&mut app, "u");
    assert_eq!(app.active_buffer().visual_mark().unwrap().anchor, 5);
    keys(&mut app, "Ctrl-r");
    assert_eq!(app.active_buffer().visual_mark().unwrap().anchor, 7);
    keys(&mut app, "g v d");
    assert_eq!(text(&app), "Z\nabcd\ncd\n", "{}", app.status);
}

#[test]
fn numbers_change_at_every_caret_and_report_refusals() {
    let mut app = editor("a1\nb9\n", 0);
    app.replace_active_selection(Selection::new(vec![Range::point(0), Range::point(3)], 0));
    keys(&mut app, "Ctrl-a");
    assert_eq!(text(&app), "a2\nb10\n");
    assert_eq!(ranges(&app), [(1, 1), (5, 5)]);
    let mut app = editor(&format!("{}\n", "9".repeat(39)), 0);
    keys(&mut app, "Ctrl-a");
    assert!(app.status.contains("38 digits"), "{}", app.status);
    let mut app = editor("no digits\n", 0);
    keys(&mut app, "Ctrl-x");
    assert!(app.status.contains("no number"), "{}", app.status);
    assert_eq!(text(&app), "no digits\n");
}

#[test]
fn macro_replay_leaves_a_visual_area_for_reselection() {
    let mut app = editor("abcd\nabcd\n", 0);
    keys(&mut app, "q a v l Esc q j v Esc g g @ a");
    super::finish_macro_replay(&mut app);
    keys(&mut app, "j g v d");
    assert_eq!(text(&app), "cd\nabcd\n", "{}", app.status);
}

#[test]
fn the_last_visual_area_follows_its_characters_through_inserts() {
    let mut app = editor("abcd\n", 1);
    keys(&mut app, "v l Esc");
    app.edit(Transaction::insert(2, "X"));
    keys(&mut app, "g v d");
    assert_eq!(text(&app), "ad\n", "{}", app.status);
    let buffer = app.active().buffer;
    keys(&mut app, "v Esc");
    assert!(app.active_buffer().visual_mark().is_some());
    app.buffers[buffer].set_text("new text\n");
    assert!(app.active_buffer().visual_mark().is_none());
}

#[test]
fn a_primary_caret_sharing_a_number_keeps_that_number_primary() {
    let mut app = editor("5\n77\n", 0);
    app.replace_active_selection(Selection::new(
        vec![Range::point(0), Range::point(2), Range::point(3)],
        2,
    ));
    keys(&mut app, "Ctrl-a");
    assert_eq!(text(&app), "6\n78\n");
    let selection = &app.active().selection;
    assert_eq!(selection.ranges().len(), 2);
    assert_eq!(selection.primary().head, 3);
}

/// The cells drawn as selected or caret on each of the first `rows` rows.
fn drawn_block(app: &mut App, rows: usize) -> Vec<String> {
    use crate::snapshot::{SnapshotRow, TextRole, TextRunKind};
    let screen = crate::layout::Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    let prepared = app.prepare_view(FrameGeometry {
        screen,
        editor: screen,
        status: Default::default(),
        message: Default::default(),
    });
    let snapshot = app.snapshot(&prepared);
    snapshot.pane(0).unwrap().rows[..rows]
        .iter()
        .map(|row| {
            let SnapshotRow::Text(row) = row else {
                panic!("text row");
            };
            row.runs
                .iter()
                .map(|run| match run.kind {
                    TextRunKind::Text {
                        role: TextRole::Plain,
                        ..
                    } => ".".repeat(run.text.chars().count()),
                    TextRunKind::Text {
                        role: TextRole::Caret | TextRole::PrimaryCaret | TextRole::SecondaryCaret,
                        ..
                    } => "|".repeat(run.text.chars().count()),
                    TextRunKind::Text { .. } => run.text.clone(),
                    _ => String::new(),
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_block_draws_its_caret_inside_the_rectangle_rather_than_one_column_past_it() {
    let mut app = editor("abcd\nabcd\nabcd\n", 1);
    keys(&mut app, "Ctrl-v j");
    assert_eq!(ranges(&app), [(1, 2), (6, 7)]);
    assert_eq!(drawn_block(&mut app, 3), [".|..", ".|..", "...."]);
    keys(&mut app, "l");
    assert_eq!(drawn_block(&mut app, 3), [".b|.", ".b|.", "...."]);
    // Left of the anchor the caret was already on the rectangle's left edge.
    keys(&mut app, "h h");
    assert_eq!(drawn_block(&mut app, 3), ["|b..", "|b..", "...."]);
    // The caret covers a whole multi-character cluster at the right edge.
    let mut app = editor("ae\u{301}c\nabc\n", 0);
    keys(&mut app, "l Ctrl-v j");
    assert_eq!(drawn_block(&mut app, 2), [".||.", ".|."]);
}

#[test]
fn scrolling_and_the_ruler_follow_the_drawn_block_caret() {
    let line = "a".repeat(400);
    let mut app = editor_with(
        &format!("{line}\n{line}\n"),
        10,
        "editor:\n  soft_wrap: false\n",
    );
    keys(&mut app, "Ctrl-v j 2 9 0 l");
    drawn_block(&mut app, 2);
    assert!(app.active().scroll_col > 200, "{}", app.active().scroll_col);
    // Moving the head back left keeps it right of the anchor, so the block
    // stays forward; the view must scroll to the caret's own column, not to
    // the cell after it.
    keys(&mut app, "1 5 0 h");
    let drawn = drawn_block(&mut app, 2);
    assert_eq!(app.active().scroll_col, 150, "{drawn:?}");
    assert!(drawn[1].starts_with('|'), "{drawn:?}");
    let screen = crate::layout::Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 30,
    };
    let prepared = app.prepare_view(FrameGeometry {
        screen,
        editor: screen,
        status: Default::default(),
        message: Default::default(),
    });
    assert_eq!(app.snapshot(&prepared).status.cursor.col, 150);
}

#[test]
fn paste_bounds_count_crlf_terminators_as_single_breaks() {
    use crate::app::visual_block::normalized_size;
    assert_eq!(normalized_size("", false), (0, 0));
    assert_eq!(normalized_size("ab\ncd", false), (5, 1));
    // Each CRLF pair reads as one line feed; a lone CR stays a character.
    assert_eq!(normalized_size("ab\r\ncd\r\n", false), (6, 2));
    assert_eq!(normalized_size("ab\r\ncd\r\n", true), (8, 2));
    assert_eq!(normalized_size("a\rb\n\r", false), (5, 1));
}

#[test]
fn putting_lines_from_an_lf_buffer_over_a_block_leaves_a_buffer_without_a_break_lf() {
    for linewise in [true, false] {
        let mut app = editor("xy", 0);
        app.registers.insert(
            '"',
            Register {
                text: "ab\r\ncd\r\n".to_owned(),
                linewise,
                literal_returns: true,
                ..Register::default()
            },
        );
        keys(&mut app, "Ctrl-v p");
        let buffer = app.active_buffer();
        assert_eq!(
            buffer.text().line_ending(),
            Some(crate::text::LineEnding::Lf),
            "{:?}",
            text(&app)
        );
        assert!(text(&app).contains("ab\r\ncd\r"), "{:?}", text(&app));
    }
}

#[test]
fn a_block_that_empties_an_unterminated_last_row_stays_on_it_beside_another_pane() {
    for (other, other_row) in [(1, 0), (3, 1), (4, 1)] {
        for (source, expected, row) in [
            ("Ctrl-v h c X Esc", "ab\nX", 1),
            ("Ctrl-v k h c X Esc", "X\nX", 0),
            ("Ctrl-v h d", "ab\n", 1),
            ("Ctrl-v h d p", "ab\ncd", 1),
            ("Ctrl-v h d u", "ab\ncd", 1),
            ("Ctrl-v h d u Ctrl-r", "ab\n", 1),
        ] {
            let context = format!("{source} beside {other}");
            let mut app = editor("ab\ncd", 4);
            let first = app.active_pane;
            app.execute(parse_colon_command("vsplit").unwrap()).unwrap();
            let second = app.active_pane;
            app.replace_active_selection(Selection::point(other));
            app.activate_pane(first);
            app.replace_active_selection(Selection::point(4));
            keys(&mut app, source);
            assert_eq!(text(&app), expected, "{context}");
            let buffer = app.active_buffer();
            for (pane, row) in [(first, row), (second, other_row)] {
                let caret = app.panes[&pane].head();
                assert!(caret <= buffer.len_chars(), "{context}");
                assert_eq!(buffer.offset_to_row(caret), row, "{context}");
            }
        }
    }
}

#[test]
fn another_pane_pastes_on_the_row_a_block_emptied() {
    let mut app = editor("ab\ncd", 4);
    let first = app.active_pane;
    app.execute(parse_colon_command("vsplit").unwrap()).unwrap();
    let second = app.active_pane;
    app.replace_active_selection(Selection::point(4));
    app.activate_pane(first);
    app.replace_active_selection(Selection::point(4));
    keys(&mut app, "Ctrl-v h d");
    app.activate_pane(second);
    keys(&mut app, "p");
    assert_eq!(text(&app), "ab\ncd");
}
