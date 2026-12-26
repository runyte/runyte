// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Two files, a wide enough screen, and a frame prepared so panes have
/// geometry: the state every comparison test starts from.
fn compared(left: &str, right: &str) -> (App, PathBuf, PathBuf) {
    let directory = temporary("diff-two-files");
    fs::create_dir_all(&directory).unwrap();
    let one = directory.join("one.txt");
    let two = directory.join("two.txt");
    fs::write(&one, left).unwrap();
    fs::write(&two, right).unwrap();
    let mut app = App::new(Config::default(), Some(one.clone())).unwrap();
    prepare(&mut app);
    app.execute_command("diff-this").unwrap();
    app.open_file(two.clone()).unwrap();
    app.execute_command("diff-this").unwrap();
    prepare(&mut app);
    (app, one, two)
}

fn prepare(app: &mut App) -> PreparedView {
    app.prepare_view(FrameGeometry {
        screen: Rect {
            width: 80,
            height: 22,
            ..Rect::default()
        },
        editor: Rect {
            width: 80,
            height: 20,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    })
}

/// The rows each pane shows, by document row, with `None` for filler.
fn rows(view: &PreparedView, pane: usize, count: usize) -> Vec<Option<usize>> {
    view.pane(pane)
        .unwrap()
        .rows
        .iter()
        .take(count)
        .map(|row| row.document_row)
        .collect()
}

fn sides(app: &App) -> (usize, usize) {
    let session = app.diffs.first().expect("a comparison is open");
    (
        session.side(Side::Left).pane,
        session.side(Side::Right).pane,
    )
}

fn settle_large_diff(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.diff_work_pending() {
        assert!(
            std::time::Instant::now() < deadline,
            "diff worker did not settle"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
        prepare(app);
    }
}

#[test]
fn large_live_comparison_keeps_far_row_mapping_while_edits_are_in_flight() {
    let left = (0..1200)
        .map(|row| {
            format!("line {row:04} with enough repeated text to exceed the async threshold\n")
        })
        .collect::<String>();
    let right = left.replacen(
        "line 0002",
        "new line inserted only on the right\nline 0002",
        1,
    );
    let (mut app, one, two) = compared(&left, &right);
    settle_large_diff(&mut app);
    let session = &app.diffs[0];
    let left_buffer = session.side(Side::Left).buffer;
    let right_buffer = session.side(Side::Right).buffer;
    assert_eq!(
        session.alignment().aligned_row(Side::Left, 900),
        session.alignment().aligned_row(Side::Right, 901)
    );

    let at = app.buffers[left_buffer]
        .text()
        .offset_of(Position::new(900, 4));
    assert!(app.apply_to_buffer(left_buffer, &Transaction::insert(at, "x")));
    prepare(&mut app);
    assert!(app.diffs[0].pending());
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 900),
        app.diffs[0].alignment().aligned_row(Side::Right, 901)
    );
    assert_eq!(app.diffs[0].change(Side::Left, 900), None);

    let at = app.buffers[left_buffer]
        .text()
        .offset_of(Position::new(100, 0));
    assert!(app.apply_to_buffer(left_buffer, &Transaction::insert(at, "new line\n")));
    prepare(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 901),
        app.diffs[0].alignment().aligned_row(Side::Right, 901)
    );
    settle_large_diff(&mut app);
    let exact = crate::diff::align_text(
        &app.buffers[left_buffer].to_string(),
        &app.buffers[right_buffer].to_string(),
    );
    assert_eq!(app.diffs[0].alignment(), &exact);
    let left_text = app.buffers[left_buffer].to_string();
    let right_text = app.buffers[right_buffer].to_string();
    app.git.apply_staged_content(
        two.clone(),
        crate::git::BaseContent::Text(left_text.clone()),
    );
    prepare(&mut app);
    settle_large_diff(&mut app);
    assert_eq!(
        app.git.rows(&two),
        crate::git::changed_rows(&left_text, &right_text)
    );
    assert_eq!(
        app.diffs[0].alignment(),
        &crate::diff::align_text(&left_text, &right_text)
    );

    app.active_pane = app.diffs[0].side(Side::Left).pane;
    app.undo();
    let pending_view = prepare(&mut app);
    let pending_snapshot = app.snapshot(&pending_view);
    let right_pane = app.diffs[0].side(Side::Right).pane;
    assert!(
        pending_snapshot
            .pane(right_pane)
            .unwrap()
            .rows
            .iter()
            .all(|row| {
                !matches!(row, crate::snapshot::SnapshotRow::Text(row) if row.change.is_some())
            })
    );
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 900),
        app.diffs[0].alignment().aligned_row(Side::Right, 901)
    );
    settle_large_diff(&mut app);
    app.redo();
    prepare(&mut app);
    settle_large_diff(&mut app);
    let exact = crate::diff::align_text(
        &app.buffers[left_buffer].to_string(),
        &app.buffers[right_buffer].to_string(),
    );
    assert_eq!(app.diffs[0].alignment(), &exact);

    let at = app.buffers[left_buffer]
        .text()
        .offset_of(Position::new(900, 4));
    assert!(app.apply_to_buffer(left_buffer, &Transaction::insert(at, "y")));
    prepare(&mut app);
    app.execute_command("diff-off").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    app.poll_diff_work();
    assert!(app.diffs.is_empty());
    fs::remove_dir_all(one.parent().unwrap()).unwrap();
}

