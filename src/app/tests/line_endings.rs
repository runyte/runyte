// SPDX-License-Identifier: MPL-2.0

//! A carriage return before a line feed, as a character and as half of an
//! ending (#230).

use super::*;
use crate::{
    snapshot::{SnapshotRow, TextRunKind},
    test_support::OwnedTempDir,
    text::LineEnding,
};

fn app_with(source: &str) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    seed(&mut app, source);
    app
}

fn with_clipboard(app: &mut App, contents: &str) {
    app.set_system_clipboard(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        contents.to_owned(),
    )))));
}

fn rows(app: &mut App, width: u16) -> Vec<Vec<(String, bool)>> {
    app.config.editor.line_numbers = false;
    let view = app.prepare_view(geometry(width, 12));
    let snapshot = app.snapshot(&view);
    snapshot
        .pane(0)
        .unwrap()
        .rows
        .iter()
        .filter_map(|row| match row {
            SnapshotRow::Text(row) => Some(
                row.runs
                    .iter()
                    .map(|run| {
                        let marked = matches!(
                            run.kind,
                            TextRunKind::Text {
                                whitespace: true,
                                ..
                            }
                        );
                        (run.text.clone(), marked)
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn geometry(width: u16, height: u16) -> crate::app::FrameGeometry {
    let rect = |y, height| crate::layout::Rect {
        x: 0,
        y,
        width,
        height,
    };
    crate::app::FrameGeometry {
        screen: rect(0, height),
        editor: rect(0, height - 2),
        status: rect(height - 2, 1),
        message: rect(height - 1, 1),
    }
}

#[test]
fn a_file_keeps_the_ending_of_most_of_its_rows_until_it_is_reloaded() {
    let root = OwnedTempDir::new().unwrap();
    let path = root.path().join("mixed.txt");
    for (source, ending) in [
        ("a\r\nb\r\nc\n", LineEnding::Crlf),
        ("a\r\nb\n", LineEnding::Lf),
        ("a\r\nb\nc\n", LineEnding::Lf),
    ] {
        std::fs::write(&path, source).unwrap();
        let mut buffer = Buffer::open(&path).unwrap();
        assert_eq!(buffer.text().line_ending(), Some(ending), "{source:?}");
        // One edit that would decide the other way on a fresh read.
        let other = match ending {
            LineEnding::Lf => "x\r\ny\r\nz\r\n",
            LineEnding::Crlf => "x\ny\nz\n",
        };
        buffer.apply(&Transaction::change(0, buffer.len_chars(), other));
        assert_eq!(buffer.text().line_ending(), Some(ending));
        buffer.undo();
        buffer.redo();
        assert_eq!(buffer.text().line_ending(), Some(ending));
        buffer.save(false).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        assert_eq!(buffer.text().line_ending(), Some(ending));
        buffer.reload().unwrap();
        assert_ne!(buffer.text().line_ending(), Some(ending));
    }
}

#[test]
fn saving_changes_only_the_bytes_that_were_edited() {
    let root = OwnedTempDir::new().unwrap();
    let path = root.path().join("mixed.txt");
    for source in [
        "a\r\nb\nc\r\r\nd\re\n\r\nlast\r",
        "a\r\nb\r\nc\nd\r\r\ne\r\n\r",
    ] {
        std::fs::write(&path, source).unwrap();
        let mut buffer = Buffer::open(&path).unwrap();
        buffer.apply(&Transaction::insert(1, "X"));
        buffer.save(false).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            source.replacen('a', "aX", 1)
        );
    }
}

#[test]
fn a_return_ending_an_lf_row_can_be_reached_and_deleted_in_the_default_preset() {
    let mut app = app_with("ab\r\ncd\n");
    press(&mut app, 'A');
    press(&mut app, 'Y');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "ab\rY\ncd\n");

    let mut app = app_with("ab\r\ncd\n");
    set_cursor(&mut app, 0, 1);
    key(&mut app, KeyCode::Right, Modifiers::NONE);
    assert_eq!(cursor(&app), Position::new(0, 2));
    press(&mut app, 'd');
    assert_eq!(text(&app), "ab\ncd\n");

    let mut app = app_with("ab\r\ncd\n");
    set_cursor(&mut app, 1, 0);
    press(&mut app, 'i');
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(text(&app), "ab\rcd\n");
}

#[test]
fn one_lf_row_leaves_a_crlf_file_editing_as_crlf() {
    let mut app = app_with("ab\r\ncd\nef\r\n");
    press(&mut app, 'A');
    press(&mut app, 'Y');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "abY\r\ncd\nef\r\n");

    // A new row follows the file, not the row it opens from.
    set_cursor(&mut app, 1, 0);
    press(&mut app, 'A');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    press(&mut app, 'o');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(text(&app), "abY\r\ncd\r\n\r\n\nef\r\n");
}

#[test]
fn a_crlf_file_keeps_its_ending_when_its_last_break_is_deleted() {
    let mut app = app_with("ab\r\ncd");
    set_cursor(&mut app, 0, 0);
    app.buffers[0].apply(&Transaction::delete(2, 4));
    press(&mut app, 'A');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(text(&app), "abcd\r\n");
}

#[test]
fn deleting_up_to_a_lone_break_in_a_crlf_file_still_makes_a_return_part_of_it() {
    // The one edit left that changes what a return is: the row ends in LF
    // although the file ends its rows in CRLF.
    let mut app = app_with("x\r\ny\r\na\rb\nc\r\n");
    set_cursor(&mut app, 2, 2);
    assert_eq!(app.active_buffer().line_len(2), 3);
    press(&mut app, 'd');
    assert_eq!(text(&app), "x\r\ny\r\na\r\nc\r\n");
    assert_eq!(app.active_buffer().line_len(2), 1);
}

#[test]
fn register_and_clipboard_pastes_take_the_buffers_line_ending() {
    // Both sides hold a lone return, which is not a break and stays.
    for (source, pasted, expected) in [
        ("a\nb\n", "x\r\ny\rz\r\n", "a\nx\ny\rz\nb\n"),
        ("a\r\nb\r\n", "x\ny\rz\n", "a\r\nx\r\ny\rz\r\nb\r\n"),
        ("a\r\nb\r\n", "x\r\ny\n", "a\r\nx\r\ny\r\nb\r\n"),
        ("a\nb\n", "x\ny\n", "a\nx\ny\nb\n"),
    ] {
        let mut app = app_with(source);
        app.registers.insert(
            '"',
            Register {
                text: pasted.to_owned(),
                linewise: true,
                ..Register::default()
            },
        );
        press(&mut app, 'p');
        assert_eq!(text(&app), expected, "register {pasted:?} into {source:?}");

        let mut app = app_with(source);
        with_clipboard(&mut app, pasted);
        for character in [' ', 'c', 'p'] {
            press(&mut app, character);
        }
        assert_eq!(text(&app), expected, "clipboard {pasted:?} into {source:?}");
    }
}

#[test]
fn text_pasted_while_inserting_takes_the_buffers_line_ending() {
    for (source, pasted, expected) in [
        ("a\nb\n", "x\r\ny\rz", "x\ny\rza\nb\n"),
        ("a\r\nb\r\n", "x\ny\rz", "x\r\ny\rza\r\nb\r\n"),
    ] {
        let mut app = app_with(source);
        press(&mut app, 'i');
        app.handle_input(InputEvent::Text(pasted.to_owned()))
            .unwrap();
        assert_eq!(text(&app), expected);

        let mut app = app_with(source);
        app.registers.insert(
            'a',
            Register {
                text: pasted.to_owned(),
                ..Register::default()
            },
        );
        press(&mut app, 'i');
        app.insert_register('a');
        assert_eq!(text(&app), expected, "Insert-mode register");
    }
}

#[test]
fn a_paste_decides_the_ending_of_a_buffer_without_a_break() {
    for (pasted, expected, ending) in [
        ("x\r\ny\r\nz\n", "x\r\ny\r\nz\r\n", LineEnding::Crlf),
        ("x\r\ny\n", "x\ny\n", LineEnding::Lf),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        press(&mut app, 'i');
        app.handle_input(InputEvent::Text(pasted.to_owned()))
            .unwrap();
        assert_eq!(text(&app), expected);
        assert_eq!(app.active_buffer().text().line_ending(), Some(ending));
    }
}

#[test]
fn a_register_keeps_the_returns_that_were_characters_where_it_was_copied() {
    let mut app = app_with("ab\r\ncd\n");
    for character in ['x', 'y', 'p'] {
        press(&mut app, character);
    }
    assert!(app.registers[&'"'].literal_returns);
    assert_eq!(app.registers[&'"'].text, "ab\r\n");

    // A CRLF buffer ends the row after the copied return.
    let register = app.registers[&'"'].clone();
    let mut crlf = app_with("x\r\ny\r\n");
    crlf.registers.insert('"', register.clone());
    press(&mut crlf, 'p');
    assert_eq!(text(&crlf), "x\r\nab\r\r\ny\r\n");

    // Appending text whose pairs are breaks keeps the two apart.
    app.registers.insert('a', register);
    app.selected_register = 'A';
    app.write_selected_register(Register {
        text: "cd\r\n".to_owned(),
        linewise: true,
        ..Register::default()
    });
    assert_eq!(app.registers[&'a'].text, "ab\r\ncd\n");
    assert!(app.registers[&'a'].literal_returns);
}

/// Yanks `ranges`, given as inclusive endpoints, into register `name`.
fn yank_into(app: &mut App, name: char, ranges: &[(usize, usize)]) {
    let ranges = ranges
        .iter()
        .map(|(from, to)| Range::new(*from, *to))
        .collect();
    app.active_mut()
        .replace_selection(Selection::new(ranges, 0));
    let register = app.yank_value(false);
    app.selected_register = name;
    app.write_selected_register(register);
    app.active_mut().replace_selection(Selection::point(0));
}

/// What inserting `register` at the start of `source` makes of it.
fn inserted_into(source: &str, register: &Register) -> String {
    let mut app = app_with(source);
    app.registers.insert('a', register.clone());
    press(&mut app, 'i');
    app.insert_register('a');
    text(&app)
}

#[test]
fn a_repeated_register_keeps_the_return_between_its_copies() {
    // Both yank a line feed, "ab" and a lone return.
    for (source, yank) in [
        ("x\nab\r\ny\n", (1, 4)),
        ("p\r\nq\r\nx\nab\rc\r\n", (7, 10)),
    ] {
        let mut yanked = app_with(source);
        yank_into(&mut yanked, '"', &[yank]);
        let register = yanked.registers[&'"'].clone();
        assert_eq!(register.text, "\nab\r");
        for (target, expected) in [
            ("x\ny\n", "x\nab\r\nab\r\ny\n"),
            ("x\r\ny\r\n", "x\r\nab\r\r\nab\r\r\ny\r\n"),
            ("x", "x\nab\r\nab\r"),
        ] {
            let mut app = app_with(target);
            app.registers.insert('"', register.clone());
            app.paste_count(crate::app::editing::Paste::After, false, 2);
            assert_eq!(text(&app), expected, "{source:?} into {target:?}");
        }
    }

    let mut app = app_with("x\ny\n");
    with_clipboard(&mut app, "\nab\r");
    app.clipboard_paste_count(false, false, 2);
    assert_eq!(text(&app), "x\nab\r\nab\r\ny\n", "clipboard");
}

#[test]
fn a_register_appended_to_keeps_the_return_it_ended_with() {
    // Both yank "ab" and a return, then append a line feed and "cd".
    for (source, first, second) in [
        ("ab\r\ncd\n", (0, 2), (3, 5)),
        ("ab\rz\r\nq\ncd\r\n", (0, 2), (7, 9)),
    ] {
        let mut app = app_with(source);
        yank_into(&mut app, 'a', &[first]);
        yank_into(&mut app, 'A', &[second]);
        let register = &app.registers[&'a'];
        assert_eq!(inserted_into("x\n", register), "ab\r\ncdx\n", "{source:?}");
        assert_eq!(
            inserted_into("x\r\n", register),
            "ab\r\r\ncdx\r\n",
            "{source:?}"
        );
    }
}

#[test]
fn several_selections_in_a_register_keep_the_returns_they_end_with() {
    let mut app = app_with("ab\rz\r\ncd\r\n");
    yank_into(&mut app, '"', &[(0, 2), (6, 7)]);
    assert_eq!(
        inserted_into("x\n", &app.registers[&'"']),
        "ab\r\ncdx\n",
        "yank"
    );

    app.active_mut()
        .replace_selection(Selection::new(vec![Range::point(2), Range::point(6)], 0));
    app.cut_characters(1, false);
    assert_eq!(
        inserted_into("x\n", &app.registers[&'"']),
        "\r\ncx\n",
        "cut characters"
    );
}

#[test]
fn a_register_from_an_lf_buffer_leaves_a_buffer_without_a_break_lf() {
    let mut yanked = app_with("ab\r\ncd\n");
    for character in ['x', 'y'] {
        press(&mut yanked, character);
    }
    let register = yanked.registers[&'"'].clone();
    assert_eq!(register.text, "ab\r\n");
    assert!(register.linewise);
    for (source, linewise, row, expected) in [
        ("", true, 0, "ab\r\n"),
        ("x", true, 1, "x\nab\r\n"),
        ("", false, 0, "ab\r\n"),
    ] {
        let mut app = app_with(source);
        app.registers.insert(
            '"',
            Register {
                linewise,
                ..register.clone()
            },
        );
        press(&mut app, 'p');
        assert_eq!(text(&app), expected);
        let ending = app.active_buffer().text().line_ending();
        assert_eq!(ending, Some(LineEnding::Lf), "{source:?}");
        assert_eq!(app.active_buffer().line_string(row), "ab\r");
    }

    let mut app = app_with("");
    app.registers.insert('a', register);
    press(&mut app, 'i');
    app.insert_register('a');
    assert_eq!(app.active_buffer().line_string(0), "ab\r", "Insert mode");

    // A rectangle whose rows mostly end in a return.
    let mut app = app_with("");
    app.registers.insert(
        '"',
        Register {
            text: "x\na\r\nb\r\nc".to_owned(),
            block: Some(3),
            literal_returns: true,
            ..Register::default()
        },
    );
    press(&mut app, 'p');
    assert_eq!(app.active_buffer().line_string(1), "a\r", "block");
}

#[test]
fn a_paste_without_a_break_leaves_the_ending_undecided() {
    let mut app = app_with("abc");
    app.registers.insert(
        '"',
        Register {
            text: "x\r\n".to_owned(),
            linewise: true,
            ..Register::default()
        },
    );
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 1)));
    press(&mut app, 'p');
    assert_eq!(text(&app), "xc");
    assert_eq!(app.active_buffer().text().line_ending(), None);
}

