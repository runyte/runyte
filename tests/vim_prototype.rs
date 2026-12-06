// SPDX-License-Identifier: MPL-2.0

//! The Vim-style preset (`keys.preset: vim`, #182), checked against Vim.
//!
//! The preset lives in `src/keymap/presets/vim.yaml`. Each case is one of two
//! kinds:
//!
//! - `vim`: the preset gives Vim's result.
//! - `differs`: an accepted difference the preset keeps, with the reason.
//!
//! Both kinds are enforced. The original pinned gap cases now match Vim;
//! unfinished areas of #182 still need additional acceptance coverage.
//!
//! Expectations assume Vim with `shiftwidth=2` (the config sets `tab_width: 2`)
//! and `backspace=indent,eol,start`, as in `defaults.vim` and Neovim.
//!
//! `cargo test --test vim_prototype -- --nocapture` prints the whole table.
//! The ignored tests are exploration probes that print what they see;
//! `probe_compile_time` also asserts the configuration compiles.

use std::time::Instant;

use runyte::{
    config::Config, headless::HeadlessEditor, input::InputEvent, keymap::KeySequence,
    selection::Selection, test_support::OwnedTempDir, text::Transaction,
};

const VIM: &str = "keys:\n  preset: vim\n";

fn config() -> Config {
    serde_yaml::from_str(&format!(
        "editor: {{scratch_markdown: false, tab_width: 2}}\n{VIM}"
    ))
    .unwrap()
}

/// An editor with the prototype loaded. Configuration errors fail here, so a
/// partly rejected configuration cannot make an unrelated case fail.
fn editor(text: &str, start: usize) -> (OwnedTempDir, HeadlessEditor) {
    editor_with(config(), text, start)
}

fn editor_with(config: Config, text: &str, start: usize) -> (OwnedTempDir, HeadlessEditor) {
    let root = OwnedTempDir::new().unwrap();
    let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
    assert!(
        editor.key_configuration_errors().is_empty(),
        "{:#?}",
        editor.key_configuration_errors()
    );
    editor
        .apply_transaction(Transaction::insert(0, text))
        .unwrap();
    editor.set_active_selection(Selection::point(start));
    editor.snapshot(100, 30);
    (root, editor)
}