#[test]
fn large_comparison_character_undo_and_redo_keep_known_row_mapping() {
    let left = (0..1200)
        .map(|row| format!("line {row:04} with enough repeated text for background comparison\n"))
        .collect::<String>();
    let right = left.replacen("line 0002", "right-only line\nline 0002", 1);
    let (mut app, one, _) = compared(&left, &right);
    settle_large_diff(&mut app);
    let side = app.diffs[0].side(Side::Left);
    app.active_pane = side.pane;
    let at = app.buffers[side.buffer]
        .text()
        .offset_of(Position::new(900, 4));
    assert!(app.apply_to_buffer(side.buffer, &Transaction::insert(at, "x")));
    prepare(&mut app);
    app.undo();
    prepare(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 900),
        app.diffs[0].alignment().aligned_row(Side::Right, 901)
    );
    app.redo();
    prepare(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 900),
        app.diffs[0].alignment().aligned_row(Side::Right, 901)
    );
    settle_large_diff(&mut app);
    assert_eq!(
        app.diffs[0].alignment(),
        &crate::diff::align_text(
            &app.buffers[side.buffer].to_string(),
            &app.buffers[app.diffs[0].side(Side::Right).buffer].to_string()
        )
    );
    fs::remove_dir_all(one.parent().unwrap()).unwrap();
}

