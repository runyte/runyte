// SPDX-License-Identifier: MPL-2.0

//! Word classes in the default preset: text written without spaces is read as
//! the words its scripts make, by every command that reads a word.

use super::*;

fn app_with(text: &str, start: usize) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, text);
    app.panes.get_mut(&0).unwrap().selection = Selection::point(start);
    app
}

fn selected(app: &App) -> String {
    let buffer = app.active_buffer();
    let range = app.active().selection.primary();
    buffer.slice(range.from(), buffer.next_grapheme(range.to()))
}

/// What each of `presses` of a key selects.
fn walk(text: &str, start: usize, key: char, presses: usize) -> Vec<String> {
    let mut app = app_with(text, start);
    (0..presses)
        .map(|_| {
            press(&mut app, key);
            selected(&app)
        })
        .collect()
}

#[test]
fn selecting_word_motions_stop_where_the_script_changes() {
    let text = "日本語はtextです。 x";
    assert_eq!(
        walk(text, 0, 'w', 6),
        ["日本語", "は", "text", "です", "。 ", "x"]
    );
    assert_eq!(
        walk(text, 0, 'e', 6),
        ["日本語", "は", "text", "です", "。", " x"]
    );
    assert_eq!(
        walk(text, 12, 'b', 5),
        ["。 ", "です", "text", "は", "日本語"]
    );
    // A long word is everything between blanks, whatever the scripts.
    assert_eq!(walk(text, 0, 'W', 1), ["日本語はtextです。 "]);
    assert_eq!(walk(text, 0, 'E', 1), ["日本語はtextです。"]);
    assert_eq!(walk(text, 12, 'B', 1), ["日本語はtextです。 "]);

    assert_eq!(
        walk("한국어abc 세계", 0, 'w', 3),
        ["한국어", "abc ", "세계"]
    );
    assert_eq!(
        walk("カタカナﾊﾝｶｸ漢字", 0, 'w', 2),
        ["カタカナﾊﾝｶｸ", "漢字"]
    );
    // The ideographic space is a blank, and kana marks join their kana.
    assert_eq!(
        walk("らーめん\u{3000}ラーメン", 0, 'w', 2),
        ["らーめん\u{3000}", "ラーメン"]
    );
}

#[test]
fn emoji_are_words_of_their_own_and_never_split() {
    let text = "ab😀👍🏽🤷\u{200D}♀\u{FE0F}, 1\u{FE0F}\u{20E3}2🇯🇵日本";
    assert_eq!(
        walk(text, 0, 'w', 7),
        [
            "ab",
            "😀👍🏽🤷\u{200D}♀\u{FE0F}",
            ", ",
            "1\u{FE0F}\u{20E3}",
            "2",
            "🇯🇵",
            "日本",
        ]
    );
}

#[test]
fn moving_word_motions_stop_where_the_script_changes() {
    let mut config = Config::default();
    config.editor.selecting_motions = false;
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "日本語はtextです。 x");
    let mut heads = |key| {
        press(&mut app, key);
        app.active().selection.primary().head
    };
    assert_eq!([(); 5].map(|()| heads('w')), [3, 4, 8, 10, 12]);
    assert_eq!([(); 5].map(|()| heads('b')), [10, 8, 4, 3, 0]);
    assert_eq!([(); 5].map(|()| heads('e')), [2, 3, 7, 9, 10]);
}

#[test]
fn word_objects_take_one_script() {
    for (text, start, keys, expected) in [
        ("日本語はtextです x", 1, "miw", "日本語"),
        ("日本語はtextです x", 3, "maw", "は"),
        ("日本語はtextです x", 8, "maw", "です "),
        ("日本語はtextです x", 5, "miw", "text"),
        ("日本語はtextです x", 5, "miW", "日本語はtextです"),
        ("は 日本x", 2, "maw", " 日本"),
        ("か\u{3099}き😀x", 1, "miw", "か\u{3099}き"),
    ] {
        let mut app = app_with(text, start);
        for key in keys.chars() {
            press(&mut app, key);
        }
        assert_eq!(selected(&app), expected, "{keys} at {start} in {text}");
    }
}

#[test]
fn insert_word_deletion_takes_one_script() {
    for (start, code, expected) in [
        (3, KeyCode::Backspace, "はtextです"),
        (4, KeyCode::Backspace, "日本語textです"),
        (8, KeyCode::Backspace, "日本語はです"),
        (0, KeyCode::Delete, "はtextです"),
        (4, KeyCode::Delete, "日本語はです"),
    ] {
        let mut app = app_with("日本語はtextです", start);
        app.mode = Mode::Insert;
        key(&mut app, code, Modifiers::ALT);
        assert_eq!(text(&app), expected, "{code:?} at {start}");
    }
}

#[test]
fn star_searches_for_the_word_of_one_script() {
    let mut app = app_with("日本は 日本 x", 1);
    press(&mut app, '*');
    assert_eq!(app.search.pattern, "日本");
    assert_eq!(app.active().selection.ranges().len(), 2);
}

#[test]
fn jump_labels_find_the_narrow_words_among_wide_ones() {
    for (text, expected) in [
        // Wide words still get no label, but no longer hide a narrow one.
        ("日本語text の", &[3][..]),
        ("abｶﾅcd", &[0, 2, 4]),
        // A mark ends no word, so a word starts only once.
        ("ne\u{301}ant foo", &[7]),
    ] {
        let mut app = app_with(text, 0);
        app.active_mut().wrap_width = 80;
        press(&mut app, 'g');
        press(&mut app, 'w');
        let labels = app.jump.as_ref().unwrap();
        let labelled = (0..text.chars().count())
            .filter(|offset| labels.label_at(*offset).is_some())
            .collect::<Vec<_>>();
        assert_eq!(labels.len(), expected.len(), "{text}");
        for offset in expected {
            assert!(
                labelled.contains(offset),
                "{offset} in {text}: {labelled:?}"
            );
        }
    }
}

#[test]
fn identifiers_keep_mixed_scripts_whole() {
    use super::super::{
        completion_support::language_completion_prefix_start,
        movement::{identifier_bounds, word_bounds},
    };

    let app = app_with("変数名カウントx = 1", 0);
    let buffer = app.active_buffer();
    // Rename and completion work on the whole name.
    assert_eq!(identifier_bounds(buffer, 4), (0, 8));
    assert_eq!(language_completion_prefix_start(buffer, 8), 0);
    assert_eq!(word_bounds(buffer, 4), (3, 7));
    // Off a name, they read what a word is.
    assert_eq!(identifier_bounds(buffer, 9), word_bounds(buffer, 9));
}