fn press(editor: &mut HeadlessEditor, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        editor.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

enum Kind {
    Vim,
    /// A difference from Vim the prototype keeps; the expectation is its own.
    Differs(&'static str),
}

/// One key sequence: the text and caret before it, and the text and mode after.
struct Case {
    label: &'static str,
    text: &'static str,
    start: usize,
    keys: &'static str,
    expected: &'static str,
    mode: &'static str,
    kind: Kind,
}

const N: &str = "NORMAL";

const fn vim(
    label: &'static str,
    text: &'static str,
    start: usize,
    keys: &'static str,
    expected: &'static str,
    mode: &'static str,
) -> Case {
    Case {
        label,
        text,
        start,
        keys,
        expected,
        mode,
        kind: Kind::Vim,
    }
}

const fn differs(
    reason: &'static str,
    label: &'static str,
    text: &'static str,
    start: usize,
    keys: &'static str,
    expected: &'static str,
    mode: &'static str,
) -> Case {
    Case {
        label,
        text,
        start,
        keys,
        expected,
        mode,
        kind: Kind::Differs(reason),
    }
}

const CASES: &[Case] = &[
    vim(
        "cw preserves final single-letter word",
        "one   t",
        3,
        "c w X Esc",
        "oneXt",
        N,
    ),
    vim(
        "cw on blank row",
        "   \ntwo\n",
        0,
        "c w X Esc",
        "X\ntwo\n",
        N,
    ),
    vim("cw on empty row", "\ntwo\n", 0, "c w X Esc", "X\ntwo\n", N),
    vim(
        "cw preserves next row indent",
        "one   \n  two\n",
        3,
        "c w X Esc",
        "oneX\n  two\n",
        N,
    ),
    vim(
        "cw at unterminated EOF",
        "one   ",
        3,
        "c w X Esc",
        "oneX",
        N,
    ),
    vim(
        "cw on spaces",
        "one   two\n",
        3,
        "c w X Esc",
        "oneXtwo\n",
        N,
    ),
    vim(
        "cW on tabs",
        "one\t\ttwo-three\n",
        3,
        "c W X Esc",
        "oneXtwo-three\n",
        N,
    ),
    vim(
        "counted cw on spaces",
        "one   two three\n",
        3,
        "c 2 w X Esc",
        "oneXthree\n",
        N,
    ),
    vim(
        "counted cW on spaces",
        "one   two-three four\n",
        3,
        "2 c W X Esc",
        "oneXfour\n",
        N,
    ),
    vim(
        "cw at word end",
        "one two\n",
        2,
        "c w X Esc",
        "onX two\n",
        N,
    ),
    vim(
        "cw keeps following newline",
        "one   \ntwo\n",
        3,
        "c w X Esc",
        "oneX\ntwo\n",
        N,
    ),
    vim(
        "cw whitespace undo",
        "one   two\n",
        3,
        "c w X Esc u",
        "one   two\n",
        N,
    ),
    vim(
        "cw whitespace dot",
        "a  b  c\n",
        1,
        "c w X Esc l l .",
        "aXbXc\n",
        N,
    ),
    vim(
        "counted cw past the last word keeps the final newline",
        "one   two\n",
        3,
        "c 3 w X Esc",
        "oneX\n",
        N,
    ),
    vim(
        "counted cw past the last word at unterminated EOF",
        "one   two",
        3,
        "c 3 w X Esc",
        "oneX",
        N,
    ),
    vim(
        "counted cw from a word past the last word",
        "one two\n",
        0,
        "c 3 w X Esc",
        "X\n",
        N,
    ),
    vim(
        "counted cw on trailing whitespace",
        "one   \n",
        3,
        "c 2 w X Esc",
        "oneX\n",
        N,
    ),
    vim(
        "counted cW runs out at unterminated EOF",
        "a\taa bbb",
        4,
        "c 2 W X Esc",
        "a\taaX",
        N,
    ),
    vim(
        "counted cw past trailing whitespace at EOF",
        "one two   ",
        0,
        "c 3 w X Esc",
        "X",
        N,
    ),
    vim(
        "counted cw stops on an empty row",
        "a \n\nb\n",
        1,
        "c 2 w X Esc",
        "aX\nb\n",
        N,
    ),
    vim(
        "counted cw stops before an indented row",
        "x  \n\n  y\n",
        1,
        "c 2 w X Esc",
        "xX\n  y\n",
        N,
    ),
    vim(
        "counted cW stops at the end of the last word's row",
        "-\n   bb\t\n\ta",
        3,
        "c 2 W X Esc",
        "-\n X\n\ta",
        N,
    ),
    vim(
        "cw on the empty last row keeps the final newline",
        "\n\n",
        1,
        "c 2 w X Esc",
        "\nX\n",
        N,
    ),
    vim(
        "cW from indentation to a later row changes the row",
        " \t\n\n  a-\t\t\n-",
        1,
        "c 2 W X Esc",
        "X\n  a-\t\t\n-",
        N,
    ),
    vim(
        "cw on a no-break space changes through the next word end",
        "a\u{a0}b c\n",
        1,
        "c w X Esc",
        "aX c\n",
        N,
    ),
    vim(
        "cw on a lone carriage return changes only it",
        "a\rb c\n",
        1,
        "c w X Esc",
        "aXb c\n",
        N,
    ),
    vim(
        "cw on a zero-width space changes through the next word end",
        "a\u{200b}b c\n",
        1,
        "c w X Esc",
        "aX c\n",
        N,
    ),
    vim(
        "cw keeps a CRLF terminator",
        "one   \r\ntwo\r\n",
        3,
        "c w X Esc",
        "oneX\r\ntwo\r\n",
        N,
    ),
    vim(
        "counted cw past the last word keeps a CRLF terminator",
        "one   two\r\n",
        3,
        "c 3 w X Esc",
        "oneX\r\n",
        N,
    ),
    vim(
        "cw grapheme",
        "e\u{301} rest\n",
        0,
        "c w X Esc",
        "X rest\n",
        N,
    ),
    // An operator's last w stops at the end of its row (#216).
    vim(
        "dw stops at the row end",
        "a b\nc\n",
        2,
        "d w",
        "a \nc\n",
        N,
    ),
    vim(
        "dw stops before an indented row",
        "a b\n  c\n",
        2,
        "d w",
        "a \n  c\n",
        N,
    ),
    vim(
        "dw inside a row's last word",
        "ab\ncd\n",
        1,
        "d w",
        "a\ncd\n",
        N,
    ),
    vim(
        "dw on a row's last punctuation",
        "ab -\ncd\n",
        3,
        "d w",
        "ab \ncd\n",
        N,
    ),
    vim(
        "dw stops before an empty row",
        "a b\n\nc\n",
        2,
        "d w",
        "a \n\nc\n",
        N,
    ),
    vim(
        "dw on a row's only word",
        "a\n\nb\n",
        0,
        "d w",
        "\n\nb\n",
        N,
    ),
    vim(
        "dW stops at the row end",
        "a b-c\nd\n",
        2,
        "d W",
        "a \nd\n",
        N,
    ),
    vim(
        "yw stops at the row end",
        "a bc\nd\n",
        2,
        "y w P",
        "a bcbc\nd\n",
        N,
    ),
    vim(
        "yW stops at the row end",
        "a b-c\nd\n",
        2,
        "y W P",
        "a b-cb-c\nd\n",
        N,
    ),
    vim(
        "gUw stops at the row end",
        "ab cd\nef\n",
        3,
        "g U w",
        "ab CD\nef\n",
        N,
    ),
    vim(
        "g~w stops at the row end",
        "ab cd\nef\n",
        3,
        "g ~ w",
        "ab CD\nef\n",
        N,
    ),
    vim(">w stays on its row", "ab\ncd\n", 0, "> w", "  ab\ncd\n", N),
    vim(
        "d2w stops at the row end",
        "a b\nc d\n",
        0,
        "d 2 w",
        "\nc d\n",
        N,
    ),
    vim(
        "2dw stops at the row end",
        "a b\nc d\n",
        0,
        "2 d w",
        "\nc d\n",
        N,
    ),
    vim(
        "d3w crosses rows before the last count",
        "a b\nc d\n",
        0,
        "d 3 w",
        "d\n",
        N,
    ),
    vim(
        "d2w counts an empty row",
        "a b\n\n\nc\n",
        2,
        "d 2 w",
        "a \n\nc\n",
        N,
    ),
    vim(
        "d3w ends the row before an exclusive end",
        "a b\n\n\nc\n",
        2,
        "d 3 w",
        "a \nc\n",
        N,
    ),
    vim(
        "dw on an empty row deletes it",
        "x\n\ny\n",
        2,
        "d w",
        "x\ny\n",
        N,
    ),
    vim(
        "d2w from a row start deletes whole rows",
        "foo\nbar\nbaz\n",
        0,
        "d 2 w",
        "baz\n",
        N,
    ),
    vim(
        "d2w from indentation deletes whole rows before blanks",
        "  foo\nbar  \nbaz\n",
        2,
        "d 2 w",
        "baz\n",
        N,
    ),
    vim(
        "y2w from a row start stays characterwise",
        "foo\nbar\nbaz\n",
        0,
        "y 2 w P",
        "foo\nbarfoo\nbar\nbaz\n",
        N,
    ),
    vim("dw dot", "a b\nc d\n", 2, "d w j l .", "a \nc \n", N),
    vim(
        "dw at the row end undo",
        "a b\nc\n",
        2,
        "d w u",
        "a b\nc\n",
        N,
    ),
    vim(
        "dw keeps a CRLF terminator",
        "a b\r\nc\r\n",
        2,
        "d w",
        "a \r\nc\r\n",
        N,
    ),
    vim(
        "d2w deletes whole CRLF rows",
        "foo\r\nbar\r\nbaz\r\n",
        0,
        "d 2 w",
        "baz\r\n",
        N,
    ),
    // An operator's w from a one-character token, or from a word's last
    // character, stops at the next word start (#217).
    vim("dw on a one-character token", "x-y\n", 1, "d w", "xy\n", N),
    vim(
        "dw on a leading one-character token",
        "-b-c d e\n",
        0,
        "d w",
        "b-c d e\n",
        N,
    ),
    vim("dw on an opening bracket", "(a) b\n", 0, "d w", "a) b\n", N),
    vim(
        "dw on a one-character word",
        "a-bc d\n",
        0,
        "d w",
        "-bc d\n",
        N,
    ),
    vim(
        "dw on a word's last character",
        "ab-c d\n",
        1,
        "d w",
        "a-c d\n",
        N,
    ),
    vim(
        "yw on an opening bracket",
        "(a) b\n",
        0,
        "y w P",
        "((a) b\n",
        N,
    ),
    vim(
        "d3w from a one-character token",
        "-b-c d e\n",
        0,
        "d 3 w",
        "c d e\n",
        N,
    ),
    vim(
        "3w from a one-character token",
        "-b-c d e\n",
        0,
        "3 w i X Esc",
        "-b-Xc d e\n",
        N,
    ),
    vim(
        "cw on an opening bracket",
        "(a) b\n",
        0,
        "c w X Esc",
        "Xa) b\n",
        N,
    ),
    vim(
        "dw counted dot over punctuation",
        "a-b-c d e\n",
        0,
        "d w 3 .",
        "c d e\n",
        N,
    ),
    vim(
        "dw counted dot over words",
        "a b c d e\n",
        0,
        "d w 3 .",
        "e\n",
        N,
    ),
    vim(
        "dW on a one-character token",
        "x-y z\n",
        1,
        "d W",
        "xz\n",
        N,
    ),
    vim(
        "dW on a word's last character",
        "ab-c d\n",
        1,
        "d W",
        "ad\n",
        N,
    ),
    vim(
        "2dw from a one-character token",
        "x-y z\n",
        1,
        "2 d w",
        "xz\n",
        N,
    ),
    vim(
        "gUw on a word's last character",
        "ab-cd e\n",
        1,
        "g U w",
        "aB-cd e\n",
        N,
    ),
    vim(
        "g~w on a one-character word",
        "a-bc d\n",
        0,
        "g ~ w",
        "A-bc d\n",
        N,
    ),
    vim(
        "yw on a word's last character",
        "ab-c d\n",
        1,
        "y w P",
        "abb-c d\n",
        N,
    ),
    vim(
        "dw on a one-character token at the row end",
        "ab-\ncd\n",
        2,
        "d w",
        "ab\ncd\n",
        N,
    ),
    vim(
        "dw on a one-character token at the row start",
        "ab\n-cd\n",
        3,
        "d w",
        "ab\ncd\n",
        N,
    ),
    vim(
        "dw on a one-character token keeps CRLF",
        "x-y\r\nz\r\n",
        1,
        "d w",
        "xy\r\nz\r\n",
        N,
    ),
    vim(
        "dw on a one-character non-ASCII word",
        "é-ü é\n",
        0,
        "d w",
        "-ü é\n",
        N,
    ),
    vim(
        "dw on a one-grapheme word",
        "e\u{301}-x\n",
        0,
        "d w",
        "-x\n",
        N,
    ),
    vim(
        "dw dot on one-character tokens",
        "(a) b\n",
        0,
        "d w .",
        ") b\n",
        N,
    ),
    // An operator's w that runs out of text at the end of the buffer ends on
    // the last character and includes it (#222).
    vim(
        "dw on the buffer's last character",
        "ab c\n",
        3,
        "d w",
        "ab \n",
        N,
    ),
    vim(
        "dw on the last character without a final newline",
        "ab c",
        3,
        "d w",
        "ab ",
        N,
    ),
    vim(
        "dw on the last character of the last word",
        "ab cd",
        4,
        "d w",
        "ab c",
        N,
    ),
    vim(
        "d2w on the buffer's last punctuation",
        "ab -",
        3,
        "d 2 w",
        "ab ",
        N,
    ),
    vim(
        "d2w on the last punctuation of a later row",
        "a-a  \naa -",
        9,
        "d 2 w",
        "a-a  \naa ",
        N,
    ),
    vim(
        "2dw on the buffer's last punctuation",
        "ab -",
        3,
        "2 d w",
        "ab ",
        N,
    ),
    vim(
        "dW on the buffer's last character",
        "ab c-d",
        5,
        "d W",
        "ab c-",
        N,
    ),
    vim(
        "d2W on the buffer's last character",
        "ab -\n",
        3,
        "d 2 W",
        "ab \n",
        N,
    ),
    vim(
        "yw on the buffer's last character",
        "ab cd",
        4,
        "y w P",
        "ab cdd",
        N,
    ),
    vim(
        "y2w on the buffer's last character",
        "ab cd",
        4,
        "y 2 w P",
        "ab cdd",
        N,
    ),
    vim(
        "gUw on the buffer's last character",
        "ab cd",
        4,
        "g U w",
        "ab cD",
        N,
    ),
    vim(
        "g~w on the buffer's last character",
        "ab cd\n",
        4,
        "g ~ w",
        "ab cD\n",
        N,
    ),
    vim(
        ">w on the buffer's last character",
        "ab cd",
        4,
        "> w",
        "  ab cd",
        N,
    ),
    vim(
        "cw on the buffer's last character",
        "ab cd",
        4,
        "c w X Esc",
        "ab cX",
        N,
    ),
    vim(
        "c2w on the buffer's last character",
        "ab cd",
        4,
        "c 2 w X Esc",
        "ab cX",
        N,
    ),
    vim(
        "dw on the last character keeps CRLF",
        "ab cd\r\n",
        4,
        "d w",
        "ab c\r\n",
        N,
    ),
    vim(
        "dw on the last character after a CRLF row",
        "x\r\nab cd",
        7,
        "d w",
        "x\r\nab c",
        N,
    ),
    vim(
        "dw on the last character before an empty row",
        "ab cd\n\n",
        4,
        "d w",
        "ab c\n\n",
        N,
    ),
    vim("dw on a last grapheme", "ab ce\u{301}", 4, "d w", "ab c", N),
    vim(
        "gUw on a last grapheme",
        "ab ce\u{301}\n",
        4,
        "g U w",
        "ab cE\u{301}\n",
        N,
    ),
    vim(
        "dw on trailing blanks at the end",
        "ab cd  ",
        5,
        "d w",
        "ab cd",
        N,
    ),
    vim(
        "dw on the last trailing blank",
        "ab cd  \n",
        6,
        "d w",
        "ab cd \n",
        N,
    ),
    vim(
        "dw dot on the buffer's last character",
        "ab cd ef\nab cd",
        3,
        "d w j l .",
        "ab ef\nab c",
        N,
    ),
    vim(
        "d2w dot on the buffer's last punctuation",
        "a b c\nxy -",
        2,
        "d 2 w j l l .",
        "a \nxy ",
        N,
    ),
    vim(
        "block linewise CRLF paste",
        "abcd\r\nabcd\r\nxy\r\n",
        12,
        "y y g g 0 l Ctrl-v j l p",
        "ad\r\nad\r\nxy\r\nxy\r\n",
        N,
    ),
    vim(
        "block counted linewise CRLF paste",
        "abcd\r\nabcd\r\nxy\r\nzz\r\n",
        12,
        "2 y y g g 0 l Ctrl-v j l 2 p",
        "ad\r\nad\r\nxy\r\nzz\r\nxy\r\nzz\r\nxy\r\nzz\r\n",
        N,
    ),
    vim(
        "block characterwise CRLF paste",
        "ab\r\ncd\r\nwxyz\r\nwxyz\r\nwxyz\r\n",
        0,
        "v j y 0 j j l Ctrl-v j l p",
        "ab\r\ncd\r\nwab\r\ncz\r\nwz\r\nwxyz\r\n",
        N,
    ),
    vim(
        "block CRLF paste undo",
        "abcd\r\nabcd\r\nxy\r\n",
        12,
        "y y g g 0 l Ctrl-v j l p u",
        "abcd\r\nabcd\r\nxy\r\n",
        N,
    ),
    vim(
        "search preserves preceding newline",
        "abc\none\n",
        1,
        "d / o n e Enter",
        "a\none\n",
        N,
    ),
    vim(
        "search promotes whole lines",
        "  abc\none\n",
        1,
        "d / o n e Enter",
        "one\n",
        N,
    ),
    vim(
        "search changes whole line content",
        "abc\none\n",
        0,
        "c / o n e Enter X Esc",
        "X\none\n",
        N,
    ),
    vim(
        "search preserves CRLF",
        "abc\r\none\r\n",
        1,
        "d / o n e Enter",
        "a\r\none\r\n",
        N,
    ),
    vim(
        "backward search joins partial lines",
        "one\nabc\n",
        5,
        "d ? o n e Enter",
        "bc\n",
        N,
    ),
    vim(
        "forward cursor search",
        "one two one",
        0,
        "/ o n e Enter x",
        "one two ne",
        N,
    ),
    vim(
        "backward cursor search",
        "one two one",
        0,
        "? o n e Enter x",
        "one two ne",
        N,
    ),
    vim(
        "counted cursor search",
        "one two one two one",
        0,
        "2 / o n e Enter x",
        "one two one two ne",
        N,
    ),
    vim(
        "directional search repeat",
        "one two one two one",
        0,
        "? o n e Enter n x",
        "one two ne two one",
        N,
    ),
    vim(
        "reverse search repeat",
        "one two one two one",
        0,
        "? o n e Enter N x",
        "ne two one two one",
        N,
    ),
    vim(
        "counted directional repeat",
        "one two one two one",
        0,
        "/ o n e Enter 2 n x",
        "ne two one two one",
        N,
    ),
    vim(
        "search empty prompt repeats query",
        "one two one two one",
        0,
        "/ o n e Enter / Enter x",
        "one two one two ne",
        N,
    ),
    vim(
        "search delete operator",
        "one two one",
        0,
        "d / o n e Enter",
        "one",
        N,
    ),
    vim(
        "backward search delete operator",
        "one two one",
        8,
        "d ? o n e Enter",
        "one",
        N,
    ),
    vim(
        "counted search delete operator",
        "one two one two one",
        0,
        "d 2 / o n e Enter",
        "one",
        N,
    ),
    vim(
        "search change operator",
        "one two one",
        0,
        "c / o n e Enter X Esc",
        "Xone",
        N,
    ),
    vim(
        "search Visual includes destination",
        "one two one",
        0,
        "v / o n e Enter d",
        "ne",
        N,
    ),
    vim(
        "failed search cancels operator",
        "one two one",
        0,
        "d / z Enter x",
        "ne two one",
        N,
    ),
    vim(
        "cancelled search cancels operator",
        "one two one",
        0,
        "d / o n e Esc x",
        "ne two one",
        N,
    ),
    vim(
        "search operator dot",
        "one two one two one",
        0,
        "d / o n e Enter .",
        "one",
        N,
    ),
    vim(
        "search operator macro",
        "one two one two one",
        0,
        "q a d / o n e Enter q @ a",
        "one",
        N,
    ),
    vim(
        "search operator from Insert",
        "one two one",
        0,
        "i Ctrl-o d / o n e Enter X Esc",
        "Xone",
        N,
    ),
    vim(
        "word search skips larger words",
        "one ones one",
        0,
        "* x",
        "one ones ne",
        N,
    ),
    vim(
        "word search from whitespace",
        "one two one two",
        3,
        "* x",
        "one two one wo",
        N,
    ),
    vim(
        "word search remembers backward",
        "one two one two one",
        0,
        "# n x",
        "one two ne two one",
        N,
    ),
    vim(
        "Insert one Visual edit",
        "abc def",
        0,
        "i Ctrl-o v l d Z Esc",
        "Zc def",
        N,
    ),
    vim(
        "Insert one Replace entry",
        "abc def",
        0,
        "i Ctrl-o R Z Esc",
        "Zbc def",
        N,
    ),
    vim(
        "Insert one Normal motion",
        "abc def",
        0,
        "i Ctrl-o w Z Esc",
        "abc Zdef",
        N,
    ),
    vim(
        "Insert one Normal operator",
        "abc def",
        0,
        "i Ctrl-o d w Z Esc",
        "Zdef",
        N,
    ),
    vim(
        "Insert one counted Normal motion",
        "a b c",
        0,
        "i Ctrl-o 2 w Z Esc",
        "a b Zc",
        N,
    ),
    vim(
        "Insert one character find",
        "abc def",
        0,
        "i Ctrl-o f d Z Esc",
        "abc Zdef",
        N,
    ),
    vim(
        "Insert one failed character find",
        "abc",
        0,
        "i Ctrl-o f z Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one cancelled operator",
        "abc",
        0,
        "i Ctrl-o d Esc Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one failed operator",
        "abc",
        0,
        "i Ctrl-o d h Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one cancelled prefix",
        "abc",
        0,
        "i Ctrl-o g Esc Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one unbound key",
        "abc",
        0,
        "i Ctrl-o F12 Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one registered yank",
        "abc",
        0,
        "i Ctrl-o \" a y y Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one command reenters Insert",
        "abc",
        0,
        "i Ctrl-o a Z Esc",
        "aZbc",
        N,
    ),
    vim(
        "Insert one command clamps line end",
        "abc",
        2,
        "a Ctrl-o h Z Esc",
        "aZbc",
        N,
    ),
    vim(
        "Insert one cancelled prompt",
        "abc",
        0,
        "i Ctrl-o : Esc Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one submitted command",
        "abc",
        0,
        "i Ctrl-o : w Enter Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert one recorded macro",
        "abc",
        0,
        "q a l q 0 i Ctrl-o @ a Z Esc",
        "aZbc",
        N,
    ),
    vim(
        "Insert indent at whitespace start",
        "    abc",
        0,
        "i Ctrl-t Z Esc",
        "  Z    abc",
        N,
    ),
    vim(
        "Insert unindent inside whitespace",
        "    abc",
        1,
        "i Ctrl-d Z Esc",
        "Z  abc",
        N,
    ),
    vim(
        "Insert indent inside whitespace",
        "    abc",
        1,
        "i Ctrl-t Z Esc",
        "   Z   abc",
        N,
    ),
    vim(
        "Insert unindent mixed whitespace",
        "\t  abc",
        1,
        "i Ctrl-d Z Esc",
        "Z  abc",
        N,
    ),
    vim(
        "Insert indent rounds upward",
        " abc",
        1,
        "i Ctrl-t Z Esc",
        "  Zabc",
        N,
    ),
    vim(
        "Insert unindent rounds downward",
        "   abc",
        3,
        "i Ctrl-d Z Esc",
        "  Zabc",
        N,
    ),
    vim(
        "Insert named register",
        "abc",
        0,
        "\" a y y i Ctrl-r a Esc",
        "abc\nabc",
        N,
    ),
    vim(
        "Insert unnamed register",
        "abc",
        0,
        "y y i Ctrl-r \" Esc",
        "abc\nabc",
        N,
    ),
    vim(
        "Insert register and continue typing",
        "ab",
        0,
        "y y i Ctrl-r \" Z Esc",
        "ab\nZab",
        N,
    ),
    vim(
        "Insert missing register continues",
        "ab",
        0,
        "i Ctrl-r z Z Esc",
        "Zab",
        N,
    ),
    vim(
        "Insert register operand cancels",
        "ab",
        0,
        "i Ctrl-r Esc Z Esc",
        "Zab",
        N,
    ),
    vim("Insert indent", "abc", 0, "i Ctrl-t Z Esc", "  Zabc", N),
    vim("Insert unindent", "  abc", 2, "i Ctrl-d Z Esc", "Zabc", N),
    vim("Insert indent blank row", "", 0, "i Ctrl-t Z Esc", "  Z", N),
    vim(
        "Insert indent and unindent",
        "abc",
        0,
        "i Ctrl-t Ctrl-d Z Esc",
        "Zabc",
        N,
    ),
    vim(
        "Insert register and indentation one undo",
        "abc",
        0,
        "y y i Ctrl-r \" Ctrl-t Esc u",
        "abc",
        N,
    ),
    differs(
        "reindent preserves text without supported syntax instead of copying the previous line's indent",
        "== plain text",
        "  one\ntwo\n",
        6,
        "= =",
        "  one\ntwo\n",
        N,
    ),
    vim(
        "cTx permits insertion",
        "axbc\n",
        2,
        "c T x Z Esc",
        "axZbc\n",
        N,
    ),
    vim(
        "dTx preserves register",
        "axbc\n",
        0,
        "y l l l d T x P",
        "axabc\n",
        N,
    ),
    vim(
        "cTx preserves register",
        "axbc\n",
        0,
        "y l l l c T x Esc P",
        "aaxbc\n",
        N,
    ),
    vim(
        "yTx empties register",
        "axbc\n",
        0,
        "y l l l y T x P",
        "axbc\n",
        N,
    ),
    vim(
        "counted till repeat",
        "axbx cxdx\n",
        0,
        "t x 2 ; x",
        "axx cxdx\n",
        N,
    ),
    vim(
        "three till repeat",
        "axbx cxdx\n",
        0,
        "t x 3 ; x",
        "axbx xdx\n",
        N,
    ),
    vim(
        "counted reverse till repeat",
        "axbx cxdxZ\n",
        9,
        "T x 2 ; x",
        "axbx cxxZ\n",
        N,
    ),
    vim(
        "counted till operator",
        "axbx cxdx\n",
        0,
        "t x d 2 ;",
        "x cxdx\n",
        N,
    ),
    vim("2fx", "axbxcd\n", 0, "2 f x x", "axbcd\n", N),
    vim("2tx", "axbxcd\n", 0, "2 t x x", "axxcd\n", N),
    vim("2Fx", "axbxcxd\n", 6, "2 F x x", "axbcxd\n", N),
    vim("2Tx", "axbxcxd\n", 6, "2 T x x", "axbxxd\n", N),
    vim("2d2fx", "axbxcxdxez\n", 0, "2 d 2 f x", "ez\n", N),
    vim("f repeat", "axbxcxd\n", 0, "f x ; x", "axbcxd\n", N),
    vim("t repeat", "axbxcxd\n", 0, "t x ; x", "axxcxd\n", N),
    vim("F repeat", "axbxcxd\n", 6, "F x ; x", "axbcxd\n", N),
    vim("T repeat", "axbxcxd\n", 6, "T x ; x", "axbxxd\n", N),
    vim("f reverse", "axbxcxd\n", 0, "f x ; , x", "abxcxd\n", N),
    vim("t reverse", "axbxcxd\n", 0, "t x ; ,", "axbxcxd\n", N),
    vim("F reverse", "axbxcxd\n", 6, "F x ; , x", "axbxcd\n", N),
    vim("T reverse", "axbxcxd\n", 6, "T x ; ,", "axbxcxd\n", N),
    vim("f operator repeat", "axbxcxd\n", 0, "f x d ;", "acxd\n", N),
    vim("t operator repeat", "axbxcxd\n", 0, "t x d ;", "xcxd\n", N),
    vim("F operator repeat", "axbxcxd\n", 6, "F x d ;", "axbxd\n", N),
    vim("T operator repeat", "axbxcxd\n", 6, "T x d ;", "axbxd\n", N),
    vim(
        "f operator reverse",
        "axbxcxd\n",
        0,
        "2 f x d ,",
        "axcxd\n",
        N,
    ),
    vim(
        "t operator reverse",
        "axbxcxd\n",
        0,
        "2 t x d ,",
        "axbxcxd\n",
        N,
    ),
    vim(
        "F operator reverse",
        "axbxcxd\n",
        6,
        "2 F x d ,",
        "axbd\n",
        N,
    ),
    vim(
        "T operator reverse",
        "axbxcxd\n",
        6,
        "2 T x d ,",
        "axbxcxd\n",
        N,
    ),
    vim(
        "reverse preserves find",
        "axbxcxdxe\n",
        0,
        "2 f x , ; x",
        "axbcxdxe\n",
        N,
    ),
    vim(
        "repeat count",
        "axbxcxdxe\n",
        0,
        "f x 2 ; x",
        "axbxcdxe\n",
        N,
    ),
    vim("adjacent dt", "axbc\n", 0, "d t x", "xbc\n", N),
    vim("adjacent dT", "axbc\n", 2, "d T x", "axbc\n", N),
    vim(
        "line local find",
        "abc\nxdef\n",
        0,
        "d f x",
        "abc\nxdef\n",
        N,
    ),
    vim("missing repeat", "abcd\n", 0, "d ;", "abcd\n", N),
    vim(
        "failed find remembered",
        "abcx\n",
        0,
        "f z d ;",
        "abcx\n",
        N,
    ),
    vim(
        "visual reverse find",
        "axbxcxd\n",
        6,
        "v h h F x d",
        "axb\n",
        N,
    ),
    vim(
        "visual repeat forward",
        "axbxcxd\n",
        0,
        "f x l l v h h ; d",
        "axbcxd\n",
        N,
    ),
    vim("find dot", "axbxcxd\n", 0, "d f x .", "cxd\n", N),
    vim("dw", "one two three\n", 0, "d w", "two three\n", N),
    vim("de", "one two three\n", 0, "d e", " two three\n", N),
    vim("cw acts as ce", "one two\n", 0, "c w X Esc", "X two\n", N),
    vim("2d3w", "a b c d e f g h\n", 0, "2 d 3 w", "g h\n", N),
    vim("dd", "one\ntwo\nthree\n", 0, "d d", "two\nthree\n", N),
    vim("3dd", "1\n2\n3\n4\n", 0, "3 d d", "4\n", N),
    vim("dj", "one\ntwo\nthree\n", 0, "d j", "three\n", N),
    vim("d2j", "1\n2\n3\n4\n", 0, "d 2 j", "4\n", N),
    vim("dk", "one\ntwo\nthree\n", 4, "d k", "three\n", N),
    vim("dG", "one\ntwo\nthree\n", 4, "d G", "one\n", N),
    vim("dgg", "one\ntwo\nthree\n", 4, "d g g", "three\n", N),
    vim("dl (one char)", "abcd\n", 1, "d l", "acd\n", N),
    vim("dh (char before)", "abcd\n", 2, "d h", "acd\n", N),
    vim("db (exclusive)", "one two\n", 4, "d b", "two\n", N),
    vim("d$", "one two\nnext\n", 0, "d $", "\nnext\n", N),
    vim("d0 (exclusive)", "one two\n", 4, "d 0", "two\n", N),
    vim("dfx", "abcxdef\n", 0, "d f x", "def\n", N),
    vim("dtx", "abcxdef\n", 0, "d t x", "xdef\n", N),
    vim("diw", "one two\n", 0, "d i w", " two\n", N),
    vim("daw", "one two\n", 0, "d a w", "two\n", N),
    vim("ci(", "f(a, b)\n", 3, "c i ( X Esc", "f(X)\n", N),
    vim("di\"", "say \"hi there\"\n", 6, "d i \"", "say \"\"\n", N),
    vim("da[", "x[1, 2]y\n", 2, "d a [", "xy\n", N),
    vim("x", "abc\n", 0, "x", "bc\n", N),
    vim("3x", "abcdef\n", 0, "3 x", "def\n", N),
    vim("3x register", "abcdef\n", 0, "3 x P", "abcdef\n", N),
    vim("3x one undo", "abcdef\n", 0, "3 x u", "abcdef\n", N),
    vim("3x dot", "abcdefghij\n", 0, "3 x .", "ghij\n", N),
    vim(
        "3x replacement dot count",
        "abcdefghij\n",
        0,
        "3 x 2 .",
        "fghij\n",
        N,
    ),
    vim("3x stops at line end", "ab\ncd\n", 0, "3 x", "\ncd\n", N),
    vim("3s", "abcdef\n", 0, "3 s Z Esc", "Zdef\n", N),
    vim("3s one undo", "abcdef\n", 0, "3 s Z Esc u", "abcdef\n", N),
    vim("s empty line", "\n", 0, "s Z Esc", "Z\n", N),
    vim("3~", "abcdef\n", 0, "3 ~", "ABCdef\n", N),
    vim("3~ advances", "abcdef\n", 0, "3 ~ x", "ABCef\n", N),
    vim("3r", "abcdef\n", 0, "3 r Z", "ZZZdef\n", N),
    vim("3r cursor", "abcdef\n", 0, "3 r Z x", "ZZdef\n", N),
    vim(
        "3r refuses short line",
        "ab\ncd\n",
        0,
        "3 r Z",
        "ab\ncd\n",
        N,
    ),
    vim("3r one undo", "abcdef\n", 0, "3 r Z u", "abcdef\n", N),
    vim(
        "2Y",
        "one\ntwo\nthree\n",
        1,
        "2 Y P",
        "one\ntwo\none\ntwo\nthree\n",
        N,
    ),
    vim("X", "abc\n", 2, "X", "ac\n", N),
    vim("D", "one two\nnext\n", 4, "D", "one \nnext\n", N),
    vim("C", "one two\n", 4, "C X Esc", "one X\n", N),
    vim("s", "abc\n", 1, "s X Esc", "aXc\n", N),
    vim("S", "one\ntwo\n", 0, "S X Esc", "X\ntwo\n", N),
    vim("r", "abc\n", 1, "r Z", "aZc\n", N),
    vim("~", "abc\n", 0, "~ ~", "ABc\n", N),
    vim("guw", "ONE TWO\n", 0, "g u w", "one TWO\n", N),
    vim("gUw", "one two\n", 0, "g U w", "ONE two\n", N),
    vim("guu", "ONE TWO\nNEXT\n", 2, "g u u", "one two\nNEXT\n", N),
    vim("gUU", "one two\nnext\n", 2, "g U U", "ONE TWO\nnext\n", N),
    vim(
        "2gUw",
        "one two three\n",
        0,
        "2 g U w",
        "ONE TWO three\n",
        N,
    ),
    vim("guw dot", "ONE TWO\n", 0, "g u w w .", "one two\n", N),
    vim("Visual u", "ABCDEF\n", 1, "v 2 l u", "AbcdEF\n", N),
    vim("Visual U", "abcdef\n", 1, "v 2 l U", "aBCDef\n", N),
    vim(
        "ge blank line",
        "one\n\nthree\n",
        5,
        "g e i X Esc",
        "one\nX\nthree\n",
        N,
    ),
    vim(
        "ge punctuation boundary",
        "one.two three\n",
        4,
        "g e x",
        "onetwo three\n",
        N,
    ),
    vim(
        "2ge consecutive blanks",
        "a\n\n\nb\n",
        4,
        "2 g e i X Esc",
        "a\nX\n\nb\n",
        N,
    ),
    vim(
        "ge CRLF blank",
        "a\r\n\r\nb\r\n",
        5,
        "g e i X Esc",
        "a\r\nX\r\nb\r\n",
        N,
    ),
    vim("dge blank line", "a\n\nbcd\n", 3, "d g e", "a\ncd\n", N),
    vim("dge BOF no-op", "abc\n", 0, "d g e", "abc\n", N),
    vim("dgE BOF no-op", "abc\n", 0, "d g E", "abc\n", N),
    vim("2ge grapheme", "a\u{301} b c\n", 5, "2 g e x", " b c\n", N),
    vim(
        "gUw Unicode expansion",
        "ß abc\n",
        0,
        "g U w",
        "SS abc\n",
        N,
    ),
    vim("ge", "one two three\n", 8, "g e x", "one tw three\n", N),
    vim("2ge", "one two three\n", 8, "2 g e x", "on two three\n", N),
    vim(
        "ge punctuation",
        "one.two three\n",
        8,
        "g e x",
        "one.tw three\n",
        N,
    ),
    vim(
        "gE punctuation",
        "one.two three\n",
        8,
        "g E x",
        "one.tw three\n",
        N,
    ),
    vim(
        "ge within word",
        "one two three\n",
        6,
        "g e x",
        "on two three\n",
        N,
    ),
    vim(
        "gE within long word",
        "one.two three\n",
        6,
        "g E x",
        "ne.two three\n",
        N,
    ),
    vim("dge", "one two three\n", 8, "d g e", "one twhree\n", N),
    vim("g~w", "one two\n", 0, "g ~ w", "ONE two\n", N),
    vim("J", "one\ntwo\n", 0, "J", "one two\n", N),
    vim("i", "abc\n", 1, "i X Esc", "aXbc\n", N),
    vim("a", "abc\n", 1, "a X Esc", "abXc\n", N),
    vim("I", "  abc\n", 4, "I X Esc", "  Xabc\n", N),
    vim("A", "abc\nd\n", 0, "A X Esc", "abcX\nd\n", N),
    vim("o", "abc\nd\n", 0, "o X Esc", "abc\nX\nd\n", N),
    vim("O", "abc\nd\n", 4, "O X Esc", "abc\nX\nd\n", N),
    vim("R", "abcd\n", 1, "R X Y Esc", "aXYd\n", N),
    vim("insert Ctrl-w", "one two\n", 7, "a Ctrl-w Esc", "one \n", N),
    vim(
        "insert Ctrl-w then text",
        "one two\n",
        7,
        "a Ctrl-w X Esc",
        "one X\n",
        N,
    ),
    vim("insert Ctrl-u", "one two\n", 7, "a Ctrl-u Esc", "\n", N),
    vim(
        "yy p (linewise paste below)",
        "one\ntwo\n",
        0,
        "y y p",
        "one\none\ntwo\n",
        N,
    ),
    vim("yw P", "one two\n", 0, "y w P", "one one two\n", N),
    vim("dd p", "one\ntwo\n", 0, "d d p", "two\none\n", N),
    vim(
        "\"add \"aP",
        "one\ntwo\nthree\n",
        0,
        "\" a d d j \" a P",
        "two\none\nthree\n",
        N,
    ),
    vim("dw .", "a b c d\n", 0, "d w .", "c d\n", N),
    vim("u", "one two\n", 0, "d w u", "one two\n", N),
    vim("v l d", "one two\n", 0, "v l d", "e two\n", N),
    vim("v e y P", "one two\n", 0, "v e y P", "oneone two\n", N),
    vim("V j d", "1\n2\n3\n", 0, "V j d", "3\n", N),
    vim("V >", "one\ntwo\n", 0, "V >", "  one\ntwo\n", N),
    vim("v i w c", "one two\n", 4, "v i w c X Esc", "one X\n", N),
    vim("v ~", "abc\n", 0, "v l ~", "ABc\n", N),
    vim("v Esc", "abc\n", 0, "v l Esc", "abc\n", N),
    vim(
        "V then v (visual-line to visual)",
        "abc\n",
        0,
        "V v",
        "abc\n",
        "VISUAL",
    ),
    vim("d Esc", "abc\n", 0, "d Esc", "abc\n", N),
    vim("2gg then dd", "1\n2\n3\n", 0, "2 g g d d", "1\n3\n", N),
    vim("G then dd", "1\n2\n3\n", 0, "G d d", "1\n2\n", N),
    vim(
        "G keeps trailing empty logical line",
        "one\n\n",
        0,
        "G d d",
        "one\n",
        N,
    ),
    vim(
        "G without final newline",
        "one\ntwo",
        0,
        "G x",
        "one\nwo",
        N,
    ),
    vim(
        "G first nonblank",
        "one\n  two\n",
        0,
        "G x",
        "one\n  wo\n",
        N,
    ),
    vim("oversized G", "one\ntwo\n", 0, "9 9 G x", "one\nwo\n", N),
    vim(
        "G whitespace line",
        "one\n   \n",
        0,
        "G r X",
        "one\n  X\n",
        N,
    ),
    vim(
        "d} preserves separator",
        "a\nb\n\nc\n",
        0,
        "d }",
        "\nc\n",
        N,
    ),
    vim("G empty document", "", 0, "G", "", N),
    vim("G single blank line", "\n", 0, "G", "\n", N),
    vim(
        "previous paragraph boundary",
        "a\nb\n\nc\n",
        5,
        "{ d d",
        "a\nb\nc\n",
        N,
    ),
    vim(
        "paragraph skips current blank run",
        "a\n\n\nb\n\nc\n",
        2,
        "} d d",
        "a\n\n\nb\nc\n",
        N,
    ),
    vim(
        "paragraph count",
        "a\n\nb\n\nc\n",
        0,
        "2 } d d",
        "a\n\nb\nc\n",
        N,
    ),
    vim(
        "paragraph whitespace is text",
        "a\n  \nb\n\nc\n",
        0,
        "} d d",
        "a\n  \nb\nc\n",
        N,
    ),
    vim("2G then dd", "1\n2\n3\n", 0, "2 G d d", "1\n3\n", N),
    vim(
        "w motion",
        "one two three\n",
        0,
        "w w x",
        "one two hree\n",
        N,
    ),
    // A word motion that runs out of words stops on the last row's last
    // character, never on the empty row after the final line break (#219).
    vim("w on the last word", "a\nb\n", 2, "w i X Esc", "a\nXb\n", N),
    vim("W on the last word", "a\nb\n", 2, "W i X Esc", "a\nXb\n", N),
    vim("w then a", "a\nb\n", 2, "w w a X Esc", "a\nbX\n", N),
    vim(
        "w on the last word after empty rows",
        "a\n\n\nb\n",
        5,
        "w i X Esc",
        "a\n\n\nXb\n",
        N,
    ),
    vim(
        "w from the last word's start",
        "a\nfoo bar\n",
        6,
        "w i X Esc",
        "a\nfoo baXr\n",
        N,
    ),
    vim(
        "3w runs out of words",
        "a\nfoo bar\n",
        2,
        "3 w i X Esc",
        "a\nfoo baXr\n",
        N,
    ),
    vim(
        "2W runs out of words",
        "a\nfoo-bar\n",
        2,
        "2 W i X Esc",
        "a\nfoo-baXr\n",
        N,
    ),
    vim(
        "w from trailing blanks",
        "a\nfoo bar  \n",
        9,
        "w i X Esc",
        "a\nfoo bar X \n",
        N,
    ),
    vim(
        "w without a final line break",
        "a\nfoo bar",
        6,
        "w i X Esc",
        "a\nfoo baXr",
        N,
    ),
    vim(
        "w on the last word, CRLF",
        "a\r\nb\r\n",
        3,
        "w i X Esc",
        "a\r\nXb\r\n",
        N,
    ),
    vim(
        "e on the last word's end",
        "a\nfoo bar\n",
        8,
        "e i X Esc",
        "a\nfoo baXr\n",
        N,
    ),
    vim(
        "E before trailing blanks",
        "a\nfoo bar  \n",
        8,
        "E i X Esc",
        "a\nfoo bar X \n",
        N,
    ),
    vim(
        "3e runs out of words",
        "foo bar\n",
        0,
        "3 e i X Esc",
        "foo baXr\n",
        N,
    ),
    vim(
        "e without a final line break",
        "a\nfoo bar",
        8,
        "e i X Esc",
        "a\nfoo baXr",
        N,
    ),
    vim(
        "e onto trailing empty rows",
        "a\nfoo bar\n\n\n",
        8,
        "e i X Esc",
        "a\nfoo bar\n\nX\n",
        N,
    ),
    // An operator's e or E with no word end left to reach still takes the
    // character under the caret, as Vim's inclusive motion does; on an
    // empty last row there is nothing to take (#225).
    vim(
        "de on the buffer's last character",
        "aaa\n",
        2,
        "d e",
        "aa\n",
        N,
    ),
    vim(
        "de on the last character without a final newline",
        "aaa",
        2,
        "d e",
        "aa",
        N,
    ),
    vim(
        "dE on the buffer's last character",
        "foo aaa\n",
        6,
        "d E",
        "foo aa\n",
        N,
    ),
    vim(
        "de on the last character of a later row",
        "foo\nbar\n",
        6,
        "d e",
        "foo\nba\n",
        N,
    ),
    vim(
        "de on a later row without a final newline",
        "foo\nbar",
        6,
        "d e",
        "foo\nba",
        N,
    ),
    vim(
        "de on the buffer's last punctuation",
        "x aa;\n",
        4,
        "d e",
        "x aa\n",
        N,
    ),
    vim(
        "d2e on the buffer's last character",
        "aaa\n",
        2,
        "d 2 e",
        "aa\n",
        N,
    ),
    vim(
        "2de on the buffer's last character",
        "aaa\n",
        2,
        "2 d e",
        "aa\n",
        N,
    ),
    vim(
        "d3E on the buffer's last character",
        "a.b\n",
        2,
        "d 3 E",
        "a.\n",
        N,
    ),
    vim(
        "ye on the buffer's last character",
        "aaa\n",
        2,
        "y e P",
        "aaaa\n",
        N,
    ),
    vim(
        "yE on the buffer's last character",
        "x aa;\n",
        4,
        "y E P",
        "x aa;;\n",
        N,
    ),
    vim(
        "ce on the buffer's last character",
        "aaa\n",
        2,
        "c e X Esc",
        "aaX\n",
        N,
    ),
    vim(
        "cE on the buffer's last character",
        "a.b\n",
        2,
        "c E X Esc",
        "a.X\n",
        N,
    ),
    vim(
        ">e on the buffer's last character",
        "aaa\n",
        2,
        "> e",
        "  aaa\n",
        N,
    ),
    vim(
        "<e on the buffer's last character",
        "  aA\n",
        3,
        "< e",
        "aA\n",
        N,
    ),
    vim(
        "g~e on the buffer's last character",
        "aaa\n",
        2,
        "g ~ e",
        "aaA\n",
        N,
    ),
    vim(
        "gUe on the buffer's last character",
        "foo\nbar",
        6,
        "g U e",
        "foo\nbaR",
        N,
    ),
    vim(
        "guE on the buffer's last character",
        "  aA\n",
        3,
        "g u E",
        "  aa\n",
        N,
    ),
    vim("de on a trailing blank", "aaa  \n", 4, "d e", "aaa \n", N),
    vim(
        "de on a last row of blanks",
        "aa\n  \n",
        4,
        "d e",
        "aa\n \n",
        N,
    ),
    vim(
        "de on the last character, CRLF",
        "aaa\r\n",
        2,
        "d e",
        "aa\r\n",
        N,
    ),
    vim(
        "ce on a later row's last character, CRLF",
        "foo\r\nbar\r\n",
        7,
        "c e X Esc",
        "foo\r\nbaX\r\n",
        N,
    ),
    vim("de on a last grapheme", "ab\u{301}\n", 1, "d e", "a\n", N),
    vim(
        "ce on a last wide character",
        "a\u{65e5}\n",
        1,
        "c e X Esc",
        "aX\n",
        N,
    ),
    vim("de on an empty last row", "aaa\n\n", 4, "d e", "aaa\n\n", N),
    vim(
        "ye on an empty last row",
        "aaa\n\n",
        4,
        "y e P",
        "aaa\n\n",
        N,
    ),
    vim(">e on an empty last row", "aaa\n\n", 4, "> e", "aaa\n\n", N),
    vim("de on an empty buffer row", "\n", 0, "d E", "\n", N),
    vim(
        "de on an empty last row, CRLF",
        "aaa\r\n\r\n",
        5,
        "d e",
        "aaa\r\n\r\n",
        N,
    ),
    vim("de onto an empty last row", "aa\n\n", 1, "d e", "a\n", N),
    vim(
        "e on the buffer's last character fails",
        "aaa\n",
        2,
        "e x",
        "aa\n",
        N,
    ),
    vim(
        "E on a trailing blank fails",
        "aaa  \n",
        4,
        "E x",
        "aaa \n",
        N,
    ),
    vim(
        "v e on the buffer's last character",
        "aaa\n",
        2,
        "v e d",
        "aa\n",
        N,
    ),
    vim(
        "de dot on the last character",
        "aaaa\n",
        3,
        "d e .",
        "aa\n",
        N,
    ),
    vim(
        "de dot from a word to the end",
        "ab cd\n",
        0,
        "d e $ .",
        " c\n",
        N,
    ),
    vim(
        "ce dot on the last character",
        "aaaa\n",
        3,
        "c e X Esc .",
        "aaaX\n",
        N,
    ),
    vim(
        ">e dot on the last character",
        "aaa\n",
        2,
        "> e .",
        "    aaa\n",
        N,
    ),
    vim(
        "d2e resumes from the word end",
        "ab.c d\n",
        0,
        "d 2 e",
        "c d\n",
        N,
    ),
    vim(
        "2de resumes from the word end",
        "ab.c d\n",
        0,
        "2 d e",
        "c d\n",
        N,
    ),
    vim("d3e through punctuation", "ab.c d\n", 0, "d 3 e", " d\n", N),
    vim(
        "c2e through punctuation",
        "ab.c d\n",
        0,
        "c 2 e X Esc",
        "Xc d\n",
        N,
    ),
    vim(
        "y2e through punctuation",
        "ab.c d\n",
        0,
        "y 2 e P",
        "ab.ab.c d\n",
        N,
    ),
    vim("d9e runs out of words", "ab.c d\n", 0, "d 9 e", "\n", N),
    vim("d2e over an empty row", "ab\n\ncd\n", 1, "d 2 e", "a\n", N),
    vim(
        "de undo on the last character",
        "aaa\n",
        2,
        "d e u",
        "aaa\n",
        N,
    ),
    vim(
        "ce undo on the last character",
        "foo\nbar",
        6,
        "c e X Esc u",
        "foo\nbar",
        N,
    ),
    // Normal-mode w, W, b and B stop on empty rows, which Vim counts as
    // words, and cross rows of spaces or tabs. b and B under an operator
    // stop there too, and an operand that ends at a later row's first
    // column ends with the previous row instead, linewise from
    // indentation (#218).
    vim(
        "w stops on an empty row",
        "a\n\nb\n",
        0,
        "w i X Esc",
        "a\nX\nb\n",
        N,
    ),
    vim(
        "w w stops on each empty row",
        "a\n\n\nb\n",
        0,
        "w w i X Esc",
        "a\n\nX\nb\n",
        N,
    ),
    vim(
        "b stops on an empty row",
        "a\n\nb\n",
        3,
        "b i X Esc",
        "a\nX\nb\n",
        N,
    ),
    vim(
        "w then e from an empty row",
        "a\n\nb c\n",
        0,
        "w e a X Esc",
        "a\n\nbX c\n",
        N,
    ),
    vim(
        "W stops on an empty row",
        "a-b\n\nc\n",
        0,
        "W i X Esc",
        "a-b\nX\nc\n",
        N,
    ),
    vim(
        "B stops on an empty row",
        "a\n\nb-c\n",
        5,
        "B i X Esc",
        "a\n\nXb-c\n",
        N,
    ),
    vim(
        "2b crosses two empty rows",
        "a\n\n\nb\n",
        4,
        "2 b i X Esc",
        "a\nX\n\nb\n",
        N,
    ),
    vim(
        "3w counts each empty row",
        "a\n\n\nb c\n",
        0,
        "3 w i X Esc",
        "a\n\n\nXb c\n",
        N,
    ),
    vim(
        "2W counts each empty row",
        "a\n\n\nb c\n",
        0,
        "2 W i X Esc",
        "a\n\nX\nb c\n",
        N,
    ),
    vim(
        "3B counts each empty row",
        "a-b\n\n\nc d\n",
        6,
        "3 B i X Esc",
        "Xa-b\n\n\nc d\n",
        N,
    ),
    vim(
        "w crosses a row of spaces",
        "a\n  \nb\n",
        0,
        "w i X Esc",
        "a\n  \nXb\n",
        N,
    ),
    vim(
        "w crosses a row of tabs",
        "a\n\t\nb\n",
        0,
        "w i X Esc",
        "a\n\t\nXb\n",
        N,
    ),
    vim(
        "b crosses a row of spaces",
        "a\n  \nb\n",
        5,
        "b i X Esc",
        "Xa\n  \nb\n",
        N,
    ),
    vim(
        "w stops on the first trailing empty row",
        "a b\n\n\n",
        2,
        "w i X Esc",
        "a b\nX\n\n",
        N,
    ),
    vim(
        "2w stops on the second trailing empty row",
        "a b\n\n\n",
        2,
        "2 w i X Esc",
        "a b\n\nX\n",
        N,
    ),
    vim(
        "3w stays on the last trailing empty row",
        "a b\n\n\n",
        2,
        "3 w i X Esc",
        "a b\n\nX\n",
        N,
    ),
    vim(
        "w onto an empty last row",
        "a\n\n",
        0,
        "w i X Esc",
        "a\nX\n",
        N,
    ),
    vim(
        "w on an empty last row stays",
        "a\n\n",
        2,
        "w i X Esc",
        "a\nX\n",
        N,
    ),
    vim(
        "w to an empty row without a final line break",
        "a\n\nb",
        0,
        "w i X Esc",
        "a\nX\nb",
        N,
    ),
    vim(
        "b to an empty row without a final line break",
        "a\n\nb",
        3,
        "b i X Esc",
        "a\nX\nb",
        N,
    ),
    vim(
        "w stops on an empty row, CRLF",
        "a\r\n\r\nb\r\n",
        0,
        "w i X Esc",
        "a\r\nX\r\nb\r\n",
        N,
    ),
    vim(
        "b stops on an empty row, CRLF",
        "a\r\n\r\nb\r\n",
        5,
        "b i X Esc",
        "a\r\nX\r\nb\r\n",
        N,
    ),
    vim(
        "w from a leading empty row",
        "\n\na\n",
        0,
        "w i X Esc",
        "\nX\na\n",
        N,
    ),
    vim(
        "b onto a leading empty row",
        "\n\na\n",
        2,
        "b i X Esc",
        "\nX\na\n",
        N,
    ),
    vim(
        "w after trailing blanks stops on an empty row",
        "x  \n\n  y\n",
        0,
        "w i X Esc",
        "x  \nX\n  y\n",
        N,
    ),
    vim(
        "d2w across an empty row",
        "a \n\nb\n",
        1,
        "d 2 w",
        "a\nb\n",
        N,
    ),
    vim(
        "d2w counts empty rows",
        "a\n\n\nb\n",
        0,
        "d 2 w",
        "\nb\n",
        N,
    ),
    vim(
        "db deletes back to an empty row",
        "a\n\nb\n",
        3,
        "d b",
        "a\nb\n",
        N,
    ),
    vim(
        "dB deletes back to an empty row",
        "a-b\n\nc\n",
        5,
        "d B",
        "a-b\nc\n",
        N,
    ),
    vim(
        "d2b crosses two empty rows",
        "a\n\n\nb\n",
        4,
        "d 2 b",
        "a\nb\n",
        N,
    ),
    vim(
        "d2b from a row start ends with the previous row",
        "x a\n\nb\n",
        5,
        "d 2 b",
        "x \nb\n",
        N,
    ),
    vim(
        "cb onto an empty row changes it",
        "a\n\nb\n",
        3,
        "c b X Esc",
        "a\nX\nb\n",
        N,
    ),
    vim(
        "cb from an empty row changes the previous row",
        "a\n\nb c\n",
        2,
        "c b X Esc",
        "X\n\nb c\n",
        N,
    ),
    vim(
        "cb to indentation changes the whole row",
        "  a\n\n  b\n",
        4,
        "c b X Esc",
        "X\n\n  b\n",
        N,
    ),
    vim(
        "cb onto an empty row, CRLF",
        "a\r\n\r\nb\r\n",
        5,
        "c b X Esc",
        "a\r\nX\r\nb\r\n",
        N,
    ),
    vim(
        "yb onto an empty row",
        "a\n\nb\n",
        3,
        "y b P",
        "a\n\n\nb\n",
        N,
    ),
    vim(
        "yb from a row start keeps the caret",
        "  a\nb c\n",
        4,
        "y b i X Esc",
        "  Xa\nb c\n",
        N,
    ),
    vim("% from before a pair", "a (bc)\n", 0, "% x", "a (bc\n", N),
    differs(
        "% uses raw text-object pairing, including quoted delimiters",
        "% quoted delimiter",
        "(\"(\")\n",
        0,
        "% x",
        "\"(\")\n",
        N,
    ),
    differs(
        "% uses text-object escaping and skips escaped delimiters",
        "% escaped delimiters",
        "\\( abc \\)\n",
        1,
        "% x",
        "\\ abc \\)\n",
        N,
    ),
    vim("% reverse", "(abc)\n", 4, "% x", "abc)\n", N),
    vim("% operator", "(abc) tail\n", 0, "d %", " tail\n", N),
    vim("e motion", "one two\n", 0, "e x", "on two\n", N),
    vim("$ motion", "one two\n", 0, "$ x", "one tw\n", N),
    vim("^ motion", "  abc\n", 5, "^ x", "  bc\n", N),
    vim("0 motion", "  abc\n", 4, "0 x", " abc\n", N),
    vim("f motion", "abcxdef\n", 0, "f x x", "abcdef\n", N),
    vim("% motion", "(abc)\n", 0, "% x", "(abc\n", N),
    vim("} motion", "a\nb\n\nc\n", 0, "} d d", "a\nb\nc\n", N),
    vim(
        "5j count",
        "1\n2\n3\n4\n5\n6\n7\n",
        0,
        "5 j x",
        "1\n2\n3\n4\n5\n\n7\n",
        N,
    ),
    vim(
        "n",
        "foo bar foo baz foo\n",
        0,
        "* n x",
        "foo bar foo baz oo\n",
        N,
    ),
    vim(
        "N",
        "foo bar foo baz foo\n",
        0,
        "* N x",
        "oo bar foo baz foo\n",
        N,
    ),
    vim("qa ... q @a", "a\nb\nc\n", 0, "q a x j q @ a", "\n\nc\n", N),
    vim("@@ before replay", "abc\n", 0, "@ @", "abc\n", N),
    vim(
        "@@ repeats replay",
        "abcdef\n",
        0,
        "q a x q @ a @ @",
        "def\n",
        N,
    ),
    vim("counted @@", "abcdefg\n", 0, "q a x q @ a 3 @ @", "fg\n", N),
    vim(
        "recording does not replace @@",
        "abcdefgh\n",
        0,
        "q a x q @ a q b l q @ @",
        "cefgh\n",
        N,
    ),
    vim(
        "@@ after nested replay",
        "abcdefghijkl\n",
        0,
        "q a x q q b @ a x q @ b @ @",
        "ghijkl\n",
        N,
    ),
    vim("dit", "<a>hello</a>\n", 4, "d i t", "<a></a>\n", N),
    vim("dat", "x<a>hello</a>y\n", 5, "d a t", "xy\n", N),
    vim("cit", "<a>hello</a>\n", 4, "c i t X Esc", "<a>X</a>\n", N),
    vim(
        "dit on opening tag",
        "<a>hello</a>\n",
        1,
        "d i t",
        "<a></a>\n",
        N,
    ),
    vim(
        "dit on closing tag",
        "<a>hello</a>\n",
        10,
        "d i t",
        "<a></a>\n",
        N,
    ),
    vim(
        "nested dit",
        "<a><a>xy</a></a>\n",
        6,
        "d i t",
        "<a><a></a></a>\n",
        N,
    ),
    vim(
        "counted dit",
        "<a><b>xy</b></a>\n",
        6,
        "d 2 i t",
        "<a></a>\n",
        N,
    ),
    vim(
        "counted dat",
        "x<a><b>xy</b></a>y\n",
        7,
        "2 d a t",
        "xy\n",
        N,
    ),
    vim(
        "tag count failure",
        "<a>x</a>\n",
        3,
        "d 2 i t",
        "<a>x</a>\n",
        N,
    ),
    vim("empty dit", "<a></a>\n", 0, "d i t", "</a>\n", N),
    vim(
        "visual one character tag",
        "<a><b>x</b></a>\n",
        6,
        "v i t d",
        "<a></a>\n",
        N,
    ),
    vim(
        "visual repeated inside tag",
        "<a><b>xy</b></a>\n",
        6,
        "v i t i t d",
        "<a></a>\n",
        N,
    ),
    vim(
        "visual outer tag growth",
        "<a><b>xy</b></a>\n",
        6,
        "v a t i t d",
        "\n",
        N,
    ),
    vim(
        "visual tag count",
        "<a><b>x</b></a>\n",
        6,
        "v 2 i t d",
        "<a></a>\n",
        N,
    ),
    vim(
        "tag case and quoted attribute",
        "<A title='>'>hello</a>\n",
        13,
        "d i t",
        "<A title='>'></a>\n",
        N,
    ),
    vim("tag Unicode", "<a>é👩‍💻</a>\n", 3, "d i t", "<a></a>\n", N),
    vim(
        "tag failure cancels operator",
        "hello\n",
        0,
        "d i t l",
        "hello\n",
        N,
    ),
    vim(
        "tag undo",
        "<a>hello</a>\n",
        4,
        "d i t u",
        "<a>hello</a>\n",
        N,
    ),
    vim(
        "tag dot",
        "<a>one</a><a>two</a>\n",
        4,
        "d i t f t .",
        "<a></a><a></a>\n",
        N,
    ),
    vim(
        "visual line inside tag",
        "<a>xy</a>\n",
        4,
        "V i t d",
        "<a></a>\n",
        N,
    ),
    vim(
        "visual line around tag",
        "x<a>xy</a>y\n",
        5,
        "V a t d",
        "xy\n",
        N,
    ),
    vim("3dl", "abcdef\n", 0, "3 d l", "def\n", N),
    vim("2d3h", "abcdefgh\n", 7, "2 d 3 h", "ah\n", N),
    vim("d2b", "one two three\n", 8, "d 2 b", "three\n", N),
    vim("d0 no-op", "abc\n", 0, "d 0", "abc\n", N),
    vim("d^ no-op", "  abc\n", 2, "d ^", "  abc\n", N),
    vim("exclusive grapheme", "áb👩‍💻c\n", 2, "d h", "b👩‍💻c\n", N),
    vim("exclusive case operator", "abcd\n", 2, "g ~ h", "aBcd\n", N),
    vim("exclusive dot", "abcdef\n", 0, "d l .", "cdef\n", N),
    vim(
        "exclusive macro",
        "abcdef\n",
        0,
        "q a d l q @ a",
        "cdef\n",
        N,
    ),
    vim(
        "visual backward stays inclusive",
        "one two\n",
        4,
        "v b d",
        "wo\n",
        N,
    ),
    vim("2dl", "abcd\n", 0, "2 d l", "cd\n", N),
    vim("d2h", "abcd\n", 3, "d 2 h", "ad\n", N),
    vim("dh at col 0", "abc\n", 0, "d h", "abc\n", N),
    vim("d x (x is not a motion)", "abc\n", 0, "d x", "abc\n", N),
    vim(
        "dh at col 0 then j",
        "one\ntwo\nthree\n",
        0,
        "d h j",
        "one\ntwo\nthree\n",
        N,
    ),
    vim(
        "d3h from col 1 (partial move)",
        "abcd\n",
        1,
        "d 3 h",
        "bcd\n",
        N,
    ),
    vim("dB", "x foo.bar\n", 8, "d B", "x r\n", N),
    vim("d^", "  abc\n", 4, "d ^", "  c\n", N),
    vim("dFx", "axbcd\n", 4, "d F x", "ad\n", N),
    vim("dTx", "axbcd\n", 4, "d T x", "axd\n", N),
    vim("cb", "one two\n", 4, "c b X Esc", "Xtwo\n", N),
    vim("yb P", "one two\n", 4, "y b P", "one one two\n", N),
    vim("di'", "a 'bc' d\n", 3, "d i '", "a '' d\n", N),
    vim("da{", "f {x} g\n", 3, "d a {", "f  g\n", N),
    vim("ci}", "f {x} g\n", 3, "c i } Y Esc", "f {Y} g\n", N),
    vim("yiw P", "one two\n", 5, "y i w P", "one twotwo\n", N),
    vim(
        "3yy P",
        "1\n2\n3\n4\n",
        0,
        "3 y y j P",
        "1\n1\n2\n3\n2\n3\n4\n",
        N,
    ),
    vim(">j", "a\nb\nc\n", 0, "> j", "  a\n  b\nc\n", N),
    vim("V j >", "a\nb\nc\n", 0, "V j >", "  a\n  b\nc\n", N),
    vim("v o", "abcd\n", 1, "v l o h d", "d\n", N),
    vim(
        "v p replaces",
        "one two\n",
        0,
        "y w w v e p",
        "one one \n",
        N,
    ),
    vim("Y P", "one two\n", 4, "Y 0 P", "one two\none two\n", N),
    vim("Y preserves column", "one two\n", 4, "Y x", "one wo\n", N),
    vim(
        "visual y leaves cursor at start",
        "one two\n",
        0,
        "v e y x",
        "ne two\n",
        N,
    ),
    vim(
        "yw leaves cursor at start",
        "one two\n",
        4,
        "y w x",
        "one wo\n",
        N,
    ),
    vim(
        "c Esc undo once",
        "one two\n",
        0,
        "c w X Esc u",
        "one two\n",
        N,
    ),
    vim("dw u Ctrl-r", "one two\n", 0, "d w u Ctrl-r", "two\n", N),
    vim("count i", "\n", 0, "3 i a b Esc", "ababab\n", N),
    vim("count a", "abc\n", 1, "3 a X Esc", "abXXXc\n", N),
    vim("count I", "  abc\n", 3, "3 I X Esc", "  XXXabc\n", N),
    vim("count A", "abc\n", 1, "3 A X Esc", "abcXXX\n", N),
    vim("count o", "abc\n", 0, "3 o X Esc", "abc\nX\nX\nX\n", N),
    vim("count O", "abc\n", 0, "3 O X Esc", "X\nX\nX\nabc\n", N),
    vim("count empty o", "abc\n", 0, "3 o Esc", "abc\n\n\n\n", N),
    vim(
        "count Insert backspace",
        "  abc",
        2,
        "3 i x y Backspace z Esc",
        "  xzxzxzabc",
        N,
    ),
    vim(
        "count Insert indent",
        "  abc",
        2,
        "3 i x Ctrl-t y Esc",
        "        xyxyxyabc",
        N,
    ),
    vim(
        "count Insert unindent",
        "  abc",
        2,
        "3 i x Ctrl-d y Esc",
        "xyxyxyabc",
        N,
    ),
    vim(
        "count Insert newline",
        "abc",
        0,
        "3 i x Enter y Esc",
        "x\nyx\nyx\nyabc",
        N,
    ),
    vim(
        "count stops on motion",
        "abc",
        1,
        "3 i x Left y Esc",
        "ayxbc",
        N,
    ),
    vim(
        "count stops outside insertion",
        "abc",
        2,
        "3 i Backspace x Esc",
        "axc",
        N,
    ),
    // Word motions read words with Vim's blanks: a carriage return, a
    // vertical tab, a form feed and a next-line character are punctuation,
    // and a zero-width space is blank. The CR cases are rows of an LF file
    // (#220).
    vim(
        "w over a lone CR",
        "a\rb c\n",
        0,
        "w i X Esc",
        "aX\rb c\n",
        N,
    ),
    vim("dw before a lone CR", "a\rb c\n", 0, "d w", "\rb c\n", N),
    vim(
        "dw before a form feed",
        "a\u{c}b c\n",
        0,
        "d w",
        "\u{c}b c\n",
        N,
    ),
    vim(
        "w over a zero-width space",
        "a\u{200b}b c\n",
        0,
        "w i X Esc",
        "a\u{200b}Xb c\n",
        N,
    ),
    vim(
        "e stops on a lone CR",
        "ab\rcd ef\n",
        1,
        "e i X Esc",
        "abX\rcd ef\n",
        N,
    ),
    vim(
        "e stops on a vertical tab",
        "ab\u{b}cd ef\n",
        1,
        "e i X Esc",
        "abX\u{b}cd ef\n",
        N,
    ),
    vim(
        "e stops on a form feed",
        "ab\u{c}cd ef\n",
        1,
        "e i X Esc",
        "abX\u{c}cd ef\n",
        N,
    ),
    vim(
        "e stops on a next-line character",
        "ab\u{85}cd ef\n",
        1,
        "e i X Esc",
        "abX\u{85}cd ef\n",
        N,
    ),
    vim(
        "e crosses a zero-width space",
        "ab\u{200b}cd ef\n",
        1,
        "e i X Esc",
        "ab\u{200b}cXd ef\n",
        N,
    ),
    vim(
        "e crosses an ideographic space",
        "ab\u{3000}cd ef\n",
        1,
        "e i X Esc",
        "ab\u{3000}cXd ef\n",
        N,
    ),
    vim(
        "e stops on a CR at a row start",
        "a\n\rx\n",
        0,
        "e i X Esc",
        "a\nX\rx\n",
        N,
    ),
    vim(
        "3e over CR and VT",
        "a\rb\u{b}c\n",
        0,
        "3 e i X Esc",
        "a\rbX\u{b}c\n",
        N,
    ),
    vim(
        "E takes a form feed into the WORD",
        "ab\u{c}cd ef\n",
        0,
        "E i X Esc",
        "ab\u{c}cXd ef\n",
        N,
    ),
    vim(
        "E stops before a zero-width space",
        "ab\u{200b}cd ef\n",
        0,
        "E i X Esc",
        "aXb\u{200b}cd ef\n",
        N,
    ),
    vim(
        "2E over NEL and ZWSP",
        "a\u{85}b c\u{200b}d e\n",
        0,
        "2 E i X Esc",
        "a\u{85}b Xc\u{200b}d e\n",
        N,
    ),
    vim(
        "ge stops on a lone CR",
        "ab\rcd\n",
        4,
        "g e i X Esc",
        "abX\rcd\n",
        N,
    ),
    vim(
        "ge stops on a next-line character",
        "ab\u{85}cd\n",
        4,
        "g e i X Esc",
        "abX\u{85}cd\n",
        N,
    ),
    vim(
        "ge crosses a zero-width space",
        "ab\u{200b}cd\n",
        4,
        "g e i X Esc",
        "aXb\u{200b}cd\n",
        N,
    ),
    vim(
        "2ge over VT",
        "ab\u{b}cd ef\n",
        7,
        "2 g e i X Esc",
        "abX\u{b}cd ef\n",
        N,
    ),
    vim(
        "gE crosses a zero-width space",
        "ab\u{200b}cd\n",
        4,
        "g E i X Esc",
        "aXb\u{200b}cd\n",
        N,
    ),
    vim(
        "gE takes a vertical tab into the WORD",
        "ab cd\u{b}ef\n",
        7,
        "g E i X Esc",
        "aXb cd\u{b}ef\n",
        N,
    ),
    vim("de to a vertical tab", "ab\u{b}cd\n", 1, "d e", "acd\n", N),
    vim(
        "de over a zero-width space",
        "ab\u{200b}cd e\n",
        1,
        "d e",
        "a e\n",
        N,
    ),
    vim(
        "ce to a next-line character",
        "ab\u{85}cd\n",
        1,
        "c e X Esc",
        "aXcd\n",
        N,
    ),
    vim("ce to a lone CR", "ab\rcd\n", 1, "c e X Esc", "aXcd\n", N),
    vim(
        "dE stops before a zero-width space",
        "ab\u{200b}cd ef\n",
        0,
        "d E",
        "\u{200b}cd ef\n",
        N,
    ),
    vim(
        "cE takes a form feed into the WORD",
        "ab\u{c}cd ef\n",
        0,
        "c E X Esc",
        "X ef\n",
        N,
    ),
    vim("d2e over FF", "a\u{c}b c\n", 0, "d 2 e", " c\n", N),
    vim("dge to a form feed", "ab\u{c}cd\n", 4, "d g e", "ab\n", N),
    vim(
        "dgE over a zero-width space",
        "ab\u{200b}cd\n",
        4,
        "d g E",
        "a\n",
        N,
    ),
    vim("v e d to a lone CR", "ab\rcd\n", 1, "v e d", "acd\n", N),
    vim(
        "v E d over a zero-width space",
        "ab\u{200b}cd e\n",
        0,
        "v E d",
        "\u{200b}cd e\n",
        N,
    ),
    vim(
        "de crosses to a later row",
        "ab\ncd ef\n",
        1,
        "d e",
        "a ef\n",
        N,
    ),
    vim(
        "v e y from a row end",
        "ab\ncd ef\n",
        1,
        "v e y P",
        "ab\ncdb\ncd ef\n",
        N,
    ),
    vim(
        "W over a zero-width space",
        "ab\u{200b}cd\n",
        0,
        "W i X Esc",
        "ab\u{200b}Xcd\n",
        N,
    ),
    vim(
        "B takes a vertical tab into the WORD",
        "ab\u{b}cd\n",
        3,
        "B i X Esc",
        "Xab\u{b}cd\n",
        N,
    ),
    vim(
        "dw before a next-line character",
        "a\u{85}b c\n",
        0,
        "d w",
        "\u{85}b c\n",
        N,
    ),
    vim(
        "cw before a vertical tab",
        "a\u{b}b c\n",
        0,
        "c w X Esc",
        "X\u{b}b c\n",
        N,
    ),
    vim("d2w over a lone CR", "a\rb c\n", 0, "d 2 w", "b c\n", N),
    vim(
        "b stops on a form feed",
        "a\u{c}b\n",
        2,
        "b i X Esc",
        "aX\u{c}b\n",
        N,
    ),
    // Visual w, W, b and B reach the Normal-mode motions' place, and the
    // selection takes the character there. One that ends on an empty row takes
    // its line break (#226).
    vim(
        "v w d takes the next word's first character",
        "foo bar\n",
        0,
        "v w d",
        "ar\n",
        N,
    ),
    vim(
        "v W d takes the next WORD's first character",
        "foo bar\n",
        0,
        "v W d",
        "ar\n",
        N,
    ),
    vim("v 2 w d", "foo bar baz\n", 0, "v 2 w d", "az\n", N),
    vim("v w w d", "foo bar baz\n", 0, "v w w d", "az\n", N),
    vim(
        "v w d to punctuation",
        "foo.bar x\n",
        0,
        "v w d",
        "bar x\n",
        N,
    ),
    vim(
        "v W d to the last character",
        "foo.bar x\n",
        0,
        "v W d",
        "\n",
        N,
    ),
    vim(
        "v w d onto an empty row",
        "foo\n\nbar\n",
        0,
        "v w d",
        "bar\n",
        N,
    ),
    vim(
        "v 2 w d over an empty row",
        "foo\n\nbar\n",
        0,
        "v 2 w d",
        "ar\n",
        N,
    ),
    vim(
        "v w d to a later row",
        "ab cd\nef\n",
        3,
        "v w d",
        "ab f\n",
        N,
    ),
    vim(
        "v b d onto an empty row",
        "foo\n\nbar\n",
        5,
        "v b d",
        "foo\nar\n",
        N,
    ),
    vim(
        "v B d onto an empty row",
        "foo\n\nbar\n",
        5,
        "v B d",
        "foo\nar\n",
        N,
    ),
    vim(
        "v W d onto an empty row",
        "a-b\n\nc\n",
        0,
        "v W d",
        "c\n",
        N,
    ),
    vim(
        "v b d from an empty row",
        "foo\n\nbar\n",
        4,
        "v b d",
        "bar\n",
        N,
    ),
    vim(
        "v w d from an empty row",
        "foo\n\nbar\n",
        4,
        "v w d",
        "foo\nar\n",
        N,
    ),
    vim(
        "v w d from one empty row to another",
        "a\n\n\nb\n",
        2,
        "v w d",
        "a\nb\n",
        N,
    ),
    vim(
        "v 2 w d counts each empty row",
        "a\n\n\nb\n",
        0,
        "v 2 w d",
        "b\n",
        N,
    ),
    vim(
        "v 2 B d crosses two empty rows",
        "a\n\n\nb\n",
        4,
        "v 2 B d",
        "a\n\n",
        N,
    ),
    vim(
        "v w d onto the last empty row keeps the final break",
        "foo bar\n\n",
        4,
        "v w d",
        "foo \n",
        N,
    ),
    vim(
        "v w d onto an empty row before indentation",
        "foo\n\n  bar\n",
        0,
        "v w d",
        "  bar\n",
        N,
    ),
    vim(
        "v w d crosses a row of blanks",
        "a b\n  \nc d\n",
        2,
        "v w d",
        "a  d\n",
        N,
    ),
    vim(
        "v w d at the buffer end",
        "foo bar\n",
        4,
        "v w d",
        "foo \n",
        N,
    ),
    vim(
        "v 5 w d runs out of words",
        "foo bar\n",
        0,
        "v 5 w d",
        "\n",
        N,
    ),
    vim(
        "v W d at an unterminated end",
        "foo b.r",
        4,
        "v W d",
        "foo ",
        N,
    ),
    vim(
        "v 9 b d runs out of words",
        "foo bar\n",
        5,
        "v 9 b d",
        "r\n",
        N,
    ),
    vim("v w d, CRLF", "ab cd\r\nef\r\n", 3, "v w d", "ab f\r\n", N),
    vim(
        "v w d onto an empty row, CRLF",
        "ab\r\n\r\ncd\r\n",
        0,
        "v w d",
        "cd\r\n",
        N,
    ),
    vim(
        "v b d onto an empty row, CRLF",
        "ab\r\n\r\ncd\r\n",
        6,
        "v b d",
        "ab\r\nd\r\n",
        N,
    ),
    vim(
        "v w b d returns",
        "foo bar baz\n",
        0,
        "v w b d",
        "oo bar baz\n",
        N,
    ),
    vim(
        "v b w d returns past the anchor",
        "foo bar baz\n",
        4,
        "v b w d",
        "foo ar baz\n",
        N,
    ),
    vim(
        "v w o b d extends the other end",
        "foo bar baz qux\n",
        4,
        "v w o b d",
        "az qux\n",
        N,
    ),
    vim(
        "v i w w d extends an object",
        "foo bar baz\n",
        5,
        "v i w w d",
        "foo az\n",
        N,
    ),
    vim(
        "v w d stops on a form feed",
        "ab\u{c}cd ef\n",
        0,
        "v w d",
        "cd ef\n",
        N,
    ),
    vim(
        "v w d crosses a zero-width space",
        "ab\u{200b}cd ef\n",
        0,
        "v w d",
        "d ef\n",
        N,
    ),
    vim("v w y P", "foo bar\n", 0, "v w y P", "foo bfoo bar\n", N),
    vim(
        "v w y P onto an empty row",
        "foo\n\nbar\n",
        0,
        "v w y P",
        "foo\n\nfoo\n\nbar\n",
        N,
    ),
    vim("v b y P", "foo bar\n", 5, "v b y P", "foo babar\n", N),
    vim("v w c", "foo bar\n", 0, "v w c X Esc", "Xar\n", N),
    vim(
        "v w c onto an empty row",
        "foo\n\nbar\n",
        0,
        "v w c X Esc",
        "Xbar\n",
        N,
    ),
    vim(
        "v w s onto an empty row, CRLF",
        "ab\r\n\r\ncd\r\n",
        0,
        "v w s X Esc",
        "Xcd\r\n",
        N,
    ),
    vim("v B c", "foo b.r\n", 6, "v B c X Esc", "foo X\n", N),
    vim("v w >", "foo bar\nbaz\n", 0, "v w >", "  foo bar\nbaz\n", N),
    vim(
        "v w > to a later row",
        "foo\nbar\nbaz\n",
        0,
        "v w >",
        "  foo\n  bar\nbaz\n",
        N,
    ),
    vim(
        "v w > onto an empty row",
        "foo\n\nbar\n",
        0,
        "v w >",
        "  foo\n\nbar\n",
        N,
    ),
    vim("v w U", "foo bar\n", 0, "v w U", "FOO Bar\n", N),
    vim(
        "v w p replaces onto an empty row",
        "ab foo\n\nbar\n",
        0,
        "y l w v w p",
        "ab abar\n",
        N,
    ),
    vim(
        "v w d undo",
        "foo\n\nbar\n",
        0,
        "v w d u",
        "foo\n\nbar\n",
        N,
    ),
    vim(
        "v w Esc g v d",
        "foo\n\nbar\n",
        0,
        "v w Esc g v d",
        "bar\n",
        N,
    ),
    vim(
        "v j d onto an empty row",
        "foo\n\nbar\n",
        0,
        "v j d",
        "bar\n",
        N,
    ),
    vim(
        "v } y P onto an empty row",
        "foo\n\nbar\n",
        0,
        "v } y P",
        "foo\n\nfoo\n\nbar\n",
        N,
    ),
    vim(
        "V w d to a later row",
        "ab cd\nef\ngh\n",
        3,
        "V w d",
        "gh\n",
        N,
    ),
    vim(
        "V w d onto an empty row",
        "foo\n\nbar\n",
        0,
        "V w d",
        "bar\n",
        N,
    ),
    vim(
        "V b d onto an empty row",
        "foo\n\nbar\n",
        5,
        "V b d",
        "foo\n",
        N,
    ),
    vim(
        "Ctrl-v w d",
        "foo bar\nbaz\n",
        0,
        "Ctrl-v w d",
        "ar\nbaz\n",
        N,
    ),
    vim(
        "Ctrl-v j W d",
        "a.b cd\na.b cd\n",
        0,
        "Ctrl-v j W d",
        "d\nd\n",
        N,
    ),
    vim("Ctrl-v b d", "foo bar\n", 6, "Ctrl-v b d", "foo \n", N),
    vim(
        "Ctrl-v w d to a later row",
        "ab cd\nef gh\n",
        3,
        "Ctrl-v w d",
        "d\nh\n",
        N,
    ),
    // Visual-block. Expectations come from Vim 9.2 with tabstop=2.
    vim(
        "block delete",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l d",
        "ad\nad\n",
        N,
    ),
    vim(
        "block delete reversed corners",
        "abcd\nabcd\n",
        7,
        "Ctrl-v k h d",
        "ad\nad\n",
        N,
    ),
    vim("block x", "abcd\nabcd\n", 1, "Ctrl-v j l x", "ad\nad\n", N),
    vim(
        "block delete keeps short row",
        "abcdef\nab\nabcdef\n",
        3,
        "Ctrl-v j j l d",
        "abcf\nab\nabcf\n",
        N,
    ),
    vim(
        "block delete row inside block",
        "abcdef\nabc\nabcdef\n",
        2,
        "Ctrl-v j j l l d",
        "abf\nab\nabf\n",
        N,
    ),
    vim(
        "block dollar delete is ragged",
        "abcdef\nab\nabcd\nx\n",
        1,
        "Ctrl-v $ j j d",
        "a\na\na\nx\n",
        N,
    ),
    vim(
        "block D deletes to each end",
        "abcdef\nabc\nabcd\n",
        1,
        "Ctrl-v j j D",
        "a\na\na\n",
        N,
    ),
    vim(
        "block yank then P",
        "abcd\nabcd\nxyz\nxyz\n",
        1,
        "Ctrl-v j l y j j P",
        "abcd\nabcd\nxbcyz\nxbcyz\n",
        N,
    ),
    vim(
        "block yank then p",
        "abcd\nabcd\nxyz\nxyz\n",
        1,
        "Ctrl-v j l y j j p",
        "abcd\nabcd\nxybcz\nxybcz\n",
        N,
    ),
    vim(
        "block paste appends rows",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l y j p",
        "abcd\nabbccd\n  bc\n",
        N,
    ),
    vim(
        "block paste pads short rows",
        "abc\na\nab\n",
        0,
        "Ctrl-v j j l y $ p",
        "abcab\na  a\nab ab\n",
        N,
    ),
    vim(
        "counted block paste",
        "ab\nab\nxy\nxy\n",
        0,
        "Ctrl-v j l y 0 j j 3 p",
        "ab\nab\nxabababy\nxabababy\n",
        N,
    ),
    vim(
        "block insert",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l I X Y Esc",
        "aXYbcd\naXYbcd\n",
        N,
    ),
    vim(
        "block insert skips shorter rows",
        "abcdef\nab\nabcdef\n",
        3,
        "Ctrl-v j j l I X Esc",
        "abcXdef\nab\nabcXdef\n",
        N,
    ),
    vim(
        "block insert includes rows ending at the edge",
        "abcd\nab\nabcd\n",
        2,
        "Ctrl-v j j I X Esc",
        "abXcd\nabX\nabXcd\n",
        N,
    ),
    vim(
        "block insert into empty rows",
        "abc\n\nabc\n",
        0,
        "Ctrl-v j j I X Esc",
        "Xabc\nX\nXabc\n",
        N,
    ),
    vim(
        "block insert edits within the text",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j I X Left Y Esc",
        "aYXbcd\naYXbcd\n",
        N,
    ),
    vim(
        "block insert backspace",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j I X Y Backspace Esc",
        "aXbcd\naXbcd\n",
        N,
    ),
    vim(
        "block insert newline cancels copies",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j I X Enter Y Esc",
        "aX\nYbcd\nabcd\n",
        N,
    ),
    vim(
        "block append pads short rows",
        "abcdef\nab\nabcdef\n",
        2,
        "Ctrl-v j j l A X Esc",
        "abcdXef\nab  X\nabcdXef\n",
        N,
    ),
    vim(
        "block dollar append",
        "abcdef\nab\n\nabcd\n",
        1,
        "Ctrl-v $ j j j A X Esc",
        "abcdefX\nabX\nX\nabcdX\n",
        N,
    ),
    vim(
        "block change",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l c X Y Esc",
        "aXYd\naXYd\n",
        N,
    ),
    vim(
        "block change newline",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j c X Enter Y Esc",
        "aX\nYcd\nacd\n",
        N,
    ),
    vim(
        "block change skips shorter rows",
        "abcdef\na\nabcdef\n",
        2,
        "Ctrl-v j j l l c X Esc",
        "abXf\na\nabXf\n",
        N,
    ),
    vim(
        "block dollar change",
        "abcdef\nab\nabcd\n",
        1,
        "Ctrl-v $ j j c X Esc",
        "aX\naX\naX\n",
        N,
    ),
    vim(
        "block replace",
        "abcdef\nabc\nabcdef\n",
        2,
        "Ctrl-v j j l l r X",
        "abXXXf\nabX\nabXXXf\n",
        N,
    ),
    vim(
        "block replace per cell over a tab",
        "0123\n\tab\n0123\n",
        0,
        "Ctrl-v j j l r X",
        "XX23\nXXab\nXX23\n",
        N,
    ),
    vim(
        "block toggle case",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l ~",
        "aBCd\naBCd\n",
        N,
    ),
    vim(
        "block lowercase",
        "ABCD\nABCD\n",
        1,
        "Ctrl-v j l u",
        "AbcD\nAbcD\n",
        N,
    ),
    vim(
        "block uppercase",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l U",
        "aBCd\naBCd\n",
        N,
    ),
    vim(
        "block shift right",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l >",
        "a  bcd\na  bcd\n",
        N,
    ),
    vim(
        "counted block shift right",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l 2 >",
        "a    bcd\na    bcd\n",
        N,
    ),
    vim(
        "block shift left",
        "a    bcd\na    bcd\n",
        1,
        "Ctrl-v j l <",
        "a  bcd\na  bcd\n",
        N,
    ),
    vim(
        "block corner switch",
        "abcdef\nabcdef\nabcdef\n",
        1,
        "Ctrl-v l l j j o l d",
        "abef\nabef\nabef\n",
        N,
    ),
    vim(
        "block horizontal corner switch",
        "abcdef\nabcdef\nabcdef\n",
        1,
        "Ctrl-v l l j j O k d",
        "aef\naef\nabcdef\n",
        N,
    ),
    vim(
        "block short row keeps desired column",
        "abcdef\nab\nabcdef\n",
        3,
        "Ctrl-v j j d",
        "abcef\nab\nabcef\n",
        N,
    ),
    vim(
        "block short row is the corner",
        "abcdef\nab\nabcdef\n",
        3,
        "Ctrl-v j d",
        "abef\nab\nabcdef\n",
        N,
    ),
    vim(
        "block to visual keeps corners",
        "abcdef\nabcdef\n",
        1,
        "Ctrl-v j l v d",
        "adef\n",
        N,
    ),
    vim(
        "block escape keeps cursor",
        "abcdef\nab\nabcdef\n",
        3,
        "Ctrl-v j j l Esc x",
        "abcdef\nab\nabcdf\n",
        N,
    ),
    vim(
        "block escape on short row",
        "abcdef\nab\n",
        3,
        "Ctrl-v j Esc x",
        "abcdef\na\n",
        N,
    ),
    vim(
        "block join",
        "ab\ncd\nef\n",
        0,
        "Ctrl-v j J",
        "ab cd\nef\n",
        N,
    ),
    vim(
        "block from visual",
        "abcd\nabcd\n",
        1,
        "v j Ctrl-v l d",
        "ad\nad\n",
        N,
    ),
    vim(
        "block keeps a partially covered wide glyph as a space",
        "012345\n你abc\n012345\n",
        1,
        "Ctrl-v j j d",
        "02345\n abc\n02345\n",
        N,
    ),
    vim(
        "block wide glyph endpoint widens",
        "012345\n你abc\n012345\n",
        7,
        "Ctrl-v j d",
        "012345\nabc\n2345\n",
        N,
    ),
    vim(
        "block partial tab",
        "0123456789\n\tabc\n0123456789\n",
        1,
        "Ctrl-v j j l d",
        "03456789\n bc\n03456789\n",
        N,
    ),
    vim(
        "block undo",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l d u",
        "abcd\nabcd\n",
        N,
    ),
    vim(
        "block insert undo",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j I X Y Esc u",
        "abcd\nabcd\n",
        N,
    ),
    vim(
        "block counted motion",
        "abcdef\nabcdef\nabcdef\n",
        0,
        "Ctrl-v 2 j 2 l d",
        "def\ndef\ndef\n",
        N,
    ),
    vim(
        "block word motion",
        "ab cd\nab cd\n",
        0,
        "Ctrl-v j w d",
        "d\nd\n",
        N,
    ),
    vim(
        "block delete repeats with dot",
        "abcdef\nabcdef\nabcdef\nabcdef\n",
        0,
        "Ctrl-v j l d 0 j j .",
        "cdef\ncdef\ncdef\ncdef\n",
        N,
    ),
    vim(
        "block insert repeats with dot",
        "abcd\nabcd\nabcd\nabcd\n",
        0,
        "Ctrl-v j I X Esc j j .",
        "Xabcd\nXabcd\nXabcd\nXabcd\n",
        N,
    ),
    vim(
        "block insert keeps a straddled wide glyph",
        "0123\n界ab\n0123\n",
        1,
        "Ctrl-v j j I X Esc",
        "0X123\n X界ab\n0X123\n",
        N,
    ),
    vim(
        "block append keeps a straddled wide glyph",
        "0123\na界b\n0123\n",
        1,
        "Ctrl-v j j A X Esc",
        "01X23\na X界b\n01X23\n",
        N,
    ),
    vim(
        "block put keeps a straddled wide glyph",
        "xy\nxy\n0123\na界b\n",
        0,
        "Ctrl-v j l y j j l l P",
        "xy\nxy\n01xy23\na xy界b\n",
        N,
    ),
    vim(
        "block shift starts at a straddled wide glyph",
        "0123\na界b\n0123\n",
        2,
        "Ctrl-v j j >",
        "01  23\na  界b\n01  23\n",
        N,
    ),
    vim(
        "block shift leaves whitespace after a straddled glyph",
        "0123\na界  b\n0123\n",
        2,
        "Ctrl-v j j >",
        "01  23\na  界  b\n01  23\n",
        N,
    ),
    vim(
        "block unindent scans after a straddled wide glyph",
        "0123  x\na界    b\n0123  x\n",
        2,
        "Ctrl-v j j <",
        "0123  x\na界  b\n0123  x\n",
        N,
    ),
    vim(
        "block insert copies the top row's growth after moving left",
        "abcd\nabcd\n",
        2,
        "Ctrl-v j I Left Left Z Esc",
        "Zabcd\nabbcd\n",
        N,
    ),
    vim(
        "block insert copies the top row's growth after moving right",
        "abcd\nabcd\n",
        2,
        "Ctrl-v j I Q Right Z Esc",
        "abQcZd\nabQccd\n",
        N,
    ),
    vim(
        "block search moves the corner",
        "abcd\nabcd\nabxd\n",
        0,
        "Ctrl-v j / x Enter d",
        "d\nd\nd\n",
        N,
    ),
    vim(
        "block backward search moves the corner",
        "abxd\nabcd\nabcd\n",
        10,
        "Ctrl-v ? x Enter d",
        "d\nd\nd\n",
        N,
    ),
    vim(
        "number increment leaves the caret on the last digit",
        "x 41 y\n",
        0,
        "Ctrl-a x",
        "x 4 y\n",
        N,
    ),
    vim(
        "number increment by a count",
        "x 41 y\n",
        0,
        "5 Ctrl-a",
        "x 46 y\n",
        N,
    ),
    vim(
        "number increment crosses zero",
        "x -3 y\n",
        0,
        "5 Ctrl-a",
        "x 2 y\n",
        N,
    ),
    vim(
        "number decrement below zero",
        "x 3 y\n",
        0,
        "5 Ctrl-x",
        "x -2 y\n",
        N,
    ),
    vim(
        "number increment keeps leading zeros",
        "007\n",
        0,
        "Ctrl-a",
        "008\n",
        N,
    ),
    vim(
        "number increment hexadecimal",
        "0xff\n",
        0,
        "Ctrl-a",
        "0x100\n",
        N,
    ),
    vim(
        "number increment binary",
        "0b101\n",
        0,
        "Ctrl-a",
        "0b110\n",
        N,
    ),
    vim(
        "number increment after a word",
        "abc9\n",
        0,
        "Ctrl-a",
        "abc10\n",
        N,
    ),
    vim(
        "number increment repeats with dot",
        "1 2\n",
        0,
        "3 Ctrl-a .",
        "7 2\n",
        N,
    ),
    vim(
        "visual number increment",
        "1 1\n1 1\n1 1\n",
        0,
        "V j Ctrl-a x",
        " 1\n2 1\n1 1\n",
        N,
    ),
    vim(
        "visual progressive increment",
        "1\n1\n1\n",
        0,
        "V j j g Ctrl-a",
        "2\n3\n4\n",
        N,
    ),
    vim(
        "block number increment",
        "1 1\n1 1\n",
        2,
        "Ctrl-v j Ctrl-a x",
        "1 \n1 2\n",
        N,
    ),
    vim(
        "visual increment without a number leaves visual",
        "ab\nab\n",
        0,
        "v j Ctrl-a x",
        "b\nab\n",
        N,
    ),
    vim(
        "gv reselects a characterwise area",
        "abcd\nabcd\n",
        1,
        "v l Esc 0 g v d",
        "ad\nabcd\n",
        N,
    ),
    vim(
        "gv reselects a linewise area",
        "abcd\nabcd\nabcd\n",
        0,
        "V j Esc G g v d",
        "abcd\n",
        N,
    ),
    vim(
        "gv reselects a block",
        "abcd\nabcd\n",
        1,
        "Ctrl-v j l Esc 0 g v d",
        "ad\nad\n",
        N,
    ),
    vim(
        "gv reselects a ragged block",
        "abcd\nab\nabc\n",
        1,
        "Ctrl-v j j $ Esc 0 g v d",
        "a\na\na\n",
        N,
    ),
    vim(
        "gv follows lines inserted above",
        "abcd\nabcd\n",
        6,
        "v l Esc g g O Z Esc g v d",
        "Z\nabcd\nad\n",
        N,
    ),
    vim(
        "gi inserts where Insert ended",
        "abcd\n",
        0,
        "i X Esc 0 g i Y Esc",
        "XYabcd\n",
        N,
    ),
    vim(
        "gi after appending at the line end",
        "ab\n",
        0,
        "A X Esc 0 g i Y Esc",
        "abXY\n",
        N,
    ),
    differs(
        "the last Visual area follows edits within its own line; Vim keeps its \
         old columns",
        "gv follows an insert on its line",
        "abcd\n",
        2,
        "v l Esc 0 i X Esc g v d",
        "Xab\n",
        N,
    ),
    vim(
        "block put replaces each row with a characterwise register",
        "abcd\nabcd\nxy\n",
        10,
        "y i w g g 0 l Ctrl-v j l p",
        "axyd\naxyd\nxy\n",
        N,
    ),
    vim(
        "block put of a linewise register puts the lines below",
        "abcd\nabcd\nxy\n",
        10,
        "y y g g 0 l Ctrl-v j l p",
        "ad\nad\nxy\nxy\n",
        N,
    ),
    vim(
        "block put of a block replaces row by row",
        "abcd\nabcd\nxy\nzw\n",
        10,
        "Ctrl-v j l y g g 0 l Ctrl-v j l p",
        "axyd\nazwd\nxy\nzw\n",
        N,
    ),
    vim(
        "visual line increment from mid-line",
        "1 x\n2 y\n",
        2,
        "V j Ctrl-a x",
        " x\n3 y\n",
        N,
    ),
    vim(
        "visual line progressive increment from mid-line",
        "1 x\n2 y\n",
        2,
        "V j g Ctrl-a",
        "2 x\n4 y\n",
        N,
    ),
    vim(
        "hexadecimal decrement keeps its width",
        "0x10\n",
        0,
        "Ctrl-x",
        "0x0f\n",
        N,
    ),
    vim(
        "binary decrement keeps its width",
        "0b100\n",
        0,
        "Ctrl-x",
        "0b011\n",
        N,
    ),
    vim(
        "hexadecimal with many leading zeros",
        "0x00000000000000000001\n",
        0,
        "Ctrl-a",
        "0x00000000000000000002\n",
        N,
    ),
    vim(
        "visual increment reads only the selected digits",
        "12345\n",
        2,
        "v l Ctrl-a",
        "12355\n",
        N,
    ),
    vim(
        "visual increment ignores an unselected sign",
        "x -5\n",
        3,
        "v Ctrl-a",
        "x -6\n",
        N,
    ),
    vim(
        "visual increment includes a selected sign",
        "x -5\n",
        2,
        "v l Ctrl-a",
        "x -4\n",
        N,
    ),
    vim(
        "progressive increment skips rows without numbers",
        "1\nx\n1\n",
        0,
        "V j j g Ctrl-a",
        "2\nx\n3\n",
        N,
    ),
    vim(
        "block put of a shorter block register",
        "abcd\nabcd\nabcd\nX\nY\n",
        15,
        "Ctrl-v j y g g 0 l Ctrl-v j j l p",
        "aXd\naYd\nad\nX\nY\n",
        N,
    ),
    vim(
        "block put of multi-line characterwise text",
        "ab\ncd\nwxyz\nwxyz\nwxyz\n",
        0,
        "v j y 0 j j l Ctrl-v j l p",
        "ab\ncd\nwab\ncz\nwz\nwxyz\n",
        N,
    ),
    vim(
        "block put of counted multi-line text",
        "ab\ncd\nwxyz\nwxyz\n",
        0,
        "v j y 0 j j l Ctrl-v j l 2 p",
        "ab\ncd\nwab\ncab\ncz\nwz\n",
        N,
    ),
    vim(
        "block put of multi-line text over a short row",
        "ab\ncd\nwxyz\na\nwxyz\n",
        0,
        "v j y 0 j j l l Ctrl-v j j p",
        "ab\ncd\nwxab\ncz\na\nwxz\n",
        N,
    ),
    vim(
        "block put of multi-line text from a short top row",
        "ab\ncd\na\nwxyz\nwxyz\n",
        0,
        "v j y 0 j j j j l l Ctrl-v k k p",
        "ab\ncd\naab\nc\nwz\nwz\n",
        N,
    ),
    differs(
        "`.` replays the keys that formed the block, so a word motion measures \
         the new text; Vim repeats a block of the same size",
        "block dot repeats the motions",
        "abc de\nabc de\nab cdef\nab cdef\n",
        0,
        "Ctrl-v j w d j j .",
        "e\ne\ndef\ndef\n",
        N,
    ),
    vim(
        "block yank register",
        "abcd\nabcd\nx\n",
        1,
        "Ctrl-v j l \" a y j j \" a p",
        "abcd\nabcd\nxbc\n bc\n",
        N,
    ),
];

#[test]
fn prototype_matches_vim_except_for_recorded_differences_and_gaps() {
    let mut failures = Vec::new();
    for case in CASES {
        let (_root, mut editor) = editor(case.text, case.start);
        press(&mut editor, case.keys);
        let text = editor.active_text();
        let mode = editor.mode_display_name().to_owned();
        let matches = text == case.expected && mode == case.mode;
        let verdict = match (&case.kind, matches) {
            (Kind::Vim, true) => "PASS".to_owned(),
            (Kind::Differs(reason), true) => format!("DIFFERS  {reason}"),
            (Kind::Vim | Kind::Differs(_), false) => {
                failures.push(format!(
                    "{}: keys {:?} gave {text:?} in {mode}, expected {:?} in {}; status {:?}",
                    case.label,
                    case.keys,
                    case.expected,
                    case.mode,
                    editor.status()
                ));
                "FAIL".to_owned()
            }
        };
        println!(
            "{:34} {:20} {text:?} {mode}  {verdict}",
            case.label, case.keys
        );
    }
    let count = |wanted: fn(&Kind) -> bool| CASES.iter().filter(|case| wanted(&case.kind)).count();
    println!(
        "{} cases: {} match Vim, known differences {}",
        CASES.len(),
        count(|kind| matches!(kind, Kind::Vim)),
        count(|kind| matches!(kind, Kind::Differs(_))),
    );
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Prints the mode, selections and status after each step, for exploring
/// behaviour that the case table does not pin down. `files` are created in the
/// editor's project root first.
fn probe(text: &str, start: usize, files: &[&str], steps: &[&str]) {
    let (root, mut editor) = editor(text, start);
    for file in files {
        std::fs::write(root.path().join(file), "").unwrap();
    }
    for keys in steps {
        for key in KeySequence::parse(keys).unwrap().as_slice() {
            let _ = editor.handle_input(InputEvent::Key(*key));
        }
        editor.snapshot(100, 30);
        let ranges: Vec<_> = editor
            .active_selection()
            .ranges()
            .iter()
            .map(|range| (range.anchor, range.head))
            .collect();
        println!(
            "after {keys:14} mode={:8} ranges={ranges:?} status={:?}",
            editor.mode_display_name(),
            editor.status()
        );
    }
}

#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_search() {
    probe(
        "fa fb\nx f\nfc\n",
        0,
        &[],
        &["/", "f", "Enter", "Esc", "j", "x"],
    );
}

#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_jumps() {
    probe(
        "1\n2\n3\n4\n",
        0,
        &[],
        &["G", "Ctrl-o", "3 g g", "Ctrl-o", "Ctrl-i"],
    );
}

#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_directory() {
    probe(
        "x\n",
        0,
        &["alpha.txt", "beta.txt", "gamma.txt"],
        &[
            "Space e", "j", "k", "G", "g g", "v", "j", "Esc", "/", "Esc", "Ctrl-o",
        ],
    );
}

