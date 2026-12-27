// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn tab_and_shift_tab_insert_opposite_styles_at_each_carets_tab_stop() {
    for (style, tab_result, other_result) in [
        (
            crate::config::IndentStyle::Spaces,
            "a   \nab  ",
            "a\t\nab\t",
        ),
        (crate::config::IndentStyle::Tabs, "a\t\nab\t", "a   \nab  "),
    ] {
        for (code, modifiers, expected) in [
            (KeyCode::Tab, Modifiers::NONE, tab_result),
            (KeyCode::BackTab, Modifiers::SHIFT, other_result),
        ] {
            let mut config = Config::default();
            config.editor.indent = style;
            let mut app = App::new(config, None).unwrap();
            seed(&mut app, "a\nab");
            app.mode = Mode::Insert;
            app.replace_active_selection(Selection::new(vec![Range::point(1), Range::point(4)], 0));

            key(&mut app, code, modifiers);
            assert_eq!(text(&app), expected, "{style:?} {code:?}");
        }
    }
}

#[test]
fn replace_mode_tab_and_shift_tab_follow_style_and_restore_overwrites() {
    for (style, code, modifiers, expected, restore_steps) in [
        (
            crate::config::IndentStyle::Spaces,
            KeyCode::Tab,
            Modifiers::NONE,
            "a   \nab  ef",
            3,
        ),
        (
            crate::config::IndentStyle::Spaces,
            KeyCode::BackTab,
            Modifiers::SHIFT,
            "a\tcd\nab\tdef",
            1,
        ),
        (
            crate::config::IndentStyle::Tabs,
            KeyCode::Tab,
            Modifiers::NONE,
            "a\tcd\nab\tdef",
            1,
        ),
        (
            crate::config::IndentStyle::Tabs,
            KeyCode::BackTab,
            Modifiers::SHIFT,
            "a   \nab  ef",
            3,
        ),
    ] {
        let mut config = Config::default();
        config.editor.indent = style;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, "abcd\nabcdef");
        app.replace_active_selection(Selection::new(vec![Range::point(1), Range::point(7)], 0));
        press(&mut app, 'R');

        key(&mut app, code, modifiers);
        assert_eq!(text(&app), expected, "{style:?} {code:?}");
        for _ in 0..restore_steps {
            key(&mut app, KeyCode::Backspace, Modifiers::NONE);
        }
        assert_eq!(
            text(&app),
            "abcd\nabcdef",
            "the overwrite trail restores each caret"
        );
    }
}

#[test]
fn replace_tab_keeps_remaining_spaces_with_caret_identity_after_nearby_carets_merge() {
    for (style, code, modifiers) in [
        (
            crate::config::IndentStyle::Spaces,
            KeyCode::Tab,
            Modifiers::NONE,
        ),
        (
            crate::config::IndentStyle::Tabs,
            KeyCode::BackTab,
            Modifiers::SHIFT,
        ),
    ] {
        let mut config = Config::default();
        config.editor.indent = style;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, "界abcdef\nabcdefgh");
        app.replace_active_selection(Selection::new(
            vec![Range::point(0), Range::point(1), Range::point(8)],
            0,
        ));
        press(&mut app, 'R');

        key(&mut app, code, modifiers);

        assert_eq!(app.active_buffer().line_string(1), "    efgh", "{style:?}");
        for _ in 0..4 {
            key(&mut app, KeyCode::Backspace, Modifiers::NONE);
        }
        assert_eq!(text(&app), "界abcdef\nabcdefgh");
    }
}

#[test]
fn indent_selected_lines_uses_configured_style_and_unindent_accepts_both() {
    for (style, expected) in [
        (crate::config::IndentStyle::Spaces, "    a\n    b"),
        (crate::config::IndentStyle::Tabs, "\ta\n\tb"),
    ] {
        let mut config = Config::default();
        config.editor.indent = style;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, "a\nb");
        press(&mut app, '%');
        press(&mut app, '>');
        assert_eq!(text(&app), expected);
        press(&mut app, '<');
        assert_eq!(text(&app), "a\nb");
    }
}

#[test]
fn shift_backspace_aliases_backspace_in_insert_and_replace_modes() {
    let mut insert = App::new(Config::default(), None).unwrap();
    seed(&mut insert, "ABC");
    insert.mode = Mode::Insert;
    set_cursor(&mut insert, 0, 3);

    key(&mut insert, KeyCode::Backspace, Modifiers::SHIFT);
    assert_eq!(text(&insert), "AB");

    let mut replace = App::new(Config::default(), None).unwrap();
    seed(&mut replace, "abc");
    press(&mut replace, 'R');
    replace
        .handle_input(InputEvent::Text("X".to_owned()))
        .unwrap();

    key(&mut replace, KeyCode::Backspace, Modifiers::SHIFT);
    assert_eq!(text(&replace), "abc");
    assert_eq!(replace.mode, Mode::Replace);
}

#[test]
fn replace_mode_overwrites_from_every_selection_head_and_restores_steps() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc\nxy");
    app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(2, 0), Range::new(4, 5)], 0);

    press(&mut app, 'R');
    assert_eq!(app.mode, Mode::Replace);
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(0), Range::point(5)]
    );

    app.handle_input(InputEvent::Text("λZ".to_owned())).unwrap();
    assert_eq!(text(&app), "λZc\nxλZ");

    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(text(&app), "λbc\nxλ");
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(text(&app), "abc\nxy");
    assert_eq!(app.mode, Mode::Replace);
}

#[test]
fn external_active_buffer_mutation_invalidates_the_replace_trail() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");

    press(&mut app, 'R');
    app.handle_input(InputEvent::Text("X".to_owned())).unwrap();
    assert_eq!(text(&app), "Xbc");
    assert_eq!(app.replace_session.as_ref().unwrap().steps.len(), 1);

    assert!(app.apply_to_buffer(
        app.active().buffer,
        &Transaction::new(vec![Change::new(0, 1, "Q")]),
    ));
    assert_eq!(text(&app), "Qbc");
    assert!(app.replace_session.is_none());

    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(text(&app), "Qbc");
    assert_eq!(app.mode, Mode::Replace);
}

#[test]
fn replace_word_restoration_uses_the_primary_carets_boundary() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "xxxxx-----yyyyyyyyyy");
    app.active_mut().selection = Selection::new(vec![Range::point(0), Range::point(10)], 1);

    press(&mut app, 'R');
    app.handle_input(InputEvent::Text("ab cd".to_owned()))
        .unwrap();
    key(&mut app, KeyCode::Backspace, Modifiers::ALT);

    assert_eq!(text(&app), "ab xx-----ab yyyyyyy");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(3), Range::point(13)]
    );
}

#[test]
fn replace_line_restoration_uses_the_primary_carets_line() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "xxxxx\nYYYYYYYYYY");
    app.active_mut().selection = Selection::new(vec![Range::point(0), Range::point(6)], 1);

    press(&mut app, 'R');
    app.handle_input(InputEvent::Text("AB".to_owned())).unwrap();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    app.handle_input(InputEvent::Text("CD".to_owned())).unwrap();
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);

    assert_eq!(text(&app), "AB\nxxx\nAB\nYYYYYYYY");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(3), Range::point(10)]
    );
}

/// Ctrl-k clears the rest of each caret's line without joining it to the next
/// one, and a caret already sitting at the line end has nothing to remove.
#[test]
fn delete_to_line_end_clears_each_carets_line_tail_without_joining_lines() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        "keep this
second line
third",
    );
    app.active_mut().selection = Selection::new(
        vec![Range::point(4), Range::point(10 + 6), Range::point(22 + 5)],
        0,
    );

    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('k'), Modifiers::CONTROL);

    assert_eq!(
        text(&app),
        "keep
second
third"
    );
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(4), Range::point(11), Range::point(17)],
        "each caret stays where the removed tail began"
    );
}

#[test]
fn no_op_pane_navigation_preserves_replace_mode_and_its_trail() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");

    press(&mut app, 'R');
    app.handle_input(InputEvent::Text("X".to_owned())).unwrap();
    app.focus_from_terminal_insert(1, 0);
    assert_eq!(app.mode, Mode::Replace);
    assert_eq!(app.replace_session.as_ref().unwrap().steps.len(), 1);

    app.next_window_from_terminal_insert();
    assert_eq!(app.mode, Mode::Replace);
    assert_eq!(app.replace_session.as_ref().unwrap().steps.len(), 1);

    app.toggle_maximized(MaximizedView::Fullscreen);
    app.focus_from_terminal_insert(-1, 0);
    assert_eq!(app.mode, Mode::Replace);
    assert_eq!(app.replace_session.as_ref().unwrap().steps.len(), 1);

    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(text(&app), "abc");
}

#[test]
fn replace_mode_appends_at_line_end_inserts_newlines_and_undoes_as_one_edit() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "ab");
    set_cursor(&mut app, 0, 1);

    press(&mut app, 'R');
    app.handle_input(InputEvent::Text("XYZ".to_owned()))
        .unwrap();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    app.handle_input(InputEvent::Text("Q".to_owned())).unwrap();
    assert_eq!(text(&app), "aXYZ\nQ");
    assert_eq!(app.mode.label(), "REP");

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    press(&mut app, 'u');
    assert_eq!(text(&app), "ab");
}

#[test]
fn lowercase_r_remains_a_single_character_normal_mode_command() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");

    press(&mut app, 'r');
    press(&mut app, 'X');

    assert_eq!(text(&app), "Xbc");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn count_prefixes_repeat_motions_and_address_lines() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = false;
    seed(&mut app, "zero\none\ntwo\nthree\nfour\n");

    press(&mut app, '3');
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(3, 0));

    press(&mut app, '2');
    press(&mut app, 'g');
    press(&mut app, 'g');
    assert_eq!(cursor(&app), Position::new(1, 0));

    press(&mut app, '4');
    press(&mut app, 'G');
    assert_eq!(cursor(&app), Position::new(3, 0));
    press(&mut app, 'G');
    assert_eq!(cursor(&app), Position::new(5, 0));
}

#[test]
fn default_soft_wrap_makes_vertical_motion_follow_visual_lines() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abcdef\nxy");
    app.active_mut().wrap_width = 3;
    set_cursor(&mut app, 0, 1);

    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(0, 4));
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(1, 1));
    press(&mut app, 'k');
    assert_eq!(cursor(&app), Position::new(0, 4));
}

#[test]
fn soft_wrap_vertical_motion_stops_at_document_edges() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abcdef");
    app.active_mut().wrap_width = 3;

    set_cursor(&mut app, 0, 1);
    press(&mut app, 'k');
    assert_eq!(cursor(&app), Position::new(0, 1));
    press(&mut app, 'k');
    assert_eq!(cursor(&app), Position::new(0, 1));

    set_cursor(&mut app, 0, 4);
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(0, 4));
    press(&mut app, 'j');
    assert_eq!(cursor(&app), Position::new(0, 4));
}

/// Page and window motions are the family measured in screen rows rather than
/// in document lines, so they are resolved against the projection the pane is
/// showing. Unwrapped, a screen row is a line; the window motions are then
/// answered from where the pane is scrolled to rather than from the document's
/// own top and bottom.
#[test]
fn page_and_window_motions_count_screen_rows_from_where_the_pane_is_scrolled() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = false;
    let document = (0..60).fold(String::new(), |mut text, line| {
        text.push_str(&format!("line {line}\n"));
        text
    });
    seed(&mut app, &document);
    let viewport = app.viewport_height();
    assert_eq!(viewport, 20, "the default viewport this test counts in");

    key(&mut app, KeyCode::PageDown, Modifiers::NONE);
    assert_eq!(cursor(&app).row, viewport);
    key(&mut app, KeyCode::Char('d'), Modifiers::CONTROL);
    assert_eq!(cursor(&app).row, viewport + viewport / 2);
    key(&mut app, KeyCode::PageUp, Modifiers::NONE);
    assert_eq!(cursor(&app).row, viewport / 2);
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    assert_eq!(cursor(&app).row, 0);

    for (motion, row) in [('H', 0), ('M', (viewport - 1) / 2), ('L', viewport - 1)] {
        press(&mut app, motion);
        assert_eq!(cursor(&app).row, row, "{motion} at the document's top");
    }

    // Scrolled down, the same three motions name three different lines: the
    // window is what they are relative to, not the file.
    app.active_mut().scroll_row = 30;
    for (motion, row) in [
        ('H', 30),
        ('M', 30 + (viewport - 1) / 2),
        ('L', 30 + viewport - 1),
    ] {
        press(&mut app, motion);
        assert_eq!(cursor(&app).row, row, "{motion} after scrolling");
    }
}

/// Under soft wrap the same motions count wrapped segments, so a page ends on
/// a column part-way through a line rather than at the start of one.
#[test]
fn page_and_window_motions_count_wrapped_segments_under_soft_wrap() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "aaaaaa\nbbbbbb\ncccccc");
    app.active_mut().wrap_width = 3;

    // Three lines of two segments each: six screen rows inside a viewport that
    // could hold twenty, so a page ends at the last of them.
    key(&mut app, KeyCode::PageDown, Modifiers::NONE);
    assert_eq!(cursor(&app), Position::new(2, 3));

    set_cursor(&mut app, 0, 0);
    press(&mut app, 'L');
    assert_eq!(cursor(&app), Position::new(2, 3));
    press(&mut app, 'M');
    assert_eq!(cursor(&app), Position::new(1, 0));
    press(&mut app, 'H');
    assert_eq!(cursor(&app), Position::new(0, 0));

    key(&mut app, KeyCode::Char('d'), Modifiers::CONTROL);
    assert_eq!(
        cursor(&app),
        Position::new(2, 3),
        "half a viewport is still more rows than the document has"
    );
    key(&mut app, KeyCode::Char('u'), Modifiers::CONTROL);
    assert_eq!(cursor(&app), Position::new(0, 0));
}

#[test]
fn wrapping_namespace_wraps_and_toggles_soft_wrap_and_whitespace_markers() {
    let mut config = Config::default();
    config.editor.hard_wrap_width = 10;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "alpha beta gamma");
    app.mode = Mode::Select;
    app.panes.get_mut(&0).unwrap().selection =
        Selection::single(Range::new(0, "alpha beta gamma".chars().count() - 1));

    for stroke in [' ', 'p', 'w'] {
        press(&mut app, stroke);
    }
    assert_eq!(text(&app), "alpha beta\ngamma");

    app.config.editor.hard_wrap_width = 6;
    app.panes.get_mut(&0).unwrap().selection =
        Selection::single(Range::new(0, text(&app).chars().count() - 1));
    for stroke in [' ', 'p', 'w'] {
        press(&mut app, stroke);
    }
    assert_eq!(text(&app), "alpha\nbeta\ngamma");
    press(&mut app, 'u');
    assert_eq!(text(&app), "alpha beta\ngamma");

    assert!(app.config.editor.soft_wrap);
    for stroke in [' ', 'p', 's'] {
        press(&mut app, stroke);
    }
    assert!(!app.config.editor.soft_wrap);

    assert!(!app.config.editor.render_whitespace);
    for stroke in [' ', 'p', '.'] {
        press(&mut app, stroke);
    }
    assert!(app.config.editor.render_whitespace);
    assert!(app.status.contains("whitespace markers enabled"));
    for stroke in [' ', 'p', '.'] {
        press(&mut app, stroke);
    }
    assert!(!app.config.editor.render_whitespace);
    assert!(app.status.contains("whitespace markers disabled"));
}

#[test]
fn wrapping_namespace_reflows_at_configured_width_as_one_edit() {
    let mut config = Config::default();
    config.editor.hard_wrap_width = 16;
    // Comment-leader reflow is what this covers, and the test buffer is the
    // pathless scratch, so the Markdown scratchpad default is turned off here.
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "// alpha beta\n// gamma delta epsilon");
    app.mode = Mode::Select;
    app.panes.get_mut(&0).unwrap().selection =
        Selection::single(Range::new(0, text(&app).chars().count() - 1));

    for stroke in [' ', 'p', 'r'] {
        press(&mut app, stroke);
    }
    assert_eq!(text(&app), "// alpha beta\n// gamma delta\n// epsilon");

    app.config.editor.hard_wrap_width = 24;
    app.panes.get_mut(&0).unwrap().selection =
        Selection::single(Range::new(0, text(&app).chars().count() - 1));
    for stroke in [' ', 'p', 'r'] {
        press(&mut app, stroke);
    }
    assert_eq!(text(&app), "// alpha beta gamma\n// delta epsilon");
    press(&mut app, 'u');
    assert_eq!(text(&app), "// alpha beta\n// gamma delta\n// epsilon");
}

#[test]
fn the_scratchpad_reflows_as_markdown_unless_the_option_or_its_text_says_otherwise() {
    let reflow = |config: Config, seeded: &str| {
        let mut app = App::new(config, None).unwrap();
        assert!(matches!(app.active_buffer().kind, BufferKind::Scratch));
        seed(&mut app, seeded);
        app.mode = Mode::Select;
        app.panes.get_mut(&0).unwrap().selection =
            Selection::single(Range::new(0, text(&app).chars().count() - 1));
        for stroke in [' ', 'p', 'r'] {
            press(&mut app, stroke);
        }
        text(&app)
    };

    let mut config = Config::default();
    config.editor.hard_wrap_width = 16;
    assert!(config.editor.scratch_markdown);
    assert_eq!(
        reflow(config.clone(), "- alpha beta gamma delta"),
        "- alpha beta\n  gamma delta",
    );

    let mut plain = config.clone();
    plain.editor.scratch_markdown = false;
    assert_eq!(
        reflow(plain, "- alpha beta gamma delta"),
        "- alpha beta\ngamma delta",
    );

    // Scratch text naming its own language is read as that language, so the
    // option never reaches it.
    assert!(
        reflow(config, "#!/bin/sh\necho alpha beta gamma delta epsilon")
            .contains("echo alpha beta gamma delta epsilon"),
    );
}

