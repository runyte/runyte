// SPDX-License-Identifier: MPL-2.0
use super::*;

const PRESET: &str = "keys:\n  preset: vim\n";

fn editor(initial: &str, start: usize) -> App {
    let mut config: Config = serde_yaml::from_str(PRESET).unwrap();
    config.editor.scratch_markdown = false;
    let mut app = App::new(config, None).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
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

#[test]
fn cursor_search_keeps_mode_and_remembers_direction_and_count() {
    let mut app = editor("one two one two one", 0);
    keys(&mut app, "/ o n e Enter");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active().selection.primary().head, 8, "{}", app.status);
    keys(&mut app, "n");
    assert_eq!(app.active().selection.primary().head, 16);
    keys(&mut app, "? o n e Enter");
    assert_eq!(app.active().selection.primary().head, 8);
    keys(&mut app, "n");
    assert_eq!(app.active().selection.primary().head, 0);
    keys(&mut app, "N");
    assert_eq!(app.active().selection.primary().head, 8);
    keys(&mut app, "2 n");
    assert_eq!(app.active().selection.primary().head, 16);
    keys(&mut app, "2 / o n e Enter");
    assert_eq!(app.active().selection.primary().head, 8);
}

#[test]
fn search_operand_runs_operator_hook_only_after_acceptance_and_repeats_change() {
    let mut app = editor("one two one two one", 0);
    keys(&mut app, "d / o n e");
    assert_eq!(text(&app), "one two one two one");
    keys(&mut app, "Enter");
    assert_eq!(text(&app), "one two one", "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
    keys(&mut app, ".");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "one", "{}", app.status);
    keys(&mut app, "u");
    assert_eq!(text(&app), "one two one");
}

#[test]
fn cursor_search_failure_and_cancel_never_run_operator_hook() {
    for input in ["d / z Enter", "d / [ Enter", "d / o Esc"] {
        let mut app = editor("one two one", 0);
        keys(&mut app, input);
        assert_eq!(text(&app), "one two one", "{input}: {}", app.status);
        assert_eq!(app.mode, Mode::Normal, "{input}");
        assert!(app.submode_return.is_none(), "{input}");
        assert!(app.grammar.program_description().is_none());
    }
}

#[test]
fn visual_search_preserves_anchors_and_includes_destination() {
    let mut app = editor("one two one", 0);
    keys(&mut app, "v / o n e Enter");
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.active().selection.primary(), Range::new(0, 8));
    keys(&mut app, "d");
    assert_eq!(text(&app), "ne");
}

#[test]
fn cursor_search_keeps_multicaret_identity_and_ignores_scoped_search_regions() {
    let mut app = editor("one two one two one", 0);
    app.search = SearchQuery {
        pattern: "one".into(),
        mode: SearchMode::Sensitive,
        region: Some(SearchRegion {
            buffer: app.active().buffer,
            spans: vec![Range::new(0, 2)],
            semantics: SelectionSemantics::Runyte,
        }),
        whole_word: None,
    };
    app.replace_active_selection(Selection::new(vec![Range::point(0), Range::point(8)], 1));
    keys(&mut app, "n");
    assert_eq!(
        app.active().selection.ranges(),
        &[Range::point(8), Range::point(16)]
    );
    assert_eq!(app.active().selection.primary_index(), 1);
}

#[test]
fn cursor_search_owns_revision_selection_and_registry_until_acceptance() {
    for invalidation in 0..3 {
        let mut app = editor("one two one", 0);
        keys(&mut app, "d / o n e");
        match invalidation {
            0 => {
                app.apply_to_buffer(app.active().buffer, &Transaction::insert(0, "x"));
            }
            1 => {
                app.replace_active_selection(Selection::point(4));
            }
            _ => {
                app.set_keymap(Arc::clone(&app.keymap));
            }
        }
        keys(&mut app, "Enter Esc");
        assert_eq!(
            text(&app),
            if invalidation == 0 {
                "xone two one"
            } else {
                "one two one"
            }
        );
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.submode_return.is_none());
        assert!(app.prompt_continuation.is_none());
    }
}