#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_help() {
    probe(
        "x\n",
        0,
        &[],
        &["Space ?", "j", "w", "v", "e", "y", "Esc", "q"],
    );
}

#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_insert_and_replace() {
    probe(
        "x\n",
        0,
        &[],
        &["i", "a", "Esc", "R", "b", "Esc", "Space e", "i"],
    );
}

/// #182 gap 5: Runyte keys showing through in Vim modes. Since the operator
/// submodes stopped inheriting `modal-keys`, `d x` reports no binding.
#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_runyte_keys_in_vim_modes() {
    probe("one two\none\n", 0, &[], &["d x", "Esc", "v", "n", "Esc"]);
}

/// Starts on the last line so `Alt-C` has lines above to copy the cursor to.
#[test]
#[ignore = "exploration probe; run with --ignored --nocapture"]
fn probe_multiple_cursors() {
    probe(
        "one\none\none\n",
        8,
        &[],
        &[
            "Alt-C", "Alt-C", "i", "X", "Esc", "Esc", "v", "e", "Space s", "Esc",
        ],
    );
}

/// Compile cost against a default configuration. Use `benchmarks/` for numbers
/// worth recording; this is a quick comparison in the current profile.
#[test]
#[ignore = "timing probe; run with --release --ignored --nocapture"]
fn probe_compile_time() {
    let keymap = runyte::keymap::default_keymap();
    for (label, config) in [
        (
            "defaults, one bind",
            serde_yaml::from_str("keys: {bind: {normal: {F5: save}}}").unwrap(),
        ),
        ("vim prototype", config()),
    ] {
        let _ = runyte::keymap::configured::compile_configuration(&config, keymap);
        let start = Instant::now();
        let compiled = runyte::keymap::configured::compile_configuration(&config, keymap);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        println!(
            "{label:20} {:>8.1} ms  {} bindings",
            start.elapsed().as_secs_f64() * 1000.0,
            compiled.keymap.bindings().len()
        );
    }
}