#[test]
fn named_registers_support_overwrite_append_and_paste() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");
    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(0, 1));

    press(&mut app, '"');
    press(&mut app, 'a');
    press(&mut app, 'y');
    assert_eq!(app.registers[&'a'].text, "ab");
    assert_eq!(app.registers[&'"'].text, "ab");

    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(2, 3));
    press(&mut app, '"');
    press(&mut app, 'A');
    press(&mut app, 'y');
    assert_eq!(app.registers[&'a'].text, "abc");

    app.panes.get_mut(&0).unwrap().selection = Selection::point(0);
    press(&mut app, '"');
    press(&mut app, 'a');
    press(&mut app, 'P');
    assert!(text(&app).starts_with("abc"));
}

#[test]
fn named_macros_record_stop_and_replay_through_the_macro_namespace() {
    let mut app = App::new(Config::default(), None).unwrap();
    for stroke in [' ', 'm', 'M', 'a', 'i', 'x'] {
        press(&mut app, stroke);
    }
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    for stroke in [' ', 'm', 'm'] {
        press(&mut app, stroke);
    }

    assert_eq!(text(&app), "x");
    assert_eq!(app.macros[&'a'].len(), 3);
    assert!(app.recording_macro.is_none());
    press(&mut app, '2');
    for stroke in [' ', 'm', 'R', 'a'] {
        press(&mut app, stroke);
    }
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "xxx");
}

#[test]
fn the_default_macro_is_recorded_replayed_and_listed_from_one_namespace() {
    let mut app = App::new(Config::default(), None).unwrap();
    for stroke in [' ', 'm', 'm', 'i', 'x'] {
        press(&mut app, stroke);
    }
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.recording_macro, Some(DEFAULT_MACRO_REGISTER));
    // The keys that spell the stop belong to the gesture, not the macro.
    for stroke in [' ', 'm', 'm'] {
        press(&mut app, stroke);
    }
    assert!(app.recording_macro.is_none());
    assert_eq!(app.macros[&DEFAULT_MACRO_REGISTER].len(), 3);
    assert!(app.macro_staging.is_empty());

    press(&mut app, '2');
    for stroke in [' ', 'm', 'r'] {
        press(&mut app, stroke);
    }
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "xxx");

    for stroke in [' ', 'm', 'l'] {
        press(&mut app, stroke);
    }
    let list = app.list.as_ref().expect("the macro list is open");
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].label, "@@");
    assert_eq!(
        list.items[0].detail,
        "ix<Esc> · Default recording · recorded"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    finish_macro_replay(&mut app);
    assert!(app.list.is_none());
    assert_eq!(text(&app), "xxxx");
}

#[test]
fn the_old_macro_aliases_are_gone_and_a_second_recording_is_refused() {
    let mut app = App::new(Config::default(), None).unwrap();
    press(&mut app, 'Q');
    assert!(app.recording_macro.is_none());
    assert!(app.status.contains('Q'), "{}", app.status);

    for stroke in [' ', 'm', 'm'] {
        press(&mut app, stroke);
    }
    for stroke in [' ', 'm', 'M', 'b'] {
        press(&mut app, stroke);
    }
    assert_eq!(app.recording_macro, Some(DEFAULT_MACRO_REGISTER));
    assert!(app.status_error);
    assert!(app.status.contains("Space m m"), "{}", app.status);
}

#[test]
fn an_empty_macro_list_says_so_instead_of_opening_an_empty_picker() {
    let mut app = App::new(Config::default(), None).unwrap();
    for stroke in [' ', 'm', 'l'] {
        press(&mut app, stroke);
    }
    assert!(app.list.is_none());
    assert_eq!(app.status, "no macros recorded or configured");
}

#[test]
fn literal_text_is_one_insert_transaction_and_one_macro_event() {
    let mut app = App::new(Config::default(), None).unwrap();
    for stroke in [' ', 'm', 'M', 'a', 'i'] {
        press(&mut app, stroke);
    }
    app.handle_input(InputEvent::Text("α\nβ".to_owned()))
        .unwrap();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    for stroke in [' ', 'm', 'm'] {
        press(&mut app, stroke);
    }

    assert_eq!(text(&app), "α\nβ");
    assert!(matches!(
        app.macros[&'a'].as_slice(),
        [
            InputEvent::Key(KeyStroke {
                code: KeyCode::Char('i'),
                modifiers: Modifiers::NONE,
            }),
            InputEvent::Text(pasted),
            InputEvent::Key(KeyStroke {
                code: KeyCode::Escape,
                modifiers: Modifiers::NONE,
            }),
        ] if pasted == "α\nβ"
    ));

    press(&mut app, 'u');
    assert_eq!(text(&app), "", "one undo removes the whole text event");
    for stroke in [' ', 'm', 'R', 'a'] {
        press(&mut app, stroke);
    }
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "α\nβ", "macro replay preserves text ordering");
}

fn replay_inputs(register: char) -> Vec<InputEvent> {
    [' ', 'm', 'R', register]
        .into_iter()
        .map(|character| InputEvent::Key(KeyStroke::char(character)))
        .collect()
}

#[test]
fn recursive_macro_replay_aborts_the_whole_root_before_trailing_inputs() {
    let mut app = App::new(Config::default(), None).unwrap();
    let mut inputs = replay_inputs('a');
    inputs.extend([
        InputEvent::Key(KeyStroke::char('i')),
        InputEvent::Text("unreachable".to_owned()),
        InputEvent::Key(KeyStroke::new(KeyCode::Escape, Modifiers::NONE)),
    ]);
    app.macros.insert('a', inputs);

    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);

    assert_eq!(text(&app), "");
    assert!(app.status_error);
    assert_eq!(app.status, "recursive macro replay stopped: @a -> @a");
}

#[test]
fn mutual_macro_recursion_reports_the_active_register_chain() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros.insert('a', replay_inputs('b'));
    app.macros.insert('b', replay_inputs('a'));

    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);

    assert!(app.status_error);
    assert_eq!(app.status, "recursive macro replay stopped: @a -> @b -> @a");
}

#[test]
fn one_total_work_budget_bounds_large_counted_replay() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);

    app.replay_macro('a', 999_999).unwrap();
    finish_macro_replay(&mut app);

    assert!(app.status_error);
    assert_eq!(
        app.status,
        format!(
            "macro replay stopped after {MAX_MACRO_REPLAY_WORK} work unit(s); \
             {MAX_MACRO_REPLAY_WORK}-unit safety limit reached"
        )
    );
}

#[test]
fn a_recorded_maximal_command_count_is_expanded_cooperatively() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, &"x".repeat(MAX_MACRO_REPLAY_WORK + 100));
    app.macros.insert(
        'a',
        "999999l"
            .chars()
            .map(|character| InputEvent::Key(KeyStroke::char(character)))
            .collect(),
    );

    app.replay_macro('a', 1).unwrap();
    app.advance_macro_replay().unwrap();

    assert!(app.macro_replay_pending());
    assert!(app.active().head() < MAX_MACRO_REPLAY_WORK);
    finish_macro_replay(&mut app);
    assert!(app.status_error);
    assert_eq!(
        app.status,
        format!(
            "macro replay stopped after {MAX_MACRO_REPLAY_WORK} work unit(s); \
             {MAX_MACRO_REPLAY_WORK}-unit safety limit reached"
        )
    );
}

#[test]
fn grammar_level_counts_cannot_bypass_the_macro_work_budget() {
    {
        let mut app = App::new(Config::default(), None).unwrap();
        let recorded = "999999x";
        let selection = app.active().selection.clone();
        app.macros.insert(
            'a',
            recorded
                .chars()
                .map(|character| InputEvent::Key(KeyStroke::char(character)))
                .collect(),
        );

        app.replay_macro('a', 1).unwrap();
        finish_macro_replay(&mut app);

        assert_eq!(app.active().selection, selection);
        assert!(app.status_error);
        assert_eq!(
            app.status,
            format!(
                "macro replay stopped after 7 work unit(s); counted range exceeds the \
                 {MAX_MACRO_REPLAY_ATOMIC_REPETITIONS}-repetition per-action limit"
            )
        );
    }
}

#[test]
fn macro_replay_preserves_action_errors_across_progress_and_completion() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");
    let mut inputs = vec![InputEvent::Key(KeyStroke::char('l')); 126];
    inputs.extend([
        InputEvent::Key(KeyStroke::char('f')),
        InputEvent::Key(KeyStroke::char('z')),
        InputEvent::Key(KeyStroke::char('l')),
    ]);
    app.macros.insert('a', inputs);

    app.replay_macro('a', 1).unwrap();
    app.advance_macro_replay().unwrap();

    assert!(app.macro_replay_pending());
    assert!(app.status_error);
    assert_eq!(app.status, "character not found: z");

    finish_macro_replay(&mut app);
    assert!(!app.status_error);
    assert_eq!(
        app.status,
        format!("replayed macro @a; {} work unit(s)", 129)
    );

    app.macros.insert(
        'b',
        vec![
            InputEvent::Key(KeyStroke::char('f')),
            InputEvent::Key(KeyStroke::char('z')),
        ],
    );
    app.replay_macro('b', 1).unwrap();
    finish_macro_replay(&mut app);
    assert!(app.status_error);
    assert_eq!(app.status, "character not found: z");
}

#[test]
fn replay_finishing_on_a_batch_boundary_releases_input_immediately() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, &"x".repeat(MACRO_REPLAY_BATCH_INPUTS + 1));
    app.macros.insert(
        'a',
        vec![InputEvent::Key(KeyStroke::char('l')); MACRO_REPLAY_BATCH_INPUTS],
    );

    app.replay_macro('a', 1).unwrap();
    app.advance_macro_replay().unwrap();

    assert!(!app.macro_replay_pending());
    assert_eq!(app.active().head(), MACRO_REPLAY_BATCH_INPUTS);
    assert_eq!(
        app.status,
        format!("replayed macro @a; {MACRO_REPLAY_BATCH_INPUTS} work unit(s)")
    );
}

#[test]
fn semantic_range_work_counts_toward_the_current_replay_slice() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros.insert(
        'a',
        "128x128x"
            .chars()
            .map(|character| InputEvent::Key(KeyStroke::char(character)))
            .collect(),
    );

    app.replay_macro('a', 1).unwrap();
    app.advance_macro_replay().unwrap();

    assert!(app.macro_replay_pending());
    assert!(app.pending_sequence().is_empty());
    assert_eq!(
        app.status,
        "replaying macro @a; 131 work unit(s) · Esc/Ctrl-c cancels"
    );

    finish_macro_replay(&mut app);
    assert_eq!(app.status, "replayed macro @a; 262 work unit(s)");
}

#[test]
fn an_oversized_recorded_text_event_is_refused_before_it_edits() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.mode = Mode::Insert;
    app.macros.insert(
        'a',
        vec![InputEvent::Text("x".repeat(MAX_MACRO_REPLAY_WORK + 1))],
    );

    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);

    assert_eq!(text(&app), "");
    assert!(app.status_error);
    assert_eq!(
        app.status,
        format!(
            "macro replay stopped after 0 work unit(s); \
             {MAX_MACRO_REPLAY_WORK}-unit safety limit reached"
        )
    );
}

#[test]
fn an_oversized_raw_recording_is_refused_before_snapshotting() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros.insert(
        'a',
        vec![InputEvent::Key(KeyStroke::char('l')); MAX_MACRO_REPLAY_WORK + 1],
    );

    app.replay_macro('a', 1).unwrap();

    assert!(!app.macro_replay_pending());
    assert_eq!(app.active().head(), 0);
    assert!(app.status_error);
    assert_eq!(
        app.status,
        format!(
            "macro replay stopped after 0 work unit(s); \
             {MAX_MACRO_REPLAY_WORK}-unit safety limit reached"
        )
    );
}

#[test]
fn a_lifecycle_command_stops_trailing_macro_input() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros.insert(
        'a',
        vec![
            InputEvent::Key(KeyStroke::char(':')),
            InputEvent::Key(KeyStroke::char('q')),
            InputEvent::Key(KeyStroke::new(KeyCode::Enter, Modifiers::NONE)),
            InputEvent::Key(KeyStroke::char('i')),
            InputEvent::Text("unreachable".to_owned()),
        ],
    );

    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);

    assert!(app.should_quit);
    assert_eq!(text(&app), "");
    assert!(!app.macro_replay_pending());
}

#[test]
fn escape_and_ctrl_c_cancel_cooperative_macro_replay() {
    for cancel in [
        KeyStroke::new(KeyCode::Escape, Modifiers::NONE),
        KeyStroke::ctrl('c'),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        app.macros
            .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
        app.replay_macro('a', 999_999).unwrap();
        app.advance_macro_replay().unwrap();
        assert!(app.macro_replay_pending());

        app.handle_key(cancel).unwrap();

        assert!(!app.macro_replay_pending());
        assert!(app.pending_sequence().is_empty());
        assert_eq!(
            app.status,
            format!("macro replay @a cancelled after {MACRO_REPLAY_BATCH_INPUTS} work unit(s)")
        );
    }
}

#[test]
fn literal_text_edits_prompts_but_is_safe_in_modal_and_jump_contexts() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.handle_input(InputEvent::Text("ignored".to_owned()))
        .unwrap();
    assert_eq!(text(&app), "");

    press(&mut app, ':');
    app.handle_input(InputEvent::Text("open α.txt".to_owned()))
        .unwrap();
    assert_eq!(app.command, "open α.txt");
    assert_eq!(app.command_cursor, 10);

    app.close_prompt();
    app.jump = JumpLabels::new([0]);
    app.handle_input(InputEvent::Text("xy".to_owned())).unwrap();
    assert!(app.jump.is_none());
    assert_eq!(app.status, "jump cancelled");
}

/// A paste arrives as one input event rather than a run of keystrokes, so
/// every overlay that accepts typing has to accept it that way too. The
/// finder's query and a filterable list's filter each take the whole pasted
/// run, and the buffer waiting behind them takes none of it.
#[test]
fn pasted_text_reaches_an_open_picker_and_list_rather_than_the_buffer() {
    let root = temporary("paste-into-overlays");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("alpha.rs");
    fs::write(&path, "mod alpha {\n    fn beta() {}\n}\n").unwrap();
    let ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    app.open_file(path).unwrap();
    let before = text(&app);

    app.open_project_picker().unwrap();
    app.handle_input(InputEvent::Text("alpha".to_owned()))
        .unwrap();
    assert_eq!(app.picker.as_ref().unwrap().query, "alpha");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.picker.is_none(), "the picker stayed open");

    app.execute_command("syntax-document-outline").unwrap();
    app.handle_input(InputEvent::Text("bet".to_owned()))
        .unwrap();
    assert_eq!(app.list.as_ref().unwrap().filter, "bet");
    assert_eq!(
        app.list.as_ref().unwrap().visible_indices().len(),
        1,
        "the pasted filter narrowed the outline"
    );

    assert_eq!(text(&app), before, "the buffer took the pasted text");
    fs::remove_dir_all(root).unwrap();
}

/// A clipboard that can hold a picture as well as text, so a paste key can be
/// asked what it does with each.
struct ImageClipboard {
    image: Option<Vec<u8>>,
    text: String,
    /// Set when reading an image fails the way a broken display server does,
    /// which must not read as an absent image.
    refuse_image: bool,
}

impl ImageClipboard {
    fn holding(image: &[u8]) -> Self {
        Self {
            image: Some(image.to_vec()),
            text: String::new(),
            refuse_image: false,
        }
    }

    fn text(text: &str) -> Self {
        Self {
            image: None,
            text: text.to_owned(),
            refuse_image: false,
        }
    }
}

impl SystemClipboard for ImageClipboard {
    fn read(&mut self) -> Result<String> {
        Ok(self.text.clone())
    }

    fn write(&mut self, text: &str) -> Result<()> {
        self.text = text.to_owned();
        Ok(())
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>> {
        if self.refuse_image {
            anyhow::bail!("no clipboard helper");
        }
        Ok(self.image.clone())
    }
}

fn png(tail: &str) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(tail.as_bytes());
    bytes
}

