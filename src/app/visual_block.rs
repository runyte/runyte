// SPDX-License-Identifier: MPL-2.0
//! Visual-block selections.
//!
//! A mode with `selection-extent: block` owns a rectangle of display columns
//! for the active pane. The rectangle is projected onto ordinary half-open
//! ranges, one per row, so rendering and generic actions see a multiple
//! selection. Motions move only the rectangle's active corner, and block edits
//! read the rectangle rather than the ranges: a short row, a straddled tab or
//! a ragged `$` edge cannot be described by the ranges alone.
//!
//! The rectangle is valid only while the pane still shows the projection it
//! installed over the same buffer revision. Anything else that changes the
//! selection starts a new rectangle from the primary range.

use super::editing::{last_cluster, split_change};
use super::{App, Mode, Register};
use crate::block_selection::{self as block, Limit, Projection, Rectangle};
use crate::command::EditorCommand;
use crate::jumplist::SelectionSemantics;
use crate::selection::{Range, Selection};
use crate::text::{Change, LineEnding, Text, Transaction};

/// Replicated insertions are bounded before any text is built.
const MAX_REPLICATED_BYTES: usize = 1 << 20;
/// A blockwise paste never writes more than this many bytes.
const MAX_PASTE_BYTES: usize = 16 << 20;

/// A register's byte length and line breaks once each of its CRLF breaks reads
/// as a line feed, counted without copying it, so the paste bound is checked
/// before any copy is made.
pub(super) fn normalized_size(text: &str, literal_returns: bool) -> (usize, usize) {
    let pairs = if literal_returns {
        0
    } else {
        text.matches("\r\n").count()
    };
    (text.len() - pairs, text.matches('\n').count())
}

#[derive(Clone, Debug)]
pub(super) struct BlockState {
    pane: usize,
    buffer: usize,
    revision: u64,
    installed: Selection,
    /// Ordinary caret offsets of the two corners. The head may rest on a
    /// short row's line end, which Vim calls its NUL position.
    anchor: usize,
    head: usize,
    rectangle: Rectangle,
    /// Display column vertical motion restores on a longer row.
    desired: usize,
}

/// Text typed on a block's top row is copied into its other rows when Insert
/// ends, as Vim's block `I`, `A` and `c` do. The copy uses the growth of the
/// top row, so edits within the inserted text still replicate while a new
/// line, or leaving the row, cancels the copy.
#[derive(Clone, Debug)]
pub(super) struct BlockInsert {
    pane: usize,
    buffer: usize,
    row: usize,
    /// Character index on the top row where insertion began.
    column: usize,
    line_len: usize,
    rows: usize,
    targets: Vec<(usize, Target)>,
    /// `I` and `A` return the caret to the block's top-left corner.
    return_to: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
enum Target {
    /// A display column, padding a short row and splitting a straddled glyph.
    Column(usize),
    /// The row's own end, for `$A`.
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BlockCase {
    Lower,
    Upper,
    Toggle,
}

fn limit_message(limit: Limit) -> &'static str {
    match limit {
        Limit::Rows => "visual block exceeds 4096 rows",
        Limit::Columns => "visual block exceeds its column bound",
        Limit::Scan => "visual block rows exceed the scan bound",
        Limit::Cells => "visual block exceeds its cell bound",
    }
}

/// Vertical motions restore the desired column; every other motion sets it.
fn vertical(command: EditorCommand) -> bool {
    matches!(
        command,
        EditorCommand::MoveUp
            | EditorCommand::MoveDown
            | EditorCommand::PageUp
            | EditorCommand::PageDown
            | EditorCommand::HalfPageUp
            | EditorCommand::HalfPageDown
    )
}

/// The changes replacing a block row's characters with `rewritten`. The last
/// character is a change of its own, so a corner on it stays at the block's
/// edge and `gv` selects the same block. A row rewritten to one character, or
/// with a glyph cut by the edge, is one change.
fn rewritten_row(text: &Text, row: &block::Row, rewritten: String) -> Vec<Change> {
    let (from, to) = (row.range.from(), row.range.to());
    let cut = (text.previous_grapheme(to), last_cluster(&rewritten));
    if cut.0 <= from || cut.1 == 0 || row.before > 0 || row.after > 0 {
        return vec![Change::new(from, to, rewritten)];
    }
    split_change(from, to, &rewritten, &[cut])
}

fn row_end(text: &Text, row: usize) -> usize {
    text.line_to_offset(row) + text.line_len(row)
}

impl App {
    fn block_tab_width(&self) -> usize {
        self.active_indentation().tab_width
    }

    /// Whether the current mode asks for a rectangle over this pane's text.
    pub(super) fn block_extent_mode(&self) -> bool {
        self.active_terminal().is_none()
            && !self.directory_tree.focused
            && !matches!(
                self.key_binding_scope(),
                crate::keymap::BindingScope::Media | crate::keymap::BindingScope::DirectoryTree
            )
            && self.current_binding_mode().is_some_and(|id| {
                self.keymap.mode_graph().is_some_and(|graph| {
                    graph.selection_extent(id) == crate::keymap::mode_graph::SelectionExtent::Block
                })
            })
    }