#[test]
fn pair_motion_keeps_grapheme_boundaries() {
    let (_root, mut editor) = editor("(\u{0600})\n", 0);
    press(&mut editor, "%");
    assert_eq!(editor.active_selection().primary().head, 1);
    let (_root, mut editor) = self::editor("(\u{0600})\n", 0);
    press(&mut editor, "v %");
    assert_eq!(editor.active_selection().primary().head, 1);
}

#[test]
fn counted_character_edits_keep_graphemes_and_one_undo_unit() {
    use runyte::selection::Range;
    for (text, heads, keys, expected) in [
        ("a\u{301}👩\u{200d}💻z\n", vec![0], "2 x", "z\n"),
        ("a\u{301}👩\u{200d}💻z\n", vec![0], "2 r X", "XXz\n"),
        ("ßab\n", vec![0], "~", "SSab\n"),
        ("abcdef\nABCDEFG\n", vec![0, 7], "3 x", "def\nDEFG\n"),
        ("ab\nABCDEF\n", vec![0, 3], "3 r X", "ab\nABCDEF\n"),
    ] {
        let (_root, mut editor) = editor(text, heads[0]);
        let original = Selection::new(heads.into_iter().map(Range::point).collect(), 0);
        editor.set_active_selection(original.clone());
        press(&mut editor, keys);
        assert_eq!(editor.active_text(), expected, "{keys}");
        if expected != text {
            press(&mut editor, "u");
            assert_eq!(editor.active_text(), text, "undo {keys}");
        }
    }
    let (_root, mut editor) = editor("ßab\n", 0);
    press(&mut editor, "~ x");
    assert_eq!(editor.active_text(), "SSb\n");
}