/// Clipboard image paste writes an ordinary Markdown link: the bytes go into
/// the workspace under a name taken from their own content, and the document
/// gets a numbered reference to that file.
#[test]
fn ctrl_v_stores_a_clipboard_image_and_writes_a_numbered_link() {
    let fixture = temporary("clipboard-image-paste");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();

    let first = png("first");
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&first)));
    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    let first_name = crate::pasted_image::file_name(&first, crate::pasted_image::ImageFormat::Png);
    assert_eq!(
        text(&app),
        format!("[Image 1](.runyte/cache/images/{first_name})")
    );
    let stored = project.join(".runyte/cache/images").join(&first_name);
    assert_eq!(
        fs::read(&stored).unwrap(),
        first,
        "the bytes reached the workspace"
    );

    // A second picture continues the numbering and gets a name of its own.
    let second = png("second");
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&second)));
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);
    let second_name =
        crate::pasted_image::file_name(&second, crate::pasted_image::ImageFormat::Png);
    assert_ne!(second_name, first_name);
    assert_eq!(
        text(&app),
        format!(
            "[Image 1](.runyte/cache/images/{first_name})[Image 2](.runyte/cache/images/{second_name})"
        )
    );

    // The same key pastes text when that is what the clipboard holds, which is
    // what lets one key be the paste key.
    app.set_system_clipboard(Box::new(ImageClipboard::text(" and prose")));
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);
    assert!(text(&app).ends_with(" and prose"), "{}", text(&app));

    // The rendered page keeps the description and drops the cache path.
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    press(&mut app, '?');
    let rendered = text(&app);
    assert!(rendered.contains("Image 1"), "{rendered}");
    assert!(rendered.contains("Image 2"), "{rendered}");
    assert!(!rendered.contains(".runyte"), "{rendered}");
    let buffer = app.active().buffer;
    let spans = app.highlights(buffer, 0, app.buffers[buffer].len_chars());
    assert!(
        spans.iter().any(|span| span.scope.name() == "markup.bold"),
        "the reference is emphasised on the page"
    );

    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn pasted_image_links_preserve_reserved_characters_in_state_paths() {
    let fixture = temporary("image-link-state-paths");
    let names = [
        "cache#scratch",
        "cache%23scratch",
        "cache (copy)#scratch",
        #[cfg(unix)]
        "cache\\scratch",
    ];
    for state_name in names {
        let project = fixture.join(state_name);
        fs::create_dir_all(&project).unwrap();
        let notes = project.join("notes.md");
        fs::write(&notes, "").unwrap();
        let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
        app.state_root = project.join(state_name);
        app.programs = external_open::ProgramCache::load(None);
        let bytes = png("reserved path");
        app.set_system_clipboard(Box::new(ImageClipboard::holding(&bytes)));
        press(&mut app, 'i');
        key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        let stored = crate::pasted_image::cache_directory(&app.state_root).join(
            crate::pasted_image::file_name(&bytes, crate::pasted_image::ImageFormat::Png),
        );
        assert_eq!(fs::read(&stored).unwrap(), bytes);
        set_cursor(&mut app, 0, 2);
        press(&mut app, 'g');
        press(&mut app, 'f');
        assert_eq!(
            app.external_target.as_ref(),
            Some(&stored),
            "{}",
            text(&app)
        );
    }
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn alt_v_pastes_an_image_when_the_outer_terminal_reserves_ctrl_v() {
    let fixture = temporary("alternate-clipboard-image-paste");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    let bytes = png("alternate");
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&bytes)));

    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('v'), Modifiers::ALT);

    let name = crate::pasted_image::file_name(&bytes, crate::pasted_image::ImageFormat::Png);
    assert_eq!(
        text(&app),
        format!("[Image 1](.runyte/cache/images/{name})"),
        "status: {}; mode: {:?}; kind: {:?}",
        app.status,
        app.mode,
        app.active_buffer().kind
    );
    assert_eq!(
        fs::read(project.join(".runyte/cache/images").join(name)).unwrap(),
        bytes
    );

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let second = png("alternate in Normal mode");
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&second)));
    key(&mut app, KeyCode::Char('v'), Modifiers::ALT);
    assert!(text(&app).contains("[Image 2](.runyte/cache/images/"));
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn semantic_image_paste_ignores_pending_key_sequences_and_operands() {
    let fixture = temporary("semantic-clipboard-image-paste");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "abc").unwrap();
    let mut baseline =
        App::new_in_project(Config::default(), Some(notes.clone()), &project).unwrap();
    baseline.set_system_clipboard(Box::new(ImageClipboard::holding(&png("pending"))));
    baseline.handle_input(InputEvent::ClipboardPaste).unwrap();
    let expected = text(&baseline);

    for prefix in [KeyStroke::ctrl('w'), KeyStroke::char('r')] {
        let mut app =
            App::new_in_project(Config::default(), Some(notes.clone()), &project).unwrap();
        app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("pending"))));
        app.handle_input(InputEvent::Key(prefix)).unwrap();
        if prefix == KeyStroke::ctrl('w') {
            assert!(!app.pending_sequence().is_empty());
        }

        app.handle_input(InputEvent::ClipboardPaste).unwrap();

        assert!(app.pending_sequence().is_empty());
        assert_eq!(app.panes.len(), 1, "paste completed a split sequence");
        assert_eq!(text(&app), expected, "pending key changed paste behavior");
    }

    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn semantic_image_paste_respects_overlay_and_terminal_ownership() {
    let fixture = temporary("semantic-image-paste-ownership");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "unchanged").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("owned"))));

    app.open_buffer_picker();
    assert!(app.has_input_overlay());
    app.handle_input(InputEvent::ClipboardPaste).unwrap();
    assert_eq!(text(&app), "unchanged");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);

    app.open_terminal_at(Some(terminal_fixture_command()), project.clone());
    assert!(app.active_terminal().is_some());
    app.handle_input(InputEvent::ClipboardPaste).unwrap();
    app.leave_terminal();
    assert_eq!(text(&app), "unchanged");
    assert!(!project.join(".runyte/cache/images").exists());
    close_test_terminals(&mut app);
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn semantic_image_paste_cancels_live_goto_word_labels() {
    let fixture = temporary("semantic-image-paste-jump-labels");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "alpha beta").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.active_mut().wrap_width = 80;
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("jump"))));

    press(&mut app, 'g');
    press(&mut app, 'w');
    assert!(app.jump.is_some());
    app.handle_input(InputEvent::ClipboardPaste).unwrap();

    assert!(app.jump.is_none());
    assert_eq!(text(&app), "alpha beta");
    assert!(!project.join(".runyte/cache/images").exists());
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn semantic_image_paste_dismisses_insert_completion_before_editing() {
    let fixture = temporary("semantic-image-paste-completion");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(project.join("docs")).unwrap();
    fs::write(project.join("docs/target.txt"), "").unwrap();
    fs::write(&notes, "").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("completion"))));

    press(&mut app, 'i');
    type_text(&mut app, "docs/ta");
    assert!(app.completion.is_some());
    app.handle_input(InputEvent::ClipboardPaste).unwrap();

    assert!(app.completion.is_none());
    let pasted = text(&app);
    assert!(pasted.contains("[Image 1](.runyte/cache/images/"));
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(
        text(&app).contains(&pasted),
        "Tab replaced the pasted image"
    );
    fs::remove_dir_all(fixture).unwrap();
}

/// Numbering continues from the document rather than from a counter the
/// editor keeps, so a file reopened in a later session does not restart at
/// one.
#[test]
fn image_numbering_continues_from_what_the_document_already_holds() {
    let fixture = temporary("clipboard-image-numbering");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "[Image 4](old.png)\n").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();

    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("late"))));
    press(&mut app, 'G');
    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert!(text(&app).contains("[Image 5]("), "{}", text(&app));
    fs::remove_dir_all(fixture).unwrap();
}

/// A read-only view refuses before anything is written, so a refused paste
/// cannot leave a file in the workspace that nothing points at.
#[test]
fn a_refused_image_paste_stores_nothing() {
    let fixture = temporary("clipboard-image-refused");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "# Title\n").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("refused"))));

    // The rendered page is read-only, and so is every generated view.
    press(&mut app, '?');
    assert!(app.active_buffer().is_read_only());
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert!(
        !crate::pasted_image::cache_directory(&app.state_root).exists(),
        "a refused paste created the image cache"
    );
    fs::remove_dir_all(fixture).unwrap();
}

/// Bytes that are not a picture Runyte can name are refused rather than stored
/// under a guessed extension.
#[test]
fn an_unrecognised_clipboard_image_is_refused() {
    let fixture = temporary("clipboard-image-unknown");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(ImageClipboard::holding(b"not a picture")));

    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert_eq!(text(&app), "");
    assert!(!crate::pasted_image::cache_directory(&app.state_root).exists());
    fs::remove_dir_all(fixture).unwrap();
}

/// An explorer is a projection of a directory, not a document, so there is
/// nothing in it for a link to be written into.
#[test]
fn an_explorer_refuses_a_pasted_image() {
    let fixture = temporary("clipboard-image-explorer");
    let project = fixture.join("project");
    fs::create_dir_all(project.join("assets")).unwrap();
    let mut app = App::new_in_project(Config::default(), None, &project).unwrap();
    app.open_explorer(Some(project.join("assets"))).unwrap();
    assert!(app.active_buffer().is_directory());
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&png("explorer"))));

    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert!(
        app.status.contains("does not hold images"),
        "{}",
        app.status
    );
    assert!(
        !crate::pasted_image::cache_directory(&app.state_root).exists(),
        "a refused paste created the image cache"
    );
    fs::remove_dir_all(fixture).unwrap();
}

/// In Normal mode, an image reference is pasted after a bare caret.
#[test]
fn a_normal_mode_image_paste_lands_after_a_bare_caret() {
    let fixture = temporary("clipboard-image-modal");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "ab\n").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    let bytes = png("modal");
    app.set_system_clipboard(Box::new(ImageClipboard::holding(&bytes)));

    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    let name = crate::pasted_image::file_name(&bytes, crate::pasted_image::ImageFormat::Png);
    assert_eq!(
        text(&app),
        format!("a[Image 1](.runyte/cache/images/{name})b\n"),
        "the reference is pasted after the caret"
    );
    assert!(app.status.contains("pasted Image 1"), "{}", app.status);
    assert!(!app.status_error, "a completed paste is not an error");
    fs::remove_dir_all(fixture).unwrap();
}

/// The same key pastes text when the clipboard holds no image, so a clipboard
/// that cannot be read at all has to report that rather than paste nothing and
/// say nothing.
#[test]
fn a_clipboard_that_cannot_be_read_at_all_reports_the_failure() {
    let fixture = temporary("clipboard-unreadable");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "start\n").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(RefusingClipboard));

    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert!(app.status_error, "a refused read is an error");
    assert!(app.status.contains("no clipboard helper"), "{}", app.status);
    assert_eq!(text(&app), "start\n");
    fs::remove_dir_all(fixture).unwrap();
}

/// A yank whose helper refuses says so instead of reporting a copy that never
/// reached the system clipboard.
#[test]
fn a_refused_clipboard_yank_reports_the_failure_rather_than_a_copy() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(RefusingClipboard));
    app.insert_text("copy me");

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    press(&mut app, ' ');
    press(&mut app, 'c');
    press(&mut app, 'y');

    assert!(app.status_error, "a refused copy is an error, not a status");
    assert!(app.status.contains("no clipboard helper"), "{}", app.status);
    assert_eq!(
        app.notifications
            .entries()
            .last()
            .map(|notification| notification.title.as_str()),
        Some("Clipboard operation failed")
    );
}

/// A clipboard that fails while being asked for an image is reported rather
/// than quietly pasting whatever text happens to be behind it.
#[test]
fn a_failing_image_read_is_reported() {
    let fixture = temporary("clipboard-image-failure");
    let project = fixture.join("project");
    let notes = project.join("notes.md");
    fs::create_dir_all(&project).unwrap();
    fs::write(&notes, "").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(notes), &project).unwrap();
    app.set_system_clipboard(Box::new(ImageClipboard {
        image: None,
        text: "stale text".to_owned(),
        refuse_image: true,
    }));

    press(&mut app, 'i');
    key(&mut app, KeyCode::Char('v'), Modifiers::CONTROL);

    assert_eq!(text(&app), "", "a failed read pasted text anyway");
    fs::remove_dir_all(fixture).unwrap();
}

pub(super) struct MemoryClipboard(pub(super) Arc<Mutex<String>>);

impl SystemClipboard for MemoryClipboard {
    fn read(&mut self) -> Result<String> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn write(&mut self, text: &str) -> Result<()> {
        *self.0.lock().unwrap() = text.to_owned();
        Ok(())
    }
}

#[test]
fn app_delegates_interpretation_state_to_the_input_grammar() {
    let source = production_source();
    let fields = source
        .split_once("pub struct App {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;

    assert!(
        fields
            .lines()
            .any(|line| line.trim() == "grammar: ActiveGrammar,")
    );
    for removed in [
        "pending: KeySequence,",
        "count: Option<usize>,",
        "awaiting_character: Option<(EditorCommand, usize)>,",
    ] {
        assert!(
            !fields.lines().any(|line| line.trim() == removed),
            "App regained grammar state {removed}"
        );
    }
    let direct_lookup = [".keymap", ".lookup_in("].concat();
    assert!(!source.contains(&direct_lookup));
}

#[test]
fn production_selection_replacements_are_revision_tracked() {
    let assigns_selection = |line: &str| {
        line.split_once(".selection")
            .and_then(|(_, rest)| rest.trim_start().strip_prefix('='))
            .is_some_and(|rest| !rest.starts_with('='))
    };
    assert!(assigns_selection("pane.selection = selection;"));
    assert!(assigns_selection("pane.selection=selection;"));
    assert!(!assigns_selection(
        "self.selection == app.active().selection"
    ));
    let source = production_source();
    let production = source.split("\n#[cfg(test)]\nmod tests").next().unwrap();
    let assignments = production
        .lines()
        .map(str::trim)
        .filter(|line| assigns_selection(line))
        .collect::<Vec<_>>();
    assert_eq!(
        assignments,
        [
            "self.selection = selection;",
            "pane.selection = pane.selection.map(transaction);",
        ],
        "semantic selection producers must use Pane::replace_selection; only the setter and transaction coordinate mapping assign directly"
    );
}

#[test]
fn system_clipboard_bindings_use_the_clipboard_boundary() {
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(MemoryClipboard(shared.clone())));
    seed(&mut app, "abc");
    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(0, 1));

    press(&mut app, ' ');
    press(&mut app, 'c');
    press(&mut app, 'y');
    assert_eq!(&*shared.lock().unwrap(), "ab");

    *shared.lock().unwrap() = "XY".to_owned();
    app.panes.get_mut(&0).unwrap().selection = Selection::point(0);
    press(&mut app, ' ');
    press(&mut app, 'c');
    press(&mut app, 'P');
    assert_eq!(text(&app), "XYabc");
}

#[test]
#[cfg(target_os = "macos")]
fn macos_command_c_copies_the_selection_in_all_editing_modes() {
    for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
        let shared = Arc::new(Mutex::new(String::new()));
        let mut app = App::new(Config::default(), None).unwrap();
        app.set_system_clipboard(Box::new(MemoryClipboard(shared.clone())));
        seed(&mut app, "abc");
        app.active_mut()
            .replace_selection(Selection::single(Range::new(0, 1)));
        app.mode = mode;
        key(&mut app, KeyCode::Char('c'), Modifiers::SUPER);
        assert_eq!(&*shared.lock().unwrap(), "ab", "{mode:?}");
        assert_eq!(text(&app), "abc");
        assert_eq!(app.mode, mode);
    }
}

#[test]
fn clipboard_linewise_paste_replaces_only_the_selected_text() {
    let shared = Arc::new(Mutex::new("copied\r\n".to_owned()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(MemoryClipboard(shared)));
    seed(&mut app, "prefix SELECTED suffix");
    app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(7, 14));

    for key in [' ', 'c', 'p'] {
        press(&mut app, key);
    }

    assert_eq!(text(&app), "prefix copied suffix");
}

