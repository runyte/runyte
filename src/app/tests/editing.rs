// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn delete_to_line_start_unions_same_line_carets_and_undoes_once() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcdef\r\nghijkl");
    app.active_mut().replace_selection(Selection::new(
        vec![
            Range::point(2),
            Range::point(5),
            Range::point(10),
            Range::point(12),
        ],
        1,
    ));
    app.mode = Mode::Insert;
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    assert_eq!(text(&app), "f\r\nkl");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(0), Range::point(3)]
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    press(&mut app, 'u');
    assert_eq!(text(&app), "abcdef\r\nghijkl");
}

/// A configuration with `editor.selecting_motions` off, so word and find
/// motions move a caret.
fn caret_motions() -> Config {
    let mut config = Config::default();
    config.editor.selecting_motions = false;
    config
}

#[test]
fn word_and_character_motions_handle_unicode_and_lines() {
    let mut app = App::new(caret_motions(), None).unwrap();
    seed(&mut app, "αβ, γδ\n\nx end");

    press(&mut app, 'e');
    assert_eq!(cursor(&app).col, 1);
    press(&mut app, 'W');
    assert_eq!(cursor(&app), Position::new(0, 4));
    press(&mut app, 'f');
    press(&mut app, 'x');
    assert_eq!(cursor(&app), Position::new(2, 0));
    press(&mut app, 'F');
    press(&mut app, 'α');
    assert_eq!(cursor(&app), Position::default());

    press(&mut app, 'h');
    assert_eq!(cursor(&app), Position::default());
    key(&mut app, KeyCode::End, Modifiers::NONE);
    assert_eq!(cursor(&app).col, 5);
}

#[test]
fn caret_word_motions_require_explicit_select_mode() {
    for motion in ['w', 'b', 'e', 'W', 'B', 'E'] {
        let mut normal = App::new(caret_motions(), None).unwrap();
        seed(&mut normal, "alpha, βeta gamma\nnext row");
        set_cursor(&mut normal, 0, 8);
        press(&mut normal, motion);

        assert_eq!(normal.mode, Mode::Normal, "plain {motion}");
        assert!(
            normal.active().selection.primary().is_empty(),
            "plain {motion} must move the caret without selecting"
        );

        let mut selecting = App::new(caret_motions(), None).unwrap();
        seed(&mut selecting, "alpha, βeta gamma\nnext row");
        set_cursor(&mut selecting, 0, 8);
        press(&mut selecting, 'v');
        press(&mut selecting, motion);

        assert_eq!(selecting.mode, Mode::Select, "v {motion}");
        assert!(
            !selecting.active().selection.primary().is_empty(),
            "v {motion} must extend the selection"
        );
    }
}

#[test]
fn paragraph_motions_cross_blank_line_runs_and_stop_at_document_edges() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\ncontinued\n\n\nbravo\n\ncharlie");
    set_cursor(&mut app, 0, 2);

    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoNextParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(4, 0));
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoNextParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(6, 0));
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoNextParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(6, 6));

    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoPreviousParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(6, 0));
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoPreviousParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(4, 0));
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoPreviousParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(0, 0));
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoPreviousParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(0, 0));
}

#[test]
fn paragraph_motions_accept_counts_and_extend_in_select_mode() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one\n\ntwo\n\nthree");

    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoNextParagraph,
            CommandExecutionContext::resolved(std::num::NonZeroUsize::new(2).unwrap(), None),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(cursor(&app), Position::new(4, 0));

    set_cursor(&mut app, 0, 0);
    press(&mut app, 'v');
    app.execute(
        CommandInvocation::editor(
            EditorCommand::GotoNextParagraph,
            CommandExecutionContext::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.active().selection.primary(), Range::new(0, 5));
}

/// A line break ends a word. Without that, the last word of a row and the
/// first word of the next row scan as one word and `e` steps past the row
/// the cursor started on.
#[test]
fn word_end_stops_at_the_end_of_the_row_it_started_on() {
    let cases = [
        ("alpha\n\nbravo", Position::new(0, 4)),
        ("alpha\nbravo", Position::new(0, 4)),
        ("alpha\n\n\n  bravo", Position::new(0, 4)),
    ];

    for (seeded, expected) in cases {
        for motion in ['e', 'E'] {
            let mut app = App::new(Config::default(), None).unwrap();
            seed(&mut app, seeded);

            press(&mut app, motion);

            assert_eq!(cursor(&app), expected, "{motion} in {seeded:?}");
        }
    }
}

/// From the end of a word the next `e` crosses the blank rows and lands on
/// the end of the following word, not its start.
#[test]
fn word_end_from_a_word_end_crosses_blank_rows_to_the_next_word_end() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbravo charlie");
    set_cursor(&mut app, 0, 4);

    press(&mut app, 'e');
    assert_eq!(cursor(&app), Position::new(2, 4));
    press(&mut app, 'e');
    assert_eq!(cursor(&app), Position::new(2, 12));
}

/// The same boundary governs `w`: the word after the one at the end of a
/// row is the first word of the next non-empty row.
#[test]
fn word_forward_from_the_last_word_of_a_row_lands_on_the_next_rows_word() {
    let cases = [
        ("alpha\nbravo", Position::new(1, 0)),
        ("alpha\n\nbravo", Position::new(2, 0)),
        ("alpha\n\n  bravo", Position::new(2, 2)),
    ];

    for (seeded, expected) in cases {
        for motion in ['w', 'W'] {
            let mut app = App::new(caret_motions(), None).unwrap();
            seed(&mut app, seeded);

            press(&mut app, motion);

            assert_eq!(cursor(&app), expected, "{motion} in {seeded:?}");
        }
    }
}

/// A caret word motion that runs out of words stops on the last row's last
/// character, as Vim's does. The empty row after a final line break is not a
/// caret position: Insert there would add a row (#219).
#[test]
fn word_motions_without_a_next_word_stop_on_the_last_row() {
    let cases = [
        ("alpha\nbravo\n", (1, 0), "wW", Position::new(1, 4)),
        ("alpha\nbravo\n", (1, 4), "wWeE", Position::new(1, 4)),
        ("alpha\nbravo  \n", (1, 4), "wWeE", Position::new(1, 6)),
        ("alpha\r\nbravo\r\n", (1, 0), "wW", Position::new(1, 4)),
        ("alpha\nbravo", (1, 0), "wW", Position::new(1, 4)),
        // Trailing empty rows are rows; only the one after the last break
        // is not, so the caret stops on the last of them.
        ("alpha\nbravo\n\n\n", (1, 4), "wWeE", Position::new(3, 0)),
        // A caret already past every row stays: a forward motion never
        // moves back.
        ("alpha\nbravo\n", (2, 0), "wWeE", Position::new(2, 0)),
    ];

    for (seeded, (row, col), motions, expected) in cases {
        for motion in motions.chars() {
            let mut app = App::new(caret_motions(), None).unwrap();
            seed(&mut app, seeded);
            set_cursor(&mut app, row, col);

            press(&mut app, motion);

            assert_eq!(cursor(&app), expected, "{motion} in {seeded:?}");
        }
    }
}

/// Selecting word motions already stop there: `w` on the last word selects
/// the word, and with nothing left to cross it leaves the selection alone.
#[test]
fn selecting_word_motions_on_the_last_word_stay_on_the_last_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\n");
    set_cursor(&mut app, 1, 0);

    press(&mut app, 'w');
    assert_eq!(app.active().selection.primary(), Range::new(6, 10));
    press(&mut app, 'w');
    assert_eq!(app.active().selection.primary(), Range::new(6, 10));
}

#[test]
fn word_back_from_an_empty_final_row_stops_on_the_previous_line() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one\ntwo\nthree\nfour\n");
    set_cursor(&mut app, 4, 0);

    press(&mut app, 'b');

    assert_eq!(cursor(&app), Position::new(3, 0));
}

#[test]
fn select_mode_extends_backwards_and_editing_orders_the_range() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcd");
    set_cursor(&mut app, 0, 2);

    press(&mut app, 'v');
    press(&mut app, 'h');
    let range = app.active().selection.primary();
    assert_eq!((range.anchor, range.head), (2, 1));
    key(&mut app, KeyCode::Char(';'), Modifiers::ALT);
    let range = app.active().selection.primary();
    assert_eq!((range.anchor, range.head), (1, 2));
    press(&mut app, 'd');

    assert_eq!(text(&app), "ad");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(cursor(&app), Position::new(0, 1));
}

#[test]
fn delete_on_an_empty_row_removes_its_line_ending() {
    let cases = [
        ("\nalpha", 0, "alpha", Position::new(0, 0)),
        ("alpha\n\nbravo", 1, "alpha\nbravo", Position::new(1, 0)),
        ("alpha\nbravo\n", 2, "alpha\nbravo", Position::new(1, 4)),
    ];

    for (before, row, after, position) in cases {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, before);
        set_cursor(&mut app, row, 0);

        press(&mut app, 'd');

        assert_eq!(text(&app), after, "deleting row {row} in {before:?}");
        assert_eq!(cursor(&app), position);
        assert_eq!(app.read_selected_register().text, "\n");

        press(&mut app, 'u');
        assert_eq!(text(&app), before, "the deletion is one undo step");
    }
}

#[test]
fn delete_in_a_truly_empty_buffer_remains_a_no_op() {
    let mut app = App::new(Config::default(), None).unwrap();

    press(&mut app, 'd');

    assert_eq!(text(&app), "");
    assert_eq!(app.active_buffer().history_len(), 0);
}

/// Rows the primary selection covers, inclusive of both ends.
fn selected_rows(app: &App) -> (usize, usize) {
    let buffer = app.active_buffer();
    let range = app.active().selection.primary();
    (
        buffer.offset_to_row(range.from()),
        buffer.offset_to_row(range.to()),
    )
}

#[test]
fn x_and_x_upper_only_ever_grow_the_selection_in_their_own_direction() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie\ndelta\necho");
    set_cursor(&mut app, 2, 3);

    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (2, 2));
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (1, 2));
    // `x` after `X` adds below rather than trimming the row `X` added.
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 3));
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (0, 3));
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (0, 4));
    // At the buffer edges nothing shrinks either.
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (0, 4));
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (0, 4));
}

#[test]
fn starting_with_x_upper_then_x_extends_down_instead_of_dropping_the_top() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie\ndelta\necho");
    set_cursor(&mut app, 2, 3);

    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (2, 2));
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (1, 2));
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 3));
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 4));
}

#[test]
fn x_and_x_upper_grow_every_selection_and_selection_undo_redo_steps_through_them() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "a\nb\nc\nd\ne\nf\ng");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::point(2), Range::point(10)], 0));
    press(&mut app, 'x');
    press(&mut app, 'X');
    press(&mut app, 'x');
    let rows = |app: &App| -> Vec<(usize, usize)> {
        let buffer = app.active_buffer();
        app.active()
            .selection
            .ranges()
            .iter()
            .map(|r| (buffer.offset_to_row(r.from()), buffer.offset_to_row(r.to())))
            .collect()
    };
    assert_eq!(rows(&app), vec![(0, 2), (4, 6)]);

    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    assert_eq!(rows(&app), vec![(0, 1), (4, 5)]);
    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    assert_eq!(rows(&app), vec![(1, 1), (5, 5)]);
    key(&mut app, KeyCode::Char('U'), Modifiers::ALT);
    assert_eq!(rows(&app), vec![(0, 1), (4, 5)]);
    key(&mut app, KeyCode::Char('U'), Modifiers::ALT);
    assert_eq!(rows(&app), vec![(0, 2), (4, 6)]);
}

#[test]
fn counted_x_and_x_upper_grow_by_that_many_rows_without_shrinking() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "a\nb\nc\nd\ne\nf\ng");
    set_cursor(&mut app, 3, 0);
    type_keys(&mut app, "x");
    type_keys(&mut app, "2X");
    assert_eq!(selected_rows(&app), (1, 3));
    type_keys(&mut app, "2x");
    assert_eq!(selected_rows(&app), (1, 5));
}

#[test]
fn x_after_x_upper_handles_crlf_and_the_last_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one\r\ntwo\r\nthree");
    set_cursor(&mut app, 1, 1);
    press(&mut app, 'X');
    press(&mut app, 'X');
    press(&mut app, 'x');
    press(&mut app, 'x');
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (0, 2));
    press(&mut app, 'd');
    assert_eq!(text(&app), "");
}

#[test]
fn x_on_a_selection_already_covering_whole_lines_grows_on_the_first_press() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "aa\nbb\ncc\ndd");
    app.active_mut()
        .replace_selection(Selection::single(Range::new(3, 4)));
    app.mode = Mode::Select;
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 2));
}

#[test]
fn selection_undo_after_x_and_x_upper_restores_mode_and_keeps_growing() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "a\nb\nc\nd\ne");
    set_cursor(&mut app, 2, 0);
    press(&mut app, 'x');
    press(&mut app, 'X');
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 3));
    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    assert_eq!(app.mode, Mode::Normal);
    key(&mut app, KeyCode::Char('U'), Modifiers::ALT);
    key(&mut app, KeyCode::Char('U'), Modifiers::ALT);
    assert_eq!(selected_rows(&app), (1, 2));
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 3));
}

#[test]
fn line_selection_down_up_down_preserves_exact_direction() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "aa\nbbb\ncccc\ndd");
    set_cursor(&mut app, 1, 1);

    for (key, expected) in [
        ('x', Range::new(3, 5)),
        ('x', Range::new(3, 10)),
        ('X', Range::new(3, 5)),
        ('x', Range::new(3, 10)),
    ] {
        if key == 'X' {
            app.execute_editor_command(EditorCommand::SelectLineUp)
                .unwrap();
        } else {
            press(&mut app, key);
        }
        assert_eq!(app.active().selection.primary(), expected, "after {key}");
    }
}

#[test]
fn line_selection_extends_from_an_empty_line() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbravo");
    set_cursor(&mut app, 1, 0);

    // The empty line has no character to highlight, but it still anchors
    // the walk, so the next press reaches the line below.
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 1));
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (1, 2));
    assert_eq!(app.selection_text("\n"), "\nbravo");
}

#[test]
fn line_selection_ends_at_the_first_other_command() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = false;
    seed(&mut app, "alpha\nbravo\ncharlie");
    set_cursor(&mut app, 0, 0);

    press(&mut app, 'x');
    assert_eq!(app.mode, Mode::Select);
    press(&mut app, 'j');
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.active().selection.primary().is_empty());
    assert_eq!(cursor(&app).row, 1);

    press(&mut app, 'x');
    press(&mut app, 'k');
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.active().selection.primary().is_empty());
    assert_eq!(cursor(&app).row, 0);
}