#[test]
fn runyte_selection_edits_still_leave_the_count_for_a_later_motion() {
    let root = OwnedTempDir::new().unwrap();
    let config: Config = serde_yaml::from_str(
        "editor: {scratch_markdown: false}\nkeys: {bind: {normal: {F6: [cut-selection, move-right]}}}",
    ).unwrap();
    let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
    assert!(editor.key_configuration_errors().is_empty());
    editor
        .apply_transaction(Transaction::insert(0, "abcdefgh\n"))
        .unwrap();
    editor.set_active_selection(Selection::point(0));
    press(&mut editor, "3 F6");
    assert_eq!(editor.active_text(), "bcdefgh\n");
    assert_eq!(editor.active_selection().primary().head, 3);
}

#[test]
fn tag_objects_keep_whole_graphemes_at_markup_boundaries() {
    for (text, start, keys, expected) in [
        ("\u{600}<a>x</a>!", 4, "v a t", "!"),
        ("<a>\u{301}x</a>", 4, "v i t", "<a</a>"),
        ("<a>x</a>\u{301}!", 3, "v a t", "!"),
    ] {
        let (_root, mut editor) = editor(text, start);
        press(&mut editor, keys);
        let source = runyte::text::Text::from(text);
        for range in editor.active_selection().ranges() {
            assert_eq!(source.grapheme_floor(range.anchor), range.anchor);
            assert_eq!(source.grapheme_floor(range.head), range.head);
        }
        press(&mut editor, "d");
        assert_eq!(editor.active_text(), expected);
    }
}