#[test]
fn clipboard_linewise_paste_over_x_selection_replaces_the_line() {
    let shared = Arc::new(Mutex::new("copied\n".to_owned()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(MemoryClipboard(shared)));
    seed(&mut app, "target words\nnext");
    press(&mut app, 'x');

    for key in [' ', 'c', 'p'] {
        press(&mut app, key);
    }

    assert_eq!(text(&app), "copied\nnext");
}

#[test]
fn clipboard_linewise_paste_replaces_degenerate_x_lines() {
    for (source, expected) in [
        ("alpha\nb\nnext", "alpha\ncopied\nnext"),
        ("alpha\n\nnext", "alpha\ncopied\nnext"),
        ("alpha\n", "alpha\ncopied"),
    ] {
        let shared = Arc::new(Mutex::new("copied\n".to_owned()));
        let mut app = App::new(Config::default(), None).unwrap();
        app.set_system_clipboard(Box::new(MemoryClipboard(shared)));
        seed(&mut app, source);
        set_cursor(&mut app, 1, 0);
        press(&mut app, 'x');

        for key in [' ', 'c', 'p'] {
            press(&mut app, key);
        }

        assert_eq!(text(&app), expected, "source {source:?}");
    }
}

#[test]
fn path_command_opens_a_popup_with_the_active_files_absolute_path() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();

    app.open_file(path.clone()).unwrap();
    app.execute_command("path").unwrap();

    assert_eq!(
        app.path_popup.as_ref().unwrap().path,
        path.display().to_string()
    );
    assert!(app.path_action_menu.is_none());

    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_command_on_a_directory_buffer_shows_its_root() {
    let mut app = App::new(Config::default(), None).unwrap();
    let directory = temporary_directory().join(format!(
        "runyte-path-dir-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();

    app.open_explorer(Some(directory.clone())).unwrap();
    app.execute_command("path").unwrap();

    assert_eq!(
        app.path_popup.as_ref().unwrap().path,
        directory.display().to_string()
    );

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn path_command_on_a_pathless_buffer_refuses() {
    let mut app = App::new(Config::default(), None).unwrap();
    assert!(app.active_buffer().path.is_none());

    app.execute_command("path").unwrap();

    assert!(app.path_popup.is_none());
    assert!(app.status_error);
}

#[test]
fn path_popup_tab_opens_a_mnemonic_action_menu_and_escape_unwinds_one_level_at_a_time() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-tab-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    assert!(app.path_popup.is_some());
    assert!(app.path_action_menu.is_none());

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let menu = app.path_action_menu.as_ref().unwrap();
    assert_eq!(menu.selected, 0);
    assert_eq!(
        menu.actions,
        vec![PathClipboardTarget::System, PathClipboardTarget::Register]
    );

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(
        app.path_action_menu.is_none(),
        "Tab backs out of just the submenu"
    );
    assert!(app.path_popup.is_some(), "the popup itself stays open");

    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(
        app.path_popup.is_none(),
        "Escape closes the bare popup fully"
    );

    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_action_menu_cycles_with_up_and_down_and_wraps() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-cycle-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();
    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);

    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 1);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert_eq!(
        app.path_action_menu.as_ref().unwrap().selected,
        0,
        "cycling wraps forward"
    );
    key(&mut app, KeyCode::Up, Modifiers::NONE);
    assert_eq!(
        app.path_action_menu.as_ref().unwrap().selected,
        1,
        "cycling wraps backward"
    );
    key(&mut app, KeyCode::BackTab, Modifiers::NONE);
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 0);

    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_action_menu_mnemonic_s_copies_to_the_system_clipboard_and_closes() {
    let shared = Arc::new(Mutex::new(String::new()));
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(MemoryClipboard(shared.clone())));
    let path = temporary_directory().join(format!("runyte-path-sys-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    press(&mut app, 's');

    assert_eq!(&*shared.lock().unwrap(), &path.display().to_string());
    assert!(app.path_action_menu.is_none());
    assert!(app.path_popup.is_none());

    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_action_menu_mnemonic_r_copies_to_the_unnamed_register_and_closes() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-reg-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    press(&mut app, 'r');

    assert_eq!(
        app.registers.get(&'"').unwrap().text,
        path.display().to_string()
    );
    assert!(app.path_action_menu.is_none());
    assert!(app.path_popup.is_none());

    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_action_menu_down_then_enter_copies_to_the_register_target() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-enter-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert_eq!(
        app.registers.get(&'"').unwrap().text,
        path.display().to_string()
    );
    assert!(app.path_action_menu.is_none());
    assert!(app.path_popup.is_none());

    std::fs::remove_file(path).unwrap();
}

/// A clipboard whose helper is unavailable, so the editor has to report the
/// failure rather than claim the path was copied.
struct RefusingClipboard;

impl SystemClipboard for RefusingClipboard {
    fn read(&mut self) -> Result<String> {
        anyhow::bail!("no clipboard helper")
    }

    fn write(&mut self, _text: &str) -> Result<()> {
        anyhow::bail!("no clipboard helper")
    }
}

/// The popup and its action menu are one overlay at a time: the bare popup
/// offers the way into the actions, and the menu replaces it with the copy
/// targets and their mnemonics rather than stacking a second overlay on top.
#[test]
fn the_path_popup_and_its_action_menu_publish_one_overlay_each() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path =
        temporary_directory().join(format!("runyte-path-overlay-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    let overlays = app.overlay_snapshots();
    assert_eq!(overlays.len(), 1);
    let popup = &overlays[0];
    assert_eq!(popup.kind, crate::snapshot::OverlayKind::Path);
    assert_eq!(popup.title, "Path");
    assert_eq!(popup.message, Some(path.display().to_string()));
    assert!(popup.rows.is_empty(), "the bare popup lists no actions");
    assert_eq!(popup.selected, None);
    assert_eq!(
        popup
            .actions
            .iter()
            .map(|action| action.key_hint.as_str())
            .collect::<Vec<_>>(),
        ["Tab", "Esc/Ctrl-c/Space"]
    );

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let overlays = app.overlay_snapshots();
    assert_eq!(overlays.len(), 1, "the menu replaces the popup overlay");
    let menu = &overlays[0];
    assert_eq!(menu.kind, crate::snapshot::OverlayKind::PathActions);
    assert_eq!(menu.selected, Some(0));
    assert_eq!(
        menu.rows
            .iter()
            .map(|row| (row.label.as_str(), row.detail.as_str()))
            .collect::<Vec<_>>(),
        [
            ("s", "copy to system clipboard"),
            ("r", "copy to Runyte register"),
        ]
    );
    assert_eq!(
        menu.message,
        Some(path.display().to_string()),
        "the menu still names the path it will copy"
    );

    std::fs::remove_file(path).unwrap();
}

/// Ctrl-c closes the popup the way Escape does, and a key that means nothing
/// here leaves it standing rather than dismissing it by accident.
#[test]
fn control_c_closes_the_path_popup_and_an_unbound_key_leaves_it_open() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-ctrlc-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    press(&mut app, 'q');
    assert!(app.path_popup.is_some(), "an unbound key is ignored here");

    key(&mut app, KeyCode::Char('c'), Modifiers::CONTROL);
    assert!(app.path_popup.is_none());
    assert!(app.path_action_menu.is_none());

    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_refused_system_clipboard_reports_the_failure_instead_of_a_copy() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_system_clipboard(Box::new(RefusingClipboard));
    let path = temporary_directory().join(format!("runyte-path-refuse-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    press(&mut app, 's');

    assert!(app.status_error, "a refused copy is an error, not a status");
    assert!(
        app.status.contains("no clipboard helper"),
        "the helper's own reason reaches the person: {:?}",
        app.status
    );
    assert_eq!(
        app.notifications
            .entries()
            .last()
            .map(|notification| notification.title.as_str()),
        Some("Clipboard operation failed"),
        "the refusal is retained rather than only flashed"
    );
    assert!(app.path_popup.is_none(), "the popup still closes");

    std::fs::remove_file(path).unwrap();
}

/// A register selected before the popup opens is the one the path lands in,
/// and the confirmation names it so the person knows where to paste from.
#[test]
fn copying_the_path_to_a_selected_register_names_that_register() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary_directory().join(format!("runyte-path-named-{}.txt", std::process::id()));
    std::fs::write(&path, "contents\n").unwrap();
    app.open_file(path.clone()).unwrap();

    press(&mut app, '"');
    press(&mut app, 'a');
    app.execute_command("path").unwrap();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    press(&mut app, 'r');

    assert_eq!(
        app.registers.get(&'a').unwrap().text,
        path.display().to_string()
    );
    assert_eq!(app.status, "copied path to register a");
    assert!(!app.status_error);

    std::fs::remove_file(path).unwrap();
}

#[test]
fn buffer_picker_filters_and_switches_the_active_pane() {
    let mut app = App::new(Config::default(), None).unwrap();
    let path = temporary("buffer-picker-switch.txt");
    fs::write(&path, "durable notes").unwrap();
    app.buffers.push(Buffer::open(&path).unwrap());
    app.syntax.push(None);

    press(&mut app, ' ');
    press(&mut app, 'b');
    press(&mut app, 'b');
    assert!(app.list.as_ref().unwrap().title.starts_with("Buffers — "));
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.active().buffer, 1);
    assert_eq!(app.active_buffer().to_string(), "durable notes");
    fs::remove_file(path).unwrap();
}

#[test]
fn buffer_picker_previews_authoritative_text_and_toggles_the_column() {
    let directory = temporary("buffer-picker-preview");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "disk text\n").unwrap();
    let mut app = App::new(Config::default(), Some(path)).unwrap();
    app.buffers[0].apply(&Transaction::insert(0, "unsaved "));

    app.open_buffer_picker();

    let picker = app.list.as_ref().unwrap();
    assert!(picker.has_preview());
    assert_eq!(picker.preview_title(), Some("Contents"));
    assert!(
        picker
            .selected_preview()
            .is_some_and(|preview| preview.starts_with("unsaved disk text"))
    );
    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::ResultList)
        .unwrap();
    assert_eq!(overlay.layout, crate::snapshot::OverlayLayout::Preview);
    assert!(matches!(
        overlay.preview,
        Some(crate::snapshot::OverlayPreview::MatchedText { ref lines, .. })
            if lines.first().is_some_and(|line| line == "unsaved disk text")
    ));

    key(&mut app, KeyCode::Char('t'), Modifiers::CONTROL);
    assert!(!app.list.as_ref().unwrap().show_preview);

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn buffer_picker_uses_names_and_project_relative_or_absolute_paths() {
    let fixture = temporary("buffer-picker-path-columns");
    let project = fixture.join("project");
    let source = project.join("src");
    let inside = source.join("lorem_ipsum.md");
    let outside = fixture.join("outside.md");
    fs::create_dir_all(&source).unwrap();
    fs::write(&inside, "inside").unwrap();
    fs::write(&outside, "outside").unwrap();
    let mut app = App::new_in_project(Config::default(), Some(inside), &project).unwrap();
    app.buffers[0].apply(&Transaction::insert(0, "changed "));
    app.open_file(outside.clone()).unwrap();

    app.open_buffer_picker();

    // Most recently activated first; the shown buffer carries the marker.
    let picker = app.list.as_ref().unwrap();
    let items = &picker.items;
    assert_eq!(
        items[0].label.trim_end(),
        format!("* [file]  {}", outside.display())
    );
    assert_eq!(items[0].trailing_detail.trim_end(), "");
    assert_eq!(
        items[1].label.trim_end(),
        format!(
            "  [file]  {}",
            Path::new("src").join("lorem_ipsum.md").display()
        )
    );
    assert_eq!(items[1].trailing_detail.trim_end(), "[+]");
    assert!(items.iter().all(|item| item.detail.is_empty()));
    let header = picker.column_header.as_ref().unwrap();
    assert_eq!(header.label.trim_end(), "  TYPE    NAME");
    assert_eq!(header.trailing_detail.trim_end(), "STATE");

    use crate::snapshot::{RowTint, TintedRun};
    assert_eq!(
        items[1].tints,
        [
            TintedRun {
                trailing: false,
                start: 2,
                len: "[file]".len(),
                tint: RowTint::File,
            },
            TintedRun {
                trailing: true,
                start: 0,
                len: "[+]".len(),
                tint: RowTint::Modified,
            },
        ]
    );
    assert_eq!(items[1].elide_from, Some("  [file]  ".len()));
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn finder_buffer_rows_use_directory_names_and_paths() {
    let fixture = temporary("buffer-picker-directory-columns");
    let project = fixture.join("project");
    let inside = project.join("assets");
    let outside = fixture.join("external");
    fs::create_dir_all(&inside).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let project_buffer = Buffer::open_directory(&project, ListingView::default()).unwrap();
    let inside_buffer = Buffer::open_directory(&inside, ListingView::default()).unwrap();
    let outside_buffer = Buffer::open_directory(&outside, ListingView::default()).unwrap();

    assert_eq!(
        buffer_picker_columns(&project_buffer, &project, false),
        ("[explorer] project".to_owned(), ".".to_owned())
    );
    assert_eq!(
        buffer_picker_columns(&inside_buffer, &project, false),
        ("[explorer] assets".to_owned(), "assets".to_owned())
    );
    assert_eq!(
        buffer_picker_columns(&outside_buffer, &project, true),
        (
            "*[explorer] external*".to_owned(),
            outside.display().to_string()
        )
    );
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn buffer_picker_keeps_special_names_and_marks_read_only_types() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.buffers
        .push(Buffer::virtual_text("[notes]", "durable notes"));
    app.syntax.push(None);
    app.active_mut().retarget(1);

    app.open_buffer_picker();

    let items = &app.list.as_ref().unwrap().items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label.trim_end(), "* [notes]  notes");
    assert_eq!(items[0].trailing_detail.trim_end(), "[RO]");
    assert_eq!(items[0].tints[0].tint, crate::snapshot::RowTint::Generated);
}

#[test]
fn space_b_n_opens_a_fresh_scratch_buffer_in_the_current_pane() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "kept in the original scratch");
    let original = app.active().buffer;
    let pane = app.active_pane;

    press(&mut app, ' ');
    press(&mut app, 'b');
    press(&mut app, 'n');

    assert_eq!(app.active_pane, pane);
    assert_ne!(app.active().buffer, original);
    assert!(matches!(app.active_buffer().kind, BufferKind::Scratch));
    assert_eq!(text(&app), "");

    app.jump_in(true, true);
    assert_eq!(app.active().buffer, original);
    assert_eq!(text(&app), "kept in the original scratch");
}

#[test]
fn buffer_new_and_its_short_spelling_open_the_same_scratch_buffer_as_the_key() {
    for spelling in ["buffer-new", "new"] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "kept in the original scratch");
        let original = app.active().buffer;
        let pane = app.active_pane;

        type_command(&mut app, spelling);

        assert_eq!(app.active_pane, pane, ":{spelling} changed pane");
        assert_ne!(app.active().buffer, original);
        assert!(matches!(app.active_buffer().kind, BufferKind::Scratch));
        assert_eq!(text(&app), "");

        app.jump_in(true, true);
        assert_eq!(app.active().buffer, original);
    }
}

#[test]
fn literal_text_does_not_mutate_the_picker_behind_a_buffer_action_menu() {
    let directory = temporary("buffer-actions-text-input");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "before").unwrap();
    let mut app = App::new(Config::default(), Some(path)).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].apply(&Transaction::insert(6, " after"));

    press(&mut app, ' ');
    press(&mut app, 'b');
    press(&mut app, 'b');
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(app.buffer_action_menu.is_some());
    let filter = app.list.as_ref().unwrap().filter.clone();

    app.handle_input(InputEvent::Text("hidden".to_owned()))
        .unwrap();

    assert_eq!(app.list.as_ref().unwrap().filter, filter);
    assert!(app.buffer_action_menu.is_some());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn buffer_picker_discard_requires_confirmation_and_keeps_the_file_open() {
    let directory = temporary("buffer-actions-discard");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "on disk").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    let file = app.active().buffer;
    app.buffers[file].apply(&Transaction::insert(0, "changed "));

    app.open_buffer_picker();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.buffer_action_menu.as_ref().unwrap().actions,
        [
            BufferAction::BringHere,
            BufferAction::Save,
            BufferAction::Discard,
            BufferAction::Float
        ]
    );
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.buffer_discard_confirmation, Some(file));
    let overlay = confirmation_snapshot(&app);
    assert_eq!(overlay.title, "Discard buffer changes");
    assert_eq!(overlay.actions[0].label, "discard changes");
    assert!(
        overlay
            .message
            .as_deref()
            .is_some_and(|message| message.contains("notes.txt"))
    );
    assert!(app.buffers[file].dirty);
    assert_eq!(app.buffers[file].to_string(), "changed on disk");

    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.buffer_discard_confirmation, None);
    assert!(!app.buffers[file].dirty);
    assert_eq!(app.buffers[file].to_string(), "on disk");
    assert!(!app.closed_buffers.contains(&file));
    assert!(app.list.is_some(), "discard returns to the buffer picker");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn explorer_rows_offer_only_to_be_brought_here() {
    let directory = temporary("buffer-actions-explorer");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("keep.txt"), "keep").unwrap();
    let mut app = App::new(Config::default(), Some(directory.clone())).unwrap();
    let explorer = app.active().buffer;

    app.open_buffer_picker();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);

    // Saving, discarding and closing are file actions; the explorer's own
    // edits are applied through its confirmation, not from here.
    let actions = &app.buffer_action_menu.as_ref().unwrap().actions;
    assert_eq!(actions[0], BufferAction::BringHere);
    assert!(!actions.iter().any(|action| matches!(
        action,
        BufferAction::Save | BufferAction::Discard | BufferAction::Close
    )));
    assert!(!app.closed_buffers.contains(&explorer));
    assert_eq!(
        fs::read_to_string(directory.join("keep.txt")).unwrap(),
        "keep"
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn closing_a_shared_buffer_redirects_every_pane() {
    let directory = temporary("buffer-actions-shared-pane");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("notes.txt");
    fs::write(&path, "shared").unwrap();
    let mut app = App::new(Config::default(), Some(path)).unwrap();
    let file = app.active().buffer;
    app.split(Axis::Horizontal, None).unwrap();

    app.open_buffer_picker();
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    // Past Bring into active pane, to Close.
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.list_close.is_some());
    assert!(!app.closed_buffers.contains(&app.active().buffer));
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(app.closed_buffers.contains(&file));
    let fallback = app.active().buffer;
    assert!(app.buffers[fallback].is_empty_clean_scratch());
    assert!(app.panes.values().all(|pane| pane.buffer == fallback));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn closing_a_buffer_releases_its_text_and_history_payloads() {
    let mut app = App::new(Config::default(), None).unwrap();
    let file = app.active().buffer;
    let path = temporary("retired-large.txt");
    let contents = "x".repeat(256 * 1024);
    app.buffers[file].path = Some(path.clone());
    app.buffers[file].kind = crate::buffer::BufferKind::File;
    app.buffers[file].set_text(&contents);
    app.buffers[file].apply(&Transaction::delete(0, contents.len() / 2));
    app.buffers[file].mark_saved();
    assert!(app.buffers[file].len_chars() > 0);
    assert!(app.buffers[file].history_footprint() > 0);

    app.close_buffer(file);

    assert!(app.closed_buffers.contains(&file));
    assert_eq!(app.buffers[file].len_chars(), 0);
    assert_eq!(app.buffers[file].history_footprint(), 0);
    assert!(app.buffers[file].path.is_none());
    assert_eq!(app.status, format!("closed {}", path.display()));
}

#[test]
fn tab_still_navigates_non_buffer_result_pickers() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.list = Some(ListPicker::new(
        "Code actions",
        vec![
            PickerItem::new("first", "action", 0),
            PickerItem::new("second", "action", 1),
        ],
    ));
    app.list_actions = vec![ListAction::CodeAction(0), ListAction::CodeAction(1)];

    key(&mut app, KeyCode::Tab, Modifiers::NONE);

    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "second"
    );
    assert!(app.buffer_action_menu.is_none());
}