#[test]
fn line_selection_hands_select_mode_back_to_v() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie");
    set_cursor(&mut app, 0, 0);

    press(&mut app, 'v');
    press(&mut app, 'x');
    assert_eq!(selected_rows(&app), (0, 0));
    // `v` was explicit, so it outlives the line selection and `j` keeps
    // extending.
    press(&mut app, 'j');
    assert_eq!(app.mode, Mode::Select);
    assert!(!app.active().selection.primary().is_empty());
}

#[test]
fn space_p_j_joins_a_line_selection_with_the_typed_delimiter() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie\ndelta");
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    assert_eq!(app.prompt_kind, PromptKind::JoinDelimiter);
    // The line selection survives the prompt: the delimiter is typed into
    // the prompt, not into the buffer.
    press(&mut app, ',');
    press(&mut app, ' ');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    // The unselected line below stays where it was.
    assert_eq!(text(&app), "alpha, bravo, charlie\ndelta");
    assert_eq!(app.prompt_kind, PromptKind::Command);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn space_p_j_defaults_to_an_empty_delimiter_and_drops_joined_indentation() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        "    let first = 1;\n        let second = 2;\ntail",
    );
    set_cursor(&mut app, 0, 0);
    press(&mut app, 'x');
    press(&mut app, 'x');

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    // The first line keeps its own indentation; only the whitespace against
    // the removed break goes.
    assert_eq!(text(&app), "    let first = 1;let second = 2;\ntail");
    press(&mut app, 'u');
    assert_eq!(
        text(&app),
        "    let first = 1;\n        let second = 2;\ntail",
        "the join is one undo step"
    );
}

#[test]
fn space_p_j_joins_a_line_selection_ending_on_an_empty_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbeta");
    set_cursor(&mut app, 0, 0);
    press(&mut app, 'x');
    press(&mut app, 'x');
    // The empty row contributes no characters, so the span stops at the
    // break before it. That break is still one the selection covers.
    assert_eq!(app.operative_spans(), vec![(0, 6)]);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    press(&mut app, '-');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(text(&app), "alpha-\nbeta");
}

#[test]
fn space_p_j_holds_back_the_terminator_of_a_half_open_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie");
    // What a pointer drag from the first row to the start of the third
    // leaves behind: the span ends at a row none of which is selected.
    let buffer = app.active_buffer();
    let end = buffer.offset_of(Position::new(2, 0));
    let pane = app.panes.get_mut(&0).unwrap();
    pane.replace_selection(Selection::single(Range::new(0, end)));
    pane.mark_selection_semantics(SelectionSemantics::HalfOpen);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    press(&mut app, '-');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(text(&app), "alpha-bravo\ncharlie");
}

#[test]
fn space_p_j_leaves_a_bare_caret_on_an_empty_row_alone() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbeta");
    set_cursor(&mut app, 1, 0);
    // `operative_span` widens a caret on an empty row over that row's
    // terminator so `d` can delete the row; nothing there is selected to
    // join.
    assert_eq!(app.operative_spans(), vec![(6, 7)]);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    press(&mut app, '-');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(text(&app), "alpha\n\nbeta");
    assert_eq!(app.status, "selection holds no line break to join");
}

#[test]
fn space_p_j_leaves_a_selection_holding_no_line_break_alone() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo");
    set_cursor(&mut app, 0, 0);
    press(&mut app, 'x');

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    press(&mut app, ' ');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(text(&app), "alpha\nbravo");
    assert_eq!(app.status, "selection holds no line break to join");
}

#[test]
fn space_p_j_joins_every_selection_as_one_transaction() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\n\ncharlie\ndelta");
    let buffer = app.active_buffer();
    let first = Range::new(0, buffer.offset_of(Position::new(1, 4)));
    let second = Range::new(
        buffer.offset_of(Position::new(3, 0)),
        buffer.offset_of(Position::new(4, 4)),
    );
    app.panes.get_mut(&0).unwrap().selection = Selection::new(vec![first, second], 0);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 'j');
    press(&mut app, '-');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(text(&app), "alpha-bravo\n\ncharlie-delta");
    press(&mut app, 'u');
    assert_eq!(text(&app), "alpha\nbravo\n\ncharlie\ndelta");
}

fn press_join(app: &mut App) {
    key(app, KeyCode::Char('J'), Modifiers::SHIFT);
}

#[test]
fn join_pulls_the_row_below_a_bare_caret_up_with_one_space() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        "    let first = 1;  \n        let second = 2;\ntail\n",
    );
    set_cursor(&mut app, 0, 6);

    press_join(&mut app);

    assert_eq!(text(&app), "    let first = 1; let second = 2;\ntail\n");
    assert_eq!(app.status, "joined the lines");
    press(&mut app, 'u');
    assert_eq!(
        text(&app),
        "    let first = 1;  \n        let second = 2;\ntail\n",
        "the join is one undo step"
    );
}

#[test]
fn join_matches_space_p_j_with_a_space_over_a_multi_row_selection() {
    let mut joined = App::new(Config::default(), None).unwrap();
    seed(&mut joined, "alpha\nbravo\ncharlie\ndelta");
    set_cursor(&mut joined, 0, 0);
    for _ in 0..3 {
        press(&mut joined, 'x');
    }
    press_join(&mut joined);

    let mut prompted = App::new(Config::default(), None).unwrap();
    seed(&mut prompted, "alpha\nbravo\ncharlie\ndelta");
    set_cursor(&mut prompted, 0, 0);
    for _ in 0..3 {
        press(&mut prompted, 'x');
    }
    for character in [' ', 'p', 'j', ' '] {
        press(&mut prompted, character);
    }
    key(&mut prompted, KeyCode::Enter, Modifiers::NONE);

    // The row below the selection is not pulled up: only a selection that
    // touches a single row reaches for the next one.
    assert_eq!(text(&joined), "alpha bravo charlie\ndelta");
    assert_eq!(text(&joined), text(&prompted));
}

#[test]
fn join_puts_no_space_against_a_blank_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbeta");
    set_cursor(&mut app, 0, 0);
    press_join(&mut app);
    assert_eq!(text(&app), "alpha\nbeta");

    let mut blank = App::new(Config::default(), None).unwrap();
    seed(&mut blank, "alpha\n\n  beta");
    set_cursor(&mut blank, 1, 0);
    press_join(&mut blank);
    assert_eq!(text(&blank), "alpha\nbeta");
}

#[test]
fn join_keeps_the_final_line_terminator() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbeta\n");
    set_cursor(&mut app, 1, 0);

    press_join(&mut app);
    assert_eq!(text(&app), "alpha\nbeta\n");
    assert_eq!(app.status, "no line below to join");

    press(&mut app, '%');
    press_join(&mut app);
    assert_eq!(text(&app), "alpha beta\n");
}

#[test]
fn join_merges_the_rows_of_neighbouring_cursors_into_one_change() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one\ntwo\nthree\nfour\nfive\nsix");
    let buffer = app.active_buffer();
    let carets = [(0, 0), (0, 2), (1, 1), (4, 0)]
        .map(|(row, col)| Range::point(buffer.offset_of(Position::new(row, col))));
    app.panes.get_mut(&0).unwrap().selection = Selection::new(carets.to_vec(), 0);

    press_join(&mut app);

    // Two carets on one row, and one on the row they pull up, make a single
    // run of three rows rather than conflicting changes.
    assert_eq!(text(&app), "one two three\nfour\nfive six");
    press(&mut app, 'u');
    assert_eq!(text(&app), "one\ntwo\nthree\nfour\nfive\nsix");
}

#[test]
fn join_holds_back_the_terminator_of_a_half_open_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie\ndelta");
    // A pointer drag from the first row to the start of the third ends at a
    // row none of which is selected, so only the first two rows join.
    let buffer = app.active_buffer();
    let end = buffer.offset_of(Position::new(2, 0));
    let pane = app.panes.get_mut(&0).unwrap();
    pane.replace_selection(Selection::single(Range::new(0, end)));
    pane.mark_selection_semantics(SelectionSemantics::HalfOpen);

    press_join(&mut app);

    assert_eq!(text(&app), "alpha bravo\ncharlie\ndelta");
}

fn selecting_app(source: &str) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, source);
    set_cursor(&mut app, 0, 0);
    app
}

fn selected(app: &App) -> (usize, usize) {
    let range = app.active().selection.primary();
    (range.anchor, range.head)
}

#[test]
fn selecting_w_takes_the_word_and_the_space_after_it() {
    let mut app = selecting_app("one two three");
    press(&mut app, 'w');
    assert_eq!(selected(&app), (0, 3));
    assert_eq!(app.mode, Mode::Normal);
    // Each press starts a fresh range at the next word.
    press(&mut app, 'w');
    assert_eq!(selected(&app), (4, 7));

    let mut delete = selecting_app("one two three");
    press(&mut delete, 'w');
    press(&mut delete, 'd');
    assert_eq!(text(&delete), "two three");

    let mut change = selecting_app("one two");
    press(&mut change, 'w');
    press(&mut change, 'c');
    assert_eq!(change.mode, Mode::Insert);
    press(&mut change, 'X');
    assert_eq!(text(&change), "Xtwo");
}

#[test]
fn selecting_e_and_b_follow_helix_word_spans() {
    let mut app = selecting_app("one two");
    press(&mut app, 'e');
    assert_eq!(selected(&app), (0, 2));
    // From a word's end, `e` takes the whitespace before the next word too.
    press(&mut app, 'e');
    assert_eq!(selected(&app), (3, 6));

    let mut back = selecting_app("hello world");
    set_cursor(&mut back, 0, 8);
    press(&mut back, 'b');
    // Backward, the anchor stays on the character under the caret and the
    // head lands on the word's start.
    assert_eq!(selected(&back), (8, 6));
    press(&mut back, 'b');
    assert_eq!(selected(&back), (5, 0));
}

#[test]
fn selecting_word_motions_never_take_a_line_break() {
    let mut app = selecting_app("foo  \n\nbar baz\n");
    press(&mut app, 'w');
    assert_eq!(selected(&app), (0, 4), "trailing spaces, not the break");
    press(&mut app, 'w');
    // Line breaks and the empty row between are stepped over first.
    assert_eq!(selected(&app), (7, 10));
    press(&mut app, 'w');
    assert_eq!(selected(&app), (11, 13));
    // Nothing is left to cross before the final terminator, so the range
    // stays rather than collapsing onto it.
    press(&mut app, 'w');
    assert_eq!(selected(&app), (11, 13));

    press(&mut app, 'b');
    assert_eq!(selected(&app), (13, 11));
}

#[test]
fn selecting_long_word_motions_cross_punctuation() {
    let mut app = selecting_app("a.b c");
    press(&mut app, 'W');
    assert_eq!(selected(&app), (0, 3));

    // Ending a word, the caret starts `w` at the next run, as in Helix: the
    // `.` alone, then the next word with its trailing space.
    let mut short = selecting_app("a.b c");
    press(&mut short, 'w');
    assert_eq!(selected(&short), (1, 1));
    press(&mut short, 'w');
    assert_eq!(selected(&short), (2, 3));
}

#[test]
fn selecting_find_motions_select_from_the_caret() {
    let mut app = selecting_app("one two three");
    press(&mut app, 'f');
    press(&mut app, 't');
    assert_eq!(selected(&app), (0, 4));
    press(&mut app, 'd');
    assert_eq!(text(&app), "wo three");

    let mut till = selecting_app("one two three");
    press(&mut till, 't');
    press(&mut till, 't');
    assert_eq!(selected(&till), (0, 3));

    let mut back = selecting_app("one two three");
    set_cursor(&mut back, 0, 12);
    press(&mut back, 'F');
    press(&mut back, 'o');
    assert_eq!(selected(&back), (12, 6));
    press(&mut back, 'T');
    press(&mut back, 'o');
    // A new find starts from the head, as every motion does.
    assert_eq!(selected(&back), (6, 1));

    let mut missing = selecting_app("one two");
    press(&mut missing, 'w');
    press(&mut missing, 'f');
    press(&mut missing, 'z');
    assert_eq!(selected(&missing), (0, 3), "a miss leaves the range alone");
    assert!(missing.status_error);
}

#[test]
fn a_replayed_counted_selecting_find_matches_the_typed_one() {
    let mut app = selecting_app("axbx axbx");
    for character in [' ', 'm', 'm', '2', 'f', 'x', ' ', 'm', 'm'] {
        press(&mut app, character);
    }
    // The grammar ignores a count on a find, so the typed gesture selects
    // through the first `x` only.
    assert_eq!(selected(&app), (0, 1));

    set_cursor(&mut app, 0, 5);
    for character in [' ', 'm', 'r'] {
        press(&mut app, character);
    }
    finish_macro_replay(&mut app);
    assert_eq!(selected(&app), (5, 6), "replay selects the same span");
}

#[test]
fn selecting_motions_leave_other_modes_and_keys_as_they_were() {
    // On by default; turned off, `w` moves a caret.
    assert!(Config::default().editor.selecting_motions);
    let mut caret = App::new(caret_motions(), None).unwrap();
    seed(&mut caret, "one two");
    set_cursor(&mut caret, 0, 0);
    press(&mut caret, 'w');
    assert_eq!(selected(&caret), (4, 4));

    // Select mode still extends from its anchor.
    let mut select = selecting_app("one two three");
    press(&mut select, 'v');
    press(&mut select, 'w');
    press(&mut select, 'w');
    assert_eq!(selected(&select), (0, 7));

    // Motions that Helix does not make select still move a caret.
    let mut plain = selecting_app("one two");
    press(&mut plain, 'w');
    press(&mut plain, 'l');
    assert_eq!(selected(&plain), (4, 4));

    // `p` keeps reading a range that holds text as one to replace.
    let mut paste = selecting_app("one two");
    press(&mut paste, 'e');
    press(&mut paste, 'y');
    press(&mut paste, 'w');
    press(&mut paste, 'w');
    press(&mut paste, 'p');
    assert_eq!(text(&paste), "one one");
}