#[test]
fn cursor_search_from_insert_and_recorded_macro_finish_once() {
    let mut app = editor("one two one", 0);
    keys(&mut app, "i Ctrl-o d / o n e Enter X Esc");
    assert_eq!(text(&app), "Xone");
    let mut app = editor("one two one two one", 0);
    keys(&mut app, "q a d / o n e Enter q @ a");
    finish_macro_replay(&mut app);
    assert_eq!(text(&app), "one");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn word_search_updates_direction_and_uses_word_boundaries() {
    let mut app = editor("one ones one one", 0);
    keys(&mut app, "? o n e Enter *");
    assert_eq!(app.active().selection.primary().head, 0);
    keys(&mut app, "n");
    assert_eq!(app.active().selection.primary().head, 9);
    keys(&mut app, "# n");
    assert_eq!(app.active().selection.primary().head, 13);
}

#[test]
fn word_search_finds_whole_words_of_every_word_class() {
    for (text, start, expected) in [
        // A word ends where the class changes, not only at a space.
        ("日本は 日本 日本語 日本x 日本", 0, [4, 11, 15, 0]),
        ("text日本 text texture のtext", 0, [7, 21, 0, 7]),
        ("ああ あああ ああ日 ああ", 1, [7, 11, 0, 7]),
        ("😀 😀😀 x😀, 😀", 0, [6, 9, 0, 6]),
        // ASCII at an edge, beside characters that change what it is: a mark, a
        // keycap, a character that takes the next letter into its cluster.
        ("ab xab abx ab\u{301} (ab)", 0, [16, 0, 16, 0]),
        ("1 a1 1\u{FE0F}\u{20E3} 12 1, 1\u{301}", 0, [12, 0, 12, 0]),
        (
            "1\u{FE0F}\u{20E3} a1\u{FE0F}\u{20E3} 1 1\u{FE0F}\u{20E3}b",
            0,
            [5, 11, 0, 5],
        ),
        ("b \u{600}ab ab bb b", 0, [4, 12, 0, 4]),
        (
            "a ab1\u{FE0F}\u{20E3} a1\u{FE0F}\u{20E3} aa",
            0,
            [8, 0, 8, 0],
        ),
        // A letter whose class Rust's `\b` does not know.
        ("x² x x² x²y", 0, [5, 0, 5, 0]),
    ] {
        let mut app = editor(text, start);
        keys(&mut app, "*");
        let mut heads = vec![app.active().selection.primary().head];
        for _ in 0..3 {
            keys(&mut app, "n");
            heads.push(app.active().selection.primary().head);
        }
        assert_eq!(heads, expected, "{text}: {}", app.status);
    }
}

#[test]
fn an_empty_prompt_repeats_a_word_search_for_whole_words() {
    for (text, expected) in [("one ones one one", 13), ("日本は日本語、日本 日本", 10)] {
        let mut app = editor(text, 0);
        keys(&mut app, "* / Enter");
        assert_eq!(app.active().selection.primary().head, expected, "{text}");
    }
    // A pattern typed over it is an ordinary search again.
    let mut app = editor("one ones one", 0);
    keys(&mut app, "* g g / o n e Enter");
    assert_eq!(app.active().selection.primary().head, 4);
}

#[test]
fn valid_unmatched_search_remembers_query_but_invalid_regex_does_not_replace_it() {
    let mut app = editor("one two one", 0);
    keys(&mut app, "/ o n e Enter ? z Enter");
    assert_eq!(app.search.pattern, "z");
    assert!(app.cursor_search_backward);
    keys(&mut app, "/ [ Enter");
    assert_eq!(app.search.pattern, "z");
    assert!(app.cursor_search_backward);
}

#[test]
fn cursor_search_uses_grapheme_starts_before_strict_direction_and_count() {
    let mut app = editor("a\u{301} b\u{301}", 0);
    app.commit_cursor_search("\u{301}", false, 1);
    assert_eq!(app.active().selection.primary().head, 3);
    app.repeat_cursor_search(false, 1);
    assert_eq!(app.active().selection.primary().head, 0);
    app.repeat_cursor_search(true, 1);
    assert_eq!(app.active().selection.primary().head, 3);
    app.repeat_cursor_search(false, 2);
    assert_eq!(app.active().selection.primary().head, 3);
    let mut app = editor("ab\n", 0);
    app.commit_cursor_search("$", false, 1);
    assert_eq!(app.active().selection.primary().head, 1);
}

#[test]
fn word_search_on_whitespace_or_punctuation_prefers_next_keyword() {
    for (text, start, target) in [
        ("one two one two", 3, 12),
        ("one . two one two", 4, 14),
        ("... ...", 3, 0),
        ("a\u{301} a\u{301}b a\u{301}", 0, 7),
    ] {
        let mut app = editor(text, start);
        keys(&mut app, "*");
        assert_eq!(
            app.active().selection.primary().head,
            target,
            "{text}: {}",
            app.status
        );
    }
}

#[test]
fn stationary_operator_search_leaves_character_semantics_and_register_unchanged() {
    let mut app = editor("one", 0);
    keys(&mut app, "d / o n e Enter");
    assert_eq!(text(&app), "one");
    assert!(!app.active().selection_semantics().is_half_open());
    assert!(app.submode_return.is_none());
    keys(&mut app, "x");
    assert_eq!(text(&app), "ne");
}

#[test]
fn exclusive_search_to_column_zero_preserves_break_or_promotes_whole_lines() {
    for (initial, start, input, expected, register, linewise) in [
        ("abc\none\n", 1, "d / o n e Enter", "a\none\n", "bc", false),
        ("abc\none\n", 0, "d / o n e Enter", "one\n", "abc\n", true),
        (
            "  abc\none\n",
            1,
            "d / o n e Enter",
            "one\n",
            "  abc\n",
            true,
        ),
        (
            "  abc\none\n",
            3,
            "d / o n e Enter",
            "  a\none\n",
            "bc",
            false,
        ),
        (
            "abc\none\n",
            1,
            "c / o n e Enter X Esc",
            "aX\none\n",
            "bc",
            false,
        ),
        (
            "abc\none\n",
            0,
            "c / o n e Enter X Esc",
            "X\none\n",
            "abc\n",
            true,
        ),
        (
            "abc\none\n",
            1,
            "y / o n e Enter",
            "abc\none\n",
            "bc",
            false,
        ),
        (
            "abc\none\n",
            0,
            "y / o n e Enter",
            "abc\none\n",
            "abc\n",
            true,
        ),
        (
            "abc\r\none\r\n",
            1,
            "d / o n e Enter",
            "a\r\none\r\n",
            "bc",
            false,
        ),
        ("one\nabc\n", 5, "d ? o n e Enter", "bc\n", "one\na", false),
    ] {
        let mut app = editor(initial, start);
        keys(&mut app, input);
        assert_eq!(
            text(&app),
            expected,
            "{initial:?} {start} {input}: {}",
            app.status
        );
        assert_eq!(app.registers.get(&'"').unwrap().text, register, "{input}");
        assert_eq!(
            app.registers.get(&'"').unwrap().linewise,
            linewise,
            "{input}"
        );
    }
}

#[test]
fn mixed_exclusive_search_ranges_keep_characterwise_register() {
    let mut app = editor("a\nx\nbc\ny", 0);
    app.replace_active_selection(Selection::new(vec![Range::point(0), Range::point(5)], 1));
    keys(&mut app, "y / x | y Enter");
    let register = app.registers.get(&'"').unwrap();
    assert_eq!(register.text, "a\n\nc");
    assert!(!register.linewise);
    assert_eq!(text(&app), "a\nx\nbc\ny");
}

#[test]
fn search_prompt_departure_and_macro_cancellation_discard_continuation() {
    let mut app = editor("one two one", 0);
    keys(&mut app, "d / o n e");
    let source = app.active_pane;
    app.split(Axis::Vertical, None).unwrap();
    keys(&mut app, "Esc");
    app.activate_pane(source);
    keys(&mut app, "Esc");
    assert_eq!(text(&app), "one two one");
    assert!(app.prompt_continuation.is_none());
    assert!(app.submode_return.is_none());

    let mut app = editor("one two one", 0);
    app.macros.insert(
        'a',
        vec![InputEvent::Key(KeyStroke::plain(KeyCode::Char('l')))],
    );
    keys(&mut app, "d / o n e");
    app.replay_macro('a', 1).unwrap();
    assert!(app.cancel_macro_replay());
    assert!(app.prompt_continuation.is_none());
    assert!(app.submode_return.is_none());
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "one two one");
}

#[test]
fn interactive_and_supplied_search_resume_ordinary_program_tails() {
    // The person's own bindings layer over the preset's mode.
    let yaml = "keys:\n  preset: vim\nkey-tables:\n  vim-normal:\n    bind:\n      F6: [{action: search-cursor-forward, extend: true, exclusive: true}, cut-selection]\n      F7: [{action: search-cursor-forward, arg: def, extend: true, exclusive: true}, cut-selection]\n";
    for input in ["F6 d e f Enter", "F7", "F6 z Enter", "F6 Esc"] {
        let mut config: Config = serde_yaml::from_str(yaml).unwrap();
        config.editor.scratch_markdown = false;
        let mut app = App::new(config, None).unwrap();
        assert!(
            app.key_configuration_errors().is_empty(),
            "{:?}",
            app.key_configuration_errors()
        );
        seed(&mut app, "abc def");
        app.replace_active_selection(Selection::point(0));
        keys(&mut app, input);
        assert_eq!(
            text(&app),
            if input.contains('z') || input.ends_with("Esc") {
                "abc def"
            } else {
                "def"
            },
            "{input}: {}",
            app.status
        );
        assert!(app.grammar.program_description().is_none());
    }
}