#[test]
fn global_search_opens_a_reusable_result_buffer_and_jumps_to_a_match() {
    let directory = temporary_directory().join(format!(
        "runyte-global-search-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(directory.join("src")).unwrap();
    let path = directory.join("src/example.txt");
    fs::write(&path, "first\nα needle here\nlast\n").unwrap();
    fs::create_dir_all(directory.join(".git")).unwrap();
    fs::write(directory.join(".git/ignored"), "needle").unwrap();

    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();
    type_text(&mut app, " //");
    type_text(&mut app, "needle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(app.active_buffer().is_workspace_search());
    let result_row = app.active_buffer().offset_to_row(app.active().head());
    assert!(
        app.active_buffer()
            .workspace_search_target_at(result_row)
            .is_some()
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.active_buffer().path.as_deref(), Some(path.as_path()));
    assert_eq!(
        app.active_buffer()
            .position_of(app.active().selection.primary().from()),
        Position::new(1, 2)
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn workspace_search_returns_to_input_before_controlled_scan_completion() {
    let directory = temporary("workspace-search-background-input");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("example.txt"), "needle\n").unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();
    seed(&mut app, "abc");
    let (service, requests) = WorkspaceSearchService::controlled();
    app.attach_workspace_search(service);

    type_text(&mut app, " /s");
    type_text(&mut app, "needle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    let request = requests.try_recv().expect("the scan was queued");
    assert_eq!(app.status, "searching workspace in the background");
    assert!(!app.active_buffer().is_workspace_search());
    let action = app
        .long_running_action_snapshot()
        .expect("the pending search owns the progress status");
    assert_eq!(action.label, "Searching workspace");
    assert_eq!(action.detail, "needle");
    assert_eq!(action.cancel_hint, None);
    assert!(app.has_long_running_action());
    press(&mut app, 'l');
    assert_eq!(app.active().head(), 1, "input remains live while scanning");

    let id = request.id;
    let (matches, limited) = crate::workspace_search::perform(request, || false)
        .unwrap()
        .unwrap();
    app.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
        id,
        matches,
        limited,
    });

    assert!(app.active_buffer().is_workspace_search());
    assert!(app.active_buffer().to_string().contains("example.txt:1:1"));
    assert!(!app.has_long_running_action());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn workspace_search_rejects_a_superseded_completion() {
    let directory = temporary("workspace-search-superseded");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("example.txt");
    fs::write(&path, "first second\n").unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();
    let (service, requests) = WorkspaceSearchService::controlled();
    app.attach_workspace_search(service);

    app.open_global_search("first", SearchMode::Insensitive);
    let first = requests.recv().unwrap();
    app.open_global_search("second", SearchMode::Insensitive);
    let second = requests.recv().unwrap();
    let first_id = first.id;
    let (matches, limited) = crate::workspace_search::perform(first, || false)
        .unwrap()
        .unwrap();

    app.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
        id: first_id,
        matches,
        limited,
    });
    assert!(!app.active_buffer().is_workspace_search());
    assert_eq!(app.status, "searching workspace in the background");

    let second_id = second.id;
    let (matches, limited) = crate::workspace_search::perform(second, || false)
        .unwrap()
        .unwrap();
    app.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
        id: second_id,
        matches,
        limited,
    });
    assert!(
        app.active_buffer()
            .to_string()
            .starts_with("Query: second\n")
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn background_workspace_search_uses_the_open_buffer_snapshot() {
    let directory = temporary("workspace-search-open-snapshot");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("example.txt");
    fs::write(&path, "needle on disk\n").unwrap();
    let mut app = App::new(Config::default(), Some(path.clone())).unwrap();
    app.project_root = directory.clone();
    let length = app.active_buffer().len_chars();
    assert!(app.apply_to_buffer(
        app.active().buffer,
        &Transaction::new(vec![Change::new(0, length, "needle live\n")]),
    ));
    let (service, requests) = WorkspaceSearchService::controlled();
    app.attach_workspace_search(service);

    app.open_global_search("needle", SearchMode::Insensitive);
    let request = requests.recv().unwrap();
    assert_eq!(request.open_buffers.len(), 1);
    assert_eq!(request.open_buffers[0].text.to_string(), "needle live\n");
    let id = request.id;
    let (matches, limited) = crate::workspace_search::perform(request, || false)
        .unwrap()
        .unwrap();
    app.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
        id,
        matches,
        limited,
    });

    let rendered = app.active_buffer().to_string();
    assert!(rendered.contains("needle live"), "{rendered}");
    assert!(!rendered.contains("needle on disk"), "{rendered}");
    fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
fn workspace_search_escapes_line_breaks_without_losing_path_identity() {
    let directory = temporary("workspace-search-newline-path");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("line\nbreak.txt");
    fs::write(&path, "needle\n").unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();

    app.open_global_search("needle", SearchMode::Insensitive);

    let rendered = app.active_buffer().to_string();
    assert!(rendered.contains("line\\nbreak.txt:1:1"), "{rendered:?}");
    let targets = (0..app.active_buffer().len_lines())
        .filter_map(|row| app.active_buffer().workspace_search_target_at(row))
        .collect::<Vec<_>>();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].path, path);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn workspace_search_reports_only_limits_reached_by_authoritative_matches() {
    for disk_limited in [false, true] {
        let directory = temporary("workspace-search-authoritative-limit");
        fs::create_dir_all(&directory).unwrap();
        let other = directory.join("a-other.txt");
        let saturated = directory.join("z-saturated.txt");
        fs::write(&other, "needle other\n").unwrap();
        fs::write(
            &saturated,
            "needle\n".repeat(crate::workspace_search::GLOBAL_SEARCH_RESULT_LIMIT),
        )
        .unwrap();
        if disk_limited {
            fs::write(
                directory.join("y-unopened.txt"),
                "needle\n".repeat(crate::workspace_search::GLOBAL_SEARCH_RESULT_LIMIT),
            )
            .unwrap();
        }
        let mut app = App::new(Config::default(), Some(saturated.clone())).unwrap();
        app.project_root = directory.clone();
        let length = app.buffers[0].len_chars();
        assert!(app.apply_to_buffer(
            0,
            &Transaction::new(vec![Change::new(0, length, "needle live\n")]),
        ));

        app.open_global_search("needle", SearchMode::Insensitive);

        let rendered = app.active_buffer().to_string();
        assert_eq!(
            app.status.contains("limit reached"),
            disk_limited,
            "{}",
            app.status
        );
        assert_eq!(rendered.contains("result limit reached"), disk_limited);
        if !disk_limited {
            assert!(rendered.contains("needle live"), "{rendered}");
            assert!(rendered.contains("needle other"), "{rendered}");
            assert!(app.status.contains("2 results"), "{}", app.status);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn workspace_search_remains_jumpable_and_is_rebuilt_in_place() {
    let directory = temporary("workspace-search-view");
    fs::create_dir_all(&directory).unwrap();
    let first = directory.join("a.txt");
    let second = directory.join("b.txt");
    fs::write(&first, "needle one\n").unwrap();
    fs::write(&second, "needle two\n").unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();

    app.open_global_search("needle", SearchMode::Insensitive);
    let search_buffer = app.active().buffer;
    assert!(app.active_buffer().is_workspace_search());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.active_buffer().path.as_deref(), Some(first.as_path()));
    assert!(!app.closed_buffers.contains(&search_buffer));

    key(&mut app, KeyCode::Char('o'), Modifiers::ALT);
    assert_eq!(app.active().buffer, search_buffer);

    app.open_global_search("two", SearchMode::Sensitive);
    assert_eq!(app.active().buffer, search_buffer);
    assert_eq!(
        app.buffers
            .iter()
            .enumerate()
            .filter(|(index, buffer)| {
                !app.closed_buffers.contains(index) && buffer.is_workspace_search()
            })
            .count(),
        1
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn workspace_search_offers_the_same_flavours_as_the_buffer() {
    let directory = temporary_directory().join(format!(
        "runyte-workspace-flavours-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("example.txt"),
        "Needle here\nneedle there\nnee(dle escaped\n",
    )
    .unwrap();

    let matches = |app: &App| {
        (0..app.active_buffer().len_lines())
            .filter(|row| {
                app.active_buffer()
                    .workspace_search_target_at(*row)
                    .is_some()
            })
            .count()
    };

    let mut app = App::new(Config::default(), None).unwrap();
    app.project_root = directory.clone();

    type_text(&mut app, " /s");
    type_text(&mut app, "needle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(matches(&app), 2, "ignoring case finds both spellings");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);

    // Literal workspace search escapes the pattern; the regex flavour does
    // not, which is the whole difference between the two.
    type_text(&mut app, " /s");
    type_text(&mut app, "nee(dle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(matches(&app), 1);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);

    type_text(&mut app, " //");
    type_text(&mut app, "nee(dle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status_error, "an unclosed group is reported, not found");

    type_text(&mut app, " //");
    type_text(&mut app, "nee.dle");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(matches(&app), 1, "Space / / is the regex workspace search");

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn remaining_multi_selection_bindings_use_regex_and_rotate_contents() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "a1 a2 b");
    press(&mut app, '%');
    press(&mut app, '/');
    type_text(&mut app, r"a\d");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.active().selection.len(), 2);

    app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::point(1), Range::point(4)], 0);
    key(&mut app, KeyCode::Char(')'), Modifiers::ALT);
    assert_eq!(text(&app), "a2 a1 b");
}

fn smart_newline_config() -> Config {
    let mut config = Config::default();
    config.editor.smart_newline = true;
    config
}

#[test]
fn syntax_newline_indentation_is_one_pre_edit_multi_caret_transaction() {
    let path = temporary("syntax-indent.rs");
    let original = "fn outer() {\n    if ready {\n    }\n}\n";
    fs::write(&path, original).unwrap();
    let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
    app.mode = Mode::Insert;
    let first = app.buffers[0].line_to_offset(0) + app.buffers[0].line_len(0);
    let second = app.buffers[0].line_to_offset(1) + app.buffers[0].line_len(1);
    app.replace_active_selection(Selection::new(
        vec![Range::point(first), Range::point(second)],
        0,
    ));

    app.edit_newline();

    assert_eq!(
        text(&app),
        "fn outer() {\n    \n    if ready {\n        \n    }\n}\n"
    );
    app.undo();
    assert_eq!(text(&app), original, "both carets must share one undo step");
    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_newline_extra_level_uses_the_configured_indent_style() {
    let path = temporary("syntax-indent-style.rs");
    let original = "fn outer() {\n    if ready {\n    }\n}\n";
    fs::write(&path, original).unwrap();
    for (style, added) in [
        (crate::config::IndentStyle::Spaces, "        "),
        (crate::config::IndentStyle::Tabs, "    \t"),
    ] {
        let mut config = smart_newline_config();
        config.editor.indent = style;
        let mut app = App::new(config, Some(path.clone())).unwrap();
        app.mode = Mode::Insert;
        let caret = app.buffers[0].line_to_offset(1) + app.buffers[0].line_len(1);
        app.replace_active_selection(Selection::point(caret));

        app.edit_newline();
        assert_eq!(
            text(&app),
            format!("fn outer() {{\n    if ready {{\n{added}\n    }}\n}}\n"),
            "{style:?}"
        );
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn smart_newline_preserves_crlf_and_uses_its_syntax_indent() {
    let path = temporary("syntax-indent-crlf.rs");
    let original = "fn outer() {\r\n    if ready {\r\n    }\r\n}\r\n";
    fs::write(&path, original).unwrap();
    let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
    app.mode = Mode::Insert;
    let caret = app.buffers[0].line_to_offset(1) + app.buffers[0].line_len(1);
    app.replace_active_selection(Selection::point(caret));

    app.edit_newline();

    assert_eq!(
        text(&app),
        "fn outer() {\r\n    if ready {\r\n        \r\n    }\r\n}\r\n"
    );
    app.undo();
    assert_eq!(text(&app), original);
    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_newline_inside_a_block_keeps_the_rows_own_indentation() {
    // Enter on an ordinary row adds nothing: the row's leading whitespace
    // already carries every enclosing level. Counting the enclosing block
    // again stepped one level deeper on every press.
    for (name, original, row) in [
        ("inside-block.yaml", "root:\n  a: 1\n  b: 2\n", 1),
        ("inside-block.yaml", "a: 1\nb: 2\n", 0),
        (
            "inside-block.jsonc",
            "{\n  // note\n  \"a\": 1,\n  \"b\": 2\n}\n",
            2,
        ),
        (
            "inside-block.rs",
            "fn f() {\n    let a = 1;\n    let b = 2;\n}\n",
            1,
        ),
        ("inside-block.py", "def f():\n    a = 1\n    b = 2\n", 1),
        ("inside-block.mk", "all:\n\t@echo ok\n\t@echo done\n", 1),
    ] {
        let path = temporary(name);
        fs::write(&path, original).unwrap();
        let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
        app.mode = Mode::Insert;
        let caret = app.buffers[0].line_to_offset(row) + app.buffers[0].line_len(row);
        app.replace_active_selection(Selection::point(caret));

        app.edit_newline();

        let line = app.buffers[0].line_string(row);
        let indent: String = line
            .chars()
            .take_while(|character| matches!(character, ' ' | '\t'))
            .collect();
        assert_eq!(
            app.buffers[0].line_string(row + 1),
            indent,
            "{name}: {original:?}"
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn syntax_newline_adds_one_level_below_a_row_that_opens_a_block() {
    // `row_indent` is the opening row's own indentation; one default
    // four-space level goes on top of it.
    for (name, original, row, row_indent) in [
        ("opens-block.yaml", "root:\n  a: 1\n", 0, ""),
        ("opens-block.yaml", "a: |\n  text\n", 0, ""),
        (
            "opens-block.json",
            "{\n  \"a\": {\n    \"b\": 1\n  }\n}\n",
            1,
            "  ",
        ),
        (
            "opens-block.py",
            "def f():\n    if x:\n        a()\n    elif y:\n        b()\n    else:\n        c()\n",
            3,
            "    ",
        ),
        (
            "opens-block.py",
            "def f():\n    try:\n        a()\n    except E:\n        b()\n    finally:\n        c()\n",
            5,
            "    ",
        ),
        (
            "opens-block.sh",
            "if a; then\n    b\nelse\n    c\nfi\n",
            2,
            "",
        ),
        (
            "opens-block.lua",
            "if a then\n    b()\nelseif c then\n    d()\nend\n",
            2,
            "",
        ),
    ] {
        let path = temporary(name);
        fs::write(&path, original).unwrap();
        let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
        app.mode = Mode::Insert;
        let caret = app.buffers[0].line_to_offset(row) + app.buffers[0].line_len(row);
        app.replace_active_selection(Selection::point(caret));

        app.edit_newline();

        assert_eq!(
            app.buffers[0].line_string(row + 1),
            format!("{row_indent}    "),
            "{name}: {original:?}"
        );
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn smart_newline_uses_the_required_make_recipe_tab() {
    let path = temporary("syntax-indent.mk");
    let original = "all:\n";
    fs::write(&path, original).unwrap();
    for style in [
        crate::config::IndentStyle::Spaces,
        crate::config::IndentStyle::Tabs,
    ] {
        let mut config = smart_newline_config();
        config.editor.indent = style;
        let mut app = App::new(config, Some(path.clone())).unwrap();
        app.mode = Mode::Insert;
        let caret = app.buffers[0].line_len(0);
        app.replace_active_selection(Selection::point(caret));

        app.edit_newline();

        assert_eq!(text(&app), "all:\n\t\n");
        app.undo();
        assert_eq!(text(&app), original);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_newline_mid_line_and_unterminated_eof_degrade_without_losing_prefix() {
    let path = temporary("syntax-indent-positions.rs");
    fs::write(&path, "fn outer() {\n    let value = 1;\n    tail").unwrap();
    let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
    app.mode = Mode::Insert;

    let middle = app.buffers[0].line_to_offset(1) + 7;
    app.replace_active_selection(Selection::point(middle));
    app.edit_newline();
    assert_eq!(
        text(&app),
        "fn outer() {\n    let\n     value = 1;\n    tail"
    );

    let eof = app.active_buffer().len_chars();
    app.replace_active_selection(Selection::point(eof));
    app.edit_newline();
    assert!(
        text(&app).ends_with("    tail\n    "),
        "an unterminated final row keeps its exact prefix as the safe fallback"
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn syntax_newline_multiline_selection_uses_normalized_insertion_row_in_both_directions() {
    let path = temporary("syntax-indent-selection.rs");
    let original = "fn outer() {\n    one();\n        two();\n}\n";
    fs::write(&path, original).unwrap();
    let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
    app.mode = Mode::Insert;
    let from = app.buffers[0].line_to_offset(1) + 4;
    let to = app.buffers[0].line_to_offset(2) + 8;

    app.replace_active_selection(Selection::single(Range::new(from, to)));
    app.edit_newline();
    let forward = text(&app);
    app.undo();
    assert_eq!(text(&app), original);

    app.replace_active_selection(Selection::single(Range::new(to, from)));
    app.edit_newline();
    assert_eq!(text(&app), forward);
    // Row 1 is the insertion row: its four spaces, not row 2's eight, and no
    // extra level because nothing opens on it.
    assert_eq!(forward, "fn outer() {\n    \n    two();\n}\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn newline_inside_leading_whitespace_preserves_the_tail_indentation() {
    for (column, expected) in [
        (0, "\n    foo\n    bar\n"),
        (2, "  \n    foo\n    bar\n"),
        (4, "    \n    foo\n    bar\n"),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "    foo\n    bar\n");
        app.mode = Mode::Insert;
        app.replace_active_selection(Selection::point(column));

        app.edit_newline();

        assert_eq!(text(&app), expected, "caret column {column}");
    }
}

#[test]
fn smart_newline_aligns_list_continuations_under_their_content() {
    for (line, expected_indent) in [
        ("- bullet", "  "),
        ("* bullet", "  "),
        ("+ bullet", "  "),
        ("1. numbered", "   "),
        ("10285. numbered", "       "),
        ("a. lettered", "   "),
        ("A. lettered", "   "),
        ("I. roman", "   "),
        ("II. roman", "    "),
        ("MCMLXXXIV. roman", "           "),
        ("    - nested", "      "),
        ("\t1. nested after a tab", "\t   "),
        ("        + nested", "          "),
        ("            a. nested", "               "),
    ] {
        let mut config = smart_newline_config();
        config.editor.scratch_markdown = false;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, line);
        app.mode = Mode::Insert;
        app.replace_active_selection(Selection::point(app.active_buffer().len_chars()));

        app.edit_newline();

        assert_eq!(text(&app), format!("{line}\n{expected_indent}"), "{line}");
    }
}

#[test]
fn smart_newline_keeps_following_continuation_lines_aligned() {
    let mut config = smart_newline_config();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "10285. numbered");
    app.mode = Mode::Insert;
    app.replace_active_selection(Selection::point(app.active_buffer().len_chars()));

    app.edit_newline();
    app.insert_text("continued");
    app.edit_newline();

    assert_eq!(text(&app), "10285. numbered\n       continued\n       ",);
}

#[test]
fn smart_newline_ignores_prose() {
    for prose in [
        "Hello. prose",
        "civil. rights",
        "mix. ingredients",
        "IIV. invalid",
    ] {
        let mut app = App::new(smart_newline_config(), None).unwrap();
        seed(&mut app, prose);
        app.mode = Mode::Insert;
        app.replace_active_selection(Selection::point(app.active_buffer().len_chars()));
        app.edit_newline();
        assert_eq!(text(&app), format!("{prose}\n"), "{prose}");
    }
}

#[test]
fn disabled_smart_newline_keeps_leading_indent_without_list_alignment() {
    for (line, expected) in [
        ("1. First line", "1. First line\n"),
        ("   Second line", "   Second line\n   "),
        ("    - nested", "    - nested\n    "),
        ("\t1. nested after a tab", "\t1. nested after a tab\n\t"),
    ] {
        let mut config = Config::default();
        config.editor.smart_newline = false;
        let mut app = App::new(config, None).unwrap();
        seed(&mut app, line);
        app.mode = Mode::Insert;
        app.replace_active_selection(Selection::point(app.active_buffer().len_chars()));

        app.edit_newline();

        assert_eq!(text(&app), expected, "{line}");
    }

    let mut config = Config::default();
    config.editor.smart_newline = false;
    let mut crlf = App::new(config, None).unwrap();
    seed(&mut crlf, "   alpha\r\nnext");
    crlf.mode = Mode::Insert;
    let caret = crlf.active_buffer().line_len(0);
    crlf.replace_active_selection(Selection::point(caret));

    crlf.edit_newline();

    assert_eq!(text(&crlf), "   alpha\r\n   \r\nnext");
}

#[test]
fn disabled_smart_newline_does_not_add_syntax_indentation() {
    let path = temporary("disabled-smart-newline.rs");
    fs::write(&path, "fn outer() {\n    if ready {\n    }\n}\n").unwrap();
    let mut config = Config::default();
    config.editor.smart_newline = false;
    let mut app = App::new(config, Some(path.clone())).unwrap();
    app.mode = Mode::Insert;
    let caret = app.buffers[0].line_to_offset(1) + app.buffers[0].line_len(1);
    app.replace_active_selection(Selection::point(caret));

    app.edit_newline();

    assert_eq!(text(&app), "fn outer() {\n    if ready {\n    \n    }\n}\n");
    fs::remove_file(path).unwrap();
}

/// View alignment moves the pane rather than the caret: the same line ends up
/// at the top, the middle, or the bottom of the viewport without the document
/// position changing.
#[test]
fn view_alignment_places_the_cursor_line_at_the_top_middle_or_bottom() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.config.editor.soft_wrap = false;
    let document = (0..60).fold(String::new(), |mut text, line| {
        text.push_str(&format!("line {line}\n"));
        text
    });
    seed(&mut app, &document);
    let viewport = app.viewport_height();
    assert_eq!(viewport, 20, "the default viewport this test counts in");
    set_cursor(&mut app, 30, 0);

    for (key, expected) in [
        ('t', 30),
        ('b', 30 - (viewport - 1)),
        ('z', 30 - viewport / 2),
    ] {
        press(&mut app, 'z');
        press(&mut app, key);
        assert_eq!(app.active().scroll_row, expected, "z{key}");
        assert_eq!(cursor(&app), Position::new(30, 0), "z{key} moved the caret");
    }
}

/// Aligning the middle is the horizontal half of the same idea, and is the one
/// alignment measured against the pane's width rather than its height.
#[test]
fn aligning_the_middle_centers_the_cursor_column_in_the_pane_width() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, &"x".repeat(400));
    set_cursor(&mut app, 0, 200);

    press(&mut app, 'z');
    press(&mut app, 'm');

    assert_eq!(app.active().scroll_col, 200 - 80 / 2);
    assert_eq!(cursor(&app), Position::new(0, 200));

    set_cursor(&mut app, 0, 10);
    press(&mut app, 'z');
    press(&mut app, 'm');
    assert_eq!(
        app.active().scroll_col,
        0,
        "a column nearer the start than half a pane cannot scroll behind itself"
    );
}

/// Under soft wrap the alignment is resolved in screen rows, so the pane
/// starts part-way through a line and remembers which of its segments that is.
#[test]
fn soft_wrapped_alignment_and_scrolling_are_measured_in_wrapped_segments() {
    let mut config = Config::default();
    config.editor.soft_wrap = true;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "aaaaaa\nbbbbbb\ncccccc");
    app.active_mut().wrap_width = 3;

    // Six screen rows in a twenty-row viewport, so the top alignment is the
    // only one with anywhere to go.
    set_cursor(&mut app, 2, 3);
    press(&mut app, 'z');
    press(&mut app, 't');
    assert_eq!(
        (app.active().scroll_row, app.active().scroll_wrap),
        (2, 1),
        "the pane starts at the second segment of the last line"
    );

    press(&mut app, 'z');
    press(&mut app, 'k');
    assert_eq!(
        (app.active().scroll_row, app.active().scroll_wrap),
        (2, 0),
        "one screen row back is the earlier segment of the same line"
    );

    press(&mut app, 'z');
    press(&mut app, 'k');
    assert_eq!(
        (app.active().scroll_row, app.active().scroll_wrap),
        (1, 1),
        "the row before it is entered at its last segment, not its first"
    );

    press(&mut app, 'z');
    press(&mut app, 'j');
    assert_eq!((app.active().scroll_row, app.active().scroll_wrap), (2, 0));
}

/// Without soft wrap a screen row is a line, so scrolling the view is a row at
/// a time in both directions and stops at the document's own edges.
#[test]
fn scrolling_the_view_without_soft_wrap_moves_one_line_and_stops_at_the_top() {
    let mut config = Config::default();
    config.editor.soft_wrap = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "one\ntwo\nthree\nfour\n");
    app.active_mut().scroll_row = 2;

    press(&mut app, 'z');
    press(&mut app, 'k');
    assert_eq!(app.active().scroll_row, 1);

    press(&mut app, 'z');
    press(&mut app, 'k');
    assert_eq!(app.active().scroll_row, 0);

    press(&mut app, 'z');
    press(&mut app, 'k');
    assert_eq!(app.active().scroll_row, 0, "the first line is the top");

    press(&mut app, 'z');
    press(&mut app, 'j');
    assert_eq!(app.active().scroll_row, 1);
}

#[test]
fn buffer_picker_closes_hidden_buffers_across_filter_preserving_visible_and_dirty() {
    let directory = temporary("close-hidden-buffers");
    fs::create_dir_all(&directory).unwrap();
    for name in ["visible.txt", "hidden.txt", "dirty.txt"] {
        fs::write(directory.join(name), "original").unwrap();
    }
    let mut app = App::new(Config::default(), Some(directory.join("hidden.txt"))).unwrap();
    let hidden = app.active().buffer;
    app.open_file(directory.join("dirty.txt")).unwrap();
    let dirty = app.active().buffer;
    app.apply_to_buffer(dirty, &Transaction::insert(0, "unsaved "));
    app.open_file(directory.join("visible.txt")).unwrap();
    let visible = app.active().buffer;
    app.open_buffer_picker();
    for character in "visible".chars() {
        press(&mut app, character);
    }
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let menu = app.buffer_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|action| *action == BufferAction::CloseHidden)
        .unwrap();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.closed_buffers.contains(&hidden));
    assert!(!app.closed_buffers.contains(&dirty));
    assert!(!app.closed_buffers.contains(&visible));
    assert!(app.buffers[dirty].dirty);
    assert_eq!(app.active().buffer, visible);
    assert_eq!(app.list.as_ref().unwrap().filter, "visible");
    assert_eq!(
        fs::read_to_string(directory.join("dirty.txt")).unwrap(),
        "original"
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn syntax_newline_adds_a_level_exactly_below_rows_that_open_one() {
    // (file, text, row Enter is pressed at the end of, whether the new row
    // is one level deeper than that row). The opening rows include ones
    // whose construct began on an earlier row, has no body yet, or does
    // not parse, which only the token ending the row identifies.
    let cases: &[(&str, &str, usize, bool)] = &[
        ("p.go", "func f() {\n    a()\n}\n", 0, true),
        ("p.go", "type S struct {\n    x int\n}\n", 0, true),
        ("p.go", "type I interface {\n    F()\n}\n", 0, true),
        ("p.go", "var x = S{\n    x: 1,\n}\n", 0, true),
        (
            "p.go",
            "func f() {\n    select {\n    case <-c:\n        a()\n    }\n}\n",
            1,
            false,
        ),
        (
            "p.swift",
            "func f() {\n    switch x {\n    case 1:\n        a()\n    default:\n        b()\n    }\n}\n",
            1,
            false,
        ),
        (
            "p.swift",
            "if a {\n    b()\n} else {\n    c()\n}\n",
            2,
            true,
        ),
        ("p.swift", "class C {\n    var x = 1\n}\n", 0, true),
        ("p.swift", "let f = {\n    print(1)\n}\n", 0, true),
        ("p.py", "def g():\n    if x:\n    y = 1\n", 1, true),
        ("p.py", "def f():\n    if x\n    y = 1\n", 1, false),
        // Recovery inserts a MISSING colon after a(), not after case 1.
        (
            "p.go",
            "package p\nfunc f() {\n    switch x {\n    case 1\n        a()\n    }\n}\n",
            4,
            false,
        ),
        ("p.py", "def g():\n    for i in r:\n    y = 1\n", 1, true),
        (
            "p.py",
            "class C:\n    def f(self):\n    def g(self):\n        pass\n",
            1,
            true,
        ),
        (
            "p.py",
            "def f(\n    a,\n    b) -> int:\n    return a\n",
            2,
            true,
        ),
        (
            "p.py",
            "def f(\n    a,\n    b,\n) -> int:\n    return a\n",
            3,
            true,
        ),
        ("p.py", "with open(\n    x\n) as f:\n    pass\n", 2, true),
        ("p.py", "d = {\"a\": 1, \"b\": 2}\nx = 1\n", 0, false),
        ("p.py", "def f():\n    return 1  # done\n", 1, false),
        ("p.py", "def f():  # note\n    return 1\n", 0, true),
        ("p.yaml", "root:\n  a: 1\n  newkey:\n  b: 2\n", 2, true),
        ("p.yaml", "a: 1\nnewkey:\nb: 2\n", 1, true),
        ("p.yaml", "a: 1\nb: 2\n", 0, false),
        ("p.yaml", "url: http://x.y\nb: 2\n", 0, false),
        (
            "p.swift",
            "func f() {\n    if a {\n        b()\n    }\n}\n",
            1,
            true,
        ),
        (
            "p.swift",
            "func f() {\n    for x in y {\n        b()\n    }\n}\n",
            1,
            true,
        ),
        (
            "p.swift",
            "func f() {\n    guard a else {\n        return\n    }\n}\n",
            1,
            true,
        ),
        ("p.swift", "func f() {\n    b()\n}\n", 1, false),
        (
            "p.rs",
            "fn f() {\n    let s = Foo {\n        a: 1,\n    };\n}\n",
            1,
            true,
        ),
        (
            "p.rs",
            "fn f() {\n    let s = Foo {\n        a: 1,\n    };\n}\n",
            2,
            false,
        ),
        (
            "p.rs",
            "mod m {\n    enum E {\n        A,\n    }\n}\n",
            1,
            true,
        ),
        (
            "p.rs",
            "impl S {\n    fn new(\n        a: u8,\n    ) -> Self {\n        S\n    }\n}\n",
            1,
            true,
        ),
        (
            "p.rs",
            "impl S {\n    fn new(\n        a: u8,\n    ) -> Self {\n        S\n    }\n}\n",
            3,
            true,
        ),
        (
            "p.rs",
            "fn f() {\n    match x {\n        A =>\n            1,\n    }\n}\n",
            2,
            true,
        ),
        ("p.rs", "fn f() {\n    let a = 1; // note {\n}\n", 1, false),
        ("p.rs", "fn f() { // note\n    a();\n}\n", 0, true),
        (
            "p.go",
            "func f() {\n    g(\n        1,\n    )\n}\n",
            1,
            true,
        ),
        (
            "p.go",
            "func f() {\n    switch x {\n    case 1:\n        a()\n    default:\n        b()\n    }\n}\n",
            1,
            false,
        ),
        (
            "p.go",
            "func f() {\n    switch x {\n    case 1:\n        a()\n    default:\n        b()\n    }\n}\n",
            2,
            true,
        ),
        (
            "p.go",
            "func f() {\n    switch x {\n    case 1:\n        a()\n    default:\n        b()\n    }\n}\n",
            3,
            false,
        ),
        (
            "p.go",
            "func f() {\n    switch x {\n    case 1:\n        a()\n    default:\n        b()\n    }\n}\n",
            4,
            true,
        ),
        (
            "p.go",
            "func f() {\n    select {\n    case <-c:\n        a()\n    }\n}\n",
            2,
            true,
        ),
        ("p.go", "var (\n    a = 1\n)\n", 0, true),
        (
            "p.c",
            "int f() {\n    switch (x) {\n    case 1:\n        a();\n    default:\n        b();\n    }\n}\n",
            2,
            true,
        ),
        (
            "p.c",
            "int f() {\n    switch (x) {\n    case 1:\n        a();\n    default:\n        b();\n    }\n}\n",
            4,
            true,
        ),
        (
            "p.c",
            "int f() {\n    switch (x) {\n    case 1:\n        a();\n    default:\n        b();\n    }\n}\n",
            3,
            false,
        ),
        ("p.c", "int f() {\n    g(\n        1);\n}\n", 1, true),
        (
            "p.js",
            "function f() {\n    switch (x) {\n        case 1:\n            a();\n        default:\n            b();\n    }\n}\n",
            2,
            true,
        ),
        (
            "p.js",
            "function f() {\n    switch (x) {\n        case 1:\n            a();\n        default:\n            b();\n    }\n}\n",
            4,
            true,
        ),
        (
            "p.js",
            "function f() {\n    return (\n        1\n    );\n}\n",
            1,
            true,
        ),
        (
            "p.js",
            "function f() {\n    return (\n        <div>\n            <span>x</span>\n        </div>\n    );\n}\n",
            2,
            true,
        ),
        (
            "p.jsx",
            "const a = (\n    <div>\n        x\n    </div>\n);\n",
            1,
            true,
        ),
        (
            "p.java",
            "class D {\n    void f(int x) {\n        switch (x) {\n            case 1:\n                a();\n            default:\n                b();\n        }\n    }\n}\n",
            3,
            true,
        ),
        (
            "p.java",
            "class D {\n    void f(int x) {\n        switch (x) {\n            case 1:\n                a();\n            default:\n                b();\n        }\n    }\n}\n",
            5,
            true,
        ),
        (
            "p.java",
            "class D {\n    void g(\n        int a) {\n    }\n}\n",
            1,
            true,
        ),
        (
            "p.html",
            "<main>\n    <div\n        class=\"x\">\n        y\n    </div>\n</main>\n",
            2,
            true,
        ),
        (
            "p.html",
            "<main>\n    <img src=\"x\">\n    <p>y</p>\n</main>\n",
            1,
            false,
        ),
        ("p.sh", "if a\nthen\n    b\nfi\n", 1, true),
        (
            "p.lua",
            "local function f(\n    a,\n    b)\n    return a\nend\n",
            0,
            true,
        ),
        (
            "p.kt",
            "fun f() {\n    when (x) {\n        else ->\n            a()\n    }\n}\n",
            2,
            true,
        ),
        (
            "p.cmake",
            "if(A)\n    message(x)\nelse()\n    message(y)\nendif()\n",
            2,
            true,
        ),
        (
            "p.cmake",
            "if(A)\n    message(x)\nelse()\n    message(y)\nendif()\n",
            1,
            false,
        ),
        (
            "p.cpp",
            "class A {\npublic:\n    int x;\n    int y : 3;\n};\n",
            1,
            true,
        ),
        (
            "p.cpp",
            "class A {\npublic:\n    int x;\n    int y : 3;\n};\n",
            2,
            false,
        ),
        ("p.yaml", "root:\n  a: 1\n  b: 2\n", 0, true),
        ("p.yaml", "root:\n  a: 1\n  b: 2\n", 1, false),
        ("p.yaml", "a: |\n  text\nb: 2\n", 0, true),
        (
            "p.json",
            "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": 2\n  }\n}\n",
            1,
            false,
        ),
        (
            "p.json",
            "{\n  \"a\": 1,\n  \"b\": {\n    \"c\": 2\n  }\n}\n",
            2,
            true,
        ),
        (
            "p.rs",
            "fn f() {\n    let a = 1;\n    if x {\n        y();\n    } else {\n        z();\n    }\n}\n",
            1,
            false,
        ),
        (
            "p.rs",
            "fn f() {\n    let a = 1;\n    if x {\n        y();\n    } else {\n        z();\n    }\n}\n",
            4,
            true,
        ),
        (
            "p.py",
            "def f():\n    if x:\n        a = 1\n    elif y:\n        b = 2\n    else:\n        c = 3\n",
            2,
            false,
        ),
        (
            "p.py",
            "def f():\n    if x:\n        a = 1\n    elif y:\n        b = 2\n    else:\n        c = 3\n",
            5,
            true,
        ),
        ("p.mk", "all:\n\t@echo ok\n\t@echo done\n", 0, true),
        ("p.mk", "all:\n\t@echo ok\n\t@echo done\n", 1, false),
        ("p.html", "<main>\n    <p>x</p>\n</main>\n", 1, false),
        ("p.html", "<main>\n    <div>\n</main>\n", 1, true),
        (
            "p.html",
            "<main>\n    <br>\n    <p>y</p>\n</main>\n",
            1,
            false,
        ),
        (
            "p.html",
            "<main>\n    <ul>\n        <li>a</li>\n    </ul>\n</main>\n",
            1,
            true,
        ),
        ("p.ini", "[editor]\nname=runyte\ncolor=blue\n", 1, false),
        ("p.css", "main {\n    color: red;\n}\n", 1, false),
        ("p.toml", "values = [\n    1,\n    2,\n]\n", 1, false),
    ];
    let mut failures = Vec::new();
    for (name, original, row, expect) in cases {
        let path = temporary(name);
        fs::write(&path, original).unwrap();
        let mut app = App::new(smart_newline_config(), Some(path.clone())).unwrap();
        app.mode = Mode::Insert;
        let caret = app.buffers[0].line_to_offset(*row) + app.buffers[0].line_len(*row);
        app.replace_active_selection(Selection::point(caret));
        let indent = |line: String| -> String {
            line.chars()
                .take_while(|character| matches!(character, ' ' | '\t'))
                .collect()
        };
        let before = indent(app.buffers[0].line_string(*row));
        app.edit_newline();
        let after = indent(app.buffers[0].line_string(row + 1));
        let expected = if *expect {
            format!(
                "{before}{}",
                if name.ends_with(".mk") { "\t" } else { "    " }
            )
        } else {
            before.clone()
        };
        if after != expected {
            failures.push(format!(
                "{name} row {row} {:?}: expected a level: {expect}, got {before:?} -> {after:?}",
                original.lines().nth(*row).unwrap()
            ));
        }
        fs::remove_file(path).unwrap();
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

fn configurable_path_menu(keys: &str) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let section = serde_yaml::from_str(keys).unwrap();
    let compiled = crate::keymap::configured::compile(&section, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(compiled.keymap);
    app.path_popup = Some(PathPopup {
        path: "example.txt".into(),
    });
    app
}

#[test]
fn configurable_path_actions_preserve_nested_ownership_and_structural_choices() {
    let mut app = configurable_path_menu(
        "control-tables: {path: {Any-Tab: null, F9: open-actions, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F7: cancel}, path-actions: {j: null, Any-Down: null, Any-Ctrl-n: null, F8: next, k: null, Any-Up: null, Any-Ctrl-p: null, Any-BackTab: null, F6: previous, Any-Enter: null, F5: accept, Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F7: cancel}}",
    );
    for code in [KeyCode::Tab, KeyCode::Escape, KeyCode::Char(' ')] {
        key(&mut app, code, Modifiers::NONE);
    }
    assert!(app.path_popup.is_some());
    assert!(app.path_action_menu.is_none());
    key(&mut app, KeyCode::Function(9), Modifiers::NONE);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    press(&mut app, 'j');
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 0);
    key(&mut app, KeyCode::Function(8), Modifiers::ALT);
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 0);
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 1);
    let snapshots = app.overlay_snapshots();
    let snapshot = snapshots
        .iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::PathActions)
        .unwrap();
    assert!(snapshot.actions.iter().any(|a| a.key_hint.contains("F8")));
    assert!(snapshot.actions.iter().any(|a| a.key_hint == "F7"));
    for code in [KeyCode::Escape, KeyCode::Tab, KeyCode::Char(' ')] {
        key(&mut app, code, Modifiers::NONE);
    }
    assert!(app.path_action_menu.is_some());
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert!(app.path_action_menu.is_none());
    assert!(app.path_popup.is_some());
    key(&mut app, KeyCode::Function(9), Modifiers::NONE);
    key(
        &mut app,
        KeyCode::Char('r'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(app.path_popup.is_none());
    assert_eq!(app.registers.get(&'"').unwrap().text, "example.txt");
    app.path_popup = Some(PathPopup {
        path: "second.txt".into(),
    });
    key(&mut app, KeyCode::Function(9), Modifiers::NONE);
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.path_action_menu.is_some());
    key(&mut app, KeyCode::Function(5), Modifiers::NONE);
    assert_eq!(app.registers.get(&'"').unwrap().text, "second.txt");
    app.path_popup = Some(PathPopup {
        path: "third.txt".into(),
    });
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert!(app.path_popup.is_none());
}

fn simple_context_menu() -> ContextActionMenu {
    use crate::keymap::{BindingScope, ContextAction, Key};
    ContextActionMenu {
        actions: vec![
            ContextAction::buffer(
                BindingScope::Markdown,
                Key::char('a'),
                "up",
                EditorCommand::MoveUp,
            ),
            ContextAction::buffer(
                BindingScope::Markdown,
                Key::char('b'),
                "down",
                EditorCommand::MoveDown,
            ),
        ],
        selected: 0,
    }
}

#[test]
fn configurable_context_actions_keep_choices_and_do_not_leak_removed_keys() {
    let mut app = configurable_path_menu(
        "control-tables: {context-actions: {j: null, Any-Down: null, Any-Ctrl-n: null, F9: next, k: null, Any-Up: null, Any-Ctrl-p: null, Any-BackTab: null, F8: previous, Any-Enter: null, F7: accept, Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}}",
    );
    app.config.editor.soft_wrap = false;
    app.path_popup = None;
    seed(&mut app, "one\ntwo\nthree");
    app.context_action_menu = Some(simple_context_menu());
    for code in [
        KeyCode::Down,
        KeyCode::Char('j'),
        KeyCode::Escape,
        KeyCode::Tab,
        KeyCode::Char(' '),
        KeyCode::Enter,
    ] {
        key(&mut app, code, Modifiers::NONE);
    }
    key(
        &mut app,
        KeyCode::Char('c'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert_eq!(app.context_action_menu.as_ref().unwrap().selected, 0);
    assert_eq!(app.active().selection.primary().head, 0);
    key(&mut app, KeyCode::Function(9), Modifiers::NONE);
    assert_eq!(app.context_action_menu.as_ref().unwrap().selected, 1);
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert!(app.context_action_menu.is_none());
    assert_eq!(app.active().selection.primary().head, 4);
    app.context_action_menu = Some(simple_context_menu());
    press(&mut app, 'a');
    assert!(app.context_action_menu.is_none());
    assert_eq!(app.active().selection.primary().head, 0);
    assert_eq!(text(&app), "one\ntwo\nthree");
}

#[test]
fn configured_leader_is_an_inherited_menu_cancel_without_rewriting_other_owners() {
    let mut app = configurable_path_menu(
        "variables: {Leader: F12}\ncontrol-tables: {path-actions: {Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}}",
    );
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert!(
        app.path_action_menu.is_some(),
        "removed cancel also removes leader dismissal"
    );
    app.path_action_menu = None;
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert!(
        app.path_popup.is_none(),
        "bare popup retains inherited leader cancellation"
    );
    app.context_action_menu = Some(simple_context_menu());
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert!(app.context_action_menu.is_none());
}

#[test]
fn macro_replay_cancel_preserves_modifiers_and_ignores_other_input() {
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        for code in [KeyCode::Escape, KeyCode::Char('c'), KeyCode::Char(' ')] {
            let mut app = App::new(Config::default(), None).unwrap();
            app.macros
                .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
            app.replay_macro('a', 999_999).unwrap();
            let key = KeyStroke::new(code, modifiers);
            app.handle_key(key).unwrap();
            assert_eq!(
                app.macro_replay_pending(),
                // D25: Shift is ignored on `Ctrl-c` as on any letter.
                !(code == KeyCode::Escape || key.canonical_for_binding() == KeyStroke::ctrl('c')),
                "{key:?}"
            );
        }
    }
}

#[test]
fn macro_replay_cancel_remaps_removes_and_reports_effective_aliases() {
    for aliases in [", F8: cancel", ""] {
        let mut app = App::new(Config::default(), None).unwrap();
        let source = format!(
            "variables: {{Leader: F8}}\ncontrol-tables: {{macro-running: {{Any-Esc: null, Ctrl-c: null{aliases}}}}}"
        );
        let result = crate::keymap::configured::compile(
            &serde_yaml::from_str(&source).unwrap(),
            crate::keymap::default_keymap(),
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        app.set_keymap(result.keymap);
        app.macros
            .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
        app.replay_macro('a', 999_999).unwrap();
        let label = if aliases.is_empty() { "unbound" } else { "F8" };
        assert!(
            app.status.ends_with(&format!("{label} cancels")),
            "{}",
            app.status
        );
        for key in [
            KeyStroke::plain(KeyCode::Escape),
            KeyStroke::ctrl('c'),
            KeyStroke::char(' '),
        ] {
            app.handle_key(key).unwrap();
            assert!(app.macro_replay_pending());
        }
        app.handle_input(InputEvent::Text("F8".into())).unwrap();
        assert!(app.macro_replay_pending());
        app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
            .unwrap();
        assert_eq!(app.macro_replay_pending(), aliases.is_empty());
    }
}

fn configured_hover(source: &str, rows: usize) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let result = crate::keymap::configured::compile(
        &serde_yaml::from_str(source).unwrap(),
        crate::keymap::default_keymap(),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    app.set_keymap(result.keymap);
    app.hover = Some(HoverState {
        lines: (0..rows)
            .map(|row| format!("documentation {row}"))
            .collect(),
    });
    app
}

#[test]
fn hover_acceptance_remaps_and_unbound_input_dismisses_then_continues() {
    for binding in [", F8: accept", ""] {
        let source = format!("control-tables: {{hover: {{Enter: null{binding}}}}}");
        let mut app = configured_hover(&source, 20);
        assert_eq!(
            app.hover_accept_label(),
            if binding.is_empty() { "unbound" } else { "F8" }
        );
        app.handle_key(KeyStroke::plain(KeyCode::Enter)).unwrap();
        assert!(app.hover.is_none());
        assert_ne!(app.active_buffer().display_name(), "[documentation]");
        let mut app = configured_hover(&source, 20);
        app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
            .unwrap();
        assert_eq!(
            app.active_buffer().display_name() == "[documentation]",
            !binding.is_empty()
        );
    }
    let mut app = configured_hover("control-tables: {hover: {Enter: null, F8: accept}}", 2);
    assert_eq!(app.hover_accept_label(), "unbound");
    app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
        .unwrap();
    assert_ne!(app.active_buffer().display_name(), "[documentation]");

    let mut app = configured_hover("control-tables: {hover: {Enter: null, F8: accept}}", 20);
    app.mode = Mode::Insert;
    app.handle_key(KeyStroke::char('x')).unwrap();
    assert_eq!(text(&app), "x");
    assert!(app.hover.is_none());
}

#[test]
fn hover_acceptance_respects_pending_sequences_operands_and_leader() {
    for source in [
        "control-tables: {hover: {Enter: null, F8: accept}}",
        "variables: {Leader: F8}\ncontrol-tables: {hover: {Enter: null, F8: accept}}",
    ] {
        let mut app = configured_hover(source, 20);
        press(&mut app, 'g');
        app.hover = Some(HoverState {
            lines: vec!["line".into(); 20],
        });
        assert_eq!(app.hover_accept_label(), "unbound");
        app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
            .unwrap();
        assert_ne!(app.active_buffer().display_name(), "[documentation]");
    }
    let mut app = configured_hover(
        "control-tables: {hover: {Enter: null, x: accept, Ctrl-x: accept}}",
        20,
    );
    seed(&mut app, "abcx");
    press(&mut app, 'f');
    assert!(app.grammar.awaiting_character().is_some());
    app.hover = Some(HoverState {
        lines: vec!["line".into(); 20],
    });
    assert_eq!(app.hover_accept_label(), "unbound");
    press(&mut app, 'x');
    assert_ne!(app.active_buffer().display_name(), "[documentation]");
    assert_eq!(app.active().selection.primary().head, 3);

    let mut app = configured_hover(
        "variables: {Leader: F8}\ncontrol-tables: {hover: {Enter: null, F8: accept}}",
        20,
    );
    assert_eq!(app.hover_accept_label(), "F8");
    app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
        .unwrap();
    assert_eq!(app.active_buffer().display_name(), "[documentation]");
}

#[test]
fn hover_acceptance_reserves_counts_and_preserves_default_modifiers() {
    let result = crate::keymap::configured::compile(
        &serde_yaml::from_str("control-tables: {hover: {Enter: null, '2': accept}}").unwrap(),
        crate::keymap::default_keymap(),
    );
    assert_eq!(result.errors.len(), 1);
    for bits in 0..64 {
        let mut app = configured_hover("{}", 20);
        let modifiers = Modifiers::from_bits(bits).unwrap();
        app.handle_key(KeyStroke::new(KeyCode::Enter, modifiers))
            .unwrap();
        assert_eq!(
            app.active_buffer().display_name() == "[documentation]",
            modifiers.is_empty(),
            "{modifiers:?}"
        );
    }
}

#[test]
fn hover_char_aliases_do_not_take_literal_input_and_covered_hints_are_inert() {
    for mode in [Mode::Insert, Mode::Replace] {
        for alias in ["x", "Meta-x", "Hyper-x"] {
            let mut app = configured_hover(
                &format!("control-tables: {{hover: {{Enter: null, {alias}: accept}}}}"),
                20,
            );
            app.mode = mode;
            assert_eq!(app.hover_accept_label(), "unbound");
            app.handle_key(KeyStroke::parse(alias).unwrap()).unwrap();
            assert_eq!(text(&app), "x");
            assert_ne!(app.active_buffer().display_name(), "[documentation]");
        }
    }
    let mut app = configured_hover("control-tables: {hover: {Enter: null, F8: accept}}", 20);
    app.path_popup = Some(PathPopup {
        path: "example.txt".into(),
    });
    assert_eq!(app.hover_accept_label(), "unbound");
    let hover = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::Hover)
        .unwrap();
    assert_eq!(hover.actions[0].key_hint, "unbound");
    app.handle_key(KeyStroke::plain(KeyCode::Function(8)))
        .unwrap();
    assert_ne!(app.active_buffer().display_name(), "[documentation]");
    app.path_popup = None;
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
    app.replay_macro('a', 999_999).unwrap();
    assert_eq!(app.hover_accept_label(), "unbound");
}

#[test]
fn replayed_hover_acceptance_preserves_legacy_opening_without_advertising_physical_input() {
    for (source, key) in [
        ("{}", KeyStroke::plain(KeyCode::Enter)),
        (
            "control-tables: {hover: {Enter: null, F8: accept}}",
            KeyStroke::plain(KeyCode::Function(8)),
        ),
    ] {
        let mut app = configured_hover(source, 20);
        app.macros.insert('a', vec![InputEvent::Key(key)]);
        app.replay_macro('a', 1).unwrap();
        app.hover = Some(HoverState {
            lines: vec!["line".into(); 20],
        });
        assert_eq!(app.hover_accept_label(), "unbound");
        app.advance_macro_replay().unwrap();
        assert_eq!(app.active_buffer().display_name(), "[documentation]");
    }
}

fn launcher_map(source: &str) -> std::sync::Arc<crate::keymap::Keymap> {
    let result = crate::keymap::configured::compile_configuration(
        &serde_yaml::from_str(source).unwrap(),
        crate::keymap::default_keymap(),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    result.keymap
}

#[test]
fn context_launcher_remaps_releases_tab_and_keeps_native_choices() {
    use crate::keymap::ContextAction;
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "abc");
    let map = launcher_map(
        "key-tables: {context-launcher: {bind: {Tab: null, F8: open-actions}}, text-normal: {bind: {Tab: move-right}}}",
    );
    let map = (*map)
        .clone()
        .with_context_actions(vec![ContextAction::buffer(
            app.key_binding_scope(),
            KeyStroke::char('a'),
            "left",
            EditorCommand::MoveLeft,
        )]);
    app.set_keymap(std::sync::Arc::new(map));
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(app.active().selection.primary().head, 1);
    assert!(app.context_action_menu.is_none());
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.context_action_menu.is_some());
    press(&mut app, 'a');
    assert!(app.context_action_menu.is_none());
    assert_eq!(app.active().selection.primary().head, 0);
}

#[test]
fn context_launcher_preserves_actual_key_fallback_and_count_with_a_server() {
    let (mut app, _, _queue) = super::language::rust_app("abcde");
    super::language::ready_language(&mut app, "rust", crate::lsp::Encoding::Utf16);
    app.set_keymap(launcher_map(
        "key-tables: {context-launcher: {bind: {Tab: null, F8: open-actions}}, text-normal: {bind: {F8: move-right}}}",
    ));
    assert!(app.has_language_server());
    press(&mut app, '2');
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(app.active().selection.primary().head, 2);
    assert!(app.context_action_menu.is_none());
    assert!(app.pending_count().is_none());
}

#[test]
fn context_launcher_removal_and_operand_ownership_do_not_invent_fallback_keys() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_keymap(launcher_map(
        "key-tables: {context-launcher: {bind: {Tab: null, F8: open-actions}}, text-normal: {bind: {F8: move-right}}}",
    ));
    seed(&mut app, "abc");
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(app.status, "No actions available for this selection");
    assert_eq!(app.active().selection.primary().head, 0);
    press(&mut app, 'f');
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(app.status, "expected a character");
    assert!(app.awaiting_character_command().is_none());
    app.set_keymap(launcher_map(
        "key-tables: {context-launcher: {bind: {Tab: null}}, text-normal: {bind: {Tab: move-right}}}",
    ));
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn context_launcher_defaults_keep_exact_tab_modifiers_and_counts_structural() {
    use crate::keymap::ui::{Action, Bindings, Owner};
    let map = Bindings::default();
    for bits in 0..64 {
        let key = KeyStroke::new(KeyCode::Tab, Modifiers::from_bits(bits).unwrap());
        assert_eq!(
            map.lookup(Owner::ContextLauncher, key),
            (bits == 0).then_some(Action::OpenActions)
        );
    }
    let result = crate::keymap::configured::compile(
        &serde_yaml::from_str("control-tables: {context-launcher: {'2': open-actions}}").unwrap(),
        crate::keymap::default_keymap(),
    );
    assert_eq!(result.errors.len(), 1);
    assert_eq!(
        result
            .keymap
            .ui()
            .label(Owner::ContextLauncher, Action::OpenActions),
        "Tab"
    );
}

#[test]
fn authored_window_chords_yield_to_structural_operands_but_factory_aliases_remain() {
    use crate::keymap::native_window::Action;
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_keymap(launcher_map(
        "key-tables: {native-window: {bind: {Ctrl-+: null, 'Ctrl-=': null, Ctrl-x: font-increase}}}",
    ));
    let key = KeyStroke::ctrl('x');
    assert_eq!(
        app.native_window_bindings().lookup(key),
        Some(Action::FontSize(1))
    );
    let captured = app.native_window_bindings();
    seed(&mut app, "abcx");
    press(&mut app, 'f');
    assert!(
        captured
            .with_current_guard(&app.native_window_bindings())
            .lookup(key)
            .is_none()
    );
    assert!(app.native_window_bindings().lookup(key).is_none());
    assert_eq!(
        app.native_window_bindings().lookup(KeyStroke::ctrl('V')),
        Some(Action::PasteText)
    );
    app.handle_key(key).unwrap();
    assert_eq!(app.active().selection.primary().head, 3);
    assert_eq!(
        app.native_window_bindings().lookup(key),
        Some(Action::FontSize(1))
    );
}

#[test]
fn authored_window_chords_yield_to_menu_mnemonics_and_prompt_text() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.set_keymap(launcher_map(
        "key-tables: {native-window: {bind: {Ctrl-+: null, 'Ctrl-=': null, Ctrl-r: font-increase, Ctrl--: null, Super-x: font-decrease}}}",
    ));
    app.path_popup = Some(PathPopup {
        path: "example.txt".into(),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(app.path_action_menu.is_some());
    assert!(
        app.native_window_bindings()
            .lookup(KeyStroke::ctrl('r'))
            .is_none()
    );
    key(&mut app, KeyCode::Char('r'), Modifiers::CONTROL);
    assert_eq!(app.registers.get(&'"').unwrap().text, "example.txt");
    assert!(
        app.native_window_bindings()
            .lookup(KeyStroke::ctrl('r'))
            .is_some()
    );
    press(&mut app, ':');
    // A key with Super types nothing in a prompt (the text rule), so the
    // window keeps its chord there.
    let super_x = KeyStroke::parse("Super-x").unwrap();
    assert!(app.native_window_bindings().lookup(super_x).is_some());
    app.handle_key(super_x).unwrap();
    assert_eq!(app.command, "");
    press(&mut app, 'x');
    assert_eq!(app.command, "x");
}

#[test]
fn clipboard_formats_share_explicit_mode_policy_for_keys_native_and_primitives() {
    for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
        for image in [false, true] {
            for route in 0..4 {
                let root = temporary("clipboard-mode-policy");
                fs::create_dir_all(&root).unwrap();
                let file = root.join("note.md");
                fs::write(&file, "abc").unwrap();
                let mut app = App::new_in_project(Config::default(), Some(file), &root).unwrap();
                app.set_editing_role(mode);
                app.set_system_clipboard(Box::new(if image {
                    ImageClipboard::holding(&png("mode policy"))
                } else {
                    ImageClipboard::text("Z")
                }));
                if route == 3 {
                    app.execute_editor_command(EditorCommand::ClipboardPaste)
                        .unwrap();
                } else {
                    let input = match route {
                        0 => InputEvent::Key(KeyStroke::ctrl('v')),
                        1 => InputEvent::Key(KeyStroke {
                            code: KeyCode::Char('v'),
                            modifiers: Modifiers::ALT,
                        }),
                        _ => InputEvent::ClipboardPaste,
                    };
                    app.handle_input(input).unwrap();
                }
                assert!(
                    !app.status_error,
                    "{mode:?} image={image} route={route}: {}",
                    app.status
                );
                let expected = if route == 3 || matches!(mode, Mode::Insert | Mode::Replace) {
                    mode
                } else {
                    Mode::Normal
                };
                assert_eq!(app.mode, expected, "{mode:?} image={image} route={route}");
                assert!(text(&app).contains(if image { "[Image 1](" } else { "Z" }));
                fs::remove_dir_all(root).unwrap();
            }
        }
    }
}

#[test]
fn clipboard_empty_error_and_refusal_preserve_mode_without_image_storage() {
    for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
        for native in [false, true] {
            for failure in 0..3 {
                let root = temporary("clipboard-mode-refusal");
                fs::create_dir_all(&root).unwrap();
                let file = root.join("note.md");
                fs::write(&file, "abc").unwrap();
                let mut app = App::new_in_project(Config::default(), Some(file), &root).unwrap();
                app.set_editing_role(mode);
                app.set_system_clipboard(Box::new(match failure {
                    0 => ImageClipboard::text(""),
                    1 => ImageClipboard {
                        image: None,
                        text: "must not fall back".into(),
                        refuse_image: true,
                    },
                    _ => ImageClipboard::holding(b"invalid image"),
                }));
                app.handle_input(if native {
                    InputEvent::ClipboardPaste
                } else {
                    InputEvent::Key(KeyStroke::ctrl('v'))
                })
                .unwrap();
                assert_eq!(app.mode, mode);
                assert_eq!(text(&app), "abc");
                assert!(!crate::pasted_image::cache_directory(&app.state_root).exists());
                fs::remove_dir_all(root).unwrap();
            }
        }
    }
}

#[test]
fn counted_edits_restore_ordinary_caret_semantics() {
    for semantics in [
        SelectionSemantics::HalfOpen,
        SelectionSemantics::ExclusiveMotion,
    ] {
        for (command, character, expected) in [
            (EditorCommand::CutCharacters, None, "a\n"),
            (EditorCommand::ReplaceCharacters, Some('X'), "aXd\n"),
            (EditorCommand::ToggleCaseCharacters, None, "aBC\n"),
        ] {
            let mut app = App::new(Config::default(), None).unwrap();
            seed(&mut app, "abcd\n");
            app.active_mut().replace_selection(Selection::point(1));
            app.active_mut().mark_selection_semantics(semantics);
            let execution = crate::command::CommandExecutionContext::resolved(
                std::num::NonZeroUsize::new(2).unwrap(),
                character,
            );
            app.execute(CommandInvocation::editor(command, execution).unwrap())
                .unwrap();
            assert_eq!(
                app.active().selection_semantics(),
                SelectionSemantics::Runyte
            );
            app.execute(
                CommandInvocation::editor(EditorCommand::CutSelection, Default::default()).unwrap(),
            )
            .unwrap();
            assert_eq!(
                app.active_buffer().to_string(),
                expected,
                "{command:?} {semantics:?}"
            );
        }
    }
}

#[test]
fn counted_actions_end_temporary_selection_without_changing_mode() {
    for command in [
        EditorCommand::YankLine,
        EditorCommand::YankLines,
        EditorCommand::ReplaceChar,
        EditorCommand::ReplaceCharacters,
        EditorCommand::CutCharacters,
        EditorCommand::CutCharactersForChange,
        EditorCommand::ToggleCaseCharacters,
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        seed(&mut app, "abcdef\n");
        press(&mut app, 'x');
        assert_eq!(app.mode, Mode::Select);
        assert!(app.line_select.is_some());
        let before = app.active().selection.clone();
        let character = matches!(
            command,
            EditorCommand::ReplaceChar | EditorCommand::ReplaceCharacters
        )
        .then_some('X');
        let execution = crate::command::CommandExecutionContext::resolved(
            std::num::NonZeroUsize::MIN,
            character,
        );
        app.execute(CommandInvocation::editor(command, execution).unwrap())
            .unwrap();
        assert_eq!(app.mode, Mode::Select, "{command:?}");
        assert!(app.line_select.is_none(), "{command:?}");
        if matches!(command, EditorCommand::YankLine | EditorCommand::YankLines) {
            assert_eq!(app.active().selection, before, "{command:?}");
        }
    }
}

#[test]
fn last_replayed_macro_tracks_admitted_registers_and_ignores_recordings() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.replay_last_macro(1).unwrap();
    assert!(app.status_error);
    assert!(app.last_replayed_macro.is_none());
    seed(&mut app, "abcdef");
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::char('l'))]);
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(app.last_replayed_macro, Some('a'));
    app.start_macro_recording('b');
    app.stop_macro_recording();
    assert_eq!(app.last_recorded_macro, Some('b'));
    assert_eq!(app.last_replayed_macro, Some('a'));
    app.replay_macro('z', 1).unwrap();
    assert_eq!(app.last_replayed_macro, Some('a'));
    app.macros.insert(
        'c',
        vec![InputEvent::Text("x".repeat(MAX_MACRO_REPLAY_WORK + 1))],
    );
    app.replay_macro('c', 1).unwrap();
    assert_eq!(app.last_replayed_macro, Some('a'));
    app.replay_last_macro(2).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(cursor(&app).col, 3);
    app.macros.insert(
        DEFAULT_MACRO_REGISTER,
        vec![InputEvent::Key(KeyStroke::char('h'))],
    );
    app.replay_macro(DEFAULT_MACRO_REGISTER, 1).unwrap();
    finish_macro_replay(&mut app);
    app.replay_last_macro(1).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(app.last_replayed_macro, Some(DEFAULT_MACRO_REGISTER));
    assert_eq!(cursor(&app).col, 1);
}

#[test]
fn last_replayed_macro_tracks_nested_calls_without_overwriting_on_recursion() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.macros.insert('a', replay_inputs('b'));
    app.macros.insert('b', replay_inputs('a'));
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(app.last_replayed_macro, Some('b'));
    assert!(app.status.contains("@a -> @b -> @a"));
}

#[test]
fn tag_objects_preserve_failed_ranges_direction_and_primary_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "<a>xy</a> plain");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::new(4, 3), Range::point(11)], 1));
    app.select_tag_object(TextObjectPart::Around, 1);
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::new(8, 0), Range::point(11)]
    );
    assert_eq!(app.active().selection.primary_index(), 1);
    assert_eq!(text(&app), "<a>xy</a> plain");
}

