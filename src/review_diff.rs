// SPDX-License-Identifier: MPL-2.0

//! What an agent review shows of one file: where the two texts differ, the
//! unified text of that, and where a row goes when the file changes.
//!
//! Everything is a reading of the one line [`Alignment`], so the unified and
//! the side-by-side form can't disagree, and a new, a deleted and an untracked
//! file need no patch from Git. This module knows nothing about buffers, panes
//! or files.

use std::{ops::Range, sync::Arc};

use crate::diff::{Alignment, Run, RunKind, Side, align_text};

/// How many unchanged lines are shown around a change, as in Git.
pub const CONTEXT_LINES: usize = 3;

/// Whether two texts differ in a way the line comparison can show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextDifference {
    None,
    /// The lines are the same and what ends them isn't: CRLF against LF, or a
    /// last line without a line break.
    LineBreaks,
    Lines,
}

pub fn text_difference(left: &str, right: &str, alignment: &Alignment) -> TextDifference {
    if !alignment.is_equal() {
        TextDifference::Lines
    } else if left == right {
        TextDifference::None
    } else {
        TextDifference::LineBreaks
    }
}

/// Two texts of one file, compared, and where the rows of the texts shown
/// before them went.
#[derive(Clone, Debug)]
pub struct ReviewComparison {
    pub left: Arc<str>,
    pub right: Arc<str>,
    pub alignment: Alignment,
    pub unified: Unified,
    pub difference: TextDifference,
    /// The left and the right text before, aligned with those now.
    moved: Option<[Alignment; 2]>,
}

impl ReviewComparison {
    pub fn new(left: Arc<str>, right: Arc<str>, before: Option<&(Arc<str>, Arc<str>)>) -> Self {
        let alignment = align_text(&left, &right);
        let unified = Unified::new(&left, &right, &alignment, CONTEXT_LINES);
        let difference = text_difference(&left, &right, &alignment);
        let moved =
            before.map(|before| [align_text(&before.0, &left), align_text(&before.1, &right)]);
        Self {
            left,
            right,
            alignment,
            unified,
            difference,
            moved,
        }
    }

    pub fn texts(&self) -> (Arc<str>, Arc<str>) {
        (Arc::clone(&self.left), Arc::clone(&self.right))
    }

    /// Where a row of one side is now.
    pub fn follow_side(&self, side: Side, row: usize) -> usize {
        self.moved.as_ref().map_or(row, |moved| {
            follow_row(&moved[usize::from(side == Side::Right)], row)
        })
    }

    /// Where a row of the unified text shown before is now.
    pub fn follow_unified(&self, before: &Unified, row: usize) -> usize {
        self.moved
            .as_ref()
            .map_or(row, |[_, right]| before.follow(row, &self.unified, right))
    }

    /// The line and side that a row of the unified text is about.
    pub fn unified_line(&self, row: usize) -> Option<(Side, usize)> {
        self.unified.rows.get(row..)?.iter().find_map(|row| {
            row.line(Side::Right)
                .map(|line| (Side::Right, line))
                .or_else(|| Some((Side::Left, row.line(Side::Left)?)))
        })
    }

    /// The row of the unified text that shows a line best.
    pub fn unified_row(&self, side: Side, line: usize) -> usize {
        self.unified
            .row_of(side, line)
            .or_else(|| self.unified.row_of(side.opposite(), line))
            .unwrap_or(0)
    }

    /// The line on the other side that stands level with a line.
    pub fn facing_line(&self, side: Side, line: usize) -> usize {
        let other = side.opposite();
        let (lines, other_lines) = (self.alignment.lines(side), self.alignment.lines(other));
        // Further past its last line a side faces what the other has past
        // its own.
        if line > lines {
            return other_lines + (line - lines);
        }
        let height = self.alignment.height();
        let mut aligned = self.alignment.aligned_row(side, line);
        loop {
            match self.alignment.row_at(other, aligned) {
                // The row after the other side's last line is not a line, and
                // stands for one only where both sides end together.
                Some(row) if row < other_lines || aligned >= height => return row,
                _ if aligned == 0 => return 0,
                _ => aligned -= 1,
            }
        }
    }

    /// The first changed line on the side that has one.
    pub fn first_change(&self) -> usize {
        self.alignment
            .changed()
            .next()
            .map_or(0, |run| run.right.start)
    }
}

/// Changes close enough to share their unchanged lines. The rows are
/// zero-based and include those lines.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hunk {
    pub left: Range<usize>,
    pub right: Range<usize>,
    pub added: usize,
    pub removed: usize,
    /// The first changed row on the right, or where the lines were removed.
    pub first_change: usize,
    /// The first changed line: an added one, or a removed one where the first
    /// change adds none.
    pub start: (Side, usize),
    /// How many changed runs of the alignment are in the hunk.
    pub changes: usize,
}

