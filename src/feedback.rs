// SPDX-License-Identifier: MPL-2.0

//! The text of feedback on selected lines: where they are, what they say, and
//! room below for the comment.
//!
//! This module knows nothing about buffers, panes or terminals.

use std::{
    ops::RangeInclusive,
    path::{Component, Path},
};

use crate::{
    diff::Side,
    review_diff::{Unified, UnifiedRow},
};

/// Selected lines, and what a reader needs to find them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quote<'a> {
    pub path: &'a str,
    /// Zero-based.
    pub first: usize,
    pub last: usize,
    /// Which text the lines come from, such as `working tree`.
    pub source: &'a str,
    /// What the code block is marked as. Empty when unknown.
    pub language: &'a str,
    pub text: &'a str,
}

impl Quote<'_> {
    /// The entry, ending in an empty line for the comment.
    pub fn entry(&self) -> String {
        let lines = if self.first == self.last {
            format!("{}", self.first + 1)
        } else {
            format!("{}-{}", self.first + 1, self.last + 1)
        };
        let fence = fence(self.text);
        let text = self.text.strip_suffix('\n').unwrap_or(self.text);
        format!(
            "{}:{lines} ({})\n{fence}{}\n{text}\n{fence}\n",
            self.path, self.source, self.language
        )
    }
}

/// A code fence that nothing in `text` can close.
fn fence(text: &str) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// `feedback` with `entry` added after what is there already.
pub fn append(feedback: &str, entry: &str) -> String {
    let before = feedback.trim_end();
    if before.is_empty() {
        entry.to_owned()
    } else {
        format!("{before}\n\n{entry}")
    }
}

/// `path` as a reader in `root` writes it: relative, with `/` between its
/// parts on every system, and with `..` when it lies outside. A path that
/// shares nothing with `root`, such as one on another drive, stays as it is.
pub fn relative_path(root: &Path, path: &Path) -> String {
    let (from, to) = (parts(root), parts(path));
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let anchored = |parts: &[Component]| {
        matches!(
            parts.first(),
            Some(Component::Prefix(_) | Component::RootDir)
        )
    };
    if shared == 0 && (anchored(&from) || anchored(&to)) {
        return path.display().to_string();
    }
    let up = std::iter::repeat_n("..".to_owned(), from.len() - shared);
    let down = to[shared..]
        .iter()
        .map(|part| part.as_os_str().to_string_lossy().into_owned());
    let relative = up.chain(down).collect::<Vec<_>>().join("/");
    if relative.is_empty() {
        ".".to_owned()
    } else {
        relative
    }
}

fn parts(path: &Path) -> Vec<Component<'_>> {
    path.components()
        .filter(|part| *part != Component::CurDir)
        .collect()
}

/// The feedback as it is pasted: without the empty lines around it, with
/// line feeds between its lines, and without control characters. A pasted
/// escape character could end the paste early, and what follows it would
/// reach the program as typed keys.
pub fn paste_text(feedback: &str) -> String {
    feedback
        .replace("\r\n", "\n")
        .trim()
        .chars()
        .filter(|character| matches!(character, '\n' | '\t') || !character.is_control())
        .collect()
}

/// What selected rows of a unified diff stand for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnifiedSelection {
    /// Lines that follow each other in one of the files.
    Side {
        side: Side,
        first: usize,
        last: usize,
    },
    /// Rows that only make sense as a diff. The lines are those of the new
    /// file, or of the old one when nothing of the new file is selected.
    Diff {
        first_row: usize,
        last_row: usize,
        side: Side,
        first: usize,
        last: usize,
    },
}