#[test]
fn distant_multi_range_undo_and_redo_keep_middle_correspondence() {
    let left = (0..1200)
        .map(|row| format!("line {row:04} with enough repeated text for background comparison\n"))
        .collect::<String>();
    let right = left.replacen("line 0002", "right-only line\nline 0002", 1);
    let (mut app, one, _) = compared(&left, &right);
    settle_large_diff(&mut app);
    let side = app.diffs[0].side(Side::Left);
    app.active_pane = side.pane;
    let text = app.buffers[side.buffer].text();
    let first = text.offset_of(Position::new(100, 0));
    let last = text.offset_of(Position::new(900, 0));
    let transaction = Transaction::new(vec![
        crate::text::Change::new(first, first, "left first\n"),
        crate::text::Change::new(last, last, "left last\n"),
    ]);
    app.buffers[side.buffer].begin_undo_group();
    assert!(app.apply_to_buffer(side.buffer, &transaction));
    let between = app.buffers[side.buffer]
        .text()
        .offset_of(Position::new(700, 4));
    assert!(app.apply_to_buffer(side.buffer, &Transaction::insert(between, "x")));
    app.buffers[side.buffer].commit_undo_group();
    prepare(&mut app);
    settle_large_diff(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 501),
        app.diffs[0].alignment().aligned_row(Side::Right, 501)
    );

    app.undo();
    prepare(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 500),
        app.diffs[0].alignment().aligned_row(Side::Right, 501),
        "undo must retain the right-only filler above the untouched middle"
    );
    app.redo();
    prepare(&mut app);
    assert_eq!(
        app.diffs[0].alignment().aligned_row(Side::Left, 501),
        app.diffs[0].alignment().aligned_row(Side::Right, 501),
        "redo must retain correspondence between distant edits"
    );
    settle_large_diff(&mut app);
    assert_eq!(
        app.diffs[0].alignment(),
        &crate::diff::align_text(
            &app.buffers[side.buffer].to_string(),
            &app.buffers[app.diffs[0].side(Side::Right).buffer].to_string()
        )
    );
    fs::remove_dir_all(one.parent().unwrap()).unwrap();
}

#[test]
fn diff_disk_places_an_immutable_disk_snapshot_left_of_the_editable_source() {
    let directory = temporary("diff-disk");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let source = app.active().buffer;
    app.apply_to_buffer(source, &Transaction::insert(4, "local\n"));
    fs::write(&path, "one\ndisk\ntwo\n").unwrap();
    prepare(&mut app);

    app.execute_command("diff-disk").unwrap();

    assert_eq!(app.diffs.len(), 1);
    let session = &app.diffs[0];
    let left = session.side(Side::Left);
    let right = session.side(Side::Right);
    assert_eq!(right.buffer, source);
    assert!(app.buffers[left.buffer].is_read_only());
    assert_eq!(app.buffers[left.buffer].to_string(), "one\ndisk\ntwo\n");
    assert!(app.buffers[left.buffer].pane_title().starts_with("[disk] "));
    assert_eq!(app.buffers[source].to_string(), "one\nlocal\ntwo\n");
    assert!(app.buffers[source].dirty);

    fs::write(&path, "one\nnew disk\ntwo\n").unwrap();
    app.execute_command("diff-disk").unwrap();
    assert_eq!(app.diffs.len(), 1);
    assert_eq!(app.diffs[0].side(Side::Left).buffer, left.buffer);
    assert_eq!(app.buffers[left.buffer].to_string(), "one\nnew disk\ntwo\n");
    fs::remove_dir_all(directory).unwrap();
}

/// The second `:diff-this` is what opens the view, and it splits by itself
/// when the buffer marked first is not on screen.
#[test]
fn marking_two_buffers_opens_them_side_by_side() {
    let (app, _, _) = compared("a\nb\nc\n", "a\nb\nc\n");
    assert_eq!(app.diffs.len(), 1);
    assert_eq!(app.panes.len(), 2);
    let (left, right) = sides(&app);
    assert_ne!(left, right);
    // Left and right are read off the screen, so the left side really is
    // the pane the person sees on the left.
    assert!(app.areas[&left].x < app.areas[&right].x);
    assert!(app.status.contains("identical"), "{}", app.status);
}