#[test]
fn tag_objects_refuse_total_scan_work_without_partial_selection() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(
        &mut app,
        &format!("<a>{}</a>", "x".repeat(3 * text_object::PAIR_REACH)),
    );
    let selection = Selection::new(vec![Range::point(70_000), Range::point(80_000)], 0);
    app.active_mut().replace_selection(selection.clone());
    app.select_tag_object(TextObjectPart::Inside, 1);
    assert_eq!(app.active().selection, selection);
    assert!(app.status.contains("scan budget"));
}

#[test]
fn tag_objects_select_read_only_text_and_refuse_hidden_media_text() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_virtual_page(
        GeneratedViewIdentity::Named("tag-object-test".into()),
        "[tags]".into(),
        "<a>xy</a>",
        ContentAlignment::default(),
    );
    assert!(app.active_buffer().is_read_only());
    app.active_mut().replace_selection(Selection::point(3));
    app.execute(
        CommandInvocation::editor(EditorCommand::SelectInsideTag, Default::default()).unwrap(),
    )
    .unwrap();
    assert_eq!(app.active().selection.primary(), Range::new(3, 4));
    for scope in [
        crate::keymap::BindingScope::Media,
        crate::keymap::BindingScope::DirectoryTree,
        crate::keymap::BindingScope::Terminal,
    ] {
        assert!(!crate::keymap::admission::admits(
            scope,
            EditorCommand::SelectInsideTag.into()
        ));
        assert!(!crate::keymap::admission::admits(
            scope,
            EditorCommand::SelectAroundTag.into()
        ));
    }
}