/// Select mode extends to where the selecting motion's head lands, so `v w`
/// stops on the space before the next word, as Helix's does, rather than
/// taking that word's first character.
#[test]
fn select_mode_word_motions_extend_to_the_selecting_head() {
    for config in [Config::default(), caret_motions()] {
        let extend = |source: &str, cursor: usize, keys: &str| {
            let mut app = App::new(config.clone(), None).unwrap();
            seed(&mut app, source);
            app.active_mut().replace_selection(Selection::point(cursor));
            for key in keys.chars() {
                press(&mut app, key);
            }
            assert_eq!(app.mode, Mode::Select, "after {keys}");
            selected(&app)
        };
        assert_eq!(extend("one two three", 0, "vw"), (0, 3));
        assert_eq!(extend("one two three", 0, "vww"), (0, 7));
        assert_eq!(extend("one two three", 0, "v2w"), (0, 7));
        assert_eq!(extend("one-two three", 0, "vW"), (0, 7));
        assert_eq!(extend("one-two three", 0, "vw"), (0, 2));
        assert_eq!(extend("one two three", 0, "ve"), (0, 2));
        assert_eq!(extend("one two three", 0, "vwb"), (0, 0));
        // The last word extends to the document's final character.
        assert_eq!(extend("one two three", 8, "vw"), (8, 12));
        // From a row's last character the head crosses the break and takes
        // the next row's word and the space after it, never resting on the
        // terminator.
        assert_eq!(extend("one\ntwo three", 2, "vw"), (2, 7));
        // A backward selection keeps its anchor as `w` turns the head round.
        assert_eq!(extend("one two three", 8, "vb"), (8, 4));
        assert_eq!(extend("one two three", 8, "vbw"), (8, 7));
    }

    let mut app = selecting_app("one two three");
    press(&mut app, 'v');
    press(&mut app, 'w');
    press(&mut app, 'y');
    assert_eq!(app.read_selected_register().text, "one ");
}

/// A syntax expansion leaves a half-open range in Select mode; a word motion
/// reads it as the inclusive range it draws, so the walk starts from the
/// character under the caret and not the one after it.
#[test]
fn select_mode_word_motions_extend_a_half_open_syntax_selection() {
    let root = crate::test_support::TestRuntimeRoot::new("select-word-half-open").unwrap();
    let path = root.path().join("note.rs");
    for (source, caret, expanded, key, operative, after_delete) in [
        ("fn demo() {}\n", 3, (3, 7), 'w', (3, 10), "fn {}\n"),
        ("fn demo() {}\n", 3, (3, 7), 'e', (3, 9), "fn  {}\n"),
        ("fn demo() {}\n", 3, (3, 7), 'b', (3, 4), "fn emo() {}\n"),
        // Walking from the character after `one` would start on the space
        // and take `+ ` as well.
        (
            "fn f() { one + two }\n",
            9,
            (9, 12),
            'w',
            (9, 13),
            "fn f() { + two }\n",
        ),
        (
            "fn f() { one + two }\n",
            9,
            (9, 12),
            'e',
            (9, 14),
            "fn f() {  two }\n",
        ),
    ] {
        fs::write(&path, source).unwrap();
        let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
        app.active_mut().replace_selection(Selection::point(caret));
        app.expand_syntax_selection().unwrap();
        app.execute(CommandInvocation::mode_entry(Mode::Select))
            .unwrap();
        assert_eq!(
            app.active().selection_semantics(),
            SelectionSemantics::HalfOpen
        );
        assert_eq!(app.operative_spans(), vec![expanded]);

        press(&mut app, key);
        assert_eq!(app.mode, Mode::Select, "after {key}");
        assert_eq!(
            app.active().selection_semantics(),
            SelectionSemantics::Runyte,
            "after {key}"
        );
        assert_eq!(app.operative_spans(), vec![operative], "{source:?} {key}");
        press(&mut app, 'd');
        assert_eq!(text(&app), after_delete, "{source:?} {key} d");
    }
}

/// A count runs as often as the key typed that often, also when the first run
/// only makes a syntax selection inclusive.
#[test]
fn counted_word_motions_after_syntax_expansion_match_typed_ones() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("count.rs");
    let source = "fn f() { aa(bb cc dd ee ff); }\n";
    fs::write(&path, source).unwrap();
    for mode in [Mode::Normal, Mode::Select] {
        for motion in ['w', 'e', 'b', 'W', 'E', 'B', 'h', 'l'] {
            let run = |keys: &str| {
                let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
                let caret = source.find("bb").unwrap();
                app.active_mut().replace_selection(Selection::point(caret));
                for typed in " xe".chars() {
                    press(&mut app, typed);
                }
                assert_eq!(app.operative_spans(), vec![(caret, caret + 2)]);
                app.execute(CommandInvocation::mode_entry(mode)).unwrap();
                for typed in keys.chars() {
                    press(&mut app, typed);
                }
                (
                    app.active().selection.clone(),
                    app.active().selection_semantics(),
                )
            };
            let typed = motion.to_string().repeat(3);
            assert_eq!(run(&format!("3{motion}")), run(&typed), "{mode:?} {motion}");
        }
    }
}

#[test]
fn join_is_refused_in_a_read_only_buffer() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbeta\n");
    app.buffers[0].kind = crate::buffer::BufferKind::Help;
    set_cursor(&mut app, 0, 0);
    press_join(&mut app);
    assert_eq!(text(&app), "alpha\nbeta\n");
    assert!(app.status_error);
}

/// The table from the issue that asked for the command, formatted by
/// selecting its rows and pressing the keys.
#[test]
fn space_p_t_aligns_the_columns_of_the_selected_table() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        "| Column 1 | Column 2 |\n\
             |---|---|\n\
             | Value | abc |\n\
             | Longer text | Very very long text |",
    );
    set_cursor(&mut app, 0, 0);
    for _ in 0..4 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(
        text(&app),
        "| Column 1    | Column 2            |\n\
             |-------------|---------------------|\n\
             | Value       | abc                 |\n\
             | Longer text | Very very long text |"
    );
    assert_eq!(app.status, "aligned the table columns");
    press(&mut app, 'u');
    assert_eq!(
        text(&app),
        "| Column 1 | Column 2 |\n|---|---|\n| Value | abc |\n| Longer text | Very very long text |",
        "the formatting is one undo step"
    );
}

#[test]
fn space_p_t_keeps_a_separator_drawn_with_plus_signs() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        "| Column 1 | Column 2 |\n+---+---+\n| Value | abc |",
    );
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(
        text(&app),
        "| Column 1 | Column 2 |\n+----------+----------+\n| Value    | abc      |"
    );
}

#[test]
fn space_p_t_widens_a_selection_that_starts_and_ends_mid_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\n| ccc | d |\ntail");
    let buffer = app.active_buffer();
    // What `v` from inside the first row to inside the third leaves behind.
    let selection = Selection::single(Range::new(
        buffer.offset_of(Position::new(0, 3)),
        buffer.offset_of(Position::new(2, 4)),
    ));
    app.panes.get_mut(&0).unwrap().replace_selection(selection);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    // Both partial rows are formatted in full, and the row below the
    // selection is left where it was.
    assert_eq!(text(&app), "| a   | bb |\n|-----|----|\n| ccc | d  |\ntail");
}

#[test]
fn space_p_t_allows_blank_lines_inside_the_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\n   \n");
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(text(&app), "| a | bb |\n|---|----|\n   \n");
}

#[test]
fn space_p_t_refuses_a_selection_that_holds_no_table() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\nprose\n");
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(text(&app), "| a | bb |\n|-|-|\nprose\n");
    assert_eq!(app.status, "no table detected in the selected lines");
    assert!(app.status_error);
}

#[test]
fn space_p_t_leaves_an_already_aligned_table_alone() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a   | bb |\n|-----|----|\n| ccc | d  |");
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(text(&app), "| a   | bb |\n|-----|----|\n| ccc | d  |");
    assert_eq!(app.status, "the table columns are already aligned");
}

#[test]
fn space_p_t_formats_every_selection_as_one_transaction() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\n\n| ccc | d |\n|-|-|");
    let buffer = app.active_buffer();
    let first = Range::new(0, buffer.offset_of(Position::new(1, 4)));
    let second = Range::new(
        buffer.offset_of(Position::new(3, 0)),
        buffer.offset_of(Position::new(4, 4)),
    );
    app.panes.get_mut(&0).unwrap().selection = Selection::new(vec![first, second], 0);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    // Each selection is its own table, so the two do not share a width.
    assert_eq!(
        text(&app),
        "| a | bb |\n|---|----|\n\n| ccc | d |\n|-----|---|"
    );
    press(&mut app, 'u');
    assert_eq!(text(&app), "| a | bb |\n|-|-|\n\n| ccc | d |\n|-|-|");
}

#[test]
fn space_p_t_folds_selections_that_widen_onto_the_same_rows() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\n| cccc | d |");
    let buffer = app.active_buffer();
    // Two ranges that do not overlap until they are widened: the first ends
    // on the separator row, the second starts further along it.
    let first = Range::new(0, buffer.offset_of(Position::new(1, 1)));
    let second = Range::new(
        buffer.offset_of(Position::new(1, 3)),
        buffer.offset_of(Position::new(2, 4)),
    );
    app.panes.get_mut(&0).unwrap().selection = Selection::new(vec![first, second], 0);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    // One table across all three rows. Formatted as two, the overlapping
    // change would have been dropped and a row left unformatted under a
    // success message.
    assert_eq!(text(&app), "| a    | bb |\n|------|----|\n| cccc | d  |");
    assert_eq!(app.status, "aligned the table columns");
}

#[test]
fn space_p_t_folds_selections_lying_on_consecutive_rows() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "| a | bb |\n|-|-|\n| cccc | d |");
    let buffer = app.active_buffer();
    // A row each, with nothing between them but the line terminators.
    let ranges = (0..3)
        .map(|row| {
            Range::new(
                buffer.offset_of(Position::new(row, 0)),
                buffer.offset_of(Position::new(row, 1)),
            )
        })
        .collect();
    app.panes.get_mut(&0).unwrap().selection = Selection::new(ranges, 0);

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    // One table sharing one set of widths, not three single-row ones — which
    // would each have been refused for holding no separator.
    assert_eq!(text(&app), "| a    | bb |\n|------|----|\n| cccc | d  |");
}

#[test]
fn space_p_t_refuses_pipe_rows_with_no_separator_among_them() {
    let mut app = App::new(Config::default(), None).unwrap();
    // What a Rust closure looks like to a formatter that only counts pipes.
    seed(&mut app, "|value| value + 1\n|item| item * 2");
    set_cursor(&mut app, 0, 0);
    press(&mut app, 'x');
    press(&mut app, 'x');

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    assert_eq!(text(&app), "|value| value + 1\n|item| item * 2");
    assert_eq!(app.status, "no table detected in the selected lines");
    assert!(app.status_error);
}

#[test]
fn space_p_t_expands_a_tab_in_a_cell_to_the_configured_tab_width() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.tab_width = 2;
    seed(&mut app, "| ab\tc | b |\n|-|-|\n| dddd | c |");
    set_cursor(&mut app, 0, 0);
    for _ in 0..3 {
        press(&mut app, 'x');
    }

    press(&mut app, ' ');
    press(&mut app, 'p');
    press(&mut app, 't');

    // `ab` reaches column 2, so the tab runs to the stop at 4 and the cell is
    // five wide. Left as a tab it would have measured three and drawn wrong.
    assert_eq!(text(&app), "| ab  c | b |\n|-------|---|\n| dddd  | c |");
}

#[test]
fn x_and_x_yanks_paste_whole_lines_but_v_yanks_remain_characterwise() {
    let mut single = App::new(Config::default(), None).unwrap();
    seed(&mut single, "alpha\nbravo\ncharlie");
    press(&mut single, 'x');
    press(&mut single, 'y');
    assert_eq!(single.registers[&'"'].text, "alpha\n");
    assert!(single.registers[&'"'].linewise);
    set_cursor(&mut single, 1, 0);
    press(&mut single, 'p');
    assert_eq!(text(&single), "alpha\nbravo\nalpha\ncharlie");
    assert_eq!(
        single.mode,
        Mode::Normal,
        "buffer paste stays in Normal mode"
    );

    let mut multiple = App::new(Config::default(), None).unwrap();
    seed(&mut multiple, "alpha\nbravo\ncharlie");
    set_cursor(&mut multiple, 2, 0);
    press(&mut multiple, 'X');
    press(&mut multiple, 'X');
    press(&mut multiple, 'y');
    assert_eq!(multiple.registers[&'"'].text, "bravo\ncharlie\n");
    assert!(multiple.registers[&'"'].linewise);

    let mut visual = App::new(Config::default(), None).unwrap();
    seed(&mut visual, "alpha\nbravo");
    press(&mut visual, 'v');
    press(&mut visual, 'g');
    press(&mut visual, 'l');
    press(&mut visual, 'y');
    assert_eq!(visual.registers[&'"'].text, "alpha");
    assert!(!visual.registers[&'"'].linewise);
    set_cursor(&mut visual, 1, 0);
    press(&mut visual, 'p');
    assert_eq!(text(&visual), "alpha\nbalpharavo");
}

#[test]
fn p_replaces_a_selection_while_capital_p_still_pastes_beside_it() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha bravo");
    press(&mut app, 'v');
    for _ in 0..4 {
        press(&mut app, 'l');
    }
    press(&mut app, 'y');
    assert_eq!(app.registers[&'"'].text, "alpha");

    set_cursor(&mut app, 0, 6);
    press(&mut app, 'v');
    for _ in 0..4 {
        press(&mut app, 'l');
    }
    press(&mut app, 'p');
    assert_eq!(text(&app), "alpha alpha");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.active().selection.primary(),
        Range::new(6, 10),
        "the replacement is left selected, so it can be replaced again"
    );
    assert_eq!(
        app.registers[&'"'].text, "alpha",
        "replacing does not consume the register"
    );
}

#[test]
fn a_yank_collapses_its_selection_so_the_paste_after_it_duplicates() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha bravo");
    press(&mut app, 'v');
    for _ in 0..4 {
        press(&mut app, 'l');
    }
    press(&mut app, 'y');
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.active().selection.primary(),
        Range::point(4),
        "the yank leaves a caret on the last character it copied"
    );

    let history = app.buffers[app.active().buffer].history_len();
    press(&mut app, 'p');
    assert_eq!(
        text(&app),
        "alphaalpha bravo",
        "`p` pastes past the caret rather than replacing the range that was yanked"
    );
    assert_eq!(
        app.buffers[app.active().buffer].history_len(),
        history + 1,
        "the paste is one edit"
    );
    press(&mut app, 'u');
    assert_eq!(text(&app), "alpha bravo", "one undo reverts it");
}