#[test]
fn comparing_refreshes_a_stale_background_file_before_checking_its_size() {
    for oversized in [false, true] {
        let directory = temporary("diff-refresh-background-file");
        fs::create_dir_all(&directory).unwrap();
        let one = directory.join("one.txt");
        let two = directory.join("two.txt");
        fs::write(&one, "before\n").unwrap();
        fs::write(&two, "after\n").unwrap();
        let mut app = App::new(Config::default(), Some(one.clone())).unwrap();
        let marked = app.active().buffer;
        app.diff_this();
        app.open_file(two).unwrap();
        let updated = if oversized {
            "x".repeat(MAX_DIFF_BYTES + 1)
        } else {
            "after\n".to_owned()
        };
        fs::write(&one, &updated).unwrap();
        let observation = app.buffers[marked].observe_now(marked).unwrap();
        app.apply_file_observation(observation);

        app.diff_this();

        assert_eq!(app.buffers[marked].to_string(), updated);
        assert!(!app.buffers[marked].external_file_status().is_stale());
        assert!(app.pending_diff.is_none());
        if oversized {
            assert!(app.diffs.is_empty());
            assert_eq!(app.panes.len(), 1);
            assert!(app.status.contains("too large to compare"));
        } else {
            assert_eq!(app.diffs.len(), 1);
            assert!(app.diffs[0].alignment().is_equal());
            assert_eq!(app.panes.len(), 2);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

/// Equal lines sit level, and a line only one side has holds the other
/// side open rather than pushing everything below it out of step.
#[test]
fn a_line_only_one_side_has_holds_the_other_side_open() {
    let (mut app, _, _) = compared("a\nc\n", "a\nb\nc\n");
    let view = prepare(&mut app);
    let (left, right) = sides(&app);
    assert_eq!(rows(&view, left, 3), [Some(0), None, Some(1)]);
    assert_eq!(rows(&view, right, 3), [Some(0), Some(1), Some(2)]);
}

/// The colours each side carries are about that side: the right one gained
/// a line, the left one is missing it.
#[test]
fn each_side_is_coloured_by_what_it_has() {
    let (mut app, _, _) = compared("a\nc\n", "a\nb\nc\n");
    let view = prepare(&mut app);
    let snapshot = app.snapshot(&view);
    let (left, right) = sides(&app);
    let compared_at =
        |pane: usize, screen_row: usize| match &snapshot.pane(pane).unwrap().rows[screen_row] {
            crate::snapshot::SnapshotRow::Text(row) => row.compared,
            crate::snapshot::SnapshotRow::Filler
            | crate::snapshot::SnapshotRow::Padding
            | crate::snapshot::SnapshotRow::Placeholder => None,
        };
    assert!(matches!(
        snapshot.pane(left).unwrap().rows[1],
        crate::snapshot::SnapshotRow::Filler
    ));
    assert_eq!(compared_at(right, 1), Some(crate::diff::Change::Added));
    assert_eq!(compared_at(right, 0), None);
    assert_eq!(compared_at(left, 0), None);
}

#[test]
fn pane_swap_moves_both_diff_sides_with_their_buffers() {
    let (mut app, _, _) = compared("a\nc\n", "a\nb\nc\n");
    let (left_before, right_before) = sides(&app);
    let layout = format!("{:?}", app.layout);

    app.swap_window();
    let view = prepare(&mut app);

    assert_eq!(app.diffs.len(), 1);
    let (left_after, right_after) = sides(&app);
    assert_eq!((left_after, right_after), (right_before, left_before));
    for side in [Side::Left, Side::Right] {
        let side = app.diffs[0].side(side);
        assert_eq!(app.panes[&side.pane].buffer, side.buffer);
    }
    assert_eq!(format!("{:?}", app.layout), layout);
    assert!(view.pane(left_after).is_some());
    assert!(view.pane(right_after).is_some());
}

/// Scrolling one side moves the other to the line facing it, which is not
/// the same row number once the two files have drifted apart.
#[test]
fn scrolling_one_side_moves_the_other_to_the_line_facing_it() {
    let left_text = (0..40).map(|line| format!("{line}\n")).collect::<String>();
    // Three lines the right side has and the left one does not, up at the
    // top, so every row below them faces a row three further down.
    let right_text = format!("x\ny\nz\n{left_text}");
    let (mut app, _, _) = compared(&left_text, &right_text);
    let (left, right) = sides(&app);

    app.activate_pane(left);
    app.panes.get_mut(&left).unwrap().scroll_row = 10;
    app.panes.get_mut(&left).unwrap().preserve_scroll = true;
    prepare(&mut app);
    assert_eq!(app.panes[&right].scroll_row, 13);

    // And the other way round: whichever pane is active leads.
    app.activate_pane(right);
    app.panes.get_mut(&right).unwrap().scroll_row = 20;
    app.panes.get_mut(&right).unwrap().preserve_scroll = true;
    prepare(&mut app);
    assert_eq!(app.panes[&left].scroll_row, 17);
}

/// Puts a pane's caret on the last row of its buffer and focuses the pane.
fn focus_last_row(app: &mut App, pane: usize) {
    let buffer = app.panes[&pane].buffer;
    let end = app.buffers[buffer].len_chars();
    app.panes.get_mut(&pane).unwrap().selection = Selection::point(end);
    app.activate_pane(pane);
}

/// A new file, a deleted file, lines added at the end and lines taken from
/// the end: the caret on the last row of the side that ends first stays
/// beside the text there, and the view does not go to the bottom.
#[test]
fn the_side_that_ends_first_keeps_the_view_where_its_last_row_is() {
    let long = (0..30).map(|line| format!("{line}\n")).collect::<String>();
    for (short, short_is_left) in [("", true), ("", false), ("0\n1\n", true), ("0\n1\n", false)] {
        let (mut app, _, _) = if short_is_left {
            compared(short, &long)
        } else {
            compared(&long, short)
        };
        let (left, right) = sides(&app);
        let (short_pane, long_pane) = if short_is_left {
            (left, right)
        } else {
            (right, left)
        };
        let lines = short.lines().count();
        let case = format!("short={short:?} left={short_is_left}");

        // Whichever side is focused, both show the top of the comparison: the
        // lines of the shorter side, the row after them, and then filler.
        for focused in [short_pane, long_pane, short_pane] {
            if focused == short_pane {
                focus_last_row(&mut app, short_pane);
            } else {
                app.activate_pane(long_pane);
            }
            let view = prepare(&mut app);
            assert_eq!(app.diffs[0].aligned_start(), 0, "{case}");
            let mut expected = (0..=lines).map(Some).collect::<Vec<_>>();
            expected.resize(lines + 4, None);
            assert_eq!(rows(&view, short_pane, lines + 4), expected, "{case}");
            assert_eq!(
                rows(&view, long_pane, 4),
                [Some(0), Some(1), Some(2), Some(3)],
                "{case}"
            );
            assert_eq!(app.panes[&short_pane].scroll_row, 0, "{case}");
            assert_eq!(app.panes[&long_pane].scroll_row, 0, "{case}");
        }
    }
}

/// With the longer side scrolled into the lines only it has, the shorter
/// side shows filler all the way down, and its scroll stays on a row it has.
#[test]
fn the_shorter_side_follows_into_the_lines_only_the_longer_side_has() {
    let long = (0..30).map(|line| format!("{line}\n")).collect::<String>();
    // The second text has no line break at its end, so no row after `1`.
    for (short, last_row) in [("0\n1\n", 2), ("0\n1", 1)] {
        let (mut app, _, _) = compared(short, &long);
        let (left, right) = sides(&app);
        app.activate_pane(right);
        app.panes.get_mut(&right).unwrap().scroll_row = 10;
        app.panes.get_mut(&right).unwrap().preserve_scroll = true;
        let view = prepare(&mut app);
        assert_eq!(app.diffs[0].aligned_start(), 10, "{short:?}");
        assert_eq!(rows(&view, right, 2), [Some(10), Some(11)], "{short:?}");
        assert_eq!(rows(&view, left, 2), [None, None], "{short:?}");
        assert_eq!(app.panes[&left].scroll_row, last_row, "{short:?}");
    }
}

/// The caret on the row after the last line of the shorter side is on screen
/// when that side is taller than the pane, with the lines above it.
#[test]
fn the_row_after_a_tall_shorter_side_is_shown_below_its_last_line() {
    let short = (0..40).map(|line| format!("{line}\n")).collect::<String>();
    let long = (0..70).map(|line| format!("{line}\n")).collect::<String>();
    for short_is_left in [true, false] {
        let (mut app, _, _) = if short_is_left {
            compared(&short, &long)
        } else {
            compared(&long, &short)
        };
        let (left, right) = sides(&app);
        let (short_pane, long_pane) = if short_is_left {
            (left, right)
        } else {
            (right, left)
        };
        focus_last_row(&mut app, short_pane);
        let view = prepare(&mut app);
        let shown = rows(&view, short_pane, usize::MAX);
        let at = shown
            .iter()
            .position(|row| *row == Some(40))
            .expect("the caret's row is on screen");
        assert!(at > 0, "left={short_is_left}");
        assert_eq!(shown[at - 1], Some(39), "left={short_is_left}");
        // The longer side shows its own line 40 level with it.
        assert_eq!(
            rows(&view, long_pane, usize::MAX)[at],
            Some(40),
            "left={short_is_left}"
        );
    }
}

/// Below the last line of a longer side that has no line break at its end,
/// neither side shows anything: filler stands for lines, and there are none.
#[test]
fn nothing_is_shown_below_a_longer_side_without_a_final_line_break() {
    let (mut app, _, _) = compared("a\n", "a\nb");
    let view = prepare(&mut app);
    let (left, right) = sides(&app);
    assert_eq!(rows(&view, left, usize::MAX), [Some(0), Some(1)]);
    assert_eq!(rows(&view, right, usize::MAX), [Some(0), Some(1)]);
}

/// A shorter side without a line break at its end has no row after its last
/// line, and filler stands in that place as it does below.
#[test]
fn a_shorter_side_without_a_final_line_break_shows_filler_after_its_last_line() {
    let long = (0..30).map(|line| format!("{line}\n")).collect::<String>();
    let (mut app, _, _) = compared("0\n1", &long);
    let (left, right) = sides(&app);
    for focused in [left, right] {
        app.activate_pane(focused);
        let view = prepare(&mut app);
        assert_eq!(rows(&view, left, 5), [Some(0), Some(1), None, None, None]);
        assert_eq!(rows(&view, right, 3), [Some(0), Some(1), Some(2)]);
    }
}

/// Both sides stay editable, and the alignment follows the text rather
/// than describing what the files used to say.
#[test]
fn editing_a_side_realigns_the_view() {
    let (mut app, _, _) = compared("a\nb\n", "a\nb\n");
    assert!(app.diffs[0].alignment().is_equal());
    app.mode = Mode::Insert;
    app.insert_text("new\n");
    prepare(&mut app);
    assert!(!app.diffs[0].alignment().is_equal());
    let session = &app.diffs[0];
    let side = session.side_of_pane(app.active_pane).unwrap();
    assert_eq!(session.change(side, 0), Some(crate::diff::Change::Added));
}

/// Alignment is line-based, so a diff pane does not wrap however the
/// editor is configured — and it wraps again once the view closes.
#[test]
fn a_diff_pane_does_not_soft_wrap() {
    let (mut app, _, _) = compared("a\n", "a\n");
    app.config.editor.soft_wrap = true;
    let (left, right) = sides(&app);
    assert!(!app.pane_soft_wrap(left));
    assert!(!app.pane_soft_wrap(right));
    app.execute_command("diff-off").unwrap();
    assert!(app.pane_soft_wrap(left));
}

#[test]
fn marking_the_same_buffer_again_takes_the_mark_back() {
    let directory = temporary("diff-unmark");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("one.txt");
    fs::write(&path, "a\n").unwrap();
    let mut app = App::new(Config::default(), Some(path)).unwrap();
    app.execute_command("diff-this").unwrap();
    assert!(app.pending_diff.is_some());
    app.execute_command("diff-this").unwrap();
    assert!(app.pending_diff.is_none());
    assert!(app.diffs.is_empty());
    assert!(app.status.contains("no longer marked"), "{}", app.status);
    fs::remove_dir_all(directory).unwrap();
}

/// `:diff-off` closes the view, and the panes stay where they are: closing
/// a comparison is not closing a window.
#[test]
fn diff_off_closes_the_comparison_and_keeps_both_panes() {
    let (mut app, _, _) = compared("a\n", "b\n");
    app.execute_command("diff-off").unwrap();
    assert!(app.diffs.is_empty());
    assert_eq!(app.panes.len(), 2);
    app.execute_command("diff-off").unwrap();
    assert!(app.status.contains("no comparison"), "{}", app.status);
}

/// A comparison needs both its panes. Closing one is not a diff command,
/// so the view has to notice on its own rather than leaving a session
/// pointing at a pane that is gone.
#[test]
fn closing_a_pane_ends_the_comparison() {
    let (mut app, _, _) = compared("a\n", "b\n");
    app.close_pane();
    prepare(&mut app);
    assert!(app.diffs.is_empty());
}

/// Retargeting a pane at another buffer ends the comparison too: the view
/// was about those two buffers, and one of them is no longer on screen.
#[test]
fn showing_another_buffer_ends_the_comparison() {
    let (mut app, one, _) = compared("a\n", "b\n");
    let (left, _) = sides(&app);
    app.activate_pane(left);
    app.buffers.push(Buffer::scratch());
    app.syntax.push(None);
    let scratch = app.buffers.len() - 1;
    app.panes.get_mut(&left).unwrap().retarget(scratch);
    prepare(&mut app);
    assert!(app.diffs.is_empty());
    drop(one);
}

/// Two buffers already in two panes keep the panes they are in, and the
/// one on the left is the one on the left however they were marked.
#[test]
fn buffers_already_in_two_panes_keep_them() {
    let directory = temporary("diff-existing-panes");
    fs::create_dir_all(&directory).unwrap();
    let one = directory.join("one.txt");
    let two = directory.join("two.txt");
    fs::write(&one, "a\nc\n").unwrap();
    fs::write(&two, "a\nb\nc\n").unwrap();
    let mut app = App::new(Config::default(), Some(one)).unwrap();
    let first = app.active_pane;
    app.split(Axis::Horizontal, None).unwrap();
    let second = app.active_pane;
    app.open_file(two).unwrap();
    prepare(&mut app);

    // Marked in the right-hand pane first, so the mark order and the
    // screen order disagree; the screen order is what decides.
    app.execute_command("diff-this").unwrap();
    app.activate_pane(first);
    app.execute_command("diff-this").unwrap();

    assert_eq!(app.panes.len(), 2, "an existing pane was not reused");
    let (left, right) = sides(&app);
    assert_eq!((left, right), (first, second));
    let view = prepare(&mut app);
    assert_eq!(rows(&view, first, 3), [Some(0), None, Some(1)]);
    assert_eq!(rows(&view, second, 3), [Some(0), Some(1), Some(2)]);
    fs::remove_dir_all(directory).unwrap();
}

/// The two spellings the report asked for reach the same command.
#[test]
fn the_comparison_commands_answer_to_their_short_spellings() {
    for (spelling, id) in [
        ("diff-this", ColonCommand::DiffThis),
        ("difft", ColonCommand::DiffThis),
        ("dt", ColonCommand::DiffThis),
        ("diff-off", ColonCommand::DiffOff),
        ("do", ColonCommand::DiffOff),
    ] {
        assert_eq!(
            parse_colon_command(spelling).unwrap().id(),
            CommandId::Colon(id),
            "{spelling}"
        );
    }
}

/// A directory listing has no lines to compare, and a buffer already in a
/// comparison is not marked for a second one.
#[test]
fn what_cannot_be_compared_says_so() {
    let (mut app, _, _) = compared("a\n", "b\n");
    app.execute_command("diff-this").unwrap();
    assert!(
        app.status.contains("already being compared"),
        "{}",
        app.status
    );
    assert_eq!(app.diffs.len(), 1);
}

/// `:diff-this` splits to make room for the buffer it was marked against,
/// and then retargets both panes itself. The pane it gets has to be the copy
/// `split` makes, so the terminal question the window-split commands answer
/// must not be answered inside `split`.
#[cfg(unix)]
#[test]
fn comparing_from_a_terminal_pane_still_opens_the_view() {
    let directory = temporary("diff-from-terminal");
    fs::create_dir_all(&directory).unwrap();
    let one = directory.join("one.txt");
    let two = directory.join("two.txt");
    fs::write(&one, "a\nb\n").unwrap();
    fs::write(&two, "a\nc\n").unwrap();

    let mut app = App::new(Config::default(), Some(one)).unwrap();
    prepare(&mut app);
    app.execute_command("diff-this").unwrap();
    app.open_file(two).unwrap();
    let compared_buffer = app.active().buffer;
    // The pane keeps that buffer behind the terminal, which is the buffer
    // `:diff-this` names.
    app.open_terminal_at(Some("/bin/cat".to_owned()), directory.clone());
    key(&mut app, KeyCode::Char('\\'), Modifiers::CONTROL);

    app.execute_command("diff-this").unwrap();
    prepare(&mut app);

    assert_eq!(app.diffs.len(), 1, "{}", app.status);
    assert_eq!(app.panes.len(), 2);
    let (left, right) = sides(&app);
    assert_eq!(app.panes[&right].buffer, compared_buffer);
    assert!(app.panes[&left].buffer != compared_buffer);
    // Retargeting a pane is asking it to stop showing a terminal, so neither
    // side is still on one.
    assert_eq!(app.terminal_of_pane(left), None);
    assert_eq!(app.terminal_of_pane(right), None);

    fs::remove_dir_all(directory).unwrap();
}

/// `:diff-disk` compares a buffer against the bytes now on disk, so each way
/// that comparison cannot be made has to be said rather than left to produce
/// an empty or misleading view. Each refusal names its own reason.
#[test]
fn diff_disk_refuses_a_comparison_it_cannot_make_and_says_why() {
    let directory = temporary("diff-disk-refusals");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "one\ntwo\n").unwrap();

    // A scratch buffer has no disk version to compare against.
    let mut app = App::new(Config::default(), None).unwrap();
    prepare(&mut app);
    app.execute_command("diff-disk").unwrap();
    assert!(
        app.status_error && app.status.contains("ordinary file buffer"),
        "{}",
        app.status
    );
    assert!(app.diffs.is_empty());

    // A buffer already being compared against another buffer is refused
    // rather than silently retargeted.
    let (mut app, one, _) = compared("a\n", "b\n");
    app.open_file(one).unwrap();
    app.execute_command("diff-disk").unwrap();
    assert!(
        app.status_error && app.status.contains(":diff-off closes it"),
        "{}",
        app.status
    );
    assert_eq!(app.diffs.len(), 1);

    // A file that has gone, and one that is no longer text, each say so.
    for (mutate, expected) in [
        (
            Box::new(|path: &PathBuf| fs::remove_file(path).unwrap()) as Box<dyn Fn(&PathBuf)>,
            "the file was deleted",
        ),
        (
            Box::new(|path: &PathBuf| fs::write(path, [0u8, 1, 2, b'x']).unwrap()),
            "binary and cannot be compared",
        ),
    ] {
        fs::write(&path, "one\ntwo\n").unwrap();
        let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
        prepare(&mut app);
        mutate(&path);
        app.execute_command("diff-disk").unwrap();
        assert!(
            app.status_error && app.status.contains(expected),
            "expected {expected:?}, got {:?}",
            app.status
        );
        assert!(app.diffs.is_empty());
    }

    fs::remove_dir_all(directory).unwrap();
}