#[test]
fn tag_objects_preserve_failed_empty_line_carets_when_another_range_succeeds() {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "<a>x</a>\n\n");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::point(3), Range::point(9)], 1));
    app.select_tag_object(TextObjectPart::Inside, 1);
    assert_eq!(app.operative_spans(), vec![(3, 4), (9, 10)]);
    app.execute(
        CommandInvocation::editor(EditorCommand::CutSelection, Default::default()).unwrap(),
    )
    .unwrap();
    assert_eq!(text(&app), "<a></a>\n");
}

#[test]
fn absolute_reindent_uses_tab_policy_crlf_and_deduplicated_rows() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("indent.rs");
    let original = "fn f() {\r\n     a(); b();\r\n}\r\n";
    fs::write(&path, original).unwrap();
    let mut config = Config::default();
    config.editor.indent = crate::config::IndentStyle::Tabs;
    let mut app = App::new(config, Some(path)).unwrap();
    app.replace_active_selection(Selection::new(vec![Range::point(15), Range::point(20)], 1));
    app.execute_editor_command(EditorCommand::Reindent).unwrap();
    assert_eq!(text(&app), "fn f() {\r\n\ta(); b();\r\n}\r\n");
    app.execute_editor_command(EditorCommand::Reindent).unwrap();
    assert_eq!(text(&app), "fn f() {\r\n\ta(); b();\r\n}\r\n", "idempotent");
    app.undo();
    assert_eq!(text(&app), original);
}