#[test]
fn capital_p_after_a_yank_pastes_before_the_last_character_yanked() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha bravo");
    press(&mut app, 'v');
    for _ in 0..4 {
        press(&mut app, 'l');
    }
    press(&mut app, 'y');
    press(&mut app, 'P');
    assert_eq!(
        text(&app),
        "alphalphaa bravo",
        "`P` pastes at the caret, which is no longer the start of the yanked range"
    );
}

#[test]
fn a_yank_leaves_one_caret_per_range() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one two one");
    app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(0, 2), Range::new(8, 10)], 0);
    press(&mut app, 'y');
    assert_eq!(
        app.active().selection.ranges(),
        [Range::point(2), Range::point(10)],
        "every range collapses; the cursors the yank was taken from survive"
    );
}

#[test]
fn a_transient_line_yank_leaves_a_caret_and_pastes_the_line_below() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\n");
    press(&mut app, 'x');
    press(&mut app, 'y');
    assert!(app.registers[&'"'].linewise);
    press(&mut app, 'p');
    assert_eq!(text(&app), "alpha\nalpha\nbravo\n");
}

#[test]
fn a_transient_line_yank_pastes_above_the_caret_it_left_with_capital_p() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = false;
    seed(&mut app, "alpha\nbravo\ncharlie\n");
    press(&mut app, 'j');
    press(&mut app, 'x');
    press(&mut app, 'y');
    assert_eq!(
        app.active().selection.primary(),
        Range::point(10),
        "the caret sits on the last character of the yanked line"
    );

    press(&mut app, 'P');
    assert_eq!(text(&app), "alpha\nbravo\nbravo\ncharlie\n");
    assert_eq!(
        app.active().selection.primary(),
        Range::point(16),
        "the copy lands above, so the caret rides the original down a row"
    );
}

#[test]
fn a_linewise_paste_over_a_line_selection_replaces_whole_lines() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie");
    press(&mut app, 'x');
    press(&mut app, 'y');
    assert!(app.registers[&'"'].linewise);

    set_cursor(&mut app, 1, 0);
    press(&mut app, 'x');
    press(&mut app, 'p');
    assert_eq!(text(&app), "alpha\nalpha\ncharlie");
    assert_eq!(
        app.active().selection.primary(),
        Range::new(6, 10),
        "the pasted line is selected without its terminator"
    );

    set_cursor(&mut app, 2, 0);
    press(&mut app, 'x');
    press(&mut app, 'p');
    assert_eq!(
        text(&app),
        "alpha\nalpha\nalpha",
        "the final line gains no terminator it never had"
    );
}

#[test]
fn linewise_paste_replaces_one_character_blank_and_final_empty_x_lines() {
    for (source, row, expected) in [
        ("alpha\nb\nnext", 1, "alpha\ncopied\nnext"),
        ("alpha\n\nnext", 1, "alpha\ncopied\nnext"),
        ("alpha\n", 1, "alpha\ncopied"),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, source);
        app.registers.insert(
            '"',
            Register {
                text: "copied\n".to_owned(),
                linewise: true,
                directory: None,
                block: None,
                literal_returns: false,
            },
        );
        set_cursor(&mut app, row, 0);
        press(&mut app, 'x');

        press(&mut app, 'p');

        assert_eq!(text(&app), expected, "source {source:?}");
        assert_eq!(app.active().selection.primary(), Range::new(6, 11));
    }
}

#[test]
fn a_paste_replaces_every_range_that_holds_text_and_inserts_beside_the_rest() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one two one");
    app.registers.insert(
        '"',
        Register {
            text: "X".to_owned(),
            linewise: false,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(0, 2), Range::new(8, 10)], 0);
    press(&mut app, 'p');
    assert_eq!(text(&app), "X two X");
    assert_eq!(
        app.active().selection.ranges(),
        [Range::point(0), Range::point(6)]
    );

    let mut mixed = App::new(Config::default(), None).unwrap();
    seed(&mut mixed, "one two");
    mixed.registers.insert(
        '"',
        Register {
            text: "X".to_owned(),
            linewise: false,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    mixed.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(0, 2), Range::point(4)], 0);
    press(&mut mixed, 'p');
    assert_eq!(
        text(&mixed),
        "X tXwo",
        "the range gives up its text; the bare caret keeps its own"
    );
}

#[test]
fn a_paste_replaces_single_character_search_matches() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "a b a");
    app.registers.insert(
        '"',
        Register {
            text: "X".to_owned(),
            linewise: false,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );

    press(&mut app, 's');
    press(&mut app, 'a');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(
        app.active().selection.ranges(),
        [Range::point(0), Range::point(4)]
    );

    press(&mut app, 'p');
    assert_eq!(text(&app), "X b X");
    assert_eq!(
        app.active().selection.ranges(),
        [Range::point(0), Range::point(4)]
    );
}

#[test]
fn linewise_paste_replaces_each_characterwise_range_without_widening() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one two\nalpha");
    app.registers.insert(
        '"',
        Register {
            text: "X\n".to_owned(),
            linewise: true,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(0, 2), Range::new(4, 6)], 0);

    press(&mut app, 'p');

    assert_eq!(text(&app), "X X\nalpha");
    assert_eq!(
        app.active().selection.ranges(),
        [Range::point(0), Range::point(2)]
    );
    assert!(app.registers[&'"'].linewise);
}

#[test]
fn linewise_paste_over_partial_text_trims_only_the_final_terminator() {
    for (register, expected) in [
        ("copied\n", "prefix copied suffix"),
        ("first\nsecond\n", "prefix first\nsecond suffix"),
        ("first\r\nsecond\r\n", "prefix first\r\nsecond suffix"),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "prefix SELECTED suffix");
        app.registers.insert(
            '"',
            Register {
                text: register.to_owned(),
                linewise: true,
                directory: None,
                block: None,
                literal_returns: false,
            },
        );
        app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(7, 14));

        press(&mut app, 'p');

        assert_eq!(text(&app), expected, "register {register:?}");
        assert!(app.registers[&'"'].linewise);
    }
}

#[test]
fn a_full_text_characterwise_selection_still_keeps_its_line() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "target\nnext");
    app.registers.insert(
        '"',
        Register {
            text: "copied\n".to_owned(),
            linewise: true,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(0, 5));

    press(&mut app, 'p');

    assert_eq!(text(&app), "copied\nnext");
}

#[test]
fn y_yanks_the_caret_character_and_capital_y_yanks_whole_lines() {
    let mut caret = App::new(Config::default(), None).unwrap();
    caret.config.editor.soft_wrap = false;
    seed(&mut caret, "alpha\nbravo");
    set_cursor(&mut caret, 0, 1);
    press(&mut caret, 'y');
    assert_eq!(caret.registers[&'"'].text, "l");
    assert!(!caret.registers[&'"'].linewise);
    assert_eq!(caret.mode, Mode::Normal);
    press(&mut caret, 'p');
    assert_eq!(text(&caret), "allpha\nbravo");

    // `v` with no motion selects nothing but the caret, so it yanks the
    // same character and hands the mode back like any other selection.
    let mut select = App::new(Config::default(), None).unwrap();
    select.config.editor.soft_wrap = false;
    seed(&mut select, "alpha\nbravo");
    set_cursor(&mut select, 0, 1);
    press(&mut select, 'v');
    press(&mut select, 'y');
    assert_eq!(select.registers[&'"'].text, "l");
    assert!(!select.registers[&'"'].linewise);
    assert_eq!(select.mode, Mode::Normal);

    let mut line = App::new(Config::default(), None).unwrap();
    line.config.editor.soft_wrap = false;
    seed(&mut line, "alpha\nbravo\ncharlie");
    set_cursor(&mut line, 0, 2);
    press(&mut line, 'Y');
    assert_eq!(line.registers[&'"'].text, "alpha\n");
    assert!(line.registers[&'"'].linewise);
    // Unlike `x`, `Y` leaves the caret and the selection alone.
    assert_eq!(cursor(&line), Position::new(0, 2));
    assert_eq!(line.mode, Mode::Normal);
    set_cursor(&mut line, 1, 0);
    press(&mut line, 'p');
    assert_eq!(text(&line), "alpha\nbravo\nalpha\ncharlie");

    // The register `Y` writes is the one `x y` writes, over every row the
    // selection touches rather than only the caret's.
    let mut spanning = App::new(Config::default(), None).unwrap();
    spanning.config.editor.soft_wrap = false;
    seed(&mut spanning, "alpha\nbravo\ncharlie");
    press(&mut spanning, 'v');
    press(&mut spanning, 'j');
    press(&mut spanning, 'Y');
    assert_eq!(spanning.registers[&'"'].text, "alpha\nbravo\n");
    assert!(spanning.registers[&'"'].linewise);
    assert_eq!(spanning.mode, Mode::Normal);

    let mut extended = App::new(Config::default(), None).unwrap();
    extended.config.editor.soft_wrap = false;
    seed(&mut extended, "alpha\nbravo\ncharlie");
    press(&mut extended, 'x');
    press(&mut extended, 'x');
    press(&mut extended, 'y');
    assert_eq!(extended.registers[&'"'].text, "alpha\nbravo\n");

    // The rows come from the raw range rather than from `operative_span`,
    // which on an empty last line resolves backwards onto the previous
    // line's terminator and would yank the row above this one.
    let mut trailing = App::new(Config::default(), None).unwrap();
    trailing.config.editor.soft_wrap = false;
    seed(&mut trailing, "alpha\nbravo\n");
    set_cursor(&mut trailing, 2, 0);
    press(&mut trailing, 'Y');
    assert_eq!(trailing.registers[&'"'].text, "\n");
    assert!(trailing.registers[&'"'].linewise);
}

#[test]
fn line_commands_hold_back_a_half_open_selection_end_row() {
    let mut yank = App::new(Config::default(), None).unwrap();
    seed(&mut yank, "alpha  \nbravo  \ncharlie");
    let next_row = yank.active_buffer().line_to_offset(1);
    yank.active_mut().selection = Selection::single(Range::new(0, next_row));
    yank.active_mut()
        .mark_selection_semantics(SelectionSemantics::HalfOpen);

    press(&mut yank, 'Y');

    assert_eq!(yank.registers[&'"'].text, "alpha  \n");

    let mut trim = App::new(Config::default(), None).unwrap();
    seed(&mut trim, "alpha  \nbravo  \ncharlie");
    let next_row = trim.active_buffer().line_to_offset(1);
    trim.active_mut().selection = Selection::single(Range::new(0, next_row));
    trim.active_mut()
        .mark_selection_semantics(SelectionSemantics::HalfOpen);

    press(&mut trim, '_');

    assert_eq!(text(&trim), "alpha\nbravo  \ncharlie");
}

#[test]
fn replace_preserves_crlf_terminators_inside_a_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "ab\r\ncd");
    app.mode = Mode::Select;
    app.active_mut().selection = Selection::single(Range::new(0, 5));

    press(&mut app, 'r');
    press(&mut app, 'z');

    assert_eq!(text(&app), "zz\r\nzz");
}

#[test]
fn linewise_delete_and_paste_keep_crlf_terminators_atomic() {
    let mut delete = App::new(Config::default(), None).unwrap();
    seed(&mut delete, "alpha\r\nbravo");
    set_cursor(&mut delete, 1, 0);

    press(&mut delete, 'x');
    press(&mut delete, 'd');

    assert_eq!(text(&delete), "alpha");
    assert_eq!(delete.registers[&'"'].text, "bravo\r\n");
    press(&mut delete, 'p');
    assert_eq!(text(&delete), "alpha\r\nbravo\r\n");

    let mut paste = App::new(Config::default(), None).unwrap();
    seed(&mut paste, "alpha\r\nbravo");
    paste.registers.insert(
        '"',
        Register {
            text: "copied\n".to_owned(),
            linewise: true,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );

    press(&mut paste, 'p');

    assert_eq!(text(&paste), "alpha\r\ncopied\r\nbravo");
}

#[test]
fn open_line_uses_the_surrounding_crlf_style_as_one_undo_group() {
    for (binding, expected) in [('o', "alpha\r\n\r\nbravo"), ('O', "\r\nalpha\r\nbravo")] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "alpha\r\nbravo");

        press(&mut app, binding);

        assert_eq!(text(&app), expected, "{binding}");
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        press(&mut app, 'u');
        assert_eq!(text(&app), "alpha\r\nbravo", "undo {binding}");
    }
}

#[test]
fn tab_stops_and_selection_alignment_use_display_columns() {
    let mut tab = App::new(Config::default(), None).unwrap();
    tab.config.editor.tab_width = 4;
    seed(&mut tab, "界");
    tab.mode = Mode::Insert;
    tab.active_mut().selection = Selection::point(1);

    key(&mut tab, KeyCode::Tab, Modifiers::NONE);

    assert_eq!(text(&tab), "界  ");

    let mut tab_after_tab = App::new(Config::default(), None).unwrap();
    tab_after_tab.config.editor.tab_width = 4;
    seed(&mut tab_after_tab, "\tx");
    tab_after_tab.mode = Mode::Insert;
    tab_after_tab.active_mut().selection = Selection::point(1);

    key(&mut tab_after_tab, KeyCode::Tab, Modifiers::NONE);

    assert_eq!(text(&tab_after_tab), "\t    x");

    let mut align = App::new(Config::default(), None).unwrap();
    align.config.editor.tab_width = 4;
    seed(&mut align, "界x\nabc");
    let second = align.active_buffer().line_to_offset(1) + 3;
    align.active_mut().selection = Selection::new(vec![Range::point(1), Range::point(second)], 0);

    press(&mut align, '&');

    assert_eq!(text(&align), "界 x\nabc");

    let mut align_after_tab = App::new(Config::default(), None).unwrap();
    align_after_tab.config.editor.tab_width = 4;
    seed(&mut align_after_tab, "\tx\nabcde");
    let second = align_after_tab.active_buffer().line_to_offset(1) + 5;
    align_after_tab.active_mut().selection =
        Selection::new(vec![Range::point(1), Range::point(second)], 0);

    press(&mut align_after_tab, '&');

    assert_eq!(text(&align_after_tab), "\t x\nabcde");
}