#[test]
fn text_pasted_in_replace_mode_gets_the_breaks_and_returns_it_gets_in_insert_mode() {
    for (source, pasted, inserted, replaced) in [
        ("abc\nz\n", "x\r\r\ny", "x\r\nyabc\nz\n", "x\r\ny\nz\n"),
        (
            "abc\r\nz\r\n",
            "x\r\r\ny\nw",
            "x\r\r\ny\r\nwabc\r\nz\r\n",
            "x\r\r\ny\r\nw\r\nz\r\n",
        ),
        ("abc", "x\r\ny\r\n", "x\r\ny\r\nabc", "x\r\ny\r\nc"),
        ("abc", "x\ny\r\n", "x\ny\nabc", "x\ny\nc"),
    ] {
        let mut endings = Vec::new();
        for (mode, expected) in [('i', inserted), ('R', replaced)] {
            let mut app = app_with(source);
            press(&mut app, mode);
            app.handle_input(InputEvent::Text(pasted.to_owned()))
                .unwrap();
            assert_eq!(text(&app), expected, "{mode} {pasted:?} into {source:?}");
            endings.push(app.active_buffer().text().line_ending());
        }
        assert_eq!(endings[0], endings[1], "{pasted:?} into {source:?}");
    }
}

#[test]
fn repeating_a_change_writes_its_pasted_breaks_as_the_new_buffer_does() {
    let root = OwnedTempDir::new().unwrap();
    for (source, pasted, other, expected) in [
        ("a\nb\n", "x\ny", "c\r\nd\r\n", "x\r\nyc\r\nd\r\n"),
        ("a\r\nb\r\n", "x\r\ny", "c\nd\n", "x\nyc\nd\n"),
    ] {
        let path = root.path().join("other.txt");
        std::fs::write(&path, other).unwrap();
        for mode in ['i', 'R'] {
            let mut app = app_with(source);
            press(&mut app, mode);
            app.handle_input(InputEvent::Text(pasted.to_owned()))
                .unwrap();
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            app.open_file(path.clone()).unwrap();
            assert_eq!(text(&app), other);
            app.repeat_last_change(None).unwrap();
            while app.macro_replay_pending() {
                app.advance_macro_replay().unwrap();
            }
            let expected = match mode {
                // The character after the break types over the row's own.
                'R' => expected.replacen('c', "", 1),
                _ => expected.to_owned(),
            };
            assert_eq!(text(&app), expected, "{mode} {pasted:?}");
        }
    }
}

