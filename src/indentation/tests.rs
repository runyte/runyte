// SPDX-License-Identifier: MPL-2.0

#[test]
fn ordinary_backspace_stops_at_the_first_non_indent_character() {
    let mut visited = 0;
    let chars = "  x"
        .chars()
        .chain(std::iter::repeat_n('a', 1_000_000))
        .inspect(|_| visited += 1);
    assert_eq!(super::backspace_start(chars, 4), None);
    assert_eq!(visited, 3);
}

#[test]
fn a_shift_is_one_unit_of_columns_in_the_configured_style() {
    use super::{IndentStyle::*, Indentation};
    for (tab_width, style, line, right, left) in [
        // Spaces before a tab share its columns.
        (2, Spaces, " \tx", "    ", ""),
        (2, Tabs, " \tx", "\t\t", ""),
        (4, Spaces, "  \tx", "        ", ""),
        (4, Tabs, "  \tx", "\t\t", ""),
        // A width that is no multiple of the unit stays off it.
        (2, Spaces, "\t x", "     ", " "),
        (2, Tabs, "   x", "\t\t ", " "),
        (4, Tabs, "   x", "\t   ", ""),
        (4, Tabs, "\t   x", "\t\t   ", "   "),
        (4, Spaces, "\t\tx", "            ", "    "),
        // Nothing to the left of the first column.
        (4, Spaces, " x", "     ", ""),
        (4, Tabs, "x", "\t", ""),
        // Blanks after the text, and other whitespace, are not indentation.
        (4, Spaces, "x\t ", "    ", ""),
        (4, Spaces, "\u{a0} x", "    ", ""),
        (4, Spaces, " \r", "     ", ""),
        (1, Tabs, "  x", "\t\t\t", "\t"),
    ] {
        let indentation = Indentation { tab_width, style };
        assert_eq!(indentation.shifted(line, false), right, "> {line:?}");
        assert_eq!(indentation.shifted(line, true), left, "< {line:?}");
    }
}