    pub(super) fn valid_block(&self) -> Option<&BlockState> {
        self.visual_block.as_ref().filter(|state| {
            state.pane == self.active_pane
                && state.buffer == self.active().buffer
                && state.revision == self.active_buffer().revision()
                && state.installed == self.active().selection
        })
    }

    /// The top-left corner of the active pane's visual block.
    pub(super) fn block_corner(&self) -> Option<usize> {
        let first = self.valid_block()?.installed.ranges().first()?;
        Some(first.from())
    }

    /// Whether this pane is showing a visual block, whose half-open rows
    /// draw their caret on the last selected cluster (`block::caret`).
    pub(crate) fn visual_block_shown(&self, pane: usize) -> bool {
        pane == self.active_pane && self.valid_block().is_some()
    }

    /// The pane's primary caret where it is drawn, for scrolling and the
    /// ruler. Commands keep reading the selection's own head.
    pub(crate) fn shown_cursor(&self, pane: usize) -> crate::buffer::Position {
        let view = &self.panes[&pane];
        let buffer = &self.buffers[view.buffer];
        if self.visual_block_shown(pane) {
            buffer.position_of(block::caret(buffer.text(), view.selection.primary()))
        } else {
            view.cursor(buffer)
        }
    }

    /// Starts, keeps or ends the rectangle after a mode or selection change.
    /// Leaving the mode restores the corners as an ordinary range, so `v`,
    /// `V` and Escape continue from Vim's anchor and cursor.
    pub(super) fn apply_block_extent(&mut self) {
        if self.block_motion {
            return;
        }
        if self.block_extent_mode() {
            if self.valid_block().is_none() {
                self.begin_block();
            }
            return;
        }
        if self.visual_block.is_some() {
            let restore = self.valid_block().map(|state| {
                let head = state.rectangle.head.column;
                let distance = state.desired.saturating_sub(head);
                let distance = (!state.rectangle.to_end).then_some(distance);
                (state.anchor, state.head, distance)
            });
            self.visual_block = None;
            if let Some((anchor, head, distance)) = restore {
                let buffer = self.active_buffer();
                let text = buffer.text();
                // A corner on a short row's end becomes that row's last
                // character, as Vim's cursor does when the block ends.
                let on_character = |offset: usize| {
                    let offset = offset.min(text.len_chars());
                    let row = text.offset_to_row(offset);
                    if offset == row_end(text, row) && text.line_len(row) > 0 {
                        buffer.previous_grapheme(offset)
                    } else {
                        offset
                    }
                };
                let range = Range::new(on_character(anchor), on_character(head));
                self.active_mut()
                    .replace_selection(Selection::single(range));
                self.active_mut()
                    .mark_selection_semantics(SelectionSemantics::Runyte);
                let from = head.min(self.active_buffer().len_chars());
                self.keep_vertical_goal_distance(range.head, from, distance);
            }
        }
    }

    /// A new rectangle from the primary range's inclusive endpoints. Vertical
    /// motions go on to the column they kept, or to row ends after `$`.
    fn begin_block(&mut self) {
        let range = self.active().selection.primary();
        let (anchor, head) =
            if self.active().selection_semantics().is_half_open() && !range.is_empty() {
                if range.anchor < range.head {
                    (range.anchor, range.head - 1)
                } else {
                    (range.anchor - 1, range.head)
                }
            } else {
                (range.anchor, range.head)
            };
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        let len = text.len_chars();
        let (anchor, head) = (anchor.min(len), head.min(len));
        let corners =
            block::corner(text, anchor, tab).and_then(|a| Ok((a, block::corner(text, head, tab)?)));
        let (anchor_corner, head_corner) = match corners {
            Ok(corners) => corners,
            Err(limit) => {
                self.visual_block = None;
                self.action_failed(limit_message(limit));
                return;
            }
        };
        let distance = self.vertical_goal_distance(range.head);
        self.install_block(BlockState {
            pane: self.active_pane,
            buffer: self.active().buffer,
            revision: 0,
            installed: Selection::default(),
            anchor,
            head,
            rectangle: Rectangle {
                anchor: anchor_corner,
                head: head_corner,
                to_end: distance.is_none(),
            },
            desired: head_corner.column + distance.unwrap_or(0),
        });
    }

    fn install_block(&mut self, mut state: BlockState) -> bool {
        let tab = self.block_tab_width();
        let projection = match state.rectangle.project(self.active_buffer().text(), tab) {
            Ok(projection) => projection,
            Err(limit) => {
                self.visual_block = None;
                self.action_failed(limit_message(limit));
                return false;
            }
        };
        let reversed = state.rectangle.head.column < state.rectangle.anchor.column;
        let ranges = projection
            .rows
            .iter()
            .map(|row| {
                if reversed {
                    Range::new(row.range.to(), row.range.from())
                } else {
                    Range::new(row.range.from(), row.range.to())
                }
            })
            .collect();
        let selection = Selection::new(ranges, projection.primary);
        self.active_mut().replace_selection(selection.clone());
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::HalfOpen);
        state.installed = selection;
        state.revision = self.active_buffer().revision();
        self.visual_block = Some(state);
        true
    }