#[test]
fn each_plugin_page_body_decides_its_own_line_ending() {
    let mut page = Buffer::virtual_text_identified(
        GeneratedViewIdentity::Plugin {
            owner: 0,
            view: "v:1".into(),
        },
        "page",
        "",
    );
    for (body, ending) in [
        ("loading\n", LineEnding::Lf),
        ("x\r\ny\r\n", LineEnding::Crlf),
        ("x\r\ny\nz\n", LineEnding::Lf),
    ] {
        let prepared = page.plugin_projection_source().prepare(body.to_owned());
        assert!(page.install_plugin_projection(prepared));
        assert_eq!(page.to_string(), body);
        assert_eq!(page.text().line_ending(), Some(ending), "{body:?}");
    }
    assert_eq!(page.line_string(0), "x\r");
}

#[test]
fn a_linewise_register_gives_up_only_its_break_when_replacing_part_of_a_row() {
    let mut app = app_with("abc\nd\n");
    app.registers.insert(
        '"',
        Register {
            text: "x\r\n".to_owned(),
            linewise: true,
            literal_returns: true,
            ..Register::default()
        },
    );
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 1)));
    press(&mut app, 'p');
    assert_eq!(text(&app), "x\rc\nd\n");
}

#[test]
fn a_return_that_is_a_character_is_drawn_and_measured_as_two_cells() {
    let mut app = app_with("a\rb\r\nc\n");
    assert_eq!(
        app.active_buffer().text().line_ending(),
        Some(LineEnding::Lf)
    );
    // Away from the caret, so that only the returns split the row.
    set_cursor(&mut app, 1, 0);
    let drawn = rows(&mut app, 20);
    assert_eq!(
        drawn[0],
        [
            ("a".to_owned(), false),
            ("^M".to_owned(), true),
            ("b".to_owned(), false),
            ("^M".to_owned(), true),
        ]
    );

    let line = app.active_buffer().line_string(0);
    assert_eq!(crate::grapheme::str_width(&line), 6);
    assert_eq!(crate::wrap::display_column(&line, 2, 4), 3);
    assert_eq!(crate::wrap::display_column(&line, 4, 4), 6);
    assert_eq!(visual_column(&line, 4, 4), 6);
    // Two cells stay together at the edge of a wrapped row.
    let wrapped = crate::wrap::segments("abc\rd", 4, 4);
    assert_eq!((wrapped[0].start, wrapped[0].end), (0, 3));

    app.config.editor.render_whitespace = true;
    let drawn = rows(&mut app, 20);
    assert_eq!(drawn[0].last(), Some(&("¬".to_owned(), true)));
    assert_eq!(
        drawn[0].iter().map(|(run, _)| &**run).collect::<String>(),
        "a^Mb^M¬"
    );
}