pub fn hunks(alignment: &Alignment, context: usize) -> Vec<Hunk> {
    let mut hunks = Vec::<Hunk>::new();
    for run in alignment.changed() {
        let before = context.min(run.left.start).min(run.right.start);
        let left = run.left.start - before..run.left.end + context;
        let right = run.right.start - before..run.right.end + context;
        match hunks.last_mut() {
            Some(last) if left.start <= last.left.end => {
                last.left.end = left.end;
                last.right.end = right.end;
                last.added += run.right.len();
                last.removed += run.left.len();
                last.changes += 1;
            }
            _ => hunks.push(Hunk {
                left,
                right,
                added: run.right.len(),
                removed: run.left.len(),
                first_change: run.right.start,
                start: if run.right.is_empty() {
                    (Side::Left, run.left.start)
                } else {
                    (Side::Right, run.right.start)
                },
                changes: 1,
            }),
        }
    }
    // Only the last hunk can reach past the end. Both sides have equally many
    // unchanged lines there.
    if let Some(last) = hunks.last_mut() {
        last.left.end = last.left.end.min(alignment.lines(Side::Left));
        last.right.end = last.right.end.min(alignment.lines(Side::Right));
    }
    hunks
}

/// Which lines a row of the unified text stands for, zero-based.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnifiedRow {
    /// The `@@` line of the hunk with this index.
    Hunk(usize),
    Unchanged {
        left: usize,
        right: usize,
    },
    Removed(usize),
    Added(usize),
}

impl UnifiedRow {
    pub const fn line(self, side: Side) -> Option<usize> {
        match (self, side) {
            (Self::Unchanged { left, .. } | Self::Removed(left), Side::Left) => Some(left),
            (Self::Unchanged { right, .. } | Self::Added(right), Side::Right) => Some(right),
            _ => None,
        }
    }
}

/// A unified diff and what each of its rows is.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Unified {
    pub text: String,
    pub rows: Vec<UnifiedRow>,
}

impl Unified {
    pub fn new(left: &str, right: &str, alignment: &Alignment, context: usize) -> Self {
        let left = left.lines().collect::<Vec<_>>();
        let right = right.lines().collect::<Vec<_>>();
        let mut unified = Self::default();
        let mut runs = alignment.runs().iter().peekable();
        for (index, hunk) in hunks(alignment, context).into_iter().enumerate() {
            unified.push(
                UnifiedRow::Hunk(index),
                "@@ ",
                &format!(
                    "-{} +{} @@",
                    header_range(&hunk.left),
                    header_range(&hunk.right)
                ),
            );
            while let Some(run) = runs.peek() {
                if run.left.start >= hunk.left.end && run.right.start >= hunk.right.end {
                    break;
                }
                unified.push_run(run, &hunk, &left, &right);
                // An unchanged run can end one hunk and begin the next.
                if run.left.end > hunk.left.end {
                    break;
                }
                runs.next();
            }
        }
        unified
    }

    fn push_run(&mut self, run: &Run, hunk: &Hunk, left: &[&str], right: &[&str]) {
        if run.kind == RunKind::Equal {
            let rows = run.left.start.max(hunk.left.start)..run.left.end.min(hunk.left.end);
            for row in rows {
                let other = run.right.start + (row - run.left.start);
                let kind = UnifiedRow::Unchanged {
                    left: row,
                    right: other,
                };
                self.push(kind, " ", right[other]);
            }
            return;
        }
        for row in run.left.clone() {
            self.push(UnifiedRow::Removed(row), "-", left[row]);
        }
        for row in run.right.clone() {
            self.push(UnifiedRow::Added(row), "+", right[row]);
        }
    }

    fn push(&mut self, row: UnifiedRow, prefix: &str, line: &str) {
        self.rows.push(row);
        self.text.push_str(prefix);
        self.text.push_str(line);
        self.text.push('\n');
    }

    /// The row showing a line, or else the nearest one that shows a line of
    /// that side. `None` when the text shows nothing of that side.
    pub fn row_of(&self, side: Side, line: usize) -> Option<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| Some((index, row.line(side)?.abs_diff(line))))
            .min_by_key(|(_, distance)| *distance)
            .map(|(index, _)| index)
    }

    /// Where a row of this text is in `new`, after the right side changed.
    /// `moved` aligns the old right side with the new one.
    pub fn follow(&self, row: usize, new: &Self, moved: &Alignment) -> usize {
        // The last difference can go while the diff is open.
        let Some(last) = new.rows.len().checked_sub(1) else {
            return 0;
        };
        let found = self.rows.get(row).and_then(|kind| match *kind {
            UnifiedRow::Removed(line) => new.row_of(Side::Left, line),
            UnifiedRow::Added(line) | UnifiedRow::Unchanged { right: line, .. } => {
                new.row_of(Side::Right, follow_row(moved, line))
            }
            // The header stays with the first line it is about.
            UnifiedRow::Hunk(_) => {
                let row = self.follow(row + 1, new, moved);
                new.rows[..=row.min(last)]
                    .iter()
                    .rposition(|kind| matches!(kind, UnifiedRow::Hunk(_)))
            }
        });
        found.unwrap_or(row).min(last)
    }
}