#[test]
fn x_delete_pastes_whole_lines_but_v_delete_remains_characterwise() {
    let mut line = App::new(Config::default(), None).unwrap();
    seed(&mut line, "alpha\nbravo\ncharlie");
    press(&mut line, 'x');
    press(&mut line, 'd');
    assert_eq!(line.registers[&'"'].text, "alpha\n");
    assert!(line.registers[&'"'].linewise);
    assert_eq!(text(&line), "bravo\ncharlie");
    press(&mut line, 'p');
    assert_eq!(text(&line), "bravo\nalpha\ncharlie");

    let mut visual = App::new(Config::default(), None).unwrap();
    seed(&mut visual, "alpha\nbravo");
    press(&mut visual, 'v');
    press(&mut visual, 'l');
    press(&mut visual, 'd');
    assert_eq!(visual.registers[&'"'].text, "al");
    assert!(!visual.registers[&'"'].linewise);
    set_cursor(&mut visual, 0, 1);
    press(&mut visual, 'p');
    assert_eq!(text(&visual), "phala\nbravo");

    let mut final_line = App::new(Config::default(), None).unwrap();
    seed(&mut final_line, "alpha\nbravo");
    set_cursor(&mut final_line, 1, 0);
    press(&mut final_line, 'x');
    press(&mut final_line, 'd');
    assert_eq!(text(&final_line), "alpha");
    press(&mut final_line, 'p');
    assert_eq!(text(&final_line), "alpha\nbravo\n");

    let mut multiple = App::new(Config::default(), None).unwrap();
    seed(&mut multiple, "alpha\nbravo\ncharlie\ndelta");
    set_cursor(&mut multiple, 2, 0);
    press(&mut multiple, 'X');
    press(&mut multiple, 'X');
    press(&mut multiple, 'd');
    assert_eq!(multiple.registers[&'"'].text, "bravo\ncharlie\n");
    assert!(multiple.registers[&'"'].linewise);
    assert_eq!(text(&multiple), "alpha\ndelta");
    set_cursor(&mut multiple, 0, 0);
    press(&mut multiple, 'p');
    assert_eq!(text(&multiple), "alpha\nbravo\ncharlie\ndelta");

    let mut change = App::new(Config::default(), None).unwrap();
    seed(&mut change, "alpha\nbravo");
    set_cursor(&mut change, 1, 0);
    press(&mut change, 'x');
    press(&mut change, 'c');
    press(&mut change, 'X');
    assert_eq!(text(&change), "alpha\nX");
}

#[test]
fn counted_line_selection_takes_that_many_lines() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\nbravo\ncharlie\ndelta");
    set_cursor(&mut app, 3, 0);

    press(&mut app, '3');
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (1, 3));
}

#[test]
fn keyed_and_direct_counted_line_selection_share_extent_but_only_default_enters_mode() {
    let mut keyed = App::new(Config::default(), None).unwrap();
    let mut direct = App::new(Config::default(), None).unwrap();
    for app in [&mut keyed, &mut direct] {
        seed(app, "alpha\nbravo\ncharlie\ndelta");
        set_cursor(app, 3, 0);
    }

    press(&mut keyed, '3');
    press(&mut keyed, 'X');
    direct
        .execute(
            CommandInvocation::editor(
                EditorCommand::ExtendLineAbove,
                CommandExecutionContext::resolved(std::num::NonZeroUsize::new(3).unwrap(), None),
            )
            .unwrap(),
        )
        .unwrap();

    assert_eq!(keyed.mode, Mode::Select);
    assert_eq!(direct.mode, Mode::Normal);
    assert_eq!(keyed.active().selection, direct.active().selection);
    assert!(keyed.line_select.is_some());
    assert!(direct.line_select.is_none());
}

#[test]
fn replace_case_and_indent_commands_are_registry_driven() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.tab_width = 2;
    seed(&mut app, "aß\nb");

    press(&mut app, '~');
    assert_eq!(app.active_buffer().line_string(0), "Aß");
    press(&mut app, 'r');
    press(&mut app, 'z');
    assert_eq!(app.active_buffer().line_string(0), "zß");

    press(&mut app, '%');
    press(&mut app, '>');
    assert_eq!(text(&app), "  zß\n  b");
    press(&mut app, '<');
    assert_eq!(text(&app), "zß\nb");
}

/// An app whose active buffer looks like a saved file, so that the syntax
/// registry can resolve a language from its extension.
fn app_with_file(name: &str, contents: &str) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    app.buffers[0].path = Some(temporary(name));
    app.buffers[0].kind = crate::buffer::BufferKind::File;
    seed(&mut app, contents);
    app
}

fn ctrl(app: &mut App, character: char) {
    key(app, KeyCode::Char(character), Modifiers::CONTROL);
}

/// Selects whole rows `from..=to`, the way `x` repeated would, without
/// leaving a transient line selection behind.
fn select_rows(app: &mut App, from: usize, to: usize) {
    let buffer = app.active_buffer();
    let start = buffer.line_to_offset(from);
    let end = buffer.line_to_offset(to) + buffer.line_len(to);
    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(start, end));
}

#[test]
fn comment_toggle_uses_the_language_marker_and_round_trips() {
    let mut app = app_with_file("toggle.rs", "let a = 1;\nlet b = 2;\n");
    select_rows(&mut app, 0, 1);
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "// let a = 1;\n// let b = 2;\n");
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "let a = 1;\nlet b = 2;\n");

    let mut python = app_with_file("toggle.py", "a = 1\nb = 2\n");
    select_rows(&mut python, 0, 1);
    ctrl(&mut python, 'c');
    assert_eq!(text(&python), "# a = 1\n# b = 2\n");
    ctrl(&mut python, 'c');
    assert_eq!(text(&python), "a = 1\nb = 2\n");
}

#[test]
fn comment_toggle_preserves_a_shebang_that_is_the_only_language_signal() {
    let mut app = app_with_file("toggle-script", "#!/bin/sh\necho one\necho two\n");
    select_rows(&mut app, 0, 2);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "#!/bin/sh\n# echo one\n# echo two\n",
        "the shebang must keep the extensionless buffer identifiable"
    );
    assert_eq!(
        buffer_language(app.active_buffer(), &app.registry)
            .map(|language| app.registry.language_name(language)),
        Some("bash")
    );
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "#!/bin/sh\necho one\necho two\n");

    select_rows(&mut app, 0, 0);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "#!/bin/sh\necho one\necho two\n",
        "selecting only the language-bearing shebang is a no-op"
    );
    assert_eq!(
        buffer_language(app.active_buffer(), &app.registry)
            .map(|language| app.registry.language_name(language)),
        Some("bash")
    );
}

#[test]
fn comment_toggle_commits_a_partly_commented_block_before_uncommenting() {
    let mut app = app_with_file("partial.rs", "// one\ntwo\n");
    select_rows(&mut app, 0, 1);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "// // one\n// two\n",
        "a mixed block commits to commented first, so the next press is its inverse"
    );
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "// one\ntwo\n");
}

#[test]
fn comment_toggle_places_the_marker_at_the_shared_minimum_indent() {
    let mut app = app_with_file("nested.rs", "    if x {\n        y();\n    }\n");
    select_rows(&mut app, 0, 2);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "    // if x {\n    //     y();\n    // }\n",
        "relative indentation inside the block survives"
    );
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "    if x {\n        y();\n    }\n");
}

#[test]
fn comment_toggle_leaves_blank_lines_alone_in_both_directions() {
    let mut app = app_with_file("blank.rs", "one\n\n  \ntwo\n");
    select_rows(&mut app, 0, 3);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "// one\n\n  \n// two\n",
        "an empty row says nothing about whether the block is commented"
    );
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "one\n\n  \ntwo\n");
}

#[test]
fn comment_toggle_removes_the_marker_with_or_without_a_following_space() {
    let mut app = app_with_file("spacing.rs", "//tight\n// loose\n//  padded\n");
    select_rows(&mut app, 0, 2);
    ctrl(&mut app, 'c');
    assert_eq!(
        text(&app),
        "tight\nloose\n padded\n",
        "exactly one space after the marker is consumed"
    );
}

#[test]
fn comment_toggle_in_insert_mode_acts_on_each_caret_row() {
    let mut app = app_with_file("insert.rs", "alpha\nbravo\n");
    set_cursor(&mut app, 1, 3);
    press(&mut app, 'i');
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "alpha\n// bravo\n");
    assert_eq!(app.mode, Mode::Insert, "the toggle does not leave Insert");
    assert_eq!(
        cursor(&app),
        Position::new(1, 6),
        "the caret rides the inserted marker and stays on the same character"
    );

    // Entering Insert collapses every range to a point, so multiple carets
    // are the only way a single press reaches more than one row.
    let mut multi = app_with_file("carets.rs", "alpha\nbravo\n");
    multi.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::point(0), Range::point(6)], 0);
    press(&mut multi, 'i');
    ctrl(&mut multi, 'c');
    assert_eq!(text(&multi), "// alpha\n// bravo\n");
}

#[test]
fn comment_toggle_reports_languages_that_have_no_line_comment() {
    let mut app = app_with_file("styles.css", "a { color: red; }\n");
    press(&mut app, '%');
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "a { color: red; }\n", "the file is left alone");
    assert_eq!(app.status, "css has no line comment");

    let mut plain = App::new(Config::default(), None).unwrap();
    seed(&mut plain, "one\ntwo\n");
    press(&mut plain, '%');
    ctrl(&mut plain, 'c');
    assert_eq!(text(&plain), "one\ntwo\n");
    assert_eq!(plain.status, "no language for this buffer");
}

#[test]
fn comment_toggle_is_refused_in_a_read_only_buffer() {
    // The refusal comes from the shared `is_mutating` gate rather than
    // from the toggle itself, which is exactly why the command has to
    // declare itself mutating.
    let mut app = App::new(Config::default(), None).unwrap();
    // Seeded before the kind changes: a read-only buffer refuses the
    // seeding transaction too.
    seed(&mut app, "let a = 1;\n");
    app.buffers[0].kind = crate::buffer::BufferKind::Help;
    press(&mut app, '%');
    ctrl(&mut app, 'c');
    assert_eq!(text(&app), "let a = 1;\n");
    assert_eq!(app.status, "help is read-only");
    assert!(app.status_error);
}

fn type_keys(app: &mut App, keys: &str) {
    for character in keys.chars() {
        press(app, character);
    }
}

/// The text a Runyte selection covers, its head's character included.
fn inclusive_text(app: &App) -> String {
    let range = app.active().selection.primary();
    let buffer = app.active_buffer();
    buffer.slice(range.from(), (range.to() + 1).min(buffer.len_chars()))
}

#[test]
fn m_i_w_and_m_a_w_select_words_in_a_buffer_without_syntax() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "call some_name(x) now");
    set_cursor(&mut app, 0, 7);

    type_keys(&mut app, "miw");
    assert_eq!(inclusive_text(&app), "some_name");
    assert_eq!(app.mode, Mode::Select);

    set_cursor(&mut app, 0, 7);
    app.mode = Mode::Normal;
    type_keys(&mut app, "maw");
    // Punctuation follows the word, so the space before it is taken.
    assert_eq!(inclusive_text(&app), " some_name");

    set_cursor(&mut app, 0, 7);
    app.mode = Mode::Normal;
    type_keys(&mut app, "miW");
    assert_eq!(inclusive_text(&app), "some_name(x)");
    type_keys(&mut app, "d");
    assert_eq!(text(&app), "call  now");
}

#[test]
fn m_i_w_again_keeps_the_word_it_selected() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one two three");
    set_cursor(&mut app, 0, 0);
    type_keys(&mut app, "miw");
    assert_eq!(inclusive_text(&app), "one");
    type_keys(&mut app, "miw");
    assert_eq!(
        inclusive_text(&app),
        "one",
        "the caret is still on the word"
    );

    // A backward range reads the same caret.
    let mut backward = App::new(Config::default(), None).unwrap();
    seed(&mut backward, "one two three");
    backward
        .active_mut()
        .replace_selection(Selection::single(Range::new(6, 4)));
    type_keys(&mut backward, "miw");
    assert_eq!(inclusive_text(&backward), "two");
}

#[test]
fn m_i_w_on_a_line_break_reports_rather_than_selecting() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "one\n\ntwo");
    set_cursor(&mut app, 1, 0);
    type_keys(&mut app, "miw");
    assert_eq!(app.status, "no word under the cursor");
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.active().selection.primary().is_empty());
}

#[test]
fn m_i_p_selects_whole_lines_so_d_removes_them() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "first\n\nalpha\n  beta\n\nlast\n");
    set_cursor(&mut app, 3, 3);

    type_keys(&mut app, "mip");
    assert_eq!(inclusive_text(&app), "alpha\n  beta");
    type_keys(&mut app, "d");
    assert_eq!(text(&app), "first\n\n\nlast\n");
    assert_eq!(app.mode, Mode::Normal);

    let mut around = App::new(Config::default(), None).unwrap();
    seed(&mut around, "first\n\nalpha\n  beta\n\nlast\n");
    set_cursor(&mut around, 2, 0);
    type_keys(&mut around, "mapd");
    // The blank line after the paragraph goes with it.
    assert_eq!(text(&around), "first\n\nlast\n");

    // `x` after `mip` keeps extending the same line selection.
    let mut extend = App::new(Config::default(), None).unwrap();
    seed(&mut extend, "a\nb\n\nc\n");
    set_cursor(&mut extend, 0, 0);
    type_keys(&mut extend, "mipxd");
    assert_eq!(text(&extend), "c\n");
}

#[test]
fn delimiter_objects_fall_back_to_the_text_and_grow_when_repeated() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "note (outer [inner (deep) text] end) tail");
    set_cursor(&mut app, 0, 21);

    type_keys(&mut app, "mi(");
    assert_eq!(inclusive_text(&app), "deep");
    type_keys(&mut app, "mi(");
    assert_eq!(inclusive_text(&app), "outer [inner (deep) text] end");

    set_cursor(&mut app, 0, 21);
    app.mode = Mode::Normal;
    type_keys(&mut app, "ma(");
    assert_eq!(inclusive_text(&app), "(deep)");
    type_keys(&mut app, "mam");
    assert_eq!(inclusive_text(&app), "[inner (deep) text]");

    let mut quoted = App::new(Config::default(), None).unwrap();
    seed(&mut quoted, "say \"hello there\" now");
    set_cursor(&mut quoted, 0, 8);
    type_keys(&mut quoted, "mi\"d");
    assert_eq!(text(&quoted), "say \"\" now");
}