#[test]
fn a_return_that_ends_a_crlf_row_is_not_drawn() {
    let mut app = app_with("ab\r\nc\r\n");
    set_cursor(&mut app, 1, 0);
    assert_eq!(rows(&mut app, 20)[0], [("ab".to_owned(), false)]);
}

#[test]
fn a_patch_page_reads_crlf_file_rows_as_ended() {
    let patch = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\r\n+new\r\n";
    let mut page = Buffer::virtual_diff("diff", patch);
    let commit = Buffer::git_commit("oid", "commit", patch, 0);
    for _ in 0..2 {
        assert_eq!(page.line_string(3), "-old");
        assert_eq!(commit.line_string(4), "+new");
        assert_eq!(page.to_string(), patch);
        assert!(page.replace_virtual_text(patch));
    }
    // The same rows in a file are three LF to two CRLF.
    assert_eq!(Text::from_str(patch).line_string(3), "-old\r");
}

#[test]
fn a_change_beside_a_return_reaches_the_language_server_as_the_whole_text() {
    let (mut app, _path, mut queue) = rust_app("// a\r\nfn main() {}\n");
    ready(&mut app, crate::lsp::Encoding::Utf8);
    let changes = |app: &mut App, queue: &mut _, transaction: Transaction| {
        drain(queue);
        let before = app.buffers[0].text().clone();
        app.buffers[0].apply(&transaction);
        app.lsp_change(0, &before, &transaction);
        drain(queue)
            .into_iter()
            .find_map(|command| match command {
                LspCommand::Change { changes, .. } => Some(changes),
                _ => None,
            })
            .expect("a change notification")
    };
    // Deleting the return needs a position no server has.
    let full = changes(&mut app, &mut queue, Transaction::delete(4, 5));
    assert_eq!(full[0].range, None);
    assert_eq!(full[0].text, "// a\nfn main() {}\n");
    let partial = changes(&mut app, &mut queue, Transaction::insert(4, "b"));
    assert!(partial[0].range.is_some());
}