#[test]
fn absolute_reindent_output_refusal_leaves_every_row_unchanged() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("indent.rs");
    let original = "fn f() {\nif ready {\nwork();\n}\n}\n";
    fs::write(&path, original).unwrap();
    let mut app = App::new(Config::default(), Some(path)).unwrap();
    app.config.editor.tab_width = usize::MAX;
    app.replace_active_selection(Selection::new(vec![Range::new(0, original.len() - 1)], 0));
    app.execute_editor_command(EditorCommand::Reindent).unwrap();
    assert_eq!(text(&app), original);
    assert!(app.status.contains("output bound"));
}

#[test]
fn insert_register_literal_preserves_registers_and_grapheme_boundaries() {
    for physical in [false, true] {
        for (initial, caret, value, expected, final_caret) in [
            ("a", 0, "\u{600}", "\u{600}a", 0),
            ("a", 1, "\u{301}", "a\u{301}", 2),
            ("a", 0, "(\n", "(\na", 2),
        ] {
            let config: Config = serde_yaml::from_str(
                "key-tables: {text-insert: {bind: {Ctrl-r: insert-register}}}",
            )
            .unwrap();
            let mut app = App::new(config, None).unwrap();
            seed(&mut app, initial);
            app.enter_named_binding_mode("insert");
            app.active_mut().replace_selection(Selection::point(caret));
            app.registers.insert(
                'a',
                Register {
                    text: value.into(),
                    linewise: false,
                    directory: None,
                    block: None,
                    literal_returns: false,
                },
            );
            app.selected_register = 'b';
            if physical {
                key(&mut app, KeyCode::Char('r'), Modifiers::CONTROL);
                press(&mut app, 'a');
            } else {
                app.execute(
                    CommandInvocation::editor(
                        EditorCommand::InsertRegister,
                        crate::command::CommandExecutionContext::resolved(
                            std::num::NonZeroUsize::MIN,
                            Some('a'),
                        ),
                    )
                    .unwrap(),
                )
                .unwrap();
            }
            assert_eq!(text(&app), expected, "physical={physical}");
            assert_eq!(app.active().selection.primary(), Range::point(final_caret));
            assert_eq!(app.registers.get(&'a').unwrap().text, value);
            assert_eq!(app.mode, Mode::Insert);
            if !physical {
                assert_eq!(app.selected_register, 'b');
            }
        }
    }
}

#[test]
fn insert_register_refuses_hidden_text_and_read_only_documents() {
    for scope in [
        crate::keymap::BindingScope::Media,
        crate::keymap::BindingScope::DirectoryTree,
        crate::keymap::BindingScope::Terminal,
    ] {
        assert!(!crate::keymap::admission::admits_command(
            scope,
            EditorCommand::InsertRegister
        ));
    }
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_virtual_page(
        GeneratedViewIdentity::Named("register-test".into()),
        "[register]".into(),
        "abc",
        ContentAlignment::default(),
    );
    app.registers.insert(
        'a',
        Register {
            text: "X".into(),
            linewise: false,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    app.mode = Mode::Insert;
    let outcome = app
        .execute(
            CommandInvocation::editor(
                EditorCommand::InsertRegister,
                crate::command::CommandExecutionContext::resolved(
                    std::num::NonZeroUsize::MIN,
                    Some('a'),
                ),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(matches!(
        outcome,
        CommandOutcome::Unavailable(_) | CommandOutcome::UserError(_)
    ));
    assert_eq!(text(&app), "abc");
}

#[test]
fn insert_indentation_preserves_seams_between_tab_stops_on_each_row() {
    let mut config: Config = serde_yaml::from_str(
        "key-tables: {text-insert: {bind: {Ctrl-t: indent, Ctrl-d: unindent}}}",
    )
    .unwrap();
    config.editor.tab_width = 2;
    config.editor.indent = crate::config::IndentStyle::Tabs;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, " abc\n abc");
    app.enter_named_binding_mode("insert");
    app.active_mut()
        .replace_selection(Selection::new(vec![Range::point(0), Range::point(5)], 1));
    key(&mut app, KeyCode::Char('t'), Modifiers::CONTROL);
    assert_eq!(text(&app), " \tabc\n \tabc");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(1), Range::point(7)]
    );
    assert_eq!(app.active().selection.primary_index(), 1);
    press(&mut app, 'Z');
    assert_eq!(text(&app), " Z\tabc\n Z\tabc");
}

#[test]
fn a_failed_save_shows_the_operating_systems_reason() {
    let root = temporary("failed-save-reason");
    fs::create_dir_all(&root).unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, "text");

    app.save(Some(root.join("missing/notes.txt")), false)
        .unwrap();

    assert!(
        app.status.contains("failed to create temporary file") && app.status.contains("os error"),
        "{}",
        app.status
    );
    assert!(app.status_error);
    fs::remove_dir_all(root).unwrap();
}