    fn current_block(&mut self) -> Option<BlockState> {
        if self.valid_block().is_none() {
            self.begin_block();
        }
        self.valid_block().cloned()
    }

    /// The corners `gv` restores: anchor, head and whether the right edge
    /// follows each row's end.
    pub(super) fn block_mark(&self) -> Option<(usize, usize, bool)> {
        self.valid_block()
            .map(|state| (state.anchor, state.head, state.rectangle.to_end))
    }

    /// Extends the block from its left edge to each row's end. `$` moves only
    /// the active corner, so it starts from the other one instead.
    pub(super) fn block_extend_line_end(&mut self) {
        let Some(mut state) = self.block_for("extending a block") else {
            return;
        };
        let previous = state.clone();
        let Rectangle { anchor, head, .. } = state.rectangle;
        if head.column < anchor.column {
            let text = self.active_buffer().text();
            match block::at_column(text, anchor.row, head.column, self.block_tab_width()) {
                // The anchor's row may have a wide cluster across this edge,
                // so the column is the edge's rather than the cluster's.
                Ok((_, offset)) => state.anchor = offset,
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    return;
                }
            }
            state.rectangle.anchor.column = head.column;
            state.rectangle.anchor.width = head.width;
        }
        if !self.install_block_to_row_ends(state) {
            // Keep the old rectangle when the extended one is out of bounds.
            self.install_block(previous);
        }
    }

    /// Gives a block restored from its corners its ragged right edge again.
    pub(super) fn extend_block_to_row_ends(&mut self) {
        if let Some(state) = self.valid_block().cloned() {
            self.install_block_to_row_ends(state);
        }
    }

    fn install_block_to_row_ends(&mut self, mut state: BlockState) -> bool {
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        let end = row_end(text, state.rectangle.head.row);
        match block::corner(text, end, tab) {
            Ok(corner) => {
                state.head = end;
                state.rectangle.head = corner;
                state.rectangle.to_end = true;
                state.desired = corner.column;
                self.install_block(state)
            }
            Err(limit) => {
                self.action_failed(limit_message(limit));
                false
            }
        }
    }

    /// Reinstalls a block a prompt suspended, when the pane still shows it.
    pub(super) fn restore_block(&mut self, state: BlockState) {
        if self.block_extent_mode()
            && state.pane == self.active_pane
            && state.buffer == self.active().buffer
        {
            self.install_block(state);
        }
    }

    /// The last row of the block whose active corner a motion is moving.
    pub(super) fn block_motion_last_row(&self) -> Option<usize> {
        let state = self.visual_block.as_ref().filter(|_| self.block_motion)?;
        Some(state.last_row())
    }

    /// Runs a motion against the active corner alone, then reprojects.
    pub(super) fn run_block_motion<T>(
        &mut self,
        command: Option<EditorCommand>,
        run: impl FnOnce(&mut Self) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let Some(state) = self.current_block() else {
            return run(self);
        };
        // The corner moves as a caret does, so `w` lands on the next word's
        // first character rather than where an extended selection would end.
        self.active_mut()
            .replace_selection(Selection::point(state.head));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.block_motion = true;
        let extend = self.step_extend.replace(false);
        let result = run(self);
        self.step_extend = extend;
        self.block_motion = false;
        // A motion that opened a prompt (`/`, `?`) resumes later; it keeps
        // this block to restore when the prompt is accepted or cancelled.
        if self.mode == Mode::Command
            && let Some(continuation) = self.prompt_continuation.as_mut()
            && continuation.block.is_none()
        {
            continuation.block = Some(state);
            self.visual_block = None;
            return result;
        }
        let unchanged_surface = self.active_pane == state.pane
            && self.active().buffer == state.buffer
            && self.active_buffer().revision() == state.revision
            && self.block_extent_mode();
        if !unchanged_surface {
            self.visual_block = None;
            self.apply_block_extent();
            return result;
        }
        let failed = result.is_err() || self.status_error || self.sequence_halted;
        let mut next = state.clone();
        if !failed {
            let tab = self.block_tab_width();
            let text = self.active_buffer().text();
            let moved = self.active().selection.primary().head.min(text.len_chars());
            let last = block::last_row(text).max(state.last_row());
            let (row, moved) = match text.offset_to_row(moved) {
                row if row > last => (last, row_end(text, last)),
                row => (row, moved),
            };
            let located = match command {
                Some(command) if vertical(command) => {
                    if state.rectangle.to_end {
                        let end = row_end(text, row);
                        block::corner(text, end, tab).map(|corner| (corner, end, state.desired))
                    } else {
                        block::at_column(text, row, state.desired, tab)
                            .map(|(corner, offset)| (corner, offset, state.desired))
                    }
                }
                _ => {
                    let to_end = matches!(
                        command,
                        Some(EditorCommand::MoveLineEnd | EditorCommand::MoveLineEndDown)
                    );
                    next.rectangle.to_end = to_end;
                    let offset = if to_end { row_end(text, row) } else { moved };
                    block::corner(text, offset, tab).map(|corner| (corner, offset, corner.column))
                }
            };
            match located {
                Ok((corner, offset, desired)) => {
                    next.head = offset;
                    next.rectangle.head = corner;
                    next.desired = desired;
                }
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    next = state.clone();
                }
            }
        }
        if !self.install_block(next) {
            // Keep the old rectangle when the moved one is out of bounds.
            self.install_block(state);
        }
        result
    }

    /// `o` moves to the opposite corner; `O` only to the other column edge.
    pub(super) fn block_switch_corner(&mut self, horizontal_only: bool) {
        let Some(mut state) = self.block_for("switching corners") else {
            return;
        };
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        if horizontal_only {
            let anchor =
                block::at_column(text, state.anchor_row(), state.rectangle.head.column, tab);
            let head = block::at_column(text, state.head_row(), state.rectangle.anchor.column, tab);
            match anchor.and_then(|anchor| Ok((anchor, head?))) {
                Ok(((anchor_corner, anchor), (head_corner, head))) => {
                    state.anchor = anchor;
                    state.head = head;
                    state.rectangle.anchor = anchor_corner;
                    state.rectangle.head = head_corner;
                }
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    return;
                }
            }
        } else {
            std::mem::swap(&mut state.anchor, &mut state.head);
            std::mem::swap(&mut state.rectangle.anchor, &mut state.rectangle.head);
        }
        state.desired = state.rectangle.head.column;
        self.install_block(state);
    }

    fn block_for(&mut self, purpose: &str) -> Option<BlockState> {
        if !self.block_extent_mode() {
            self.action_failed(format!("{purpose} needs a visual block"));
            return None;
        }
        self.current_block()
    }

    fn block_projection(&mut self, purpose: &str) -> Option<(BlockState, Projection)> {
        let state = self.block_for(purpose)?;
        match state
            .rectangle
            .project(self.active_buffer().text(), self.block_tab_width())
        {
            Ok(projection) => Some((state, projection)),
            Err(limit) => {
                self.action_failed(limit_message(limit));
                None
            }
        }
    }

    /// The block's text as Vim yanks it: rows strictly left of a fixed block
    /// contribute the block's width in spaces, partial glyphs their cells.
    fn block_register(&self, projection: &Projection) -> Register {
        let text = self.active_buffer().text();
        let width = projection.right.map_or_else(
            || {
                projection
                    .rows
                    .iter()
                    .map(|row| row.selected_width)
                    .max()
                    .unwrap_or(0)
            },
            |right| right - projection.left,
        );
        let lines: Vec<String> = projection
            .rows
            .iter()
            .map(|row| match projection.right {
                Some(_) if row.width < projection.left => " ".repeat(width),
                _ => row.text(text),
            })
            .collect();
        Register {
            // The rows were joined here, so every return is one of their
            // characters whatever the buffer ends its own rows with.
            literal_returns: true,
            text: lines.join("\n"),
            linewise: false,
            directory: None,
            block: Some(width),
        }
    }

    /// The caret at the block's top-left corner, on a real character.
    fn block_top_left(&self, row: usize, column: usize) -> usize {
        let text = self.active_buffer().text();
        block::at_column(text, row, column, self.block_tab_width())
            .map(|(_, offset)| offset)
            .unwrap_or_else(|_| text.line_to_offset(row))
    }

    fn leave_block_to_normal(&mut self, caret: usize) {
        self.visual_block = None;
        let caret = caret.min(self.active_buffer().len_chars());
        self.active_mut().replace_selection(Selection::point(caret));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.enter_normal_mode();
    }

    pub(super) fn block_yank(&mut self) {
        let Some((_, projection)) = self.block_projection("yanking a block") else {
            return;
        };
        let register = self.block_register(&projection);
        self.write_selected_register(register);
        self.status("yanked block");
        let caret = self.block_top_left(projection.rows[0].row, projection.left);
        self.leave_block_to_normal(caret);
    }

    /// Delete the block, keeping the outside cells of a straddled glyph.
    fn delete_block(&mut self, projection: &Projection) {
        let changes = Self::block_deletions(projection);
        self.visual_block = None;
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
    }

    pub(super) fn block_cut(&mut self, for_change: bool) {
        let Some((_, projection)) = self.block_projection(if for_change {
            "changing a block"
        } else {
            "cutting a block"
        }) else {
            return;
        };
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return;
        }
        let register = self.block_register(&projection);
        self.write_selected_register(register);
        self.delete_block(&projection);
        let top = projection.rows[0].row;
        if !for_change {
            let caret = self.block_top_left(top, projection.left);
            self.leave_block_to_normal(caret);
            return;
        }
        // `c` inserts on every row that reached the block's left edge.
        let targets = projection
            .rows
            .iter()
            .filter(|row| row.width >= projection.left)
            .map(|row| (row.row, Target::Column(projection.left)))
            .collect();
        self.start_block_insert(top, targets);
    }

    pub(super) fn block_replace(&mut self, replacement: char) {
        let Some((_, projection)) = self.block_projection("replacing a block") else {
            return;
        };
        let width = crate::grapheme::str_width(&replacement.to_string());
        if width == 0 || replacement == '\n' || replacement == '\r' {
            self.action_failed("block replacement needs a visible character");
            return;
        }
        let buffer = self.active_buffer().text();
        let changes = projection
            .rows
            .iter()
            .filter(|row| !row.range.is_empty())
            .flat_map(|row| {
                let mut text = " ".repeat(row.before);
                text.extend(std::iter::repeat_n(replacement, row.selected_width / width));
                text.push_str(&" ".repeat(row.selected_width % width + row.after));
                rewritten_row(buffer, row, text)
            })
            .collect::<Vec<_>>();
        self.visual_block = None;
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
        let caret = self.block_top_left(projection.rows[0].row, projection.left);
        self.leave_block_to_normal(caret);
    }

    pub(super) fn block_change_case(&mut self, case: BlockCase) {
        let Some((_, projection)) = self.block_projection("changing case") else {
            return;
        };
        let text = self.active_buffer().text();
        let changes = projection
            .rows
            .iter()
            .filter(|row| !row.range.is_empty())
            .filter_map(|row| {
                let original = text.slice_string(row.range.from(), row.range.to());
                let converted: String = original
                    .chars()
                    .flat_map(|ch| {
                        let upper = match case {
                            BlockCase::Lower => false,
                            BlockCase::Upper => true,
                            BlockCase::Toggle => ch.is_lowercase(),
                        };
                        if upper {
                            ch.to_uppercase().collect::<Vec<_>>()
                        } else {
                            ch.to_lowercase().collect::<Vec<_>>()
                        }
                    })
                    .collect();
                (converted != original).then(|| rewritten_row(text, row, converted))
            })
            .flatten()
            .collect::<Vec<_>>();
        self.visual_block = None;
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
        let caret = self.block_top_left(projection.rows[0].row, projection.left);
        self.leave_block_to_normal(caret);
    }

    /// `>` and `<` shift the text after the block's left edge, not the line's
    /// indentation. Whitespace from the edge is rewritten with the buffer's
    /// indentation style; a straddled tab keeps its cells before the edge.
    pub(super) fn block_shift(&mut self, unindent: bool, count: usize) {
        let Some((_, projection)) = self.block_projection("shifting a block") else {
            return;
        };
        let indentation = self.active_indentation();
        let tab = indentation.tab_width.max(1);
        let amount = tab.saturating_mul(count.max(1));
        let left = projection.left;
        let text = self.active_buffer().text();
        let mut changes = Vec::new();
        let mut bytes = 0usize;
        for row in projection.rows.iter().filter(|row| row.width > left) {
            let insertion = match block::insertion(text, row.row, left, tab) {
                Ok(insertion) => insertion,
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    return;
                }
            };
            // Where the whitespace run begins. A split tab contributes its
            // right part; a wide glyph across the edge stays whole, so Vim
            // shifts from its start and unindents only what follows it.
            let (from, column, pad) = match insertion.moved {
                Some((glyph, chars)) if unindent => {
                    (insertion.from + chars, glyph.column + glyph.width, 0)
                }
                Some((glyph, _)) => (insertion.from, glyph.column, 0),
                None => (insertion.from, left, insertion.before),
            };
            let mut end = if insertion.moved.is_some() {
                from
            } else {
                insertion.to
            };
            let mut end_column = column
                + if insertion.moved.is_some() {
                    0
                } else {
                    insertion.after
                };
            let line_end = row_end(text, row.row);
            while end < line_end && insertion.moved.is_none_or(|_| unindent) {
                match text.char_at(end) {
                    Some(' ') => end_column += 1,
                    Some('\t') => end_column += tab - end_column % tab,
                    _ => break,
                }
                end += 1;
            }
            if unindent && end == from {
                continue;
            }
            let space = end_column - column;
            let target = if unindent {
                space.saturating_sub(amount)
            } else {
                space.saturating_add(amount)
            };
            // Checked before building: a large count must not allocate first.
            bytes = bytes.saturating_add(pad).saturating_add(target);
            if bytes > MAX_REPLICATED_BYTES {
                self.action_failed("block shift exceeds its output bound");
                return;
            }
            let mut replacement = " ".repeat(pad);
            match indentation.style {
                crate::config::IndentStyle::Tabs => {
                    let mut at = column;
                    let goal = column + target;
                    while at + (tab - at % tab) <= goal {
                        replacement.push('\t');
                        at += tab - at % tab;
                    }
                    replacement.push_str(&" ".repeat(goal - at));
                }
                crate::config::IndentStyle::Spaces => replacement.push_str(&" ".repeat(target)),
            }
            changes.push(Change::new(from, end, replacement));
        }
        self.visual_block = None;
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
        let caret = self.block_top_left(projection.rows[0].row, left);
        self.leave_block_to_normal(caret);
    }

    /// `I` inserts at the left edge of every row reaching it; `A` appends at
    /// the right edge, padding short rows, or at each row's end after `$`.
    pub(super) fn block_insert(&mut self, append: bool) {
        let Some((_, projection)) = self.block_projection(if append {
            "appending to a block"
        } else {
            "inserting into a block"
        }) else {
            return;
        };
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return;
        }
        let top = projection.rows[0].row;
        let targets = match (append, projection.right) {
            (true, None) => projection
                .rows
                .iter()
                .map(|row| (row.row, Target::End))
                .collect(),
            (true, Some(right)) => projection
                .rows
                .iter()
                .map(|row| (row.row, Target::Column(right)))
                .collect(),
            (false, _) => projection
                .rows
                .iter()
                .filter(|row| row.width >= projection.left || row.row == top)
                .map(|row| (row.row, Target::Column(projection.left)))
                .collect(),
        };
        let return_to = projection.left;
        self.start_block_insert(top, targets);
        if let Some(session) = self.block_insert.as_mut() {
            session.return_to = Some(return_to);
        }
    }

    /// Prepares the top row, enters Insert there, and records the other rows.
    fn start_block_insert(&mut self, top: usize, targets: Vec<(usize, Target)>) {
        self.block_insert = None;
        self.visual_block = None;
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        let top_target = targets
            .iter()
            .find(|(row, _)| *row == top)
            .map(|(_, target)| *target);
        let (edit, caret) = match top_target {
            Some(Target::End) | None => (None, row_end(text, top)),
            Some(Target::Column(column)) => match block::insertion(text, top, column, tab) {
                // The caret stays inside the current text until the padding
                // edit below has landed.
                Ok(insertion)
                    if insertion.before + insertion.after > 0 || insertion.to > insertion.from =>
                {
                    (Some(insertion), insertion.from)
                }
                Ok(insertion) => (None, insertion.from),
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    return;
                }
            },
        };
        self.active_mut().replace_selection(Selection::point(caret));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.enter_insert(false);
        if !self.accepts_text_input() {
            return;
        }
        if let Some(insertion) = edit {
            self.edit(Transaction::change(
                insertion.from,
                insertion.to,
                insertion.text(""),
            ));
            let caret = insertion.from + insertion.before;
            self.active_mut().replace_selection(Selection::point(caret));
        }
        let text = self.active_buffer().text();
        let caret = self.active().selection.primary().head;
        self.block_insert = Some(BlockInsert {
            pane: self.active_pane,
            buffer: self.active().buffer,
            row: top,
            column: caret - text.line_to_offset(top),
            line_len: text.line_len(top),
            rows: text.len_lines(),
            targets: targets.into_iter().filter(|(row, _)| *row != top).collect(),
            return_to: None,
        });
    }

    /// Copies the top row's insertion into the other rows. Runs while Insert
    /// is still active, so the copies share its undo group. Returns where the
    /// caret belongs afterwards for `I` and `A`.
    pub(super) fn finish_block_insert(&mut self) -> Option<usize> {
        let session = self.block_insert.take()?;
        if !self.accepts_text_input()
            || session.pane != self.active_pane
            || session.buffer != self.active().buffer
        {
            return None;
        }
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        if text.len_lines() != session.rows
            || text.offset_to_row(self.active().selection.primary().head) != session.row
        {
            return None;
        }
        let line_len = text.line_len(session.row);
        if line_len <= session.line_len {
            return None;
        }
        let start = text.line_to_offset(session.row) + session.column;
        let inserted = text.slice_string(start, start + (line_len - session.line_len));
        if inserted.contains(['\n', '\r']) {
            return None;
        }
        let over_bound = |app: &mut Self| {
            app.status("block insert exceeds its replication bound; top row kept");
        };
        if inserted.len().saturating_mul(session.targets.len()) > MAX_REPLICATED_BYTES {
            over_bound(self);
            return None;
        }
        // Padding counts too: a block far right of short rows pads each one.
        let mut bytes = 0usize;
        let mut changes = Vec::with_capacity(session.targets.len());
        for (row, target) in &session.targets {
            let (from, to, before, after) = match target {
                Target::End => (row_end(text, *row), row_end(text, *row), 0, 0),
                Target::Column(column) => match block::insertion(text, *row, *column, tab) {
                    Ok(insertion) => (
                        insertion.from,
                        insertion.to,
                        insertion.before,
                        insertion.after,
                    ),
                    Err(limit) => {
                        self.status(limit_message(limit));
                        return None;
                    }
                },
            };
            bytes = bytes
                .saturating_add(before)
                .saturating_add(inserted.len())
                .saturating_add(after);
            if bytes > MAX_REPLICATED_BYTES {
                over_bound(self);
                return None;
            }
            let mut replacement = String::with_capacity(before + inserted.len() + after);
            replacement.extend(std::iter::repeat_n(' ', before));
            replacement.push_str(&inserted);
            replacement.extend(std::iter::repeat_n(' ', after));
            changes.push(Change::new(from, to, replacement));
        }
        let caret = self.active().selection.clone();
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
            self.active_mut().replace_selection(caret);
        }
        let text = self.active_buffer().text();
        session.return_to.map(|column| {
            block::at_column(text, session.row, column, tab)
                .map(|(_, offset)| offset)
                .unwrap_or(start)
        })
    }

    /// `I` and `A` leave the caret at the block's top-left corner, but only
    /// when the insertion was copied, as in Vim.
    pub(super) fn return_from_block_insert(&mut self, caret: usize) {
        if self.accepts_text_input() {
            return;
        }
        let caret = self.active_buffer().clamp_offset(caret, false);
        self.active_mut().replace_selection(Selection::point(caret));
    }

    /// Pastes a blockwise register as a rectangle at the primary caret.
    /// Returns false when the register is not blockwise.
    pub(super) fn paste_block(&mut self, register: &Register, before: bool, count: usize) -> bool {
        let Some(width) = register.block else {
            return false;
        };
        if register.linewise {
            return false;
        }
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return true;
        }
        self.decide_line_ending(register);
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        let caret = self.active().selection.primary().head.min(text.len_chars());
        let corner = match block::corner(text, caret, tab) {
            Ok(corner) => corner,
            Err(limit) => {
                self.action_failed(limit_message(limit));
                return true;
            }
        };
        let column = if before || corner.width == 0 {
            corner.column
        } else {
            corner.column + corner.width
        };
        let lines: Vec<&str> = register.text.split('\n').collect();
        if let Some(top) = self.put_block(&lines, width, corner.row, column, count, None) {
            let caret = self.block_top_left(top, column);
            self.active_mut().replace_selection(Selection::point(caret));
            self.active_mut()
                .mark_selection_semantics(SelectionSemantics::Runyte);
        }
        true
    }

    /// `p` over a block, as Vim puts over one: the block goes to the
    /// unnamed register and the register takes its place. A block register
    /// replaces it row by row, a one-line characterwise register replaces
    /// every row, a longer characterwise register is put as text at the
    /// block's top-left corner, and a linewise register below the block.
    pub(super) fn block_put(&mut self, count: usize) {
        let Some((_, projection)) = self.block_projection("putting over a block") else {
            return;
        };
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return;
        }
        let register = self.read_selected_register();
        if register.text.is_empty() || register.directory.is_some() {
            self.action_failed("the register has no text to put over a block");
            return;
        }
        self.decide_line_ending(&register);
        let deleted = self.block_register(&projection);
        let top = projection.rows[0].row;
        let left = projection.left;
        let caret = if register.linewise {
            self.put_lines_below_block(&register, &projection, count)
        } else if register.block.is_none() && register.text.contains('\n') {
            self.put_text_over_block(&register, &projection, count)
        } else {
            let replicated;
            let lines: Vec<&str> = if register.block.is_none() && !register.text.contains('\n') {
                replicated = register.text.as_str();
                vec![replicated; projection.rows.len()]
            } else {
                register.text.split('\n').collect()
            };
            let width = register.block.unwrap_or_else(|| {
                lines
                    .iter()
                    .map(|line| crate::grapheme::str_width(line))
                    .max()
                    .unwrap_or(0)
            });
            self.put_block(&lines, width, top, left, count, Some(&projection))
                .map(|top| self.block_top_left(top, left))
        };
        let Some(caret) = caret else {
            return;
        };
        self.write_selected_register(deleted);
        self.leave_block_to_normal(caret);
    }

    /// Deletes the block and puts a linewise register's lines, `count`
    /// times, below its last row. Returns the first put line's start.
    fn put_lines_below_block(
        &mut self,
        register: &Register,
        projection: &Projection,
        count: usize,
    ) -> Option<usize> {
        let count = count.max(1);
        let (len, breaks) = normalized_size(&register.text, register.literal_returns);
        let terminated = usize::from(register.text.ends_with('\n'));
        // Each repeat is a line ending and the body, its breaks converted to
        // line endings of at most two bytes.
        let repeat = (len - terminated) + (breaks - terminated) + 2;
        if repeat.saturating_mul(count) > MAX_PASTE_BYTES {
            self.action_failed("block paste exceeds its bound");
            return None;
        }
        let normalized = LineEnding::Lf.convert(&register.text, register.literal_returns);
        let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
        let last = projection.rows[projection.rows.len() - 1].row;
        let text = self.active_buffer().text();
        let newline = text.line_break();
        let end = row_end(text, last);
        let mut changes = Self::block_deletions(projection);
        let mut lines = String::new();
        for _ in 0..count {
            lines.push_str(newline);
            lines.push_str(&body.replace('\n', newline));
        }
        changes.push(Change::new(end, end, lines));
        let removed: usize = projection
            .rows
            .iter()
            .map(|row| row.range.to() - row.range.from())
            .sum();
        let added: usize = projection
            .rows
            .iter()
            .map(|row| row.before + row.after)
            .sum();
        self.visual_block = None;
        self.edit(Transaction::new(changes));
        Some(end + added - removed + newline.chars().count())
    }

    /// Deletes the block and puts a multi-line characterwise register,
    /// `count` times, where its top-left corner was.
    fn put_text_over_block(
        &mut self,
        register: &Register,
        projection: &Projection,
        count: usize,
    ) -> Option<usize> {
        let count = count.max(1);
        let top = &projection.rows[0];
        let text = self.active_buffer().text();
        let newline = text.line_break();
        // Counted after line endings are converted, which can lengthen it.
        let (len, breaks) = normalized_size(&register.text, register.literal_returns);
        let size = len + breaks * (newline.len() - 1);
        if size.saturating_mul(count) > MAX_PASTE_BYTES {
            self.action_failed("block paste exceeds its bound");
            return None;
        }
        let inserted = text
            .line_ending()
            .unwrap_or(LineEnding::Lf)
            .convert(&register.text, register.literal_returns)
            .repeat(count);
        let mut changes = Self::block_deletions(projection);
        let caret = if top.range.is_empty() {
            let insertion =
                match block::insertion(text, top.row, projection.left, self.block_tab_width()) {
                    Ok(insertion) => insertion,
                    Err(limit) => {
                        self.action_failed(limit_message(limit));
                        return None;
                    }
                };
            // A row ending before the block takes the text at its end, as
            // Vim puts it, without padding up to the block.
            if insertion.from == row_end(text, top.row) {
                changes.push(Change::new(insertion.from, insertion.from, inserted));
                insertion.from
            } else {
                changes.push(Change::new(
                    insertion.from,
                    insertion.to,
                    insertion.text(&inserted),
                ));
                insertion.from + insertion.before
            }
        } else {
            // The top row's block becomes its kept cells around the text.
            let first = changes.remove(0);
            let mut replacement = " ".repeat(top.before);
            replacement.push_str(&inserted);
            replacement.extend(std::iter::repeat_n(' ', top.after));
            changes.insert(0, Change::new(first.from, first.to, replacement));
            top.range.from() + top.before
        };
        self.visual_block = None;
        self.edit(Transaction::new(changes));
        Some(caret)
    }

    fn block_deletions(projection: &Projection) -> Vec<Change> {
        projection
            .rows
            .iter()
            .filter(|row| !row.range.is_empty())
            .map(|row| {
                Change::new(
                    row.range.from(),
                    row.range.to(),
                    " ".repeat(row.before + row.after),
                )
            })
            .collect()
    }

    /// Puts `lines` as a rectangle with its left edge at `column`, from row
    /// `top` down, appending rows past the end. With `replacing`, each of the
    /// projection's rows first gives up its block, in the same transaction.
    /// Returns the top row when the text changed.
    fn put_block(
        &mut self,
        lines: &[&str],
        width: usize,
        top: usize,
        column: usize,
        count: usize,
        replacing: Option<&Projection>,
    ) -> Option<usize> {
        let count = count.max(1);
        let rows = lines.len().max(replacing.map_or(0, |p| p.rows.len()));
        let estimate = lines
            .iter()
            .map(|line| (line.len() + width + column + 1).saturating_mul(count))
            .fold(0usize, usize::saturating_add);
        if lines.len() > block::MAX_ROWS || estimate > MAX_PASTE_BYTES {
            self.action_failed("block paste exceeds its bound");
            return None;
        }
        let tab = self.block_tab_width();
        let text = self.active_buffer().text();
        // A replaced block may end on a last row that an edit emptied.
        let replaced = replacing.and_then(|projection| projection.rows.last());
        let last = block::last_row(text)
            .max(top)
            .max(replaced.map_or(0, |row| row.row));
        let newline = text.line_break();
        let mut changes = Vec::new();
        let mut appended = String::new();
        for index in 0..rows {
            let row = top + index;
            let line = lines.get(index).copied().unwrap_or("");
            let line_width = crate::grapheme::str_width(line);
            let pad = width.saturating_sub(line_width);
            let mut fragment = String::new();
            for repetition in 0..count {
                fragment.push_str(line);
                if repetition + 1 < count {
                    fragment.extend(std::iter::repeat_n(' ', pad));
                }
            }
            // A row of the replaced block: its range becomes the fragment,
            // between the cells kept of glyphs straddling the block's edges.
            if let Some(block_row) = replacing
                .and_then(|projection| projection.rows.get(index))
                .filter(|block_row| !block_row.range.is_empty())
            {
                let mut replacement = " ".repeat(block_row.before);
                // Rows below a shorter register only give up their block.
                if index < lines.len() {
                    replacement.push_str(&fragment);
                    if block_row.range.to() < row_end(text, row) || block_row.after > 0 {
                        replacement.extend(std::iter::repeat_n(' ', pad));
                    }
                }
                replacement.extend(std::iter::repeat_n(' ', block_row.after));
                changes.push(Change::new(
                    block_row.range.from(),
                    block_row.range.to(),
                    replacement,
                ));
                continue;
            }
            if row > last {
                if index < lines.len() {
                    appended.push_str(newline);
                    appended.extend(std::iter::repeat_n(' ', column));
                    appended.push_str(&fragment);
                }
                continue;
            }
            let insertion = match block::insertion(text, row, column, tab) {
                Ok(insertion) => insertion,
                Err(limit) => {
                    self.action_failed(limit_message(limit));
                    return None;
                }
            };
            // Text after the paste keeps the block's width aligned.
            if insertion.to < row_end(text, row) || insertion.after > 0 {
                fragment.extend(std::iter::repeat_n(' ', pad));
            } else if line.is_empty() {
                continue;
            }
            changes.push(Change::new(
                insertion.from,
                insertion.to,
                insertion.text(&fragment),
            ));
        }
        if !appended.is_empty() {
            let end = row_end(text, last);
            changes.push(Change::new(end, end, appended));
        }
        self.visual_block = None;
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
        Some(top)
    }
}

impl BlockState {
    fn anchor_row(&self) -> usize {
        self.rectangle.anchor.row
    }

    fn head_row(&self) -> usize {
        self.rectangle.head.row
    }

    fn last_row(&self) -> usize {
        self.anchor_row().max(self.head_row())
    }
}