#[test]
fn delimiter_objects_use_the_syntax_tree_and_grow_through_it() {
    let path = temporary("m-objects-syntax.rs");
    let source = "fn demo() { call(a, (b + c)); let s = \"(x)\"; }\n";
    fs::write(&path, source).unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    assert!(app.command_capabilities().syntax.is_available());

    let b = source.find('b').unwrap();
    app.active_mut().replace_selection(Selection::point(b));
    type_keys(&mut app, "mi(");
    assert_eq!(inclusive_text(&app), "b + c");
    type_keys(&mut app, "mi(");
    assert_eq!(inclusive_text(&app), "a, (b + c)");

    app.enter_normal_mode();
    let x = source.find('x').unwrap();
    app.active_mut().replace_selection(Selection::point(x));
    type_keys(&mut app, "mi\"");
    assert_eq!(inclusive_text(&app), "(x)");

    app.enter_normal_mode();
    app.active_mut().replace_selection(Selection::point(b));
    type_keys(&mut app, "mif");
    assert_eq!(
        inclusive_text(&app),
        "{ call(a, (b + c)); let s = \"(x)\"; }"
    );

    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_objects_say_why_they_are_unavailable_without_a_tree() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "plain (text) here");
    set_cursor(&mut app, 0, 8);
    let before = app.active().selection.clone();
    type_keys(&mut app, "mif");
    assert_eq!(app.status, "syntax is unavailable for this buffer");
    assert_eq!(app.active().selection, before);

    // The delimiter objects need no tree at all.
    type_keys(&mut app, "mi(");
    assert_eq!(inclusive_text(&app), "text");
}

#[test]
fn a_line_selection_ending_on_an_empty_row_deletes_that_row_too() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "alpha\n\nbeta\n");
    set_cursor(&mut app, 0, 0);
    type_keys(&mut app, "xxd");
    assert_eq!(text(&app), "beta\n");
    // The register already held both rows; now the text agrees with it.
    assert_eq!(app.read_selected_register().text, "alpha\n\n");

    let mut upward = App::new(Config::default(), None).unwrap();
    seed(&mut upward, "alpha\n\nbeta\n");
    set_cursor(&mut upward, 2, 0);
    type_keys(&mut upward, "XXd");
    assert_eq!(text(&upward), "alpha\n");
}

#[test]
fn extend_line_above_grows_outer_edge_and_selection_undo_restores_it() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "αα\nbravo\ncharlie\ndelta");
    set_cursor(&mut app, 1, 2);
    press(&mut app, 'x');
    press(&mut app, 'x');
    let before = app.active().selection.clone();
    press(&mut app, 'X');
    assert_eq!(selected_rows(&app), (0, 2));
    assert!(app.active().selection.primary().anchor > app.active().selection.primary().head);
    key(&mut app, KeyCode::Char('u'), Modifiers::ALT);
    assert_eq!(app.active().selection, before);
    key(&mut app, KeyCode::Char('U'), Modifiers::ALT);
    assert_eq!(selected_rows(&app), (0, 2));
    press(&mut app, 'd');
    assert_eq!(app.active_buffer().text().to_string(), "delta");
}

#[test]
fn extend_line_commands_cover_partial_reversed_and_empty_ranges() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc\ndef\n\nxyz");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::new(6, 5), Range::point(8)], 1));
    app.execute_editor_command(EditorCommand::ExtendLineAbove)
        .unwrap();
    assert_eq!(selected_rows(&app), (2, 2));
    assert_eq!(app.active().selection.ranges().len(), 2);
    app.execute_editor_command(EditorCommand::ExtendLineBelow)
        .unwrap();
    assert_eq!(selected_rows(&app), (2, 3));
    assert_eq!(app.active().selection.ranges()[0], Range::new(4, 8));
    app.execute_editor_command(EditorCommand::ExtendLineAbove)
        .unwrap();
    assert_eq!(selected_rows(&app), (0, 3));
    app.execute_editor_command(EditorCommand::ExtendLineAbove)
        .unwrap();
    assert_eq!(selected_rows(&app), (0, 3));
    let mut app = App::new(Config::default(), None).unwrap();
    press(&mut app, 'X');
    assert_eq!(app.active().selection.primary(), Range::point(0));
}

#[test]
fn open_lines_preserve_exact_indentation_and_undo_the_insert_session() {
    for (source, prefix) in [
        ("  αβ", "  "),
        ("\t  text", "\t  "),
        (" \t", " \t"),
        ("", ""),
    ] {
        for above in [false, true] {
            let mut app = App::new(Config::default(), None).unwrap();
            app.config.editor.smart_newline = false;
            seed(&mut app, source);
            press(&mut app, if above { 'O' } else { 'o' });
            assert_eq!(
                cursor(&app),
                Position::new(usize::from(!above), prefix.chars().count())
            );
            press(&mut app, 'z');
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            let expected = if above {
                format!("{prefix}z\n{source}")
            } else {
                format!("{source}\n{prefix}z")
            };
            assert_eq!(app.active_buffer().text().to_string(), expected);
            press(&mut app, 'u');
            assert_eq!(app.active_buffer().text().to_string(), source);
            press(&mut app, 'U');
            assert_eq!(app.active_buffer().text().to_string(), expected);
        }
    }
}

#[test]
fn open_lines_preserve_crlf_and_deduplicate_selected_rows() {
    for above in [false, true] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "  αβ\r\n\tγ\r\n");
        app.active_mut().replace_selection(Selection::new(
            vec![Range::point(2), Range::point(3), Range::point(7)],
            0,
        ));
        press(&mut app, if above { 'O' } else { 'o' });
        assert_eq!(app.active().selection.ranges().len(), 2);
        press(&mut app, 'z');
        assert_eq!(
            app.active_buffer().text().to_string(),
            if above {
                "  z\r\n  αβ\r\n\tz\r\n\tγ\r\n"
            } else {
                "  αβ\r\n  z\r\n\tγ\r\n\tz\r\n"
            }
        );
    }
}

#[test]
fn auto_close_is_opt_in_and_pairs_typed_characters_only() {
    let mut app = App::new(Config::default(), None).unwrap();
    press(&mut app, 'i');
    press(&mut app, '(');
    assert_eq!(app.active_buffer().text().to_string(), "(");
    app.config.editor.auto_close = true;
    for (opener, closer) in [('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"')] {
        let mut app = App::new(app.config.clone(), None).unwrap();
        press(&mut app, 'i');
        press(&mut app, opener);
        assert_eq!(
            app.active_buffer().text().to_string(),
            format!("{opener}{closer}")
        );
        assert_eq!(cursor(&app).col, 1);
        key(&mut app, KeyCode::Backspace, Modifiers::NONE);
        assert_eq!(app.active_buffer().text().to_string(), "");
        press(&mut app, opener);
        press(&mut app, closer);
        assert_eq!(cursor(&app).col, 2);
        assert_eq!(
            app.active_buffer().text().to_string(),
            format!("{opener}{closer}")
        );
        app.handle_input(InputEvent::Text("([".to_owned())).unwrap();
        assert_eq!(
            app.active_buffer().text().to_string(),
            format!("{opener}{closer}([")
        );
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        press(&mut app, 'u');
        assert_eq!(app.active_buffer().text().to_string(), "");
    }
}

#[test]
fn auto_close_respects_quote_boundaries_escapes_and_replace_mode() {
    let mut config = Config::default();
    config.editor.auto_close = true;
    for (source, typed, expected) in [
        ("can", '\'', "can'"),
        ("\\", '"', "\\\""),
        ("\\\\", '"', "\\\\\"\""),
        ("界", '\'', "界'"),
    ] {
        let mut app = App::new(config.clone(), None).unwrap();
        seed(&mut app, source);
        press(&mut app, 'A');
        press(&mut app, typed);
        assert_eq!(app.active_buffer().text().to_string(), expected);
    }
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc");
    press(&mut app, 'i');
    press(&mut app, '(');
    assert_eq!(app.active_buffer().text().to_string(), "(abc");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    set_cursor(&mut app, 0, 0);
    press(&mut app, 'R');
    press(&mut app, '[');
    assert_eq!(app.active_buffer().text().to_string(), "[abc");
}

#[test]
fn auto_close_maps_mixed_multi_caret_edits_and_nesting() {
    let mut config = Config::default();
    config.editor.auto_close = true;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "α\n \n");
    app.active_mut().replace_selection(Selection::new(
        vec![Range::point(0), Range::point(3), Range::point(4)],
        1,
    ));
    press(&mut app, 'i');
    press(&mut app, '(');
    assert_eq!(app.active_buffer().text().to_string(), "(α\n ()\n()");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(1), Range::point(5), Range::point(8)]
    );
    press(&mut app, ')');
    assert_eq!(app.active_buffer().text().to_string(), "()α\n ()\n()");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(2), Range::point(7), Range::point(10)]
    );
    app.active_mut().replace_selection(Selection::point(1));
    press(&mut app, '[');
    press(&mut app, '{');
    assert!(app.active_buffer().text().to_string().starts_with("([{}])"));
}

#[test]
fn auto_close_backspace_handles_backslashes_and_overlapping_pairs() {
    let mut config = Config::default();
    config.editor.auto_close = true;
    let mut app = App::new(config.clone(), None).unwrap();
    seed(&mut app, "\\");
    press(&mut app, 'A');
    press(&mut app, '(');
    assert_eq!(app.active_buffer().text().to_string(), "\\()");
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(app.active_buffer().text().to_string(), "\\");
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "\"\"\"");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::point(1), Range::point(2)], 1));
    press(&mut app, 'i');
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(app.active_buffer().text().to_string(), "");
    assert_eq!(app.active().selection.ranges(), &[Range::point(0)]);
}

#[test]
fn extend_line_counts_first_snap_on_empty_and_single_character_rows() {
    for row in ["x", ""] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, &format!("first\nsecond\n{row}\nlast"));
        set_cursor(&mut app, 2, 0);
        press(&mut app, 'X');
        assert_eq!(selected_rows(&app), (2, 2));
        press(&mut app, 'X');
        assert_eq!(selected_rows(&app), (1, 2));
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        set_cursor(&mut app, 2, 0);
        press(&mut app, '2');
        press(&mut app, 'X');
        assert_eq!(selected_rows(&app), (1, 2));
    }
}

/// Enters Insert mode with `entry` on `b` in `  abcd`, types `typed`, and
/// leaves with Escape, returning the text and the character under the caret.
fn escape_after(entry: &str, typed: &str) -> (String, Option<char>) {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "  abcd\n");
    app.replace_active_selection(Selection::point(3));
    type_keys(&mut app, entry);
    if !typed.is_empty() {
        app.handle_input(InputEvent::Text(typed.to_owned()))
            .unwrap();
    }
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    let head = app.active().selection.primary().head;
    let text = text(&app);
    let under = text.chars().nth(head);
    (text, under)
}

#[test]
fn escape_after_append_rests_on_the_last_inserted_character_like_helix() {
    // `i` leaves the caret on the character the text went in front of, as
    // Helix does; every append form rests on the last inserted character,
    // in mid-line as at the line end.
    for (entry, text, under) in [
        ("i", "  aXYbcd\n", 'b'),
        ("I", "XY  abcd\n", ' '),
        ("c", "  aXYcd\n", 'c'),
        ("a", "  abXYcd\n", 'Y'),
        ("A", "  abcdXY\n", 'Y'),
        ("o", "  abcd\n  XY\n", 'Y'),
        ("O", "  XY\n  abcd\n", 'Y'),
    ] {
        assert_eq!(
            escape_after(entry, "XY"),
            (text.to_owned(), Some(under)),
            "{entry}"
        );
    }
}

#[test]
fn escape_straight_after_append_returns_to_the_original_character() {
    assert_eq!(escape_after("a", ""), ("  abcd\n".to_owned(), Some('b')));
    assert_eq!(escape_after("i", ""), ("  abcd\n".to_owned(), Some('b')));
}

#[test]
fn escape_after_append_steps_back_over_a_whole_grapheme_and_not_across_rows() {
    let flag = "\u{1F1F5}\u{1F1F1}";
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "ab\n");
    app.replace_active_selection(Selection::point(0));
    press(&mut app, 'a');
    app.handle_input(InputEvent::Text(flag.to_owned())).unwrap();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), format!("a{flag}b\n"));
    assert_eq!(
        app.active().selection.primary().head,
        1,
        "on the flag's start"
    );

    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "ab\n");
    app.replace_active_selection(Selection::point(0));
    press(&mut app, 'a');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "a\nb\n");
    assert_eq!(
        app.active().selection.primary().head,
        2,
        "an append ending at a row start stays on that row"
    );
}

#[test]
fn escape_after_append_steps_back_at_every_caret() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "ab\ncd\n");
    app.replace_active_selection(Selection::new(vec![Range::point(0), Range::point(3)], 0));
    press(&mut app, 'a');
    press(&mut app, 'X');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "aXb\ncXd\n");
    let heads: Vec<_> = app
        .active()
        .selection
        .ranges()
        .iter()
        .map(|range| range.head)
        .collect();
    assert_eq!(heads, vec![1, 5]);
}

#[test]
fn an_append_session_left_without_escape_does_not_reach_a_later_insert() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcd\n");
    app.replace_active_selection(Selection::point(1));
    press(&mut app, 'a');
    // Some workflows leave Insert mode by assigning the mode directly, and
    // others enter it the same way. Neither path is Escape or `a`.
    app.mode = Mode::Normal;
    press(&mut app, 'h');
    app.mode = Mode::Insert;
    press(&mut app, 'X');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "aXbcd\n");
    assert_eq!(app.active().selection.primary().head, 2, "still on `b`");
}

#[test]
fn a_caret_move_after_append_keeps_escape_where_the_caret_was_put() {
    // Typing an existing auto-closer keeps the append record even though
    // stepping over it leaves the buffer revision unchanged.
    let mut config = Config::default();
    config.editor.auto_close = true;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "f x");
    app.replace_active_selection(Selection::point(0));
    press(&mut app, 'a');
    press(&mut app, '(');
    let revision = app.buffers[app.active().buffer].revision();
    press(&mut app, ')');
    assert_eq!(app.buffers[app.active().buffer].revision(), revision);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "f() x");
    assert_eq!(app.active().selection.primary().head, 2, "on `)`");

    // Left after `a` puts the caret on `b`; Escape leaves it there, as it
    // would after `i`, rather than stepping back again onto `a`.
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcd\n");
    app.replace_active_selection(Selection::point(1));
    press(&mut app, 'a');
    key(&mut app, KeyCode::Left, Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.active().selection.primary().head, 1, "on `b`");

    // Typing after the move inserts in front of `b` and rests on it, as
    // after `i`.
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcd\n");
    app.replace_active_selection(Selection::point(1));
    press(&mut app, 'a');
    key(&mut app, KeyCode::Left, Modifiers::NONE);
    press(&mut app, 'X');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "aXbcd\n");
    assert_eq!(app.active().selection.primary().head, 2, "on `b`");

    // Edits keep the record current: typing, deleting, and typing again
    // still rest on the last character typed.
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcd\n");
    app.replace_active_selection(Selection::point(1));
    press(&mut app, 'a');
    type_keys(&mut app, "XY");
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    press(&mut app, 'Z');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "abXZcd\n");
    assert_eq!(app.active().selection.primary().head, 3, "on `Z`");
}