/// Reads selected rows of a unified diff. `None` when they show no line of
/// either file, as a hunk header alone does.
pub fn unified_selection(
    unified: &Unified,
    rows: RangeInclusive<usize>,
) -> Option<UnifiedSelection> {
    let is_line = |row: &usize| {
        unified
            .rows
            .get(*row)
            .is_some_and(|kind| !matches!(kind, UnifiedRow::Hunk(_)))
    };
    let end = (*rows.end()).min(unified.rows.len().checked_sub(1)?);
    let first_row = (*rows.start()..=end).find(is_line)?;
    let last_row = (first_row..=end).rev().find(is_line)?;
    let selected = &unified.rows[first_row..=last_row];

    let only_removed = selected
        .iter()
        .all(|row| matches!(row, UnifiedRow::Removed(_)));
    let side = if only_removed {
        Side::Left
    } else {
        Side::Right
    };
    let mut lines = selected.iter().filter_map(|row| row.line(side));
    let first = lines.next()?;
    let last = lines.next_back().unwrap_or(first);
    // Every row is a line of that side, and none between them is left out.
    let one_side =
        selected.iter().all(|row| row.line(side).is_some()) && last - first == last_row - first_row;
    Some(if one_side {
        UnifiedSelection::Side { side, first, last }
    } else {
        UnifiedSelection::Diff {
            first_row,
            last_row,
            side,
            first,
            last,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{diff::align_text, review_diff::CONTEXT_LINES};

    fn quote(text: &str) -> Quote<'_> {
        Quote {
            path: "src/app.rs",
            first: 9,
            last: 10,
            source: "working tree",
            language: "rust",
            text,
        }
    }

    #[test]
    fn an_entry_says_where_the_lines_are_and_leaves_room_below() {
        assert_eq!(
            quote("one\ntwo\n").entry(),
            "src/app.rs:10-11 (working tree)\n```rust\none\ntwo\n```\n"
        );
        let single = Quote {
            last: 9,
            language: "",
            ..quote("one")
        };
        assert_eq!(
            single.entry(),
            "src/app.rs:10 (working tree)\n```\none\n```\n"
        );
    }

    #[test]
    fn an_empty_last_line_stays_in_the_quote() {
        assert!(quote("one\n\n").entry().contains("rust\none\n\n```\n"));
    }

    #[test]
    fn quoted_backticks_cannot_close_the_block() {
        let entry = quote("```rust\nlet a = `b`;\n````\n").entry();
        assert!(entry.contains("\n`````rust\n"), "{entry}");
        assert!(entry.ends_with("\n`````\n"), "{entry}");
    }

    #[test]
    fn a_second_entry_follows_the_first_comment() {
        assert_eq!(append("", "b\n"), "b\n");
        assert_eq!(append(" \n", "b\n"), "b\n");
        assert_eq!(append("a\ncomment", "b\n"), "a\ncomment\n\nb\n");
        assert_eq!(append("a\ncomment\n\n\n", "b\n"), "a\ncomment\n\nb\n");
    }

    #[test]
    fn a_path_is_written_from_the_workspace() {
        let root = Path::new("/work/project");
        let relative = |path: &str| relative_path(root, Path::new(path));
        assert_eq!(relative("/work/project/src/app.rs"), "src/app.rs");
        assert_eq!(relative("/work/project/./src/app.rs"), "src/app.rs");
        assert_eq!(relative("/work/other/notes.md"), "../other/notes.md");
        assert_eq!(relative("/etc/hosts"), "../../etc/hosts");
        assert_eq!(relative("/work/project"), ".");
        assert_eq!(
            relative_path(Path::new("project"), Path::new("project/a b.rs")),
            "a b.rs"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_path_on_another_drive_stays_whole() {
        let root = Path::new(r"C:\work\project");
        assert_eq!(
            relative_path(root, Path::new(r"C:\work\project\src\app.rs")),
            "src/app.rs"
        );
        assert_eq!(
            relative_path(root, Path::new(r"C:\work\notes.md")),
            "../notes.md"
        );
        assert_eq!(
            relative_path(root, Path::new(r"D:\notes.md")),
            r"D:\notes.md"
        );
    }

    #[test]
    fn pasted_feedback_has_no_keys_in_it() {
        assert_eq!(paste_text("\n\na\r\n\tb\n\n"), "a\n\tb");
        assert_eq!(paste_text("a\u{1b}[201~\nrm\u{7f}\u{9b}"), "a[201~\nrm");
        assert_eq!(paste_text(" \n\t\n"), "");
    }

    /// Rows: header, 1, 2, 3, -4, +four, 5, 6, 7, then a second hunk.
    fn unified() -> Unified {
        let left = (1..=30).map(|n| format!("{n}\n")).collect::<String>();
        let right = left.replace("\n4\n", "\nfour\n").replace("\n20\n", "\n");
        Unified::new(&left, &right, &align_text(&left, &right), CONTEXT_LINES)
    }

    #[test]
    fn rows_of_one_file_are_quoted_from_that_file() {
        let unified = unified();
        assert_eq!(unified.rows[4], UnifiedRow::Removed(3));
        let side = |side, first, last| Some(UnifiedSelection::Side { side, first, last });
        assert_eq!(unified_selection(&unified, 4..=4), side(Side::Left, 3, 3));
        assert_eq!(unified_selection(&unified, 5..=7), side(Side::Right, 3, 5));
        // The header above the lines isn't one of them.
        assert_eq!(unified_selection(&unified, 0..=2), side(Side::Right, 0, 1));
    }

    #[test]
    fn rows_of_both_files_are_quoted_as_a_diff() {
        assert_eq!(
            unified_selection(&unified(), 3..=5),
            Some(UnifiedSelection::Diff {
                first_row: 3,
                last_row: 5,
                side: Side::Right,
                first: 2,
                last: 3,
            })
        );
    }

    #[test]
    fn rows_of_two_hunks_are_quoted_as_a_diff() {
        let unified = unified();
        let second = unified
            .rows
            .iter()
            .rposition(|row| matches!(row, UnifiedRow::Hunk(_)));
        let second = second.unwrap();
        assert!(second > 5);
        assert!(matches!(
            unified_selection(&unified, second - 1..=second + 1),
            Some(UnifiedSelection::Diff { .. })
        ));
    }

    #[test]
    fn a_header_alone_has_nothing_to_quote() {
        assert_eq!(unified_selection(&unified(), 0..=0), None);
        assert_eq!(unified_selection(&unified(), 500..=510), None);
        assert_eq!(unified_selection(&Unified::default(), 0..=3), None);
    }
}
