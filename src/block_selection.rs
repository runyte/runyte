// SPDX-License-Identifier: MPL-2.0
//! Rectangular selection geometry over logical rows and terminal display cells.
//!
//! Columns may be virtual on short rows. The projection uses ordinary
//! half-open character ranges; partial wide characters additionally carry
//! the spaces outside the rectangle that an edit must preserve. No projection
//! includes a line terminator or splits a grapheme.

use crate::{grapheme, selection::Range, text::Text};

pub const MAX_ROWS: usize = 4096;
pub const MAX_SCAN_CHARS: usize = 262_144;
pub const MAX_COLUMN: usize = 65_536;
/// Aggregate cells a projection may describe: selected cells, preserved
/// partial-glyph spaces and, for a fixed rectangle, its padded area. Every
/// string or edit built from a projection is bounded by this before it exists.
pub const MAX_CELLS: usize = 1 << 20;
/// Widest tab the geometry accepts; wider settings are refused rather than
/// measured differently from the renderer.
pub const MAX_TAB_WIDTH: usize = 256;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Corner {
    pub row: usize,
    pub column: usize,
    /// Width of the endpoint grapheme; zero denotes a one-cell empty-row caret.
    pub width: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rectangle {
    pub anchor: Corner,
    pub head: Corner,
    /// Select through each row's own end, rather than a fixed right column.
    pub to_end: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Limit {
    Rows,
    Columns,
    Scan,
    Cells,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub row: usize,
    pub range: Range,
    /// Display width of the complete row, excluding its terminator.
    pub width: usize,
    /// Cells selected; partially covered wide clusters contribute spaces.
    pub selected_width: usize,
    /// Spaces to preserve before/after an edit cutting through a wide character.
    pub before: usize,
    pub after: usize,
    /// Selected cells and character length of a partially covered edge cluster.
    first_partial: Option<(usize, usize)>,
    last_partial: Option<(usize, usize)>,
}

impl Row {
    /// The selected text, with partially selected wide clusters replaced by spaces.
    pub fn text(&self, text: &Text) -> String {
        let from = self.range.from();
        let to = self.range.to();
        if from == to {
            return String::new();
        }
        if self
            .first_partial
            .or(self.last_partial)
            .is_some_and(|(_, chars)| to == from + chars)
        {
            return " ".repeat(self.selected_width);
        }
        let mut result = String::new();
        if let Some((width, _)) = self.first_partial {
            result.push_str(&" ".repeat(width));
        }
        let start = from + self.first_partial.map_or(0, |(_, chars)| chars);
        let end = to - self.last_partial.map_or(0, |(_, chars)| chars);
        result.extend(text.rope().slice(start..end).chars());
        if let Some((width, _)) = self.last_partial {
            result.push_str(&" ".repeat(width));
        }
        result
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Projection {
    pub rows: Vec<Row>,
    pub primary: usize,
    pub left: usize,
    /// Exclusive fixed edge; absent for a ragged end-of-line rectangle.
    pub right: Option<usize>,
}

impl Rectangle {
    pub fn point(corner: Corner) -> Self {
        Self {
            anchor: corner,
            head: corner,
            to_end: false,
        }
    }

    /// `o` changes both active edges; `O` changes the horizontal edge only.
    pub fn switch_corner(&mut self, horizontal_only: bool) {
        std::mem::swap(&mut self.anchor.column, &mut self.head.column);
        std::mem::swap(&mut self.anchor.width, &mut self.head.width);
        if !horizontal_only {
            std::mem::swap(&mut self.anchor.row, &mut self.head.row);
        }
    }

    pub fn project(self, text: &Text, tab_width: usize) -> Result<Projection, Limit> {
        let tab_width = checked_tab_width(tab_width)?;
        // Not `last_row`: a block may start on a last row that an edit emptied.
        let first = self.anchor.row.min(self.head.row).min(text.last_row());
        let last = self.anchor.row.max(self.head.row).min(text.last_row());
        if last - first >= MAX_ROWS {
            return Err(Limit::Rows);
        }
        if self.anchor.column >= MAX_COLUMN || self.head.column >= MAX_COLUMN {
            return Err(Limit::Columns);
        }
        let left = self.anchor.column.min(self.head.column);
        let edge = |corner: Corner| {
            corner
                .column
                .checked_add(corner.width.max(1))
                .filter(|&end| end <= MAX_COLUMN)
                .ok_or(Limit::Columns)
        };
        let fixed_right = edge(self.anchor)?.max(edge(self.head)?);
        let right = if self.to_end { None } else { Some(fixed_right) };
        let height = last - first + 1;
        // A fixed rectangle may be padded to its full area, so refuse that
        // before scanning; each row then counts its larger materialization.
        let fixed_width = right.map_or(0, |right| right - left);
        fixed_width
            .checked_mul(height)
            .filter(|&area| area <= MAX_CELLS)
            .ok_or(Limit::Cells)?;
        let mut cells = 0usize;
        let mut budget = MAX_SCAN_CHARS;
        let mut rows = Vec::with_capacity(height);
        for row in first..=last {
            let row = project_row(text, row, left, right, tab_width, &mut budget)?;
            cells = cells
                .checked_add(row.selected_width.max(fixed_width) + row.before + row.after)
                .filter(|&cells| cells <= MAX_CELLS)
                .ok_or(Limit::Cells)?;
            rows.push(row);
        }
        Ok(Projection {
            rows,
            primary: self.head.row.min(last).saturating_sub(first),
            left,
            right,
        })
    }
}

/// Where a projected row's caret is shown. A row is a half-open range, so a
/// forward row's head is the cell after the block; its caret belongs on the
/// last cluster it selects, as Vim's does, so a one-column block looks one
/// column wide and the view scrolls to the cell actually drawn.
pub fn caret(text: &Text, range: Range) -> usize {
    if range.anchor < range.head {
        text.grapheme_floor(range.head - 1)
    } else {
        range.head
    }
}

/// The last row a block extends to: a final newline does not create another.
/// A block can only start on the empty row after it, when the caret is there.
pub fn last_row(text: &Text) -> usize {
    let last = text.last_row();
    if last > 0 && text.line_len(last) == 0 {
        last - 1
    } else {
        last
    }
}

/// Resolve an ordinary character caret to its display-column start.
pub fn corner(text: &Text, offset: usize, tab_width: usize) -> Result<Corner, Limit> {
    let tab_width = checked_tab_width(tab_width)?;
    let row = text.offset_to_row(offset);
    let start = text.line_to_offset(row);
    let len = text.line_len(row);
    // Without the terminator: in an LF document a return ending the row is a
    // character of its own, which the line feed after it must not join.
    let end = grapheme::floor(
        text.line(row).slice(..len),
        offset.saturating_sub(start).min(len),
    );
    if end > MAX_SCAN_CHARS {
        return Err(Limit::Scan);
    }
    let mut column = 0;
    for cluster in grapheme::clusters(text.line(row).chars().take(end)) {
        column += cells(cluster, column, tab_width);
        if column >= MAX_COLUMN {
            return Err(Limit::Columns);
        }
    }
    let width = grapheme::clusters(text.line(row).chars_at(end).take(text.line_len(row) - end))
        .next()
        .map_or(0, |cluster| cells(cluster, column, tab_width));
    Ok(Corner { row, column, width })
}

/// Locate the glyph containing a desired display column, or the row's NUL
/// position if it is shorter. The caller retains the desired column separately
/// when vertical motion must restore it on a later, longer row.
pub fn at_column(
    text: &Text,
    row: usize,
    desired: usize,
    tab_width: usize,
) -> Result<(Corner, usize), Limit> {
    locate(text, row, desired, tab_width).map(|(corner, offset, _)| (corner, offset))
}

/// Where text inserted at a display column belongs on one row. A shorter row
/// is padded with `before` spaces. A tab straddling the column is replaced by
/// `before` and `after` spaces around the insertion, as Vim splits a tab; any
/// other straddling glyph stays whole and moves after the insertion, padded
/// by `before` spaces, as Vim's block insert and put move it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Insertion {
    pub from: usize,
    pub to: usize,
    pub before: usize,
    pub after: usize,
    /// The straddling glyph kept whole, with its character count. It starts
    /// at `from`.
    pub moved: Option<(Corner, usize)>,
}

impl Insertion {
    /// The replacement for `from..to` that puts `inserted` at the column.
    pub fn text(&self, inserted: &str) -> String {
        let mut text = String::with_capacity(self.before + inserted.len() + self.after);
        text.extend(std::iter::repeat_n(' ', self.before));
        text.push_str(inserted);
        text.extend(std::iter::repeat_n(' ', self.after));
        text
    }
}

pub fn insertion(
    text: &Text,
    row: usize,
    column: usize,
    tab_width: usize,
) -> Result<Insertion, Limit> {
    let (corner, offset, chars) = locate(text, row, column, tab_width)?;
    let at = |before, moved| Insertion {
        from: offset,
        to: offset,
        before,
        after: 0,
        moved,
    };
    Ok(if corner.width == 0 {
        at(column - corner.column, None)
    } else if corner.column == column {
        at(0, None)
    } else if text.char_at(offset) == Some('\t') {
        Insertion {
            from: offset,
            to: offset + chars,
            before: column - corner.column,
            after: corner.column + corner.width - column,
            moved: None,
        }
    } else {
        at(column - corner.column, Some((corner, chars)))
    })
}

/// Display width of a row, refusing rows longer than the scan bound.
pub fn row_width(text: &Text, row: usize, tab_width: usize) -> Result<usize, Limit> {
    let tab_width = checked_tab_width(tab_width)?;
    let row = row.min(last_row(text));
    let len = text.line_len(row);
    if len > MAX_SCAN_CHARS {
        return Err(Limit::Scan);
    }
    let mut column = 0;
    for cluster in grapheme::clusters(text.line(row).chars().take(len)) {
        column += cells(cluster, column, tab_width);
    }
    Ok(column)
}

fn locate(
    text: &Text,
    row: usize,
    desired: usize,
    tab_width: usize,
) -> Result<(Corner, usize, usize), Limit> {
    let tab_width = checked_tab_width(tab_width)?;
    if desired >= MAX_COLUMN {
        return Err(Limit::Columns);
    }
    // Not `last_row`: an edit may have emptied a row the block had selected.
    let row = row.min(text.last_row());
    let start = text.line_to_offset(row);
    let len = text.line_len(row);
    let mut column = 0;
    let mut offset = start;
    for cluster in grapheme::clusters(text.line(row).chars().take(len.min(MAX_SCAN_CHARS))) {
        let width = cells(cluster, column, tab_width);
        if column + width > desired {
            return Ok((Corner { row, column, width }, offset, cluster.chars));
        }
        column += width;
        offset += cluster.chars;
    }
    if len > MAX_SCAN_CHARS {
        return Err(Limit::Scan);
    }
    Ok((
        Corner {
            row,
            column,
            width: 0,
        },
        offset,
        0,
    ))
}

/// The renderer treats a zero tab width as one cell; larger widths than the
/// geometry supports are refused instead of being measured differently.
fn checked_tab_width(tab_width: usize) -> Result<usize, Limit> {
    match tab_width.max(1) {
        width if width <= MAX_TAB_WIDTH => Ok(width),
        _ => Err(Limit::Columns),
    }
}

/// `tab_width` must already have passed [`checked_tab_width`].
fn cells(cluster: grapheme::Cluster, column: usize, tab_width: usize) -> usize {
    if cluster.first == '\t' {
        tab_width - column % tab_width
    } else {
        cluster.width
    }
}

fn project_row(
    text: &Text,
    row: usize,
    left: usize,
    right: Option<usize>,
    tab_width: usize,
    budget: &mut usize,
) -> Result<Row, Limit> {
    let len = text.line_len(row);
    *budget = budget.checked_sub(len).ok_or(Limit::Scan)?;
    let start = text.line_to_offset(row);
    let mut result = Row {
        row,
        range: Range::point(start + len),
        width: 0,
        selected_width: 0,
        before: 0,
        after: 0,
        first_partial: None,
        last_partial: None,
    };
    let mut offset = start;
    let right = right.unwrap_or(usize::MAX);
    for cluster in grapheme::clusters(text.line(row).chars().take(len)) {
        let column = result.width;
        let width = cells(cluster, column, tab_width);
        result.width = column.saturating_add(width);
        if column < right && result.width > left {
            let first = result.range.is_empty();
            if first {
                result.range.anchor = offset;
            }
            result.range.head = offset + cluster.chars;
            if column < left || result.width > right {
                let before = left.saturating_sub(column).min(width);
                let after = result.width.saturating_sub(right).min(width);
                let selected = width - before - after;
                result.selected_width += selected;
                if first && before > 0 {
                    result.before = before;
                    result.first_partial = Some((selected, cluster.chars));
                }
                if after > 0 {
                    result.after = after;
                    result.last_partial = Some((selected, cluster.chars));
                }
            } else {
                result.selected_width += width;
            }
        }
        offset += cluster.chars;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(a: (usize, usize), h: (usize, usize), to_end: bool) -> Rectangle {
        Rectangle {
            anchor: Corner {
                row: a.0,
                column: a.1,
                width: 1,
            },
            head: Corner {
                row: h.0,
                column: h.1,
                width: 1,
            },
            to_end,
        }
    }
    fn selected(text: &Text, rectangle: Rectangle, tab_width: usize) -> Vec<String> {
        rectangle
            .project(text, tab_width)
            .unwrap()
            .rows
            .iter()
            .map(|row| row.text(text))
            .collect()
    }

    #[test]
    fn rectangle_projects_ragged_rows_without_selecting_terminators() {
        let text = Text::from("abcd\r\nx\r\n\r\nabcdef\r\n");
        let rectangle = rect((0, 1), (3, 2), false);
        assert_eq!(selected(&text, rectangle, 4), ["bc", "", "", "bc"]);
        let projection = rectangle.project(&text, 4).unwrap();
        assert_eq!(projection.primary, 3);
        assert_eq!(projection.rows[1].range, Range::point(7));
        assert_eq!(projection.rows[2].range, Range::point(9));
        assert_eq!(
            selected(&text, rect((0, 1), (3, 2), true), 4),
            ["bcd", "", "", "bcdef"]
        );
        assert_eq!(last_row(&text), 3);
        // A return ending an LF row is a character with a column of its own.
        let lf = Text::from("ab\r\ncd\n");
        assert_eq!(corner(&lf, 2, 4).unwrap().column, 2);
        assert_eq!(corner(&lf, 3, 4).unwrap().column, 4);
        assert_eq!(last_row(&Text::from("")), 0);
        assert_eq!(last_row(&Text::from("\n\n")), 1);
    }

    #[test]
    fn a_block_reaches_an_emptied_last_row_only_from_a_corner_on_it() {
        for (source, start) in [("ab\n", 3), ("ab\r\n", 4), ("\n", 1)] {
            let text = Text::from(source);
            assert_eq!(last_row(&text), 0);
            let (corner, offset) = at_column(&text, 1, 0, 4).unwrap();
            assert_eq!((corner.row, corner.column, offset), (1, 0, start));
            let place = insertion(&text, 1, 2, 4).unwrap();
            assert_eq!((place.from, place.to, place.before), (start, start, 2));
            assert_eq!(super::corner(&text, start, 4).unwrap(), corner);
            let rows = rect((0, 0), (1, 0), false).project(&text, 4).unwrap().rows;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].range, Range::point(start));
            let rows = rect((0, 0), (0, 0), false).project(&text, 4).unwrap().rows;
            assert_eq!(rows.len(), 1);
        }
    }

    #[test]
    fn all_corner_switches_retain_the_rectangle_and_change_primary_row() {
        let text = Text::from("abcd\nefgh\nijkl");
        let mut rectangle = rect((0, 1), (2, 2), false);
        for horizontal in [false, true, false, true] {
            rectangle.switch_corner(horizontal);
            let projection = rectangle.project(&text, 4).unwrap();
            assert_eq!(projection.primary, rectangle.head.row);
            assert_eq!(selected(&text, rectangle, 4), ["bc", "fg", "jk"]);
        }
        assert_eq!(rectangle, rect((0, 1), (2, 2), false));
    }

    #[test]
    fn partial_tabs_preserve_outside_cells_and_whole_tabs_remain_tabs() {
        let text = Text::from("a\tb\tc");
        for (left, right, expected, before, after) in [
            (2, 2, " ", 1, 1),
            (1, 2, "  ", 0, 1),
            (2, 3, "  ", 1, 0),
            (1, 3, "\t", 0, 0),
            (2, 6, "  b  ", 1, 1),
            (0, 2, "a  ", 0, 1),
        ] {
            let projection = rect((0, left), (0, right), false)
                .project(&text, 4)
                .unwrap();
            let row = &projection.rows[0];
            assert_eq!(row.text(&text), expected, "{left}..={right}");
            assert_eq!((row.before, row.after), (before, after));
        }
    }

    #[test]
    fn wide_and_combining_graphemes_are_never_split() {
        let text = Text::from("a界e\u{301}👩‍💻z\n");
        assert_eq!(
            selected(&text, rect((0, 2), (0, 4), false), 4),
            [" e\u{301} "]
        );
        assert_eq!(
            corner(&text, 5, 4).unwrap(),
            Corner {
                row: 0,
                column: 4,
                width: 2
            }
        );
        assert_eq!(selected(&text, rect((0, 7), (0, 8), false), 4), [""]);
    }

    #[test]
    fn endpoint_glyphs_expand_the_block_and_short_rows_clamp_the_actual_corner() {
        let text = Text::from("a\tbc\nxy\na界bc");
        let (tab, offset) = at_column(&text, 0, 2, 4).unwrap();
        assert_eq!(offset, 1);
        assert_eq!((tab.column, tab.width), (1, 3));
        assert_eq!(selected(&text, Rectangle::point(tab), 4), ["\t"]);
        let (short, offset) = at_column(&text, 1, 4, 4).unwrap();
        assert_eq!(offset, text.line_to_offset(1) + 2);
        assert_eq!((short.column, short.width), (2, 0));
        let (wide, offset) = at_column(&text, 2, 2, 4).unwrap();
        assert_eq!(corner(&text, offset, 4).unwrap(), wide);
        assert_eq!((wide.column, wide.width), (1, 2));
        assert_eq!(selected(&text, Rectangle::point(wide), 4), ["界"]);
        assert_eq!(at_column(&text, 0, MAX_COLUMN, 4), Err(Limit::Columns));
        let marks = Text::from("\u{301}".repeat(MAX_SCAN_CHARS + 1).as_str());
        assert_eq!(at_column(&marks, 0, 1, 4), Err(Limit::Scan));
    }

    #[test]
    fn aggregate_scan_and_geometry_limits_refuse_before_unbounded_allocation() {
        assert_eq!(
            rect((0, 0), (MAX_ROWS, 0), false)
                .project(&Text::from("x\n".repeat(MAX_ROWS + 1).as_str()), 4),
            Err(Limit::Rows)
        );
        assert_eq!(
            Rectangle::point(Corner {
                row: 0,
                column: MAX_COLUMN,
                width: 1
            })
            .project(&Text::from(""), 4),
            Err(Limit::Columns)
        );
        let text = Text::from("x".repeat(MAX_SCAN_CHARS + 1).as_str());
        assert_eq!(
            Rectangle::point(Corner::default()).project(&text, 4),
            Err(Limit::Scan)
        );
        assert_eq!(corner(&text, MAX_SCAN_CHARS + 1, 4), Err(Limit::Scan));
        assert_eq!(corner(&text, MAX_COLUMN, 4), Err(Limit::Columns));
    }

    #[test]
    fn materialized_cells_are_bounded_before_any_string_is_built() {
        // Wide tabs on many rows cannot expand a partial rectangle unboundedly.
        let tabs = Text::from("\t\t\n".repeat(3000).as_str());
        let partial = rect((0, 1), (2999, 299), false);
        assert_eq!(partial.project(&tabs, MAX_TAB_WIDTH), Err(Limit::Cells));
        assert!(partial.project(&tabs, 1).is_ok());
        let area = rect((0, 0), (MAX_ROWS - 1, 512), false);
        let empty = Text::from("\n".repeat(MAX_ROWS).as_str());
        assert_eq!(area.project(&empty, 4), Err(Limit::Cells));
        // A ragged rectangle is bounded by the cells it actually selects.
        let wide = Text::from(format!("{}\n", "\t".repeat(4096)).repeat(64).as_str());
        let ragged = rect((0, 0), (63, 0), true);
        assert_eq!(ragged.project(&wide, 8), Err(Limit::Cells));
        assert!(ragged.project(&wide, 2).is_ok());
        // Unsupported tab widths are refused, not silently clamped.
        let text = Text::from("\tx");
        assert_eq!(
            Rectangle::point(Corner::default()).project(&text, MAX_TAB_WIDTH + 1),
            Err(Limit::Columns)
        );
        assert_eq!(corner(&text, 1, MAX_TAB_WIDTH + 1), Err(Limit::Columns));
        assert_eq!(
            at_column(&text, 0, 0, MAX_TAB_WIDTH + 1),
            Err(Limit::Columns)
        );
        // Insertion pads short rows, splits a straddled tab into spaces and
        // moves any other straddled glyph after the insertion.
        let rows = Text::from("ab\na\tb\na界b");
        let at = |row, column| insertion(&rows, row, column, 4).unwrap();
        assert_eq!(
            at(0, 4),
            Insertion {
                from: 2,
                to: 2,
                before: 2,
                after: 0,
                moved: None,
            }
        );
        assert_eq!(
            at(0, 1),
            Insertion {
                from: 1,
                to: 1,
                before: 0,
                after: 0,
                moved: None,
            }
        );
        assert_eq!(
            at(1, 2),
            Insertion {
                from: 4,
                to: 5,
                before: 1,
                after: 2,
                moved: None,
            }
        );
        assert_eq!(at(1, 2).text("X"), " X  ");
        assert_eq!(
            at(2, 2),
            Insertion {
                from: 8,
                to: 8,
                before: 1,
                after: 0,
                moved: Some((
                    Corner {
                        row: 2,
                        column: 1,
                        width: 2
                    },
                    1
                )),
            }
        );
        assert_eq!(at(2, 2).text("X"), " X");
        assert_eq!(row_width(&rows, 1, 4).unwrap(), 5);
        assert_eq!(row_width(&rows, 2, 4).unwrap(), 4);
        // A zero tab width measures as the renderer's one cell.
        assert_eq!(corner(&text, 1, 0).unwrap().column, 1);
    }
}