#[test]
fn mode_properties_control_motion_without_changing_the_editing_role() {
    for (policy, expected) in [("move", (4, 4)), ("select", (0, 3)), ("extend", (0, 3))] {
        let config: Config = serde_yaml::from_str(&format!(
            "editor: {{scratch_markdown: false}}\nkey-tables:\n  text-normal:\n    motions: {policy}\n"
        ))
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, "one two three");
        press(&mut app, 'w');
        assert_eq!(selected(&app), expected, "{policy}");
        assert_eq!(app.mode, Mode::Normal);
        press(&mut app, 'l');
        assert_eq!(
            selected(&app),
            if policy == "extend" {
                (0, 4)
            } else {
                (expected.1 + 1, expected.1 + 1)
            },
            "{policy}"
        );
    }
}

#[test]
fn mode_properties_explicit_motion_wins_over_live_shorthand() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false, selecting_motions: false}\nkey-tables: {text-normal: {motions: extend}}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc def");
    press(&mut app, 'l');
    assert_eq!(selected(&app), (0, 1));
    app.config.editor.selecting_motions = true;
    press(&mut app, 'l');
    assert_eq!(selected(&app), (0, 2));
}

#[test]
fn mode_properties_custom_mode_inherits_motions_and_step_extend_overrides_them() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables:\n  child:\n    inherits: parent\n    bind:\n      F2: {action: move-right, extend: false}\n  parent: {inherits: text-normal, motions: extend}\nbuffer-types: {text: child}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc def");
    press(&mut app, 'l');
    assert_eq!(selected(&app), (0, 1));
    key(&mut app, KeyCode::Function(2), Modifiers::NONE);
    assert_eq!(selected(&app), (2, 2));
}

fn property_input_app(policy: &str) -> App {
    let config: Config = serde_yaml::from_str(&format!(
        "editor: {{scratch_markdown: false}}\nkey-tables:\n  text-normal:\n    unbound-keys: {policy}\n"
    ))
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc");
    app
}

#[test]
fn mode_properties_choose_literal_input_and_overwrite_independently_of_role() {
    for (policy, expected) in [
        ("pass-to-buffer", "Xabc"),
        ("overwrite", "Xbc"),
        ("report", "abc"),
    ] {
        let mut app = property_input_app(policy);
        app.handle_input(InputEvent::Text("X".into())).unwrap();
        assert_eq!(text(&app), expected, "{policy}");
        assert_eq!(app.mode, Mode::Normal);
    }
}

#[test]
fn mode_properties_reload_retires_overwrite_inverses_and_closes_undo_groups() {
    let mut app = property_input_app("overwrite");
    app.handle_input(InputEvent::Text("X".into())).unwrap();
    assert!(app.replace_session.is_some());
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {unbound-keys: pass-to-buffer}}\n")
            .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
    assert!(app.replace_session.is_none());
    app.handle_input(InputEvent::Text("Y".into())).unwrap();
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {unbound-keys: overwrite}}\n").unwrap();
    app.set_keymap(
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
            .keymap,
    );
    assert!(app.replace_session.is_none());
    app.undo();
    assert_eq!(
        text(&app),
        "Xbc",
        "pass-through edit is a separate undo group"
    );
    app.undo();
    assert_eq!(text(&app), "abc");
}

#[test]
fn mode_properties_overwrite_focus_preserves_its_source_role() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables:\n  text-insert: {unbound-keys: overwrite}\n  text-replace: {unbound-keys: pass-to-buffer}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc");
    app.execute_command("vsplit").unwrap();
    app.enter_named_binding_mode("insert");
    let previous = app.active_pane;
    app.next_window_from_terminal_insert();
    assert_ne!(app.active_pane, previous);
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.overwrites_text_input());
    app.handle_input(InputEvent::Text("X".into())).unwrap();
    assert_eq!(text(&app), "Xbc");
}

#[test]
fn mode_properties_shorthand_preserves_word_and_find_behavior_for_every_preset_select_mode() {
    use crate::command::{CommandExecutionContext, CommandInvocation, EditorCommand};
    use crate::keymap::mode_graph::Motions;
    let names = crate::keymap::default_keymap()
        .mode_graph()
        .unwrap()
        .modes()
        .filter(|(_, mode)| mode.authored().motions == Some(Motions::Select))
        .map(|(_, mode)| mode.name().to_owned())
        .collect::<Vec<_>>();
    assert!(names.iter().any(|name| name == "help-normal"));
    assert!(!names.iter().any(|name| name == "terminal-normal"));
    // Exercise each preset property table over the same text. View-specific
    // command admission is covered independently by the descriptor inventory.
    for enabled in [false, true] {
        let mut config = Config::default();
        config.editor.scratch_markdown = false;
        config.editor.selecting_motions = enabled;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, "one two three");
        for name in &names {
            let id = app.keymap.mode_graph().unwrap().id(name).unwrap();
            app.remember_binding_mode(id);
            app.active_mut().replace_selection(Selection::point(0));
            app.execute_editor_command(EditorCommand::MoveWordForward)
                .unwrap();
            assert_eq!(
                selected(&app),
                if enabled { (0, 3) } else { (4, 4) },
                "{name}, shorthand={enabled}"
            );
            app.active_mut().replace_selection(Selection::point(0));
            let invocation = CommandInvocation::editor(
                EditorCommand::FindNextChar,
                CommandExecutionContext::default().with_character('t'),
            )
            .unwrap();
            app.execute(invocation).unwrap();
            assert_eq!(
                selected(&app),
                if enabled { (0, 4) } else { (4, 4) },
                "{name}, shorthand={enabled}"
            );
        }
    }
}

#[test]
fn mode_properties_conflict_only_with_authored_shorthand_and_preserve_user_modes() {
    for (source, expected) in [
        ("key-tables: {text-normal: {motions: move}}\n", 0),
        (
            "editor: {selecting_motions: true}\nkey-tables: {text-normal: {motions: move}, help-normal: {motions: extend}}\n",
            1,
        ),
        (
            "editor: {selecting_motions: false}\nkey-tables: {custom: {motions: select}}\n",
            0,
        ),
    ] {
        let config: Config = serde_yaml::from_str(source).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors.len(), expected, "{:?}", compiled.errors);
        if expected == 1 {
            assert!(compiled.errors[0].contains("key-tables.text-normal.motions"));
            assert!(compiled.errors[0].contains("key-tables.help-normal.motions"));
            assert!(compiled.errors[0].contains("editor.selecting_motions"));
        }
        if let Some(id) = compiled.keymap.mode_graph().unwrap().id("custom") {
            assert_eq!(
                compiled.keymap.mode_graph().unwrap().motions(id),
                crate::keymap::mode_graph::Motions::Select
            );
        }
    }
}

#[test]
fn mode_properties_same_input_mode_reentry_preserves_append_and_undo() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables: {text-insert: {bind: {F6: {action: mode-enter, arg: insert}}}}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc");
    press(&mut app, 'a');
    press(&mut app, 'X');
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    press(&mut app, 'Y');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "aXYbc");
    assert_eq!(app.active().selection.primary().head, 2);
    app.undo();
    assert_eq!(text(&app), "abc");
}

#[test]
fn mode_properties_read_only_input_policy_still_dispatches_bindings() {
    let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables: {help-normal: {unbound-keys: pass-to-buffer, bind: {F6: move-right}}}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    app.execute_command("help").unwrap();
    let before = app.active().selection.primary().head;
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    assert_eq!(app.active().selection.primary().head, before + 1);
    let original = text(&app);
    app.handle_input(InputEvent::Text("X".into())).unwrap();
    assert_eq!(text(&app), original);
}

#[test]
fn mode_properties_graphless_maps_keep_legacy_input_sessions() {
    let mut config = Config::default();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abc");
    app.set_keymap(std::sync::Arc::new(
        crate::keymap::Keymap::new(Vec::new()).unwrap(),
    ));
    assert!(app.enter_mode_preserving_selection(Mode::Replace));
    assert!(app.replace_session.is_some());
    app.handle_input(InputEvent::Text("X".into())).unwrap();
    assert_eq!(text(&app), "Xbc");
    app.enter_normal_mode();
    app.undo();
    assert_eq!(text(&app), "abc");
    app.active_mut().replace_selection(Selection::point(0));
    app.execute_editor_command(crate::command::EditorCommand::AppendAfter)
        .unwrap();
    app.handle_input(InputEvent::Text("Y".into())).unwrap();
    app.enter_normal_mode();
    assert_eq!(text(&app), "aYbc");
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn linewise_projection_keeps_half_open_end_exclusive_and_unions_edit_spans() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "aaa\nbbb\nccc\n");
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 4)).with_mode_linewise());
    app.active_mut()
        .mark_selection_semantics(SelectionSemantics::HalfOpen);
    assert_eq!(app.operative_spans(), vec![(0, 3)]);
    app.cut_selection(true, false);
    assert_eq!(text(&app), "\nbbb\nccc\n");

    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "aaa\nbbb\nccc\n");
    app.active_mut().replace_selection(
        Selection::new(vec![Range::new(0, 4), Range::new(6, 8)], 1).with_mode_linewise(),
    );
    app.active_mut()
        .mark_selection_semantics(SelectionSemantics::Runyte);
    assert_eq!(app.operative_spans(), vec![(0, 7), (4, 11)]);
    app.replace_with_char('X');
    assert_eq!(text(&app), "XXX\nXXX\nXXX\n");
    app.undo();
    assert_eq!(text(&app), "aaa\nbbb\nccc\n");
    app.cut_selection(true, false);
    assert_eq!(text(&app), "\n");
}

#[test]
fn linewise_raw_caret_projects_plugin_search_filter_and_preview_content() {
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {selection-extent: linewise}}\n").unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "first word\nsecond\n");
    app.active_mut()
        .replace_selection(Selection::point(2).with_mode_linewise());
    let spans = app.plugin_selection_spans(app.active_pane);
    assert_eq!((spans[0].from, spans[0].to), (0, 10));
    let region = app.scoping_region().unwrap();
    assert_eq!(region_spans(app.active_buffer(), &region), vec![(0, 10)]);
    app.set_search_from_selection();
    assert_eq!(app.search.pattern, "first word");
    app.filter_selections(true, "word");
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.active().selection.primary(), Range::point(2));
    app.native_media = true;
    app.preview_document();
    assert_eq!(app.document_previews[&app.active_pane].text, "first word");
    assert!(app.document_previews[&app.active_pane].selection_only);
}

#[test]
fn explicit_line_points_preserve_dev_character_register_paste_variants() {
    use super::super::editing::Paste;
    for (source, point, before_after, replaced) in [
        ("a\nz\n", 0, ("Ra\nz\n", "aR\nz\n"), "R\nz\n"),
        ("\nz\n", 0, ("R\nz\n", "R\nz\n"), "Rz\n"),
        ("a\n", 2, ("a\nR", "a\nR"), "aR"),
    ] {
        for (paste, expected) in [
            (Paste::Before, before_after.0),
            (Paste::After, before_after.1),
            (Paste::AfterOrReplace, before_after.1),
            (Paste::BeforeOrReplace, before_after.0),
            (Paste::Replace, replaced),
        ] {
            let mut app = App::new(Config::default(), None).unwrap();
            seed(&mut app, source);
            app.active_mut().replace_selection(Selection::point(point));
            app.select_line_up();
            assert!(app.active().selection.is_linewise());
            app.paste_register(
                &Register {
                    text: "R".into(),
                    linewise: false,
                    directory: None,
                    block: None,
                    literal_returns: false,
                },
                paste,
                true,
            );
            assert_eq!(text(&app), expected, "{source:?} {paste:?}");
        }
    }
}

#[test]
fn explicit_empty_line_change_preserves_dev_separator_consumption() {
    for source in ["\nsecond\n", "\r\nsecond\r\n"] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, source);
        app.active_mut().replace_selection(Selection::point(0));
        for key in crate::keymap::KeySequence::parse("x c X Esc")
            .unwrap()
            .as_slice()
        {
            app.handle_key(*key).unwrap();
        }
        assert_eq!(
            text(&app),
            if source.starts_with("\r") {
                "Xsecond\r\n"
            } else {
                "Xsecond\n"
            }
        );
    }
}

#[test]
fn insert_exit_previous_is_inherited_overridable_and_grapheme_safe() {
    for (property, expected) in [("null", 1), ("false", 3), ("true", 1)] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  typing: {{insert-exit-previous: true}}\n  text-insert: {{insert-exit-previous: {property}}}\n"
        )).unwrap();
        let mut app = App::new(config, None).unwrap();
        assert!(app.key_configuration_errors().is_empty());
        seed(&mut app, "ab\ncd\n");
        app.replace_active_selection(Selection::new(vec![Range::point(1), Range::point(4)], 0));
        press(&mut app, 'i');
        app.handle_input(InputEvent::Text("🇵🇱".to_owned())).unwrap();
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        assert_eq!(text(&app), "a🇵🇱b\nc🇵🇱d\n");
        let heads: Vec<_> = app
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| range.head)
            .collect();
        assert_eq!(heads, vec![expected, expected + 5], "{property}");
    }
}

#[test]
fn insert_exit_previous_does_not_cross_rows_or_apply_to_replace() {
    for (initial, start, entry, expected) in [
        ("ab\n", 0, 'i', 0),
        ("ab\n\ncd", 3, 'i', 3),
        ("abc", 1, 'R', 1),
    ] {
        let config: Config = serde_yaml::from_str(
            "key-tables: {text-insert: {insert-exit-previous: true}, text-replace: {insert-exit-previous: true}}",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, initial);
        app.replace_active_selection(Selection::point(start));
        press(&mut app, entry);
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        assert_eq!(
            app.active().selection.primary().head,
            expected,
            "{initial:?} {entry}"
        );
    }
}