#[test]
fn reindent_operators_use_selected_lines_and_one_undo_group() {
    for (keys, expected) in [
        ("= =", "fn f() {\n  if ready {\nwork();\n}\n}\n"),
        ("= j", "fn f() {\n  if ready {\n    work();\n}\n}\n"),
        ("2 = =", "fn f() {\n  if ready {\n    work();\n}\n}\n"),
        ("V j =", "fn f() {\n  if ready {\n    work();\n}\n}\n"),
        ("= G", "fn f() {\n  if ready {\n    work();\n  }\n}\n"),
    ] {
        let root = OwnedTempDir::new().unwrap();
        let original = "fn f() {\nif ready {\nwork();\n}\n}\n";
        std::fs::write(root.path().join("indent.rs"), original).unwrap();
        let mut editor = HeadlessEditor::configured_in(root.path(), config()).unwrap();
        assert!(
            editor.key_configuration_errors().is_empty(),
            "{:?}",
            editor.key_configuration_errors()
        );
        editor
            .execute(runyte::command::parse_colon_command("open indent.rs").unwrap())
            .unwrap();
        editor.snapshot(100, 30);
        editor.set_active_selection(Selection::point(9));
        press(&mut editor, keys);
        assert_eq!(
            editor.active_text(),
            expected,
            "{keys}: {}",
            editor.status()
        );
        assert_eq!(editor.mode_display_name(), N, "{keys}");
        press(&mut editor, "u");
        assert_eq!(editor.active_text(), original, "undo {keys}");
    }
}

