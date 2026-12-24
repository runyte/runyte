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
        assert_eq!(indentation.shifted(line, false, 1), right, "> {line:?}");
        assert_eq!(indentation.shifted(line, true, 1), left, "< {line:?}");
    }
}

#[test]
fn a_shift_of_several_levels_is_one_rewrite() {
    use super::{IndentStyle::*, Indentation};
    for (tab_width, style, line, levels, right, left) in [
        (2, Spaces, "x", 3, "      ", ""),
        (2, Tabs, "x", 3, "\t\t\t", ""),
        (2, Spaces, " \tx", 2, "      ", ""),
        (4, Tabs, "\t\t   x", 2, "\t\t\t\t   ", "   "),
        (4, Spaces, "\t\t   x", 2, "                   ", "   "),
        // A level that reaches past the first column stops there.
        (4, Spaces, "\t  x", 3, "                  ", ""),
    ] {
        let indentation = Indentation { tab_width, style };
        assert_eq!(
            indentation.shifted(line, false, levels),
            right,
            "{levels}> {line:?}"
        );
        assert_eq!(
            indentation.shifted(line, true, levels),
            left,
            "{levels}< {line:?}"
        );
    }
    let widest = Indentation {
        tab_width: 16,
        style: Spaces,
    };
    assert_eq!(widest.shift_columns(usize::MAX), usize::MAX);
    assert_eq!(widest.shifted("\t x", true, usize::MAX), "");
}