/// Presses `keys` in the default preset with `range` selected.
fn rewrite_selection(initial: &str, range: Range, keys: &str) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, initial);
    app.mode = Mode::Select;
    app.replace_active_selection(Selection::single(range));
    for character in keys.chars() {
        press(&mut app, character);
    }
    app
}

#[test]
fn rewriting_characters_keeps_them_selected() {
    for (initial, (anchor, head), keys, expected, selected) in [
        ("abcd\nefgh\n", (0, 1), "rx", "xxcd\nefgh\n", (0, 1)),
        ("abcd\nefgh\n", (2, 1), "rx", "axxd\nefgh\n", (2, 1)),
        ("abcd\nefgh\n", (2, 6), "rx", "abxx\nxxgh\n", (2, 6)),
        ("abcd\nefgh\n", (6, 2), "rx", "abxx\nxxgh\n", (6, 2)),
        ("abcd\nefgh\n", (0, 3), "rx", "xxxx\nefgh\n", (0, 3)),
        ("abcd\r\nefgh\r\n", (2, 7), "rx", "abxx\r\nxxgh\r\n", (2, 7)),
        ("ab\n\ncd\n", (1, 4), "rx", "ax\n\nxd\n", (1, 4)),
        ("ab\n\ncd\n", (1, 3), "rx", "ax\n\ncd\n", (1, 3)),
        ("abcd", (1, 2), "r世", "a世世d", (1, 2)),
        ("abcd", (1, 2), "rx~", "aXXd", (1, 2)),
        ("abcd\nefgh\n", (0, 1), "~", "ABcd\nefgh\n", (0, 1)),
        ("abcd\nefgh\n", (6, 2), "~", "abCD\nEFgh\n", (6, 2)),
        // A last character that becomes several stays covered.
        ("straße", (3, 4), "~", "strASSe", (3, 5)),
        ("straße", (4, 3), "~", "strASSe", (5, 3)),
        ("ßab", (0, 1), "~", "SSAb", (0, 2)),
        ("xİy", (0, 1), "~", "Xi\u{307}y", (0, 1)),
        ("ae\u{301}b", (0, 1), "~", "AE\u{301}b", (0, 1)),
        ("ae\u{301}b", (0, 1), "rx", "xxxb", (0, 2)),
    ] {
        let mut app = rewrite_selection(initial, Range::new(anchor, head), keys);
        assert_eq!(text(&app), expected, "{initial:?} {keys}");
        assert_eq!(app.mode, Mode::Normal);
        let range = Range::new(selected.0, selected.1);
        assert_eq!(
            app.active().selection.primary(),
            range,
            "{initial:?} {anchor}..{head} {keys}"
        );
        for _ in 0..keys.matches(['r', '~']).count() {
            press(&mut app, 'u');
        }
        assert_eq!(text(&app), initial, "undo {initial:?} {keys}");
        assert_eq!(
            app.active().selection.primary(),
            Range::new(anchor, head),
            "undo {initial:?} {anchor}..{head} {keys}"
        );
        press(&mut app, 'U');
        for _ in 1..keys.matches(['r', '~']).count() {
            press(&mut app, 'U');
        }
        assert_eq!(text(&app), expected, "redo {initial:?} {keys}");
        assert_eq!(
            app.active().selection.primary(),
            range,
            "redo {initial:?} {anchor}..{head} {keys}"
        );
    }
}

#[test]
fn rewriting_characters_keeps_half_open_ranges_and_carets() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "straße");
    app.replace_active_selection(Selection::single(Range::new(3, 5)));
    app.active_mut()
        .mark_selection_semantics(SelectionSemantics::HalfOpen);
    app.toggle_case();
    assert_eq!(text(&app), "strASSe");
    assert_eq!(app.active().selection.primary(), Range::new(3, 6));

    let app = rewrite_selection("straße", Range::point(4), "~");
    assert_eq!(text(&app), "straSSe");
    assert_eq!(app.active().selection.primary(), Range::point(4));
}

#[test]
fn rewriting_characters_changes_the_same_text_as_one_change_per_span() {
    let source = "ab ßİ ΣΑΣ\r\n\r\ne\u{301}fg ŉǰ 👩\u{200d}💻\r\nlast";
    let length = source.chars().count();
    let mut state = 236usize;
    let mut next = |bound: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) % bound
    };
    for round in 0..400 {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, source);
        let buffer = app.active_buffer();
        let ranges = (0..1 + next(3))
            .map(|_| {
                let mut end = || buffer.clamp_offset(next(length), false);
                Range::new(end(), end())
            })
            .collect();
        let mut selection = Selection::new(ranges, 0);
        if next(3) == 0 {
            selection = selection.with_mode_linewise();
        }
        app.replace_active_selection(selection);
        let buffer = app.active_buffer();
        // Overlapping spans keep only the first, as Transaction::new does.
        let whole = |convert: &dyn Fn(char) -> String| {
            let changes = app
                .operative_edit_spans()
                .into_iter()
                .filter(|(from, to)| from < to)
                .map(|(from, to)| {
                    let text = buffer
                        .slice(from, to)
                        .chars()
                        .map(convert)
                        .collect::<String>();
                    Change::new(from, to, text)
                })
                .collect();
            let mut text = buffer.text().clone();
            text.apply(&Transaction::new(changes));
            text.to_string()
        };
        // Every return in the source ends a row.
        let replaced = whole(&|ch| match ch {
            '\r' | '\n' => ch.to_string(),
            _ => "x".to_owned(),
        });
        let upper = whole(&|ch| ch.to_uppercase().collect());
        let lower = whole(&|ch| ch.to_lowercase().collect());
        let toggled = whole(&|ch| {
            if ch.is_lowercase() {
                ch.to_uppercase().collect()
            } else {
                ch.to_lowercase().collect()
            }
        });
        let original = app.active().selection.clone();
        let undo_steps = app.active_buffer().history_len();
        for (index, expected) in [replaced, upper, lower, toggled].into_iter().enumerate() {
            app.replace_active_selection(original.clone());
            match index {
                0 => app.replace_with_char('x'),
                1 => app.change_case(Some(true)),
                2 => app.change_case(Some(false)),
                _ => app.toggle_case(),
            }
            assert_eq!(text(&app), expected, "round {round}: {original:?}");
            // A linewise caret on an empty row has nothing to rewrite.
            let edited = app.active_buffer().history_len() - undo_steps;
            assert!(edited <= 1, "round {round}: {original:?}");
            if edited == 1 {
                app.undo();
            }
            assert_eq!(text(&app), source, "round {round}: {original:?}");
        }
    }
}

#[test]
fn rewriting_characters_keeps_other_panes_and_jumps_in_place() {
    let mut app = rewrite_selection("abcdefgh\nijkl\n", Range::new(1, 6), "");
    let first = app.active_pane;
    app.split_window(Axis::Horizontal).unwrap();
    let second = app.active_pane;
    assert_ne!(first, second);
    app.panes.get_mut(&second).unwrap().selection = Selection::single(Range::new(3, 4));
    app.active_pane = first;
    app.push_jump();
    let jumps = format!("{:?}", app.active().jumps);
    app.replace_with_char('x');
    assert_eq!(text(&app), "axxxxxxh\nijkl\n");
    assert_eq!(app.panes[&first].selection.primary(), Range::new(1, 6));
    assert_eq!(app.panes[&second].selection.primary(), Range::new(3, 4));
    assert_eq!(format!("{:?}", app.active().jumps), jumps);
    app.undo();
    assert_eq!(app.panes[&first].selection.primary(), Range::new(1, 6));
    assert_eq!(app.panes[&second].selection.primary(), Range::new(3, 4));
}

#[test]
fn row_spans_grow_to_the_edges_join_and_drop_those_that_cannot() {
    let rows = |rows: &[usize]| rows.iter().map(|&row| (row, row)).collect::<Vec<_>>();
    let grow = |carets: &[usize], primary, above, below| {
        super::super::movement::grow_row_spans(rows(carets), primary, above, below, 4)
    };
    assert_eq!(grow(&[1], 0, 0, 0), Some((vec![(1, 1)], 0)));
    assert_eq!(grow(&[1], 0, 0, 2), Some((vec![(1, 3)], 0)));
    assert_eq!(grow(&[1], 0, 0, usize::MAX), Some((vec![(1, 4)], 0)));
    assert_eq!(grow(&[2], 0, usize::MAX, 0), Some((vec![(0, 2)], 0)));
    assert_eq!(grow(&[4], 0, 0, 1), None);
    assert_eq!(grow(&[0], 0, 1, 0), None);
    assert_eq!(grow(&[4], 0, 0, 0), Some((vec![(4, 4)], 0)));
    // A row past the last one is kept, and cannot grow.
    assert_eq!(grow(&[5], 0, 0, 0), Some((vec![(5, 5)], 0)));
    assert_eq!(grow(&[5], 0, 0, 1), None);
    // Shared rows join; rows that only touch do not.
    assert_eq!(grow(&[0, 1, 4], 1, 0, 1), Some((vec![(0, 2)], 0)));
    assert_eq!(grow(&[0, 2], 1, 0, 1), Some((vec![(0, 1), (2, 3)], 1)));
    // A dropped primary passes to the span before it, or to the first.
    assert_eq!(grow(&[0, 2, 4], 2, 0, 1), Some((vec![(0, 1), (2, 3)], 1)));
    assert_eq!(grow(&[0, 2, 4], 0, 1, 0), Some((vec![(1, 2), (3, 4)], 0)));
}

/// Vim's results, with nothing to undo in the text as it was opened. A count
/// past the first or last change still goes to the change, and an undo or redo
/// of nothing leaves the cursor, whatever was undone before.
#[test]
fn vim_preset_undo_past_the_last_change_goes_to_it_and_undoing_nothing_stays() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("undo.txt");
    fs::write(&path, "one two\nabc def\nxyz uvw\nlast row\n").unwrap();
    let restored = "one two\nabc def\nxyz uvw\nlast row\n";
    let deleted = "one two\nxyz uvw\nlast row\n";
    for (keys, expected, caret) in [
        ("d d u G 5 Ctrl-r", deleted, 8),
        (
            "y y p u G 5 Ctrl-r",
            "one two\nabc def\nabc def\nxyz uvw\nlast row\n",
            8,
        ),
        ("d d G 9 9 u", restored, 8),
        ("d d j d d G 9 9 u", restored, 8),
        ("x G 2 u", restored, 8),
        ("x j x G 9 u", restored, 8),
        // Replayed.
        ("q a 5 Ctrl-r q d d u G @ a", deleted, 8),
        ("q a 9 u q d d G @ a", restored, 8),
        // Nothing to undo or redo.
        ("G u", restored, 24),
        ("d d u G u", restored, 24),
        ("d d u G 9 9 u", restored, 24),
        ("d d G u G u", restored, 24),
        ("d d G Ctrl-r", deleted, 16),
        ("d d G 5 Ctrl-r", deleted, 16),
        ("d d u Ctrl-r G Ctrl-r", deleted, 16),
        // After an undo or redo that does not move the cursor.
        ("d d F5 G u", restored, 24),
        ("d d F5 G 9 u", restored, 24),
        ("d d u F6 G 2 Ctrl-r", deleted, 16),
    ] {
        let mut config: Config = serde_yaml::from_str(
            "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {F5: undo, F6: redo}}}",
        )
        .unwrap();
        config.editor.soft_wrap = false;
        let mut app = App::new(config, Some(path.clone())).unwrap();
        app.replace_active_selection(Selection::point(8));
        for stroke in crate::keymap::KeySequence::parse(keys).unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*stroke)).unwrap();
            while app.macro_replay.is_some() {
                app.advance_macro_replay().unwrap();
            }
        }
        assert_eq!(
            (text(&app).as_str(), app.active().head()),
            (expected, caret),
            "{keys}"
        );
    }
}

/// The undo and redo steps of one binding are one undo to
/// `move-to-undone-change`, as the repetitions of a count are.
#[test]
fn undoing_nothing_keeps_the_change_an_earlier_step_of_the_binding_undid() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("undo.txt");
    let restored = "one two\nabc def\nxyz uvw\nlast row\n";
    let deleted = "one two\nxyz uvw\nlast row\n";
    fs::write(&path, restored).unwrap();
    for (keys, expected, caret) in [
        // One change, then two.
        ("d d G F8", restored, 8),
        ("d d u G F9", deleted, 8),
        ("d d j d d G F8", restored, 8),
        ("x x u u G F9", "one two\nc def\nxyz uvw\nlast row\n", 8),
        // Nothing to undo or redo, whatever an earlier binding undid.
        ("G F8", restored, 24),
        ("d d F5 G F8", restored, 24),
        ("d d G F9", deleted, 16),
        ("d d u F6 G F9", deleted, 16),
        // A move between the steps uses up what was undone before it.
        ("d d G F11", restored, 8),
        // Steps of the mode's completion program belong to the binding.
        ("d d G F10 F5", restored, 8),
        // Replayed.
        ("q a F8 q d d G @ a", restored, 8),
        // A count is one undo, typed or replayed, and the move has its own key.
        ("d d G 9 F5 F7", restored, 8),
        ("q a 9 F5 F7 q d d G @ a", restored, 8),
        // Two bindings are two undos.
        ("d d G F5 F7", restored, 8),
        ("d d G F5 F5 F7", restored, 24),
    ] {
        let mut config: Config = serde_yaml::from_str(
            r#"
key-tables:
  vim-normal:
    bind:
      F5: undo
      F6: redo
      F7: move-to-undone-change
      F8: [undo, undo, move-to-undone-change]
      F9: [redo, redo, move-to-undone-change]
      F10: {action: mode-enter, arg: undoing}
      F11: [undo, move-to-undone-change, undo, move-to-undone-change]
  undoing:
    after-each: [undo, move-to-undone-change, {action: mode-enter, arg: normal}]
    bind:
      F5: undo
keys:
  preset: vim
"#,
        )
        .unwrap();
        config.editor.soft_wrap = false;
        let mut app = App::new(config, Some(path.clone())).unwrap();
        assert!(
            app.key_configuration_errors().is_empty(),
            "{:?}",
            app.key_configuration_errors()
        );
        app.replace_active_selection(Selection::point(8));
        for stroke in crate::keymap::KeySequence::parse(keys).unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*stroke)).unwrap();
            while app.macro_replay.is_some() {
                app.advance_macro_replay().unwrap();
            }
        }
        assert_eq!(
            (text(&app).as_str(), app.active().head()),
            (expected, caret),
            "{keys}"
        );
    }
}