#[test]
fn reindent_dot_repeats_the_operator_as_a_separate_undo_unit() {
    let root = OwnedTempDir::new().unwrap();
    let original = "fn f() {\na();\nb();\n}\n";
    std::fs::write(root.path().join("indent.rs"), original).unwrap();
    let mut editor = HeadlessEditor::configured_in(root.path(), config()).unwrap();
    editor
        .execute(runyte::command::parse_colon_command("open indent.rs").unwrap())
        .unwrap();
    editor.snapshot(100, 30);
    editor.set_active_selection(Selection::point(9));
    press(&mut editor, "= = j .");
    assert_eq!(editor.active_text(), "fn f() {\n  a();\n  b();\n}\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), "fn f() {\n  a();\nb();\n}\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), original);
}

/// Vim runs with `ts` and `sw` set to the width, plus `et` for spaces or `noet`
/// for tabs. Counts, Visual, `.` and undo act on mixed indentation too (#227).
#[test]
fn shifts_measure_columns_and_rewrite_indentation_as_vim_does() {
    const SPACES: &str = "spaces";
    const TABS: &str = "tabs";
    for (tab_width, indent, text, start, keys, expected) in [
        (2, SPACES, " \tfoo\n", 0, "< <", "foo\n"),
        (2, TABS, " \tfoo\n", 0, "< <", "foo\n"),
        (2, TABS, " \tfoo\n", 0, "< w", "foo\n"),
        (2, TABS, "   foo\n", 0, "> >", "\t\t foo\n"),
        (2, TABS, "  \tfoo\n", 0, "> >", "\t\t\tfoo\n"),
        (2, SPACES, "\tfoo bar\n", 0, "> w", "    foo bar\n"),
        (2, SPACES, "\t\tfoo\n", 0, "< <", "  foo\n"),
        (2, SPACES, "\t foo\n", 0, "> >", "     foo\n"),
        (4, SPACES, "  \tfoo\n", 0, "> >", "        foo\n"),
        (4, SPACES, "  \tfoo\n", 0, "< <", "foo\n"),
        (4, SPACES, "\t   foo\n", 0, "> >", "           foo\n"),
        (4, SPACES, "\t   foo\n", 0, "< <", "   foo\n"),
        (4, SPACES, " foo\n", 0, "< <", "foo\n"),
        (4, SPACES, " \t\n", 0, "> >", "        \n"),
        (4, SPACES, "\n", 0, "> >", "\n"),
        (4, SPACES, " \tfoo", 0, "> >", "        foo"),
        (4, TABS, "  \tfoo\n", 0, "> >", "\t\tfoo\n"),
        (4, TABS, "  \tfoo\n", 0, "< <", "foo\n"),
        (4, TABS, "\t   foo\n", 0, "> >", "\t\t   foo\n"),
        (4, TABS, "\t   foo\n", 0, "< <", "   foo\n"),
        (4, TABS, " foo\n", 0, "< <", "foo\n"),
        (4, TABS, " \t\n", 0, "> >", "\t\t\n"),
        (4, TABS, "\n", 0, "> >", "\n"),
        (4, TABS, " \tfoo", 0, "> >", "\t\tfoo"),
        (
            2,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "> j",
            "  a\n    b\n\n   c\nd\n",
        ),
        (
            2,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "< j",
            "a\nb\n\n   c\nd\n",
        ),
        (
            2,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > >",
            "  a\n    b\n\n     c\nd\n",
        ),
        (
            2,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "< 3 j",
            "a\n  b\n c\nd\n\n  e\n",
        ),
        (
            2,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V j >",
            "a\n      b\n     c\n \td\n\n  e\n",
        ),
        (
            2,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V G <",
            "a\n  b\n c\nd\n\ne\n",
        ),
        (
            2,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "v j >",
            "    x\n    y\n \t z\n",
        ),
        (
            2,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "> > j .",
            "    x\n    y\n \t z\n",
        ),
        (
            2,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "< < .",
            "x\n  y\n \t z\n",
        ),
        (
            2,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > > u",
            "a\n \tb\n\n   c\nd\n",
        ),
        (
            2,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            0,
            "V G < u Ctrl-r",
            "a\n  b\n c\nd\n\ne\n",
        ),
        (2, SPACES, "  \tfoo\n", 0, "i Ctrl-t Esc", "      foo\n"),
        (
            2,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "> j",
            "\ta\n\t\tb\n\n   c\nd\n",
        ),
        (
            2,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "< j",
            "a\nb\n\n   c\nd\n",
        ),
        (
            2,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > >",
            "\ta\n\t\tb\n\n\t\t c\nd\n",
        ),
        (
            2,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "< 3 j",
            "a\n\tb\n c\nd\n\n  e\n",
        ),
        (
            2,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V j >",
            "a\n\t\t\tb\n\t\t c\n \td\n\n  e\n",
        ),
        (
            2,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V G <",
            "a\n\tb\n c\nd\n\ne\n",
        ),
        (
            2,
            TABS,
            "\tx\n  y\n \t z\n",
            0,
            "v j >",
            "\t\tx\n\t\ty\n \t z\n",
        ),
        (
            2,
            TABS,
            "\tx\n  y\n \t z\n",
            0,
            "> > j .",
            "\t\tx\n\t\ty\n \t z\n",
        ),
        (2, TABS, "\tx\n  y\n \t z\n", 0, "< < .", "x\n  y\n \t z\n"),
        (
            2,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > > u",
            "a\n \tb\n\n   c\nd\n",
        ),
        (
            2,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            0,
            "V G < u Ctrl-r",
            "a\n\tb\n c\nd\n\ne\n",
        ),
        (2, TABS, "  \tfoo\n", 0, "i Ctrl-t Esc", "\t\t\tfoo\n"),
        (
            4,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "> j",
            "    a\n        b\n\n   c\nd\n",
        ),
        (
            4,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "< j",
            "a\nb\n\n   c\nd\n",
        ),
        (
            4,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > >",
            "    a\n        b\n\n       c\nd\n",
        ),
        (
            4,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "< 3 j",
            "a\n    b\nc\nd\n\n  e\n",
        ),
        (
            4,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V j >",
            "a\n            b\n       c\n \td\n\n  e\n",
        ),
        (
            4,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V G <",
            "a\n    b\nc\nd\n\ne\n",
        ),
        (
            4,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "v j >",
            "        x\n      y\n \t z\n",
        ),
        (
            4,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "> > j .",
            "        x\n      y\n \t z\n",
        ),
        (
            4,
            SPACES,
            "\tx\n  y\n \t z\n",
            0,
            "< < .",
            "x\n  y\n \t z\n",
        ),
        (
            4,
            SPACES,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > > u",
            "a\n \tb\n\n   c\nd\n",
        ),
        (
            4,
            SPACES,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            0,
            "V G < u Ctrl-r",
            "a\n    b\nc\nd\n\ne\n",
        ),
        (4, SPACES, "  \tfoo\n", 0, "i Ctrl-t Esc", "        foo\n"),
        (
            4,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "> j",
            "\ta\n\t\tb\n\n   c\nd\n",
        ),
        (
            4,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "< j",
            "a\nb\n\n   c\nd\n",
        ),
        (
            4,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > >",
            "\ta\n\t\tb\n\n\t   c\nd\n",
        ),
        (
            4,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "< 3 j",
            "a\n\tb\nc\nd\n\n  e\n",
        ),
        (
            4,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V j >",
            "a\n\t\t\tb\n\t   c\n \td\n\n  e\n",
        ),
        (
            4,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            2,
            "V G <",
            "a\n\tb\nc\nd\n\ne\n",
        ),
        (
            4,
            TABS,
            "\tx\n  y\n \t z\n",
            0,
            "v j >",
            "\t\tx\n\t  y\n \t z\n",
        ),
        (
            4,
            TABS,
            "\tx\n  y\n \t z\n",
            0,
            "> > j .",
            "\t\tx\n\t  y\n \t z\n",
        ),
        (4, TABS, "\tx\n  y\n \t z\n", 0, "< < .", "x\n  y\n \t z\n"),
        (
            4,
            TABS,
            "a\n \tb\n\n   c\nd\n",
            0,
            "4 > > u",
            "a\n \tb\n\n   c\nd\n",
        ),
        (
            4,
            TABS,
            "a\n\t\tb\n   c\n \td\n\n  e\n",
            0,
            "V G < u Ctrl-r",
            "a\n\tb\nc\nd\n\ne\n",
        ),
        (4, TABS, "  \tfoo\n", 0, "i Ctrl-t Esc", "\t\tfoo\n"),
    ] {
        let mut config = config();
        config.editor.tab_width = tab_width;
        config.editor.indent = serde_yaml::from_str(indent).unwrap();
        let (_root, mut editor) = editor_with(config, text, start);
        press(&mut editor, keys);
        let case = format!("{indent} {tab_width}: {text:?} {keys}");
        assert_eq!(editor.active_text(), expected, "{case}");
        assert_eq!(editor.mode_display_name(), N, "{case}");
    }
}