/// Where a row of a text is after the text changed. A row that has gone gives
/// the place it was at. `moved` aligns the old text with the new one.
pub fn follow_row(moved: &Alignment, row: usize) -> usize {
    let new = match moved.run_at(Side::Left, row) {
        Some(run) => {
            let offset = row - run.left.start;
            run.right.start + offset.min(run.right.len().saturating_sub(1))
        }
        None => moved.lines(Side::Right),
    };
    new.min(moved.lines(Side::Right).saturating_sub(1))
}

/// One side of an `@@` line. An empty side names the line before it.
fn header_range(rows: &Range<usize>) -> String {
    match rows.len() {
        0 => format!("{},0", rows.start),
        1 => format!("{}", rows.start + 1),
        count => format!("{},{count}", rows.start + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::align_text;

    fn unified(left: &str, right: &str) -> Unified {
        Unified::new(left, right, &align_text(left, right), CONTEXT_LINES)
    }

    fn numbered(count: usize) -> Vec<String> {
        (1..=count).map(|line| line.to_string()).collect()
    }

    fn text(lines: &[String]) -> String {
        lines.iter().map(|line| format!("{line}\n")).collect()
    }

    /// Reads one side back from a unified text.
    fn side(unified: &Unified, side: Side) -> String {
        unified
            .text
            .lines()
            .zip(&unified.rows)
            .filter(|(_, row)| row.line(side).is_some())
            .map(|(line, _)| format!("{}\n", &line[1..]))
            .collect()
    }

    #[test]
    fn the_text_is_what_git_writes() {
        let old = numbered(20);
        let mut new = old.clone();
        new[3] = "four".into();
        new.remove(15);
        assert_eq!(
            unified(&text(&old), &text(&new)).text,
            "@@ -1,7 +1,7 @@\n 1\n 2\n 3\n-4\n+four\n 5\n 6\n 7\n\
             @@ -13,7 +13,6 @@\n 13\n 14\n 15\n-16\n 17\n 18\n 19\n"
        );
    }

    /// A line faces a line: where the other side ended higher up, its last
    /// one, and never the row after it. The row after the last line of the
    /// shorter side faces the line it is shown beside.
    #[test]
    fn a_line_past_the_other_sides_end_faces_its_last_line() {
        let compare =
            |left: &str, right: &str| ReviewComparison::new(left.into(), right.into(), None);
        let appended = compare("a\nb\n", "a\nb\nc\nd\n");
        assert_eq!(appended.facing_line(Side::Right, 1), 1);
        assert_eq!(appended.facing_line(Side::Right, 2), 1);
        assert_eq!(appended.facing_line(Side::Right, 3), 1);
        assert_eq!(appended.facing_line(Side::Right, 4), 1);
        assert_eq!(appended.facing_line(Side::Left, 2), 2);
        let added = compare("", "a\nb\n");
        assert_eq!(added.facing_line(Side::Right, 1), 0);
        assert_eq!(added.facing_line(Side::Left, 0), 0);
        let removed = compare("a\nb\n", "");
        assert_eq!(removed.facing_line(Side::Left, 1), 0);
        assert_eq!(removed.facing_line(Side::Right, 0), 0);
        // Where both sides end together, the rows after them face each other.
        let changed = compare("a\nb\n", "a\nB\n");
        assert_eq!(changed.facing_line(Side::Left, 2), 2);
        assert_eq!(changed.facing_line(Side::Right, 3), 3);
    }

    #[test]
    fn new_and_deleted_files_have_one_side() {
        let added = unified("", "a\nb\n");
        assert_eq!(added.text, "@@ -0,0 +1,2 @@\n+a\n+b\n");
        let deleted = unified("a\n", "");
        assert_eq!(deleted.text, "@@ -1 +0,0 @@\n-a\n");
        assert_eq!(deleted.rows, [UnifiedRow::Hunk(0), UnifiedRow::Removed(0)]);
        assert_eq!(deleted.row_of(Side::Right, 0), None);
        assert_eq!(unified("same\n", "same\n"), Unified::default());
    }

    #[test]
    fn close_changes_share_a_hunk_and_distant_ones_do_not() {
        for (second, expected) in [(7, 1), (8, 1), (9, 2)] {
            let old = numbered(20);
            let mut new = old.clone();
            new[1] = "x".into();
            new[second] = "y".into();
            let alignment = align_text(&text(&old), &text(&new));
            let hunks = hunks(&alignment, CONTEXT_LINES);
            assert_eq!(hunks.len(), expected, "changes in rows 1 and {second}");
            assert_eq!(hunks[0].left.start, 0);
            assert_eq!(hunks[0].first_change, 1);
            assert_eq!(hunks[0].start, (Side::Right, 1));
            assert_eq!(hunks.iter().map(|hunk| hunk.added).sum::<usize>(), 2);
            assert_eq!(hunks.iter().map(|hunk| hunk.changes).sum::<usize>(), 2);
        }
    }

    #[test]
    fn a_hunk_that_only_removes_lines_starts_on_the_old_side() {
        let old = numbered(20);
        let mut new = old.clone();
        new.drain(9..11);
        let alignment = align_text(&text(&old), &text(&new));
        let hunks = hunks(&alignment, CONTEXT_LINES);
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].start, (Side::Left, 9));
        assert_eq!(hunks[0].first_change, 9);
        assert_eq!((hunks[0].added, hunks[0].removed), (0, 2));
    }

    #[test]
    fn every_row_names_the_line_it_shows() {
        // Every pair of short texts over three different lines.
        let texts = (0..81)
            .map(|seed| {
                (0..4)
                    .scan(seed, |rest, _| {
                        let line = ["a\n", "b\n", ""][*rest % 3];
                        *rest /= 3;
                        Some(line)
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        for left in &texts {
            for right in &texts {
                for context in [0, 1, 10] {
                    let alignment = align_text(left, right);
                    let unified = Unified::new(left, right, &alignment, context);
                    assert_eq!(unified.text.lines().count(), unified.rows.len());
                    for (line, row) in unified.text.lines().zip(&unified.rows) {
                        for (text, side) in [(left, Side::Left), (right, Side::Right)] {
                            if let Some(number) = row.line(side) {
                                assert_eq!(&line[1..], text.lines().nth(number).unwrap());
                            }
                        }
                    }
                    if context == 10 && !alignment.is_equal() {
                        assert_eq!(&side(&unified, Side::Left), left);
                        assert_eq!(&side(&unified, Side::Right), right);
                    }
                }
            }
        }
    }

    #[test]
    fn the_reader_stays_on_the_same_line_when_the_file_changes() {
        let base = numbered(30);
        let mut old = base.clone();
        old[20] = "changed".into();
        let mut new = old.clone();
        new.insert(2, "inserted".into());
        let before = unified(&text(&base), &text(&old));
        let after = unified(&text(&base), &text(&new));
        let moved = align_text(&text(&old), &text(&new));

        let line =
            |unified: &Unified, row: usize| unified.text.lines().nth(row).unwrap().to_owned();
        for row in 1..before.rows.len() {
            let new_row = before.follow(row, &after, &moved);
            assert_eq!(line(&after, new_row), line(&before, row));
        }
        // The header goes with its lines, to the second hunk now.
        let header = before.follow(0, &after, &moved);
        assert_eq!(after.rows[header], UnifiedRow::Hunk(1));
    }

    #[test]
    fn a_line_that_has_gone_leaves_the_reader_at_its_place() {
        let moved = align_text("a\nb\nc\nd\n", "a\nd\n");
        assert_eq!(follow_row(&moved, 0), 0);
        assert_eq!(follow_row(&moved, 1), 1);
        assert_eq!(follow_row(&moved, 2), 1);
        assert_eq!(follow_row(&moved, 3), 1);
        assert_eq!(follow_row(&moved, 9), 1);
        assert_eq!(follow_row(&align_text("a\n", ""), 0), 0);

        // Nothing is left to show, so any row is as good as the first.
        let before = unified("a\n", "b\n");
        let after = unified("a\n", "a\n");
        let moved = align_text("b\n", "a\n");
        for row in 0..before.rows.len() {
            assert_eq!(before.follow(row, &after, &moved), 0);
        }
    }

    #[test]
    fn differences_a_line_comparison_cannot_show_are_named() {
        let difference =
            |left: &str, right: &str| text_difference(left, right, &align_text(left, right));
        assert_eq!(difference("a\nb\n", "a\nb\n"), TextDifference::None);
        assert_eq!(
            difference("a\nb\n", "a\r\nb\r\n"),
            TextDifference::LineBreaks
        );
        assert_eq!(difference("a\nb\n", "a\nb"), TextDifference::LineBreaks);
        assert_eq!(difference("a\n", "b\n"), TextDifference::Lines);
    }
}