#[test]
fn change_word_evaluates_whitespace_separately_for_each_cursor() {
    use runyte::selection::Range;
    let (_root, mut editor) = editor("one   two\nthree four\n", 3);
    editor.set_active_selection(Selection::new(vec![Range::point(3), Range::point(10)], 0));
    press(&mut editor, "c w X Esc");
    assert_eq!(editor.active_text(), "oneXtwo\nX four\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), "one   two\nthree four\n");
}

#[test]
fn word_operand_stops_at_each_cursors_row_end() {
    use runyte::selection::Range;
    let original = "one two\nthree four\nfive\n";
    let (_root, mut editor) = editor(original, 4);
    editor.set_active_selection(Selection::new(vec![Range::point(4), Range::point(14)], 0));
    press(&mut editor, "d w");
    assert_eq!(editor.active_text(), "one \nthree \nfive\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), original);
}

#[test]
fn word_operand_stops_at_each_cursors_next_token() {
    use runyte::selection::Range;
    // One-character tokens and a word's last character, one caret per row
    // (#217); Vim gives the same text applying dw at each caret in turn.
    let original = "x-y\n(a) b\nab-c d\n";
    let (_root, mut editor) = editor(original, 1);
    editor.set_active_selection(Selection::new(
        vec![Range::point(1), Range::point(4), Range::point(11)],
        0,
    ));
    press(&mut editor, "d w");
    assert_eq!(editor.active_text(), "xy\na) b\na-c d\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), original);
}

#[test]
fn word_operand_deletes_whole_rows_only_when_every_cursor_does() {
    use runyte::selection::Range;
    // Both carets are on empty rows, so dw deletes both rows.
    let original = "a\n\nb\n\nc\n";
    let (_root, mut editor) = editor(original, 2);
    editor.set_active_selection(Selection::new(vec![Range::point(2), Range::point(5)], 0));
    press(&mut editor, "d w");
    assert_eq!(editor.active_text(), "a\nb\nc\n");
    press(&mut editor, "u");
    assert_eq!(editor.active_text(), original);

    // One caret on an empty row, one inside a row: each deletes its own part.
    let (_mixed_root, mut mixed) = self::editor("x\n\ny z\n", 2);
    mixed.set_active_selection(Selection::new(vec![Range::point(2), Range::point(5)], 0));
    press(&mut mixed, "d w");
    assert_eq!(mixed.active_text(), "x\ny \n");
}

#[test]
fn word_operand_includes_the_last_character_at_a_cursor_at_the_end() {
    use runyte::selection::Range;
    // One caret on the buffer's last character (#222); Vim gives the same
    // text applying the operator at each caret in turn, the last first.
    for (keys, expected) in [
        ("d w", "acd\nef g"),
        ("c w X Esc", "aX cd\nef gX"),
        ("g U w", "aB cd\nef gH"),
    ] {
        let original = "ab cd\nef gh";
        let (_root, mut editor) = editor(original, 1);
        editor.set_active_selection(Selection::new(vec![Range::point(1), Range::point(10)], 0));
        press(&mut editor, keys);
        assert_eq!(editor.active_text(), expected, "{keys}");
        assert_eq!(editor.mode_display_name(), N, "{keys}");
        press(&mut editor, "u");
        assert_eq!(editor.active_text(), original, "undo {keys}");
    }
}

#[test]
fn word_end_operand_takes_the_character_at_each_cursor_that_cannot_move() {
    use runyte::selection::Range;
    // Only a caret on the text's last character cannot move; the others
    // move, and each caret takes its own operand. Vim gives the same text
    // applying the operator at each caret in turn, the last first (#225).
    for (original, carets, keys, expected) in [
        ("foo aaa\n", &[0, 6][..], "d e", " aa\n"),
        ("foo bar  \n", &[0, 7, 8], "d e", " bar\n"),
        ("ab cd\nef gh", &[1, 10], "d e", "a\nef g"),
        ("ab cd\nef gh", &[1, 10], "c e X Esc", "aX\nef gX"),
        ("ab cd\nef gh", &[1, 10], "g U e", "aB CD\nef gH"),
        ("aa bb cc\n", &[0, 7], "d 2 e", " c\n"),
        // A caret on an empty last row takes nothing, while the others act.
        ("ab\n\n", &[0, 3], "d e", "\n\n"),
        ("ab\n\n", &[0, 3], "c e X Esc", "X\nX\n"),
    ] {
        let (_root, mut editor) = editor(original, carets[0]);
        editor.set_active_selection(Selection::new(
            carets.iter().map(|&caret| Range::point(caret)).collect(),
            0,
        ));
        press(&mut editor, keys);
        assert_eq!(editor.active_text(), expected, "{original:?} {keys}");
        assert_eq!(editor.mode_display_name(), N, "{original:?} {keys}");
        press(&mut editor, "u");
        assert_eq!(editor.active_text(), original, "undo {original:?} {keys}");
    }
}

#[test]
fn visual_word_motions_extend_each_cursor() {
    use runyte::selection::Range;
    // Vim gives the same text applying the keys at each caret in turn, the
    // last first (#226).
    for (original, carets, keys, expected) in [
        ("foo bar\nbaz qux\n", [0, 8], "v w d", "ar\nux\n"),
        ("foo bar\nbaz qux\n", [6, 14], "v b d", "foo \nbaz \n"),
        ("foo bar\nbaz qux\n", [0, 8], "v w c X Esc", "Xar\nXux\n"),
        // Only the first selection ends on the empty row and takes its break.
        ("foo\n\nbar baz\n", [0, 5], "v w d", "az\n"),
    ] {
        let (_root, mut editor) = editor(original, carets[0]);
        editor.set_active_selection(Selection::new(carets.map(Range::point).to_vec(), 0));
        press(&mut editor, keys);
        assert_eq!(editor.active_text(), expected, "{original:?} {keys}");
        press(&mut editor, "u");
        assert_eq!(editor.active_text(), original, "undo {original:?} {keys}");
    }
}

/// #226 changes only the Vim preset: the default preset's Select mode stops
/// before the next word, steps over empty rows, and leaves the line break of
/// an empty row it ends on.
#[test]
fn default_preset_select_mode_keeps_its_word_walk_and_empty_rows() {
    for (text, start, keys, expected) in [
        ("foo bar\n", 0, "v w d", "bar\n"),
        ("foo.bar x\n", 0, "v W d", "x\n"),
        ("foo\n\nbar\n", 5, "v b d", "ar\n"),
        ("foo\n\nbar\n", 0, "v j d", "\nbar\n"),
        ("foo\n\nbar\n", 4, "v b d", "\nbar\n"),
    ] {
        let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\n").unwrap();
        let root = OwnedTempDir::new().unwrap();
        let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
        editor
            .apply_transaction(Transaction::insert(0, text))
            .unwrap();
        editor.set_active_selection(Selection::point(start));
        editor.snapshot(100, 30);
        press(&mut editor, keys);
        assert_eq!(
            editor.active_text(),
            expected,
            "{text:?} from {start}: {keys}"
        );
    }
}

/// A default-preset motion: text, caret, key, the selection a selecting
/// motion leaves as (anchor, head), and the caret a caret motion leaves.
type DefaultMotion = (&'static str, usize, &'static str, (usize, usize), usize);

/// Runs each motion in the default preset, once with
/// `editor.selecting_motions` on and once with it off.
fn check_default_preset_motions(motions: &[DefaultMotion]) {
    for selecting in [true, false] {
        let config: Config = serde_yaml::from_str(&format!(
            "editor: {{scratch_markdown: false, selecting_motions: {selecting}}}\n"
        ))
        .unwrap();
        for &(text, start, keys, range, caret) in motions {
            let root = OwnedTempDir::new().unwrap();
            let mut editor = HeadlessEditor::configured_in(root.path(), config.clone()).unwrap();
            editor
                .apply_transaction(Transaction::insert(0, text))
                .unwrap();
            editor.set_active_selection(Selection::point(start));
            editor.snapshot(100, 30);
            press(&mut editor, keys);
            let primary = editor.active_selection().primary();
            let expected = if selecting { range } else { (caret, caret) };
            assert_eq!(
                (primary.anchor, primary.head),
                expected,
                "{keys} from {start} in {text:?}, selecting_motions: {selecting}"
            );
        }
    }
}

/// The default preset keeps Helix's word motions, which step over empty rows,
/// whether Normal mode selects what a motion crosses or moves a caret (#218
/// changes only the Vim preset).
#[test]
fn default_preset_word_motions_still_step_over_empty_rows() {
    const MOTIONS: &[DefaultMotion] = &[
        ("a\n\nb\n", 0, "w", (3, 3), 3),
        ("a\n\nb\n", 0, "b", (0, 0), 0),
        ("a\n\nb\n", 0, "W", (3, 3), 3),
        ("a\n\nb\n", 0, "B", (0, 0), 0),
        ("a\n\n\nb\n", 0, "w", (4, 4), 4),
        ("a\n\n\nb\n", 0, "b", (0, 0), 0),
        ("a\n\n\nb\n", 0, "W", (4, 4), 4),
        ("a\n\n\nb\n", 0, "B", (0, 0), 0),
        ("a\n\nb\n", 3, "w", (3, 3), 3),
        ("a\n\nb\n", 3, "b", (0, 0), 0),
        ("a\n\nb\n", 3, "W", (3, 3), 3),
        ("a\n\nb\n", 3, "B", (0, 0), 0),
        ("a\n\nb c\n", 0, "w", (3, 4), 3),
        ("a\n\nb c\n", 0, "b", (0, 0), 0),
        ("a\n\nb c\n", 0, "W", (3, 4), 3),
        ("a\n\nb c\n", 0, "B", (0, 0), 0),
        ("a \n\nb\n", 1, "w", (4, 4), 4),
        ("a \n\nb\n", 1, "b", (1, 0), 0),
        ("a \n\nb\n", 1, "W", (4, 4), 4),
        ("a \n\nb\n", 1, "B", (1, 0), 0),
        ("a\n  \nb\n", 0, "w", (2, 3), 5),
        ("a\n  \nb\n", 0, "b", (0, 0), 0),
        ("a\n  \nb\n", 0, "W", (2, 3), 5),
        ("a\n  \nb\n", 0, "B", (0, 0), 0),
        ("a b\n\n\n", 2, "w", (2, 2), 5),
        ("a b\n\n\n", 2, "b", (1, 0), 0),
        ("a b\n\n\n", 2, "W", (2, 2), 5),
        ("a b\n\n\n", 2, "B", (1, 0), 0),
        ("a\n\nb", 3, "w", (3, 3), 3),
        ("a\n\nb", 3, "b", (0, 0), 0),
        ("a\n\nb", 3, "W", (3, 3), 3),
        ("a\n\nb", 3, "B", (0, 0), 0),
        ("a\r\n\r\nb\r\n", 0, "w", (5, 5), 5),
        ("a\r\n\r\nb\r\n", 0, "b", (0, 0), 0),
        ("a\r\n\r\nb\r\n", 0, "W", (5, 5), 5),
        ("a\r\n\r\nb\r\n", 0, "B", (0, 0), 0),
        ("a\r\n\r\nb\r\n", 5, "w", (5, 5), 5),
        ("a\r\n\r\nb\r\n", 5, "b", (0, 0), 0),
        ("a\r\n\r\nb\r\n", 5, "W", (5, 5), 5),
        ("a\r\n\r\nb\r\n", 5, "B", (0, 0), 0),
        ("a-b\n\nc-d\n", 6, "w", (7, 7), 7),
        ("a-b\n\nc-d\n", 6, "b", (5, 5), 5),
        ("a-b\n\nc-d\n", 6, "W", (6, 7), 7),
        ("a-b\n\nc-d\n", 6, "B", (6, 5), 5),
    ];
    check_default_preset_motions(MOTIONS);
}

/// The default preset keeps its own word classes, in which a carriage
/// return, a vertical tab, a form feed and a next-line character are
/// whitespace and a zero-width space is punctuation, whether Normal mode
/// selects what a motion crosses or moves a caret (#220 changes only the Vim
/// preset).
#[test]
fn default_preset_word_motions_keep_runyte_word_classes() {
    const MOTIONS: &[DefaultMotion] = &[
        ("a\rb c\n", 0, "w", (2, 3), 2),
        ("a\rb c\n", 0, "b", (0, 0), 0),
        ("a\rb c\n", 0, "e", (2, 2), 2),
        ("a\rb c\n", 0, "W", (2, 3), 2),
        ("a\rb c\n", 0, "B", (0, 0), 0),
        ("a\rb c\n", 0, "E", (2, 2), 2),
        ("a\rb c\n", 1, "w", (2, 3), 2),
        ("a\rb c\n", 1, "b", (0, 0), 0),
        ("a\rb c\n", 1, "e", (2, 2), 2),
        ("a\rb c\n", 1, "W", (2, 3), 2),
        ("a\rb c\n", 1, "B", (0, 0), 0),
        ("a\rb c\n", 1, "E", (2, 2), 2),
        ("a\u{c}b c\n", 0, "w", (0, 1), 2),
        ("a\u{c}b c\n", 0, "b", (0, 0), 0),
        ("a\u{c}b c\n", 0, "e", (1, 2), 2),
        ("a\u{c}b c\n", 0, "W", (0, 1), 2),
        ("a\u{c}b c\n", 0, "B", (0, 0), 0),
        ("a\u{c}b c\n", 0, "E", (1, 2), 2),
        ("a\u{c}b c\n", 1, "w", (2, 3), 2),
        ("a\u{c}b c\n", 1, "b", (1, 0), 0),
        ("a\u{c}b c\n", 1, "e", (1, 2), 2),
        ("a\u{c}b c\n", 1, "W", (2, 3), 2),
        ("a\u{c}b c\n", 1, "B", (1, 0), 0),
        ("a\u{c}b c\n", 1, "E", (1, 2), 2),
        ("a\u{200b}b c\n", 0, "w", (1, 1), 1),
        ("a\u{200b}b c\n", 0, "b", (0, 0), 0),
        ("a\u{200b}b c\n", 0, "e", (1, 1), 1),
        ("a\u{200b}b c\n", 0, "W", (0, 3), 4),
        ("a\u{200b}b c\n", 0, "B", (0, 0), 0),
        ("a\u{200b}b c\n", 0, "E", (0, 2), 2),
        ("a\u{200b}b c\n", 1, "w", (2, 3), 2),
        ("a\u{200b}b c\n", 1, "b", (0, 0), 0),
        ("a\u{200b}b c\n", 1, "e", (2, 2), 2),
        ("a\u{200b}b c\n", 1, "W", (1, 3), 4),
        ("a\u{200b}b c\n", 1, "B", (1, 0), 0),
        ("a\u{200b}b c\n", 1, "E", (1, 2), 2),
        ("ab\rcd ef\n", 1, "w", (3, 5), 3),
        ("ab\rcd ef\n", 1, "b", (1, 0), 0),
        ("ab\rcd ef\n", 1, "e", (3, 4), 4),
        ("ab\rcd ef\n", 1, "W", (3, 5), 3),
        ("ab\rcd ef\n", 1, "B", (1, 0), 0),
        ("ab\rcd ef\n", 1, "E", (3, 4), 4),
        ("ab\u{b}cd ef\n", 1, "w", (1, 2), 3),
        ("ab\u{b}cd ef\n", 1, "b", (1, 0), 0),
        ("ab\u{b}cd ef\n", 1, "e", (2, 4), 4),
        ("ab\u{b}cd ef\n", 1, "W", (1, 2), 3),
        ("ab\u{b}cd ef\n", 1, "B", (1, 0), 0),
        ("ab\u{b}cd ef\n", 1, "E", (2, 4), 4),
        ("ab\u{c}cd ef\n", 1, "w", (1, 2), 3),
        ("ab\u{c}cd ef\n", 1, "b", (1, 0), 0),
        ("ab\u{c}cd ef\n", 1, "e", (2, 4), 4),
        ("ab\u{c}cd ef\n", 1, "W", (1, 2), 3),
        ("ab\u{c}cd ef\n", 1, "B", (1, 0), 0),
        ("ab\u{c}cd ef\n", 1, "E", (2, 4), 4),
        ("ab\u{85}cd ef\n", 1, "w", (1, 2), 3),
        ("ab\u{85}cd ef\n", 1, "b", (1, 0), 0),
        ("ab\u{85}cd ef\n", 1, "e", (2, 4), 4),
        ("ab\u{85}cd ef\n", 1, "W", (1, 2), 3),
        ("ab\u{85}cd ef\n", 1, "B", (1, 0), 0),
        ("ab\u{85}cd ef\n", 1, "E", (2, 4), 4),
        ("ab\u{200b}cd ef\n", 1, "w", (2, 2), 2),
        ("ab\u{200b}cd ef\n", 1, "b", (1, 0), 0),
        ("ab\u{200b}cd ef\n", 1, "e", (2, 2), 2),
        ("ab\u{200b}cd ef\n", 1, "W", (1, 5), 6),
        ("ab\u{200b}cd ef\n", 1, "B", (1, 0), 0),
        ("ab\u{200b}cd ef\n", 1, "E", (1, 4), 4),
        ("a\u{85}b c\u{200b}d e\n", 0, "w", (0, 1), 2),
        ("a\u{85}b c\u{200b}d e\n", 0, "b", (0, 0), 0),
        ("a\u{85}b c\u{200b}d e\n", 0, "e", (1, 2), 2),
        ("a\u{85}b c\u{200b}d e\n", 0, "W", (0, 1), 2),
        ("a\u{85}b c\u{200b}d e\n", 0, "B", (0, 0), 0),
        ("a\u{85}b c\u{200b}d e\n", 0, "E", (1, 2), 2),
        ("a\u{85}b c\u{200b}d e\n", 1, "w", (2, 3), 2),
        ("a\u{85}b c\u{200b}d e\n", 1, "b", (1, 0), 0),
        ("a\u{85}b c\u{200b}d e\n", 1, "e", (1, 2), 2),
        ("a\u{85}b c\u{200b}d e\n", 1, "W", (2, 3), 2),
        ("a\u{85}b c\u{200b}d e\n", 1, "B", (1, 0), 0),
        ("a\u{85}b c\u{200b}d e\n", 1, "E", (1, 2), 2),
    ];
    check_default_preset_motions(MOTIONS);
}
