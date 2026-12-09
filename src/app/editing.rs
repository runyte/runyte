// SPDX-License-Identifier: MPL-2.0

//! Selection-first movement, transactional edits, registers, and syntax actions.

use std::borrow::Cow;

use crate::command::EditorCommand;
use crate::selection::SelectionExtent;
use crate::text::LineEnding;
use crate::word_class::{self, WordClass};

// Application-module dependencies:
use crate::buffer::EditStart;

use super::{
    App, Assoc, BTreeMap, Buffer, Change, DelimiterPair, DirectoryRegister, HashMap, HashSet,
    HistoryReset, Jump, JumpLabels, KeyCode, KeyStroke, LanguageId, ListAction, ListPicker, Mode,
    Modifiers, Motion, Offset, OperandRows, Outline, Pane, PickerItem, Position, Press, Range,
    Regex, Register, Result, SearchSelectionPresentation, Selection, SelectionSemantics,
    ShrinkResult, SyntaxError, SyntaxObject, SyntaxObjectPart, SyntaxSelectionRange,
    SyntaxSelectionTransform, TerminalId, TextObjectPart, Transaction, TransferMode, VerticalGoal,
    VerticalGoals, WordMotionEnd, WordTarget, buffer_language, column_at_visual_column,
    fold_degradation_suffix, insert_word_back, insert_word_forward, is_single_cell,
    merged_line_spans, move_offset, move_offset_projected, navigate_text_object, next_visible_row,
    outline_item_detail, outline_status, previous_visible_row, project_visible_rows,
    select_delimiter, select_text_object, select_word_motion, syntax_object_label,
    syntax_object_part_label, text_object, trailing_whitespace_changes, transform_selection,
    visual_column, without_trailing_line_terminator, word_end, word_end_forward, word_forward_kind,
    word_or_empty_row_forward,
};

/// Which edit a register paste makes at each range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Paste {
    /// Before every range; never replaces.
    Before,
    /// After every range, a range that holds text included; never replaces.
    After,
    /// Over every range, a bare caret's character included.
    Replace,
    /// Over a range that holds text, otherwise after the caret. `p`.
    AfterOrReplace,
    /// Over a range that holds text, otherwise before the caret. `P`.
    BeforeOrReplace,
}

impl Paste {
    /// Whether text that replaces nothing goes before rather than after.
    fn before(self) -> bool {
        matches!(self, Self::Before | Self::BeforeOrReplace)
    }
}

#[derive(Clone, Copy)]
enum ListKind<'a> {
    Bullet(char),
    Decimal(&'a str),
    Letter(char),
    Roman(&'a str),
}

struct ListItem<'a> {
    indent: &'a str,
    marker: &'a str,
    separator: &'a str,
    task_separator: Option<&'a str>,
    kind: ListKind<'a>,
    content_start: usize,
}

pub(super) struct ListAlignment {
    pub buffer: usize,
    pub pane: usize,
    pub revision: u64,
    pub head: Offset,
    pub indent_start: Offset,
}

impl ListItem<'_> {
    fn hanging_indent(&self, include_task: bool) -> String {
        format!(
            "{}{}{}{}",
            self.indent,
            " ".repeat(self.marker.chars().count()),
            self.separator,
            if include_task {
                self.task_separator
                    .map_or(String::new(), |separator| format!("   {separator}"))
            } else {
                String::new()
            }
        )
    }
}

fn canonical_roman(marker: &str) -> bool {
    fn take_prefix(input: &mut &str, prefixes: &[&str]) {
        if let Some(prefix) = prefixes.iter().find(|prefix| input.starts_with(**prefix)) {
            *input = &input[prefix.len()..];
        }
    }
    if marker.is_empty()
        || !marker
            .chars()
            .all(|character| matches!(character, 'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M'))
    {
        return false;
    }
    let mut rest = marker;
    take_prefix(&mut rest, &["MMM", "MM", "M"]);
    take_prefix(
        &mut rest,
        &["CM", "CD", "DCCC", "DCC", "DC", "D", "CCC", "CC", "C"],
    );
    take_prefix(
        &mut rest,
        &["XC", "XL", "LXXX", "LXX", "LX", "L", "XXX", "XX", "X"],
    );
    take_prefix(
        &mut rest,
        &["IX", "IV", "VIII", "VII", "VI", "V", "III", "II", "I"],
    );
    rest.is_empty()
}

/// The kind of the list marker `body` starts with, and the marker's length.
fn list_marker(body: &str) -> Option<(ListKind<'_>, usize)> {
    match body.chars().next()? {
        bullet @ ('-' | '*' | '+') => Some((ListKind::Bullet(bullet), 1)),
        _ => {
            let period = body.find('.')?;
            let token = &body[..period];
            let kind = if !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit()) {
                ListKind::Decimal(token)
            } else if token.len() == 1 && token.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                ListKind::Letter(token.chars().next()?)
            } else if token.len() > 1 && canonical_roman(token) {
                ListKind::Roman(token)
            } else {
                return None;
            };
            Some((kind, period + 1))
        }
    }
}

fn parse_list_item(line: &str) -> Option<ListItem<'_>> {
    let indent_end = line.find(|character: char| !matches!(character, ' ' | '\t'))?;
    let body = &line[indent_end..];
    let (kind, marker_end) = list_marker(body)?;
    let after_marker = &body[marker_end..];
    let separator_end = after_marker
        .find(|character: char| !matches!(character, ' ' | '\t'))
        .unwrap_or(after_marker.len());
    if separator_end == 0 {
        return None;
    }
    let separator = &after_marker[..separator_end];
    let after_separator = &after_marker[separator_end..];
    let task_separator = if matches!(kind, ListKind::Bullet('-'))
        && (after_separator.starts_with("[ ]")
            || after_separator.starts_with("[x]")
            || after_separator.starts_with("[X]"))
    {
        let after_task = &after_separator[3..];
        let end = after_task
            .find(|character: char| !matches!(character, ' ' | '\t'))
            .unwrap_or(after_task.len());
        (end > 0).then_some(&after_task[..end])
    } else {
        None
    };
    let content_start = indent_end
        + marker_end
        + separator_end
        + task_separator.map_or(0, |separator| 3 + separator.len());
    Some(ListItem {
        indent: &line[..indent_end],
        marker: &body[..marker_end],
        separator,
        task_separator,
        kind,
        content_start,
    })
}

/// Finds the content column of the list immediately above a new line. Only
/// contiguous, indented continuation rows connect that line to its marker.
/// Bound both the lookback and each row read so Tab stays cheap in large notes.
fn preceding_list_column(buffer: &Buffer, row: usize, width: usize) -> Option<usize> {
    let mut continuation_column = usize::MAX;
    for previous in (row.saturating_sub(256)..row).rev() {
        if buffer.line_len(previous) > 4096 {
            return None;
        }
        let line = buffer.line_string(previous);
        let body = line.trim_start_matches([' ', '\t']);
        if body.is_empty() || body.starts_with("```") || body.starts_with("~~~") {
            return None;
        }
        if let Some(item) = parse_list_item(&line) {
            let indent = item.hanging_indent(true);
            let column = visual_column(&indent, indent.len(), width);
            let marker_column = visual_column(item.indent, item.indent.len(), width);
            if marker_column >= continuation_column {
                // The rows below have returned to a parent item. Walk past
                // this nested item to find that parent's marker.
                continue;
            }
            return (item.content_start < line.len() && column <= continuation_column)
                .then_some(column);
        }
        let leading = line.len() - body.len();
        if leading == 0 {
            return None;
        }
        continuation_column = continuation_column.min(visual_column(&line, leading, width));
    }
    None
}

fn roman_value(marker: &str) -> usize {
    let value = |character| match character {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        'L' => 50,
        'C' => 100,
        'D' => 500,
        'M' => 1000,
        _ => 0,
    };
    let mut total = 0;
    let mut previous = 0;
    for character in marker.chars().rev() {
        let current = value(character);
        if current < previous {
            total -= current;
        } else {
            total += current;
        }
        previous = current;
    }
    total
}

fn roman_style_before(buffer: &Buffer, row: usize, indent: &str) -> bool {
    for previous_row in (0..row).rev() {
        let line = buffer.line_string(previous_row);
        if line.trim().is_empty() {
            break;
        }
        if let Some(item) = parse_list_item(&line) {
            if item.indent == indent {
                match item.kind {
                    ListKind::Roman(_) => return true,
                    ListKind::Letter('I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M') => continue,
                    ListKind::Bullet(_) | ListKind::Decimal(_) | ListKind::Letter(_) => {
                        return false;
                    }
                }
            }
            if item.indent.starts_with(indent) && item.indent.len() > indent.len() {
                continue;
            }
            break;
        }
        let body = line.trim_start_matches([' ', '\t']);
        let leading = &line[..line.len() - body.len()];
        if leading == indent {
            if let Some(marker) = body.strip_suffix('.') {
                if marker.len() == 1
                    && marker.chars().next().is_some_and(|character| {
                        matches!(character, 'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M')
                    })
                {
                    continue;
                }
                return marker.len() > 1 && canonical_roman(marker);
            }
            break;
        }
        if !leading.starts_with(indent) || leading.len() <= indent.len() {
            break;
        }
    }
    false
}

fn next_roman(value: usize) -> Option<String> {
    if value > 3999 {
        return None;
    }
    let mut remaining = value;
    let mut output = String::new();
    for (number, symbol) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while remaining >= number {
            output.push_str(symbol);
            remaining -= number;
        }
    }
    Some(output)
}

fn next_decimal(marker: &str) -> String {
    let mut digits = marker.as_bytes().to_vec();
    for digit in digits.iter_mut().rev() {
        if *digit < b'9' {
            *digit += 1;
            return String::from_utf8(digits).expect("decimal marker is ASCII");
        }
        *digit = b'0';
    }
    digits.insert(0, b'1');
    String::from_utf8(digits).expect("decimal marker is ASCII")
}

/// The marker after `marker` in its list: `-` after `-`, `10.` after `9.`.
fn following_marker(marker: &str, roman_style: bool) -> Option<String> {
    let (kind, _) = list_marker(marker)?;
    Some(match kind {
        ListKind::Bullet(character) => character.to_string(),
        ListKind::Decimal(number) => format!("{}.", next_decimal(number)),
        ListKind::Roman(roman) => format!("{}.", next_roman(roman_value(roman) + 1)?),
        ListKind::Letter(character) => {
            if roman_style && matches!(character, 'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M') {
                format!("{}.", next_roman(roman_value(&character.to_string()) + 1)?)
            } else {
                let next = match character {
                    'a'..='y' | 'A'..='Y' => char::from_u32(character as u32 + 1)?,
                    _ => return None,
                };
                format!("{next}.")
            }
        }
    })
}

/// The start of the item after `item`, whose own marker is `marker`: the
/// item's marker as written, or the one renumbering is giving it.
fn next_list_prefix(item: &ListItem<'_>, marker: &str, roman_style: bool) -> Option<String> {
    let marker = following_marker(marker, roman_style)?;
    let task = item
        .task_separator
        .map_or(String::new(), |separator| format!("[ ]{separator}"));
    Some(format!("{}{marker}{}{task}", item.indent, item.separator))
}

/// Markers that the items of ordered lists will carry once every caret's
/// inserted or removed item is in place, keyed by pre-edit row.
///
/// An item is renumbered only while it continues the sequence it already had,
/// so a list numbered `1.` throughout, or one with a deliberate gap, keeps its
/// numbers from that point on. Carets are visited top to bottom. A run that
/// reaches the row of a later caret gives that item its new marker and stops
/// there, and the later caret carries the run on from its own item, so several
/// carets in one list shift everything after them without any row being
/// walked twice.
struct Renumbering {
    markers: BTreeMap<usize, String>,
    /// Rows whose caret inserts an item after them or removes their marker.
    anchors: HashSet<usize>,
    /// Anchors a Roman run handed over to. Whether a single `V.` or `X.` is a
    /// numeral is otherwise read from the siblings above it, and that reading
    /// stops at a blank line that the run itself passes over.
    roman_anchors: HashSet<usize>,
    /// The spans the transaction's other changes replace, by each row they
    /// touch. A run stops at a marker one of them overlaps rather than
    /// rewrite text that change is editing.
    edits: HashMap<usize, Vec<(Offset, Offset)>>,
}

impl Renumbering {
    /// Starts renumbering around the carets on `anchors`, alongside `changes`,
    /// or `None` when a caret spans rows or shares its row with another, so
    /// that which items it adds or removes is not a question of one row.
    fn new(
        buffer: &Buffer,
        ranges: &[Range],
        anchors: HashSet<usize>,
        changes: &[Change],
    ) -> Option<Self> {
        let mut rows = HashSet::new();
        for range in ranges {
            let row = buffer.offset_to_row(range.from());
            if buffer.offset_to_row(range.to()) != row || !rows.insert(row) {
                return None;
            }
        }
        let mut edits: HashMap<usize, Vec<(Offset, Offset)>> = HashMap::new();
        for change in changes {
            let span = (change.from, change.to);
            let first = buffer.offset_to_row(change.from);
            let last = buffer.offset_to_row(change.to);
            edits.entry(first).or_default().push(span);
            if last != first {
                edits.entry(last).or_default().push(span);
            }
        }
        Some(Self {
            markers: BTreeMap::new(),
            anchors,
            roman_anchors: HashSet::new(),
            edits,
        })
    }

    fn marker<'a>(&'a self, row: usize, item: &'a ListItem<'_>) -> &'a str {
        self.markers.get(&row).map_or(item.marker, String::as_str)
    }

    /// Whether `item` on `row` counts Roman numerals, so that `V.` follows `IV.`.
    fn roman_style(&self, buffer: &Buffer, row: usize, item: &ListItem<'_>) -> bool {
        self.roman_anchors.contains(&row)
            || matches!(item.kind, ListKind::Roman(_))
            || roman_style_before(buffer, row, item.indent)
    }

    /// Renumbers the siblings after the item on `row`, which gains a new item
    /// after it when `inserting` and otherwise loses its own marker.
    fn follow(
        &mut self,
        buffer: &Buffer,
        row: usize,
        item: &ListItem<'_>,
        roman_style: bool,
        inserting: bool,
    ) {
        let marker = self.marker(row, item).to_owned();
        // A run from above stops here, so the next sibling is still in
        // sequence when it follows this item's marker as written.
        let Some(old) = following_marker(item.marker, roman_style) else {
            return;
        };
        let new = if inserting {
            following_marker(&marker, roman_style)
                .and_then(|inserted| following_marker(&inserted, roman_style))
        } else {
            Some(marker)
        };
        if let Some(new) = new {
            self.shift(buffer, row, item.indent, roman_style, old, new);
        }
    }

    /// Gives the first sibling after `row` marked `old` the marker `new`, and
    /// each later sibling still in sequence the marker after the previous one.
    ///
    /// Nested items, continuation lines, and blank lines between siblings
    /// belong to the list and are passed over; anything indented no deeper
    /// than the siblings ends it.
    fn shift(
        &mut self,
        buffer: &Buffer,
        row: usize,
        indent: &str,
        roman_style: bool,
        mut old: String,
        mut new: String,
    ) {
        // A bullet follows itself, so there is nothing to renumber.
        if old == new {
            return;
        }
        for next_row in row + 1..buffer.len_lines() {
            let line = buffer.line_string(next_row);
            let body = line.trim_start_matches([' ', '\t']);
            if body.is_empty() {
                continue;
            }
            if let Some(item) = parse_list_item(&line)
                && item.indent == indent
            {
                let anchor = self.anchors.contains(&next_row);
                let start = buffer.line_to_offset(next_row) + item.indent.chars().count();
                // Markers are ASCII, so their byte length is their width.
                let end = start + item.marker.len();
                if self.marker(next_row, &item) != old
                    || !anchor && self.overlaps_edit(buffer, next_row, start, end)
                {
                    break;
                }
                if anchor && roman_style {
                    self.roman_anchors.insert(next_row);
                }
                let following =
                    following_marker(&old, roman_style).zip(following_marker(&new, roman_style));
                let Some((next_old, next_new)) = following.filter(|_| !anchor) else {
                    self.markers.insert(next_row, new);
                    break;
                };
                self.markers
                    .insert(next_row, std::mem::replace(&mut new, next_new));
                old = next_old;
                continue;
            }
            let leading = &line[..line.len() - body.len()];
            if !leading.starts_with(indent) || leading.len() <= indent.len() {
                break;
            }
        }
    }

    /// Whether another change replaces text inside `[from, to)` on `row`,
    /// inserts strictly within it, or removes the line break before `row`,
    /// joining the marker onto the line above as ordinary text.
    fn overlaps_edit(&self, buffer: &Buffer, row: usize, from: Offset, to: Offset) -> bool {
        let row_start = buffer.line_to_offset(row);
        self.edits.get(&row).is_some_and(|spans| {
            spans.iter().any(|&(start, end)| {
                (start < to && end > from) || (start < row_start && end >= row_start)
            })
        })
    }

    /// The marker rewrites, leaving out the rows in `unmarked`, whose markers
    /// another change in the same transaction removes.
    fn changes(self, buffer: &Buffer, unmarked: &HashSet<usize>) -> Vec<Change> {
        self.markers
            .into_iter()
            .filter(|(row, _)| !unmarked.contains(row))
            .filter_map(|(row, marker)| {
                let line = buffer.line_string(row);
                let item = parse_list_item(&line)?;
                let start = buffer.line_to_offset(row) + item.indent.chars().count();
                (item.marker != marker)
                    .then(|| Change::new(start, start + item.marker.len(), marker))
            })
            .collect()
    }
}

impl App {
    pub(super) fn active_mut(&mut self) -> &mut Pane {
        self.panes.get_mut(&self.active_pane).unwrap()
    }

    /// Records the active pane's position before a non-local move.
    ///
    /// Called by the handful of operations that take the caret somewhere it
    /// could not have walked to: opening a buffer, following a language-server
    /// result, starting a search, and jumping to a file boundary.
    pub(super) fn push_jump(&mut self) {
        let pane_id = self.active_pane;
        let pane = &self.panes[&pane_id];
        let jump = Jump::new(
            pane.buffer,
            pane.selection.clone(),
            pane.selection_semantics(),
        )
        .with_terminal(pane.terminal.map(TerminalId::get));
        self.panes.get_mut(&pane_id).unwrap().jumps.push(jump);
    }

    pub(super) fn jump(&mut self, backward: bool) {
        self.jump_in(backward, false)
    }

    /// Steps through jump history, optionally only between buffers.
    ///
    /// `across_buffers` exists because the two traversals answer different
    /// questions: one retraces reading, the other retraces which file was open.
    /// They share one history, so a file-level step lands on a real recorded
    /// position rather than the top of the file.
    pub(super) fn jump_in(&mut self, backward: bool, across_buffers: bool) {
        let pane_id = self.active_pane;
        let here = {
            let pane = &self.panes[&pane_id];
            Jump::new(
                pane.buffer,
                pane.selection.clone(),
                pane.selection_semantics(),
            )
            .with_terminal(pane.terminal.map(TerminalId::get))
        };
        let pane = self.panes.get_mut(&pane_id).unwrap();
        let target = match (backward, across_buffers) {
            (true, false) => pane.jumps.backward(here),
            (true, true) => pane.jumps.backward_across_buffers(here),
            (false, false) => pane.jumps.forward(),
            (false, true) => pane.jumps.forward_across_buffers(&here),
        };
        let Some(target) = target else {
            self.status(match (backward, across_buffers) {
                (true, false) => "no earlier position",
                (true, true) => "no earlier buffer",
                (false, false) => "no later position",
                (false, true) => "no later buffer",
            });
            return;
        };
        let terminal = target
            .terminal
            .map(TerminalId::from_raw)
            .filter(|id| self.terminals.get(*id).is_some());
        if terminal.is_none() {
            self.refresh_background_buffer(target.buffer);
        }
        // Remembered selections are mapped through every transaction, but a
        // buffer can also be replaced wholesale, so clamp before trusting them.
        let Some(buffer) = self.buffers.get(target.buffer) else {
            self.action_failed("that position's buffer is gone");
            return;
        };
        let selection = target.selection.transform_coordinates(|range| {
            Range::new(
                buffer.clamp_offset(range.anchor, false),
                buffer.clamp_offset(range.head, false),
            )
        });
        {
            let pane = self.panes.get_mut(&pane_id).unwrap();
            pane.retarget(target.buffer);
            pane.replace_selection(selection);
            pane.mark_selection_semantics(target.semantics);
            pane.preserve_scroll = false;
        }
        if let Some(id) = terminal {
            self.move_terminal_to_pane(id, pane_id);
        } else {
            self.refresh_markdown_page(target.buffer);
        }
        self.set_editing_role(Mode::Normal);
        if terminal.is_none() {
            self.keep_carets_on_text_rows(self.active().buffer, &[pane_id]);
        }
        self.status(if backward {
            "jumped back"
        } else {
            "jumped forward"
        });
    }

    pub(super) fn motion_extends(&self) -> bool {
        self.step_extend
            .unwrap_or(self.motion_policy() == crate::keymap::mode_graph::Motions::Extend)
    }

    /// The operand of `cw`/`cW`, independently evaluated for each caret.
    pub(super) fn select_words_for_change(&mut self, long: bool, count: usize) {
        self.counted_insert = None;
        let buffer = self.active_buffer();
        let selection = self
            .active()
            .selection
            .transform(|range| super::movement::words_for_change(buffer, range.head, long, count));
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::HalfOpen);
        pane.preserve_scroll = false;
        self.reveal_active_selection_from_folds();
        // Changing an empty row is still a successful operand: enter Insert.
        self.grammar.note_binding_effect();
    }

    /// The operand of an operator's `w`/`W` other than `cw`/`cW`, evaluated
    /// independently for each caret. The selection is linewise only when
    /// every caret's operand is; otherwise a linewise operand keeps its whole
    /// rows as characters.
    pub(super) fn select_words_for_operator(&mut self, long: bool, count: usize, delete: bool) {
        self.counted_insert = None;
        let buffer = self.active_buffer();
        let mut linewise = true;
        let selection = self.active().selection.transform(|range| {
            let operand =
                super::movement::words_for_operator(buffer, range.head, long, count, delete);
            linewise &= operand.linewise;
            operand.range
        });
        // An empty operand (an empty last row) leaves the operator without
        // running it, as Vim does nothing there.
        if selection.ranges().iter().all(Range::is_empty) {
            return;
        }
        let extent = if linewise {
            SelectionExtent::Linewise
        } else {
            SelectionExtent::Characterwise
        };
        let pane = self.active_mut();
        pane.replace_selection(selection.with_extent(extent));
        pane.mark_selection_semantics(SelectionSemantics::HalfOpen);
        pane.preserve_scroll = false;
        self.reveal_active_selection_from_folds();
        self.grammar.note_binding_effect();
    }

    pub(super) fn motion(&mut self, motion: Motion) {
        self.counted_insert = None;
        self.motion_with_extension(motion, self.motion_extends());
    }

    /// Moves to the end of the row, or with a count to the end of the row
    /// that many rows down, this one included. Vertical motions after it stay
    /// at row ends.
    pub(super) fn move_line_end_down(&mut self, count: usize) {
        if count <= 1 {
            self.motion(Motion::LineEnd);
        } else if !self.move_rows_down(count, |buffer, row| buffer.row_end_offset(row, false)) {
            return;
        }
        self.keep_row_ends();
    }

    /// Vim's `_`: as `move_line_end_down`, to the row's first non-blank.
    pub(super) fn move_first_non_blank_down(&mut self, count: usize) {
        if count <= 1 {
            self.motion(Motion::FirstNonBlank);
        } else {
            self.move_rows_down(count, super::movement::first_non_blank);
        }
    }

    /// Moves to the place `at` names in the row a count of rows down, this one
    /// included. A caret on the last row cannot go down: it stays, or is
    /// dropped when the motion would extend it. When no caret can go down, the
    /// motion fails, as in Vim.
    fn move_rows_down(&mut self, count: usize, at: impl Fn(&Buffer, usize) -> Offset) -> bool {
        self.counted_insert = None;
        let extend = self.motion_extends();
        let buffer = self.active_buffer();
        let folds = self.resolved_folds(self.active_pane);
        let last_caret_row = self
            .last_caret_row(buffer)
            .max(self.block_motion_last_row().unwrap_or(0));
        let selection = &self.active().selection;
        let mut ranges = Vec::with_capacity(selection.ranges().len());
        let mut primary = 0;
        let mut moved = false;
        for (index, range) in selection.ranges().iter().enumerate() {
            let last = last_caret_row.max(buffer.offset_to_row(range.to()));
            let row = buffer.offset_to_row(range.head);
            if next_visible_row(&folds, row, last) != row {
                let mut target = row;
                for _ in 1..count {
                    let next = next_visible_row(&folds, target, last);
                    if next == target {
                        break;
                    }
                    target = next;
                }
                let head = at(buffer, target);
                ranges.push(if extend {
                    range.extend_to(head)
                } else {
                    Range::point(head)
                });
                moved = true;
            } else if !extend || !range.is_empty() {
                ranges.push(*range);
            }
            if index <= selection.primary_index() {
                primary = ranges.len().saturating_sub(1);
            }
        }
        if !moved {
            self.fail_without_row(false);
            return false;
        }
        let pane = self.active_mut();
        pane.preserve_scroll = false;
        pane.replace_selection(Selection::new(ranges, primary));
        self.reveal_active_selection_from_folds();
        true
    }

    /// Vim's rule for a characterwise delete over several rows: when it starts
    /// in its first row's indentation and leaves only blanks on its last, it
    /// deletes those rows whole. Any other selection stays as it is.
    pub(super) fn select_lines_for_delete(&mut self) {
        let buffer = self.active_buffer();
        let blank = |offset: Offset| matches!(buffer.char_at(offset), Some(' ' | '\t'));
        let rows: Option<Vec<Range>> = self
            .operative_spans()
            .into_iter()
            .map(|(from, to)| {
                let (first, last) = (buffer.offset_to_row(from), buffer.offset_to_row(to));
                let start = buffer.line_to_offset(first);
                let end = buffer.row_end_offset(last, true);
                (last > first && (start..from).all(blank) && (to..end).all(blank))
                    .then(|| Range::new(start, buffer.row_end_offset(last, false)))
            })
            .collect();
        let Some(rows) = rows else {
            return;
        };
        let primary = self.active().selection.primary_index();
        let pane = self.active_mut();
        pane.replace_selection(
            Selection::new(rows, primary).with_extent(SelectionExtent::Linewise),
        );
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
    }

    /// Whether a word or find motion should select what it crosses rather
    /// than move a caret. Only Normal mode changes: Select mode already
    /// extends, and a terminal's review selection has motions of its own.
    pub(super) fn selecting_motions_apply(&self, command: EditorCommand) -> bool {
        command
            .descriptor()
            .supports_crossed_selection_in(self.key_binding_scope())
            && self.step_extend.is_none()
            && self.motion_policy() == crate::keymap::mode_graph::Motions::Select
            && self.active_terminal().is_none()
    }

    /// Runs a word motion, selecting the word it crosses when
    /// `editor.selecting_motions` is on.
    ///
    /// Select mode extends to where that selection's head lands rather than
    /// to the offset a caret would move to, whatever the setting, as Helix's
    /// extending word motions do. A caret's `w` stops on the next word's first
    /// character, and an inclusive range extended there would take it too.
    /// The walk reads inclusive ranges, so a half-open one, such as a syntax
    /// expansion leaves, is converted first and the result is inclusive.
    pub(super) fn word_motion(&mut self, motion: Motion, command: EditorCommand) {
        if self.step_exclusive && self.motion_extends() {
            self.exclusive_word_motion(motion);
            return;
        }
        let (target, long) = match motion {
            Motion::WordForward => (WordTarget::NextStart, false),
            Motion::WordEnd => (WordTarget::NextEnd, false),
            Motion::WordBack => (WordTarget::PreviousStart, false),
            Motion::LongWordForward => (WordTarget::NextStart, true),
            Motion::LongWordEnd => (WordTarget::NextEnd, true),
            Motion::LongWordBack => (WordTarget::PreviousStart, true),
            _ => unreachable!("only word motions select words"),
        };
        let extend = self.motion_extends() && self.active_terminal().is_none();
        if !extend && !self.selecting_motions_apply(command) {
            self.motion(motion);
            return;
        }
        let mut selection = self.active().selection.clone();
        if extend && self.active().selection_semantics() != SelectionSemantics::Runyte {
            selection = self.half_open_to_inclusive(selection);
        }
        let buffer = self.active_buffer();
        let selection = selection.transform(|range| {
            let crossed = select_word_motion(buffer, range, target, long);
            if extend {
                range.extend_to(crossed.head)
            } else {
                crossed
            }
        });
        let pane = self.active_mut();
        pane.preserve_scroll = false;
        pane.replace_selection(selection);
        if extend {
            pane.mark_selection_semantics(SelectionSemantics::Runyte);
        }
        self.reveal_active_selection_from_folds();
    }

    /// Runs one of Vim's forward word motions, which stop on a word start or
    /// an empty row, or on a word end. It moves a caret or extends a selection
    /// to the same offset in every mode; only an exclusive step changes where
    /// a motion that runs out of words ends.
    ///
    /// In a submode with a hook, such as an operator's, `e` and `E` select
    /// each caret's operand instead, so one that cannot move still takes the
    /// character under the caret, as Vim's inclusive motion does.
    pub(super) fn vim_forward_word_motion(&mut self, motion: Motion) {
        let word_end = match motion {
            Motion::WordEndForward => Some(false),
            Motion::LongWordEndForward => Some(true),
            _ => None,
        };
        if self.step_exclusive && self.motion_extends() {
            self.exclusive_word_motion(motion);
        } else if let Some(long) = word_end.filter(|_| {
            self.motion_extends()
                && self.grammar.has_pending_hook()
                && self.active_terminal().is_none()
        }) {
            self.select_word_end_for_operator(long);
        } else {
            self.motion(motion);
        }
    }

    /// The operand of an operator's `e`/`E`, evaluated independently for
    /// each caret. An empty operand (an empty last row) takes nothing; when
    /// every caret's operand is empty the operator does not run, as Vim
    /// deletes nothing there.
    fn select_word_end_for_operator(&mut self, long: bool) {
        self.counted_insert = None;
        let mut selection = self.active().selection.clone();
        // A count runs the motion again from the end the last step reached.
        if self.active().selection_semantics().is_half_open() {
            selection = self.half_open_to_inclusive(selection);
        }
        let buffer = self.active_buffer();
        let selection = selection
            .transform(|range| super::movement::word_end_for_operator(buffer, range, long));
        if selection.ranges().iter().all(Range::is_empty) {
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::HalfOpen);
        pane.preserve_scroll = false;
        self.reveal_active_selection_from_folds();
        self.grammar.note_binding_effect();
    }

    /// An exclusive extend by a word motion, as an exclusive operator step
    /// configures. A forward motion that runs out of words ends just past the
    /// last character rather than on it, so the operand still takes it.
    fn exclusive_word_motion(&mut self, motion: Motion) {
        let scan: fn(&Buffer, Offset, bool, WordMotionEnd) -> Offset = match motion {
            Motion::WordForward | Motion::LongWordForward => word_forward_kind,
            Motion::WordEnd | Motion::LongWordEnd => word_end,
            Motion::WordOrEmptyRowForward | Motion::LongWordOrEmptyRowForward => {
                word_or_empty_row_forward
            }
            Motion::WordEndForward | Motion::LongWordEndForward => word_end_forward,
            _ => {
                self.motion(motion);
                return;
            }
        };
        let long = matches!(
            motion,
            Motion::LongWordForward
                | Motion::LongWordEnd
                | Motion::LongWordOrEmptyRowForward
                | Motion::LongWordEndForward
        );
        self.counted_insert = None;
        let buffer = self.active_buffer();
        let selection = self.active().selection.transform(|range| {
            let head = scan(buffer, range.head, long, WordMotionEnd::Exclusive);
            // The scans read code points; the head rests on a character,
            // as `move_offset` leaves it.
            range.extend_to(buffer.grapheme_floor(head))
        });
        let pane = self.active_mut();
        pane.preserve_scroll = false;
        pane.replace_selection(selection);
        self.reveal_active_selection_from_folds();
    }

    pub(super) fn motion_with_extension(&mut self, motion: Motion, extend: bool) {
        let pane_id = self.active_pane;
        self.panes.get_mut(&pane_id).unwrap().preserve_scroll = false;
        let buffer_id = self.panes[&pane_id].buffer;
        let viewport_height = self.viewport_height();
        let scroll_row = self.panes[&pane_id].scroll_row;
        let scroll_wrap = self.panes[&pane_id].scroll_wrap;
        let wrap_width = self.panes[&pane_id].wrap_width.max(1);
        let soft_wrap = self.pane_soft_wrap(pane_id);
        let tab_width = self.active_indentation().tab_width;
        let buffer = &self.buffers[buffer_id];
        let folds = self.resolved_folds(pane_id);
        let diff = self.diff_projection(pane_id);
        // A selection that started on the row after a final line break can
        // return there.
        let last_caret_row = self
            .last_caret_row(buffer)
            .max(self.block_motion_last_row().unwrap_or(0));
        let vertical = matches!(
            motion,
            Motion::Up
                | Motion::Down
                | Motion::PageUp
                | Motion::PageDown
                | Motion::HalfPageUp
                | Motion::HalfPageDown
        );
        let column = |offset| {
            super::movement::vertical_column(buffer, offset, wrap_width, tab_width, soft_wrap)
        };
        let projected = |offset, column, last_row| {
            move_offset_projected(
                buffer,
                offset,
                motion,
                (viewport_height, scroll_row, scroll_wrap),
                wrap_width,
                tab_width,
                soft_wrap,
                &folds,
                diff,
                last_row,
                column,
            )
        };
        let row_end = |row| buffer.row_end_offset(row, false);
        let mut goals = Vec::new();
        let selection = self.panes[&pane_id].selection.transform(|range| {
            let last_row = last_caret_row.max(buffer.offset_to_row(range.to()));
            let head = if vertical {
                let goal = self.vertical_goal(range.head);
                let row = buffer.offset_to_row(range.head);
                let head = match (goal, motion) {
                    (VerticalGoal::Column(column), _) => projected(range.head, column, last_row),
                    (VerticalGoal::RowEnd, Motion::Up) => {
                        row_end(previous_visible_row(&folds, row))
                    }
                    (VerticalGoal::RowEnd, Motion::Down) => {
                        row_end(next_visible_row(&folds, row, last_row))
                    }
                    (VerticalGoal::RowEnd, _) => {
                        row_end(buffer.offset_to_row(projected(range.head, 0, last_row)))
                    }
                };
                goals.push((head, goal));
                head
            } else if matches!(
                motion,
                Motion::WindowTop | Motion::WindowCenter | Motion::WindowBottom
            ) {
                projected(range.head, column(range.head), last_row)
            } else {
                let head = move_offset(buffer, range.head, motion, viewport_height, scroll_row);
                if buffer.offset_to_row(head) > last_row {
                    buffer.row_end_offset(last_row, false)
                } else {
                    head
                }
            };
            if extend {
                range.extend_to(head)
            } else {
                Range::point(head)
            }
        });
        let pane = self.panes.get_mut(&pane_id).unwrap();
        pane.replace_selection(selection);
        pane.vertical_goals = None;
        if vertical {
            self.keep_vertical_goals(goals);
        }
        self.reveal_active_selection_from_folds();
    }

    /// Makes the next vertical motions follow the row ends the carets are on.
    fn keep_row_ends(&mut self) {
        let ranges = self.active().selection.ranges().iter();
        let goals = ranges
            .map(|range| (range.head, VerticalGoal::RowEnd))
            .collect();
        self.keep_vertical_goals(goals);
    }

    /// Records the columns the next vertical motions go to, until the text or
    /// the selection changes.
    fn keep_vertical_goals(&mut self, mut goals: Vec<(Offset, VerticalGoal)>) {
        goals.sort_unstable_by_key(|(head, _)| *head);
        let buffer_revision = self.active_buffer().revision();
        let pane = self.active_mut();
        pane.vertical_goals = Some(VerticalGoals {
            buffer_revision,
            selection_revision: pane.selection_revision,
            goals,
        });
    }

    /// The columns recorded for the active pane's carets, by offset.
    pub(super) fn kept_vertical_goals(&self) -> &[(Offset, VerticalGoal)] {
        let pane = self.active();
        pane.vertical_goals
            .as_ref()
            .filter(|kept| {
                kept.buffer_revision == self.active_buffer().revision()
                    && kept.selection_revision == pane.selection_revision
            })
            .map_or(&[], |kept| &kept.goals)
    }

    /// Where a vertical motion from the caret at `head` would go in a row.
    fn vertical_goal(&self, head: Offset) -> VerticalGoal {
        let kept = self.kept_vertical_goals();
        match kept.binary_search_by_key(&head, |(head, _)| *head) {
            Ok(index) => kept[index].1,
            Err(_) => VerticalGoal::Column(self.vertical_column(head)),
        }
    }

    /// The column `head` is in, as vertical motions count it.
    fn vertical_column(&self, head: Offset) -> usize {
        super::movement::vertical_column(
            self.active_buffer(),
            head,
            self.active().wrap_width.max(1),
            self.active_indentation().tab_width,
            self.pane_soft_wrap(self.active_pane),
        )
    }

    /// How far right of `head` a vertical motion from it would go in a longer
    /// row. `None` is the row's end.
    pub(super) fn vertical_goal_distance(&self, head: Offset) -> Option<usize> {
        match self.vertical_goal(head) {
            VerticalGoal::RowEnd => None,
            VerticalGoal::Column(column) => Some(column.saturating_sub(self.vertical_column(head))),
        }
    }

    /// Makes the next vertical motions from the caret at `head` go that far
    /// right of `from`.
    pub(super) fn keep_vertical_goal_distance(
        &mut self,
        head: Offset,
        from: Offset,
        distance: Option<usize>,
    ) {
        let goal = match distance {
            Some(distance) => VerticalGoal::Column(self.vertical_column(from) + distance),
            None => VerticalGoal::RowEnd,
        };
        self.keep_vertical_goals(vec![(head, goal)]);
    }

    /// The column in `row` that the vertical motion goes to from `head`, in
    /// the same segment of a wrapped row.
    fn vertical_goal_column(&self, head: Offset, row: usize) -> usize {
        let buffer = self.active_buffer();
        let len = buffer.line_len(row);
        let column = match self.vertical_goal(head) {
            VerticalGoal::RowEnd => return len,
            VerticalGoal::Column(column) => column,
        };
        if !self.pane_soft_wrap(self.active_pane) {
            return column.min(len);
        }
        let width = self.active().wrap_width.max(1);
        let tab = self.active_indentation().tab_width;
        let from = buffer.position_of(head);
        let segments = crate::wrap::movable_segments(buffer, row, width, tab);
        let segment = crate::wrap::line_segment_index(buffer, from.row, from.col, width, tab)
            .min(segments.saturating_sub(1));
        crate::wrap::line_column_for_screen(buffer, row, segment, column, width, tab)
    }

    pub(super) fn goto_document_line(&mut self, one_based: Option<usize>) {
        let buffer = self.active_buffer();
        let extends = self.motion_extends() || self.block_motion;
        let last = super::movement::last_document_row(buffer);
        let last = if extends && self.last_caret_row(buffer) == last {
            last.max(self.last_selected_row(buffer))
        } else {
            last
        };
        let row = one_based.unwrap_or(last + 1).saturating_sub(1).min(last);
        let head = super::movement::first_non_blank(buffer, row);
        let selection = if self.motion_extends() {
            self.active()
                .selection
                .transform(|range| range.extend_to(head))
        } else {
            Selection::point(head)
        };
        self.push_jump();
        self.active_mut().replace_selection(selection);
        self.reveal_active_selection_from_folds();
    }

    /// Moves to the row a count names, keeping the column, as a count does
    /// before Vim's `zz`. Vertical motions after it return to the column they
    /// were in. Without a count it does nothing.
    pub(super) fn goto_counted_line(&mut self, one_based: Option<usize>) {
        let Some(one_based) = one_based.filter(|_| self.text_selection_surface()) else {
            return;
        };
        let buffer = self.active_buffer();
        let last = self
            .last_caret_row(buffer)
            .max(self.last_selected_row(buffer));
        let row = one_based.saturating_sub(1).min(last);
        let extend = self.motion_extends();
        let mut goals = Vec::new();
        let mut target = |range: Range| {
            let column = buffer.position_of(range.head).col;
            let head = buffer.clamp_offset(
                buffer.offset_of(Position::new(row, column.min(buffer.line_len(row)))),
                false,
            );
            goals.push((head, self.vertical_goal(range.head)));
            if extend {
                range.extend_to(head)
            } else {
                Range::point(head)
            }
        };
        let selection = &self.active().selection;
        let same_row = buffer.offset_to_row(selection.primary().head) == row;
        let selection = if extend {
            selection.transform(&mut target)
        } else {
            Selection::single(target(selection.primary()))
        };
        if !same_row {
            self.push_jump();
        }
        self.active_mut().replace_selection(selection);
        self.keep_vertical_goals(goals);
        self.reveal_active_selection_from_folds();
    }

    /// The count of Vim's `v` and `V`: extends each selection by one less
    /// characters than the count, or in a linewise mode rows, so a caret
    /// becomes as many as the count. It stops at the row's or the text's end,
    /// and rows keep the column of the vertical motions.
    pub(super) fn extend_by_count(&mut self, count: usize) {
        if count <= 1 || !self.text_selection_surface() {
            return;
        }
        let buffer = self.active_buffer();
        let rows = self.mode_forces_linewise_extent();
        let folds = self.resolved_folds(self.active_pane);
        let last_row = self.last_caret_row(buffer);
        let mut goals = Vec::new();
        let selection = self.active().selection.transform(|range| {
            let start = buffer.offset_to_row(range.head);
            let mut head = range.head;
            if rows {
                let mut row = start;
                for _ in 1..count {
                    let next = next_visible_row(&folds, row, last_row.max(start));
                    if next == row {
                        break;
                    }
                    row = next;
                }
                let column = self.vertical_goal_column(head, row);
                head = buffer.clamp_offset(buffer.offset_of(Position::new(row, column)), false);
                goals.push((head, self.vertical_goal(range.head)));
            } else {
                for _ in 1..count {
                    let next = buffer.next_grapheme(head);
                    if next == head || next >= buffer.row_end_offset(start, true) {
                        break;
                    }
                    head = next;
                }
            }
            range.extend_to(head)
        });
        self.active_mut().replace_selection(selection);
        if rows {
            self.keep_vertical_goals(goals);
        } else {
            // A block takes its column from where the count led.
            self.visual_block = None;
        }
        self.reveal_active_selection_from_folds();
    }

    /// The last row the selection or a moving block covers. A motion can go
    /// as far, even when that is the row after a final line break.
    fn last_selected_row(&self, buffer: &Buffer) -> usize {
        let ranges = self.active().selection.ranges().iter();
        ranges
            .map(|range| buffer.offset_to_row(range.to()))
            .chain(self.block_motion_last_row())
            .max()
            .unwrap_or(0)
    }

    pub(super) fn goto_line(&mut self, one_based: usize) {
        let buffer = self.active_buffer();
        let last = self
            .last_caret_row(buffer)
            .max(self.last_selected_row(buffer));
        let row = one_based.saturating_sub(1).min(last);
        let head = buffer.clamp_offset(buffer.line_to_offset(row), false);
        let selection = if self.motion_extends() {
            self.active()
                .selection
                .transform(|range| range.extend_to(head))
        } else {
            Selection::point(head)
        };
        self.push_jump();
        self.active_mut().replace_selection(selection);
    }

    /// Paints a jump label over every eligible word visible in the active pane.
    ///
    /// A word remains eligible when its first two characters are single-cell,
    /// but a one-key label needs only its first cell to be visible. Candidates
    /// are ranked in projected screen space, so folds and wraps cannot make a
    /// distant document offset look close. Label assignment removes and
    /// regenerates any two-key label that would cross the viewport edge.
    pub(super) fn label_visible_words(&mut self) {
        let height = self.viewport_height();
        let tab_width = self.active_indentation().tab_width;
        let soft_wrap = self.pane_soft_wrap(self.active_pane);
        let pane = self.active();
        // The width the pane actually wraps at, gutter already subtracted, as
        // recorded by the last frame. Recomputing it here would disagree with
        // what is on screen by the width of the line-number column.
        let (first_row, scroll_wrap, scroll_col, wrap_width) = (
            pane.scroll_row,
            pane.scroll_wrap,
            pane.scroll_col,
            pane.wrap_width.max(1),
        );
        let buffer = self.active_buffer();
        let cursor = pane.cursor(buffer);
        let folds = self.resolved_folds(self.active_pane);

        // A wrapped row occupies several screen rows, so the last text row on
        // screen is not `scroll_row + height`, and a row can be on screen with
        // only some of its columns drawn. Both come from the wrapper, which is
        // the same geometry rendering uses.
        let projected = project_visible_rows(
            buffer,
            &folds,
            first_row,
            scroll_wrap,
            height,
            wrap_width,
            tab_width,
            soft_wrap,
            self.diff_projection(self.active_pane),
        );
        let cursor_screen_row = projected
            .iter()
            .position(|visual| {
                visual.document_row == Some(cursor.row)
                    && visual.segment.is_none_or(|segment| {
                        crate::wrap::segment_contains(
                            buffer, cursor.row, segment, cursor.col, wrap_width, tab_width,
                        )
                    })
            })
            .unwrap_or_else(|| {
                let first = projected.iter().find_map(|row| row.document_row);
                if first.is_some_and(|row| cursor.row < row) {
                    0
                } else {
                    projected.len().saturating_sub(1)
                }
            });
        let cursor_line = buffer.line_string(cursor.row);
        let cursor_screen_col = projected
            .get(cursor_screen_row)
            .filter(|visual| visual.document_row == Some(cursor.row))
            .map_or(0, |visual| {
                visual.segment.map_or_else(
                    || {
                        crate::wrap::cells_from_column(
                            &cursor_line,
                            scroll_col,
                            cursor.col,
                            tab_width,
                        )
                    },
                    |_| {
                        crate::wrap::visible_screen_column(
                            buffer, cursor.row, cursor.col, wrap_width, tab_width, scroll_col,
                        )
                        .unwrap_or(0)
                    },
                )
            })
            .min(wrap_width.saturating_sub(1));

        #[derive(Clone, Copy)]
        struct Candidate {
            offset: Offset,
            screen_row: usize,
            screen_col: usize,
            visible_label_cells: usize,
            order: usize,
        }

        let mut candidates = Vec::new();
        for (screen_row, visual) in projected.into_iter().enumerate() {
            // Filler and padding carry no text, so they offer nothing to label.
            let Some(row) = visual.document_row else {
                continue;
            };
            let start = buffer.line_to_offset(row);
            let line_string = buffer.line_string(row);
            let columns = visual.segment.map_or_else(
                || {
                    // Reject offscreen word starts before measuring their
                    // prefixes. The relative tab origin matches rendering.
                    scroll_col
                        ..crate::wrap::column_for_scrolled_cell(
                            &line_string,
                            scroll_col,
                            wrap_width,
                            tab_width,
                        )
                },
                |segment| segment.start..segment.end,
            );
            let line: Vec<char> = line_string.chars().collect();
            // A label replaces the two characters it covers, so neither may
            // carry a mark or joiner that would be left behind.
            let mut starts = Vec::with_capacity(line.len());
            let mut classes = Vec::with_capacity(line.len());
            for cluster in crate::grapheme::clusters(line.iter().copied()) {
                let class = word_class::classify(starts.len(), |at| line.get(at).copied())
                    .unwrap_or(WordClass::Blank);
                for part in 0..cluster.chars {
                    starts.push(part == 0);
                    classes.push(class);
                }
            }
            for (begin, column) in word_class::words(&classes) {
                if column - begin >= 2
                    && columns.contains(&begin)
                    && visual.segment.is_none_or(|segment| {
                        crate::wrap::segment_contains(
                            buffer, row, segment, begin, wrap_width, tab_width,
                        )
                    })
                    && line[begin..begin + 2].iter().copied().all(is_single_cell)
                    && starts[begin + 1]
                    && starts.get(begin + 2).is_none_or(|start| *start)
                {
                    let screen_col = visual.segment.map_or_else(
                        || {
                            crate::wrap::cells_from_column(
                                &line_string,
                                scroll_col,
                                begin,
                                tab_width,
                            )
                        },
                        |_| {
                            crate::wrap::visible_screen_column(
                                buffer, row, begin, wrap_width, tab_width, scroll_col,
                            )
                            .unwrap_or(usize::MAX)
                        },
                    );
                    let visible_label_cells = visual.segment.map_or_else(
                        || wrap_width.saturating_sub(screen_col).min(2),
                        |segment| {
                            let second = crate::wrap::segment_contains(
                                buffer,
                                row,
                                segment,
                                begin + 1,
                                wrap_width,
                                tab_width,
                            );
                            usize::from(second) + 1
                        },
                    );
                    let visible_label_cells =
                        visible_label_cells.min(wrap_width.saturating_sub(screen_col));
                    if visible_label_cells > 0 && screen_col < wrap_width {
                        candidates.push(Candidate {
                            offset: start + begin,
                            screen_row,
                            screen_col,
                            visible_label_cells,
                            order: candidates.len(),
                        });
                    }
                }
            }
        }

        candidates.sort_by_key(|candidate| {
            (
                candidate.screen_row.abs_diff(cursor_screen_row) * 10
                    + candidate.screen_col.abs_diff(cursor_screen_col),
                candidate.order,
            )
        });

        match JumpLabels::with_visible_lengths(
            candidates
                .into_iter()
                .map(|candidate| (candidate.offset, candidate.visible_label_cells)),
        ) {
            Some(labels) => {
                self.status(format!("jump to word: {} labels", labels.len()));
                self.jump = Some(labels);
            }
            None => self.action_failed("no words on screen to jump to"),
        }
    }

    pub(super) fn handle_jump_labels(&mut self, key: KeyStroke) -> Result<()> {
        // Only a plain character can name a label, so everything else —
        // Escape, a chord, an arrow — is a way out.
        let typed = match key.code {
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT) =>
            {
                character
            }
            _ => {
                self.jump = None;
                self.status("jump cancelled");
                self.report_input_feedback();
                return Ok(());
            }
        };

        let mut labels = self.jump.take().expect("jump labels are live");
        match labels.press(typed) {
            Press::Narrowed => {
                self.jump = Some(labels);
                let target = if self.directory_tree.focused {
                    "tree entry"
                } else {
                    "word"
                };
                self.status(format!(
                    "jump to {target}: {typed} … (type the second label key; Esc cancels)"
                ));
            }
            Press::Jumped(offset) => {
                if self.directory_tree.focused {
                    if let Some(path) = self.directory_tree_jump_paths.get(offset / 2)
                        && self
                            .directory_tree
                            .rows()
                            .iter()
                            .any(|row| row.path == *path)
                    {
                        self.directory_tree.selected = path.clone();
                    }
                    self.directory_tree_jump_paths.clear();
                } else if let Some(id) = self.active_terminal() {
                    let (_, rows) = self.pane_cells(self.active_pane);
                    let scroll_offset = self.config.editor.scroll_offset;
                    let extend = self.motion_extends();
                    if let Some(session) = self.terminals.get_mut(id) {
                        session.goto_review_offset(offset, extend);
                        session.focus_review_selection(rows.max(1), scroll_offset);
                    }
                } else {
                    self.jump_to_word(offset);
                }
                self.status("jump complete");
            }
            Press::Missed => self.action_failed(format!("no jump label matches '{typed}'")),
        }
        self.report_input_feedback();
        Ok(())
    }

    /// Moves to a labelled word, extending the selection in Select mode as any
    /// other motion would.
    fn jump_to_word(&mut self, offset: Offset) {
        let head = self.active_buffer().clamp_offset(offset, false);
        let selection = if self.motion_extends() {
            self.active()
                .selection
                .transform(|range| range.extend_to(head))
        } else {
            Selection::point(head)
        };
        self.push_jump();
        self.active_mut().replace_selection(selection);
    }

    /// Applies a transaction to the active buffer and maps every pane's
    /// selection through it, so panes sharing a buffer stay consistent.
    pub(crate) fn edit(&mut self, transaction: Transaction) -> bool {
        let buffer_id = self.active().buffer;
        self.interrupt_program_edit(buffer_id);
        if self.accepts_text_input() {
            self.buffers[buffer_id].begin_undo_group();
        }
        let buffer = &self.buffers[buffer_id];
        let changes_lines = transaction.changes().iter().any(|change| {
            change.text.contains('\n')
                || buffer.offset_to_row(change.from) != buffer.offset_to_row(change.to)
        });
        let changed = self.apply_to_buffer(buffer_id, &transaction);
        if changed {
            if changes_lines {
                let pane = self.active_mut();
                pane.horizontal_reset = Some((pane.buffer, pane.binding_generation));
            }
            self.report_new_registry_errors();
        }
        changed
    }

    /// The single path from a transaction to a changed buffer.
    ///
    /// Language-server edits reach buffers other than the active one, so this
    /// takes the buffer explicitly; everything that keeps a derived view of the
    /// text consistent — the syntax tree, the servers, and every pane's
    /// selection — happens here and nowhere else.
    pub(crate) fn apply_to_buffer(&mut self, buffer_id: usize, transaction: &Transaction) -> bool {
        if !self.admit_counted_insert_edit(buffer_id, transaction) {
            return false;
        }
        if !transaction.is_empty() && !self.buffers[buffer_id].is_read_only() {
            self.prepare_program_edit(buffer_id);
        }
        let language_before = buffer_language(&self.buffers[buffer_id], &self.registry);
        // Both the syntax tree and `didChange` need the pre-edit text: one to
        // convert character offsets into tree-sitter's bytes, the other into
        // the server's own column encoding. Snapshot it once, and only when
        // something is actually watching.
        let watched = self.syntax[buffer_id].is_some()
            || self.pending_syntax.contains_key(&buffer_id)
            || self.lsp_documents.contains_key(&buffer_id)
            || self
                .diffs
                .iter()
                .any(|session| session.has_buffer(buffer_id));
        let before = watched.then(|| self.buffers[buffer_id].text().clone());
        let repeat_changed = self.change_unit.is_some()
            && transaction.changes().iter().any(|change| {
                self.buffers[buffer_id]
                    .text()
                    .rope()
                    .get_slice(change.from..change.to)
                    .is_none_or(|before| !before.chars().eq(change.text.chars()))
            });
        let start = self.edit_start(buffer_id);
        self.buffers[buffer_id].note_edit_start(start);
        if !self.buffers[buffer_id].apply(transaction) {
            return false;
        }
        self.map_counted_insert_edit(buffer_id, transaction);
        self.note_change_edit(repeat_changed);
        if let Some(before) = before.as_ref() {
            let after = self.buffers[buffer_id].text();
            for session in &mut self.diffs {
                session.note_transaction(buffer_id, before, after, transaction);
            }
        }
        if self.overwrites_text_input() && self.active().buffer == buffer_id {
            // Replace's own overwrites and restorations take the session out
            // around this call. Every other mutation of the active Replace
            // buffer invalidates inverse ranges recorded against older text.
            self.replace_session = None;
        }
        self.reconcile_applied_transaction(
            buffer_id,
            language_before,
            before.as_ref(),
            transaction,
        );
        true
    }

    /// Where an edit made now to a buffer starts, for a later undo to return
    /// to: the start of each selection in the active pane.
    fn edit_start(&self, buffer_id: usize) -> Option<EditStart> {
        let pane = self.active();
        if pane.buffer != buffer_id || self.active_terminal().is_some() {
            return None;
        }
        let buffer = &self.buffers[buffer_id];
        if self.block_extent_mode() {
            let corner = pane.selection.ranges()[0].from();
            return Some(EditStart {
                positions: vec![buffer.position_of(corner)],
                primary: 0,
            });
        }
        let operand = self.operand_rows(&pane.operand_rows, true);
        let positions = pane
            .selection
            .ranges()
            .iter()
            .enumerate()
            .map(|(index, range)| {
                let mut start = buffer.position_of(range.from());
                if let Some(rows) = operand {
                    start.col = rows[index].column;
                } else if pane.selection.mode_imposed_linewise()
                    && buffer.offset_to_row(range.head) >= buffer.offset_to_row(range.anchor)
                {
                    start.col = 0;
                }
                start
            })
            .collect();
        Some(EditStart {
            positions,
            primary: pane.selection.primary_index(),
        })
    }

    pub(super) fn reconcile_applied_transaction(
        &mut self,
        buffer_id: usize,
        language_before: Option<LanguageId>,
        before: Option<&crate::text::Text>,
        transaction: &Transaction,
    ) -> bool {
        self.invalidate_partial_guards(buffer_id);
        self.invalidate_merge_file_guards(buffer_id);
        if !self.buffers[buffer_id].is_read_only() {
            self.word_index_notify_update(buffer_id);
        }
        let language_after = buffer_language(&self.buffers[buffer_id], &self.registry);
        self.clear_syntax_history(buffer_id);
        let synchronized = if language_before == language_after {
            self.reparse(buffer_id, before, transaction);
            if let Some(before) = before {
                self.lsp_change(buffer_id, before, transaction)
            } else {
                true
            }
        } else {
            self.reparse_whole(buffer_id);
            self.retire_lsp_buffer(buffer_id);
            self.lsp_touch(buffer_id);
            true
        };
        self.map_transaction_views(buffer_id, std::slice::from_ref(transaction));
        synchronized
    }

    /// The half-open span a user-facing operation acts on. This includes the
    /// character under the caret, because Normal and Select modes draw a block
    /// caret sitting *on* a character rather than between two.
    pub(super) fn operative_spans(&self) -> Vec<(Offset, Offset)> {
        self.active()
            .selection
            .ranges()
            .iter()
            .map(|range| self.operative_range(range))
            .collect()
    }

    pub(super) fn operative_range(&self, range: &Range) -> (Offset, Offset) {
        if range.is_empty() && self.takes_empty_row_breaks() {
            return super::movement::operative_span_with_empty_row_break(
                self.active_buffer(),
                range,
            );
        }
        super::movement::selection_span(
            self.active_buffer(),
            range,
            self.active().selection_semantics(),
            self.active().selection.mode_imposed_linewise(),
        )
    }

    /// These older consumers intentionally interpret characterwise ranges as
    /// inclusive even when their source retained half-open pointer semantics.
    pub(super) fn inclusive_operative_range(&self, range: &Range) -> (Offset, Offset) {
        if self.active().selection.mode_imposed_linewise() {
            self.operative_range(range)
        } else {
            super::operative_span(self.active_buffer(), range)
        }
    }

    /// Projected linewise ranges may overlap even when their raw endpoints do
    /// not. Edit each union once; retain operative_spans for range-zipped users.
    pub(super) fn operative_edit_spans(&self) -> Vec<(Offset, Offset)> {
        let spans = self.operative_spans();
        if !self.active().selection.mode_imposed_linewise() {
            return spans;
        }
        merge_operative_spans(spans)
    }

    /// The spans a cut, change or yank takes, and a paste replaces.
    fn text_spans(&self) -> Vec<(Offset, Offset)> {
        if self.takes_empty_row_breaks() {
            let buffer = self.active_buffer();
            self.active()
                .selection
                .ranges()
                .iter()
                .map(|range| super::movement::operative_span_with_empty_row_break(buffer, range))
                .collect()
        } else {
            self.operative_edit_spans()
        }
    }

    /// Whether those spans take the line break of an empty row a range ends
    /// on. Only inclusive characterwise selections do: half-open ranges name
    /// their end, linewise ones own their breaks, and a directory listing
    /// transfers entries rather than text.
    fn takes_empty_row_breaks(&self) -> bool {
        self.mode_includes_empty_row_break()
            && !self.active().selection.is_linewise()
            && !self.active().selection_semantics().is_half_open()
            && !self.active_buffer().is_directory()
    }

    pub(super) fn insert_char(&mut self, ch: char) {
        let selection = self.active().selection.clone();
        let transaction = selection.change_by(|_| Some(ch.to_string()));
        self.edit(transaction);
    }

    pub(super) fn insert_typed_character(&mut self, ch: char) {
        if self.counted_insert.is_none() {
            self.insert_typed_character_unrecorded(ch);
            return;
        }
        self.with_counted_insert_operation(
            super::counted_insert::Operation::Character(ch),
            |app| app.insert_typed_character_unrecorded(ch),
        );
    }

    fn insert_typed_character_unrecorded(&mut self, ch: char) {
        if !self.config.editor.auto_close
            || self.unbound_key_policy() != crate::keymap::mode_graph::UnboundKeys::PassToBuffer
        {
            self.insert_char(ch);
            return;
        }
        let buffer = self.active_buffer();
        let selection = self.active().selection.clone();
        let mut changes = Vec::new();
        let mut carets = Vec::new();
        for range in selection.ranges() {
            let head = range.from();
            let next = buffer.char_at(head);
            let previous = head
                .checked_sub(1)
                .and_then(|offset| buffer.char_at(offset));
            let quote = matches!(ch, '\'' | '"');
            let escaped = quote && pair_quote_escaped(buffer, head);
            if range.is_empty()
                && matches!(ch, ')' | ']' | '}' | '\'' | '"')
                && next == Some(ch)
                && !escaped
            {
                carets.push((head + 1, Assoc::Before, 0));
                continue;
            }
            let closer = pair_closer(ch).filter(|_| {
                range.is_empty()
                    && !escaped
                    && next.is_none_or(|next| {
                        next.is_whitespace()
                            || matches!(next, ')' | ']' | '}' | '\'' | '"' | ',' | ';')
                    })
                    && (!quote
                        || previous.is_none_or(|previous| {
                            !previous.is_alphanumeric() && !matches!(previous, '_' | '\'' | '"')
                        }))
            });
            if let Some(closer) = closer {
                changes.push(Change::new(head, head, format!("{ch}{closer}")));
                carets.push((head, Assoc::Before, 1));
            } else {
                changes.push(Change::new(range.from(), range.to(), ch.to_string()));
                carets.push((range.to(), Assoc::After, 0));
            }
        }
        let has_changes = !changes.is_empty();
        let transaction = Transaction::new(changes);
        let ranges = carets
            .into_iter()
            .map(|(offset, assoc, extra)| {
                Range::point(transaction.map_offset(offset, assoc) + extra)
            })
            .collect();
        if !has_changes || self.edit(transaction) {
            self.active_mut()
                .replace_selection(Selection::new(ranges, selection.primary_index()));
        }
        if !has_changes {
            // Stepping over a closer is typing that leaves the revision
            // alone, so the append record would otherwise read it as a move.
            self.record_append_insert_carets();
        }
    }

    pub(super) fn insert_literal_at_carets(&mut self, text: &str) {
        if self.counted_insert.is_none() {
            self.insert_literal_at_carets_unrecorded(text);
            return;
        }
        self.with_counted_insert_operation(
            super::counted_insert::Operation::Literal(text.to_owned()),
            |app| app.insert_literal_at_carets_unrecorded(text),
        );
    }

    fn insert_literal_at_carets_unrecorded(&mut self, text: &str) {
        let selection = self.active().selection.clone();
        let transaction = Transaction::new(
            selection
                .ranges()
                .iter()
                .map(|range| Change::new(range.head, range.head, text.to_owned()))
                .collect(),
        );
        let ranges = selection
            .ranges()
            .iter()
            .map(|range| Range::point(transaction.map_offset(range.head, Assoc::After)))
            .collect();
        if self.edit(transaction) {
            self.active_mut()
                .replace_selection(Selection::new(ranges, selection.primary_index()));
            self.active_mut()
                .mark_selection_semantics(SelectionSemantics::Runyte);
            self.normalize_buffer(self.active().buffer);
        }
    }

    pub(super) fn insert_text(&mut self, text: &str) {
        if self.counted_insert.is_none() {
            self.insert_text_unrecorded(text);
            return;
        }
        self.with_counted_insert_operation(
            super::counted_insert::Operation::Text(text.to_owned()),
            |app| app.insert_text_unrecorded(text),
        );
    }

    fn insert_text_unrecorded(&mut self, text: &str) {
        let selection = self.active().selection.clone();
        let transaction = selection.change_by(|_| Some(text.to_owned()));
        self.edit(transaction);
    }

    /// Overwrites one character at every Replace caret, appending at line end.
    /// Line terminators are structural: a typed newline inserts one, while no
    /// other character is allowed to consume LF or either half of CRLF.
    pub(super) fn replace_mode_text(&mut self, text: &str) {
        let pairs = self.active_buffer().text().pairs_returns();
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            if pairs && character == '\r' && characters.peek() == Some(&'\n') {
                characters.next();
                self.replace_mode_character('\n');
            } else {
                self.replace_mode_character(character);
            }
        }
    }

    fn replace_mode_character(&mut self, character: char) {
        let _ = self.replace_mode_characters(|_| Some(character), false);
    }

    /// One overwrite round. A caret that already reached its tab stop moves
    /// through the same transaction without writing another space.
    fn replace_mode_characters(
        &mut self,
        character_at: impl Fn(usize) -> Option<char>,
        capture_heads: bool,
    ) -> Option<Vec<usize>> {
        let buffer_id = self.active().buffer;
        let before = self.active().selection.clone();
        let buffer = self.active_buffer();
        let changes = before
            .ranges()
            .iter()
            .enumerate()
            .filter_map(|(index, range)| {
                let character = character_at(index)?;
                let head = range.head;
                if character == '\n' {
                    Some(Change::new(head, head, buffer.text().line_break()))
                } else {
                    let row = buffer.offset_to_row(head);
                    let row_end = buffer.line_to_offset(row) + buffer.line_len(row);
                    if head < row_end {
                        // Overtyping replaces a whole character, never one
                        // code point of an emoji sequence.
                        let end = buffer.next_grapheme(head).min(row_end);
                        Some(Change::new(head, end, character.to_string()))
                    } else {
                        Some(Change::new(head, head, character.to_string()))
                    }
                }
            })
            .collect::<Vec<_>>();
        let transaction = Transaction::new(changes);
        let mut preview = self.buffers[buffer_id].text().clone();
        let inverse = preview.apply(&transaction).into_transaction();
        let mapped_ranges = before
            .ranges()
            .iter()
            .enumerate()
            .map(|(index, range)| {
                let character = character_at(index);
                let start = transaction.map_offset(range.head, crate::text::Assoc::Before);
                let inserted = if character == Some('\n') {
                    self.active_buffer().text().line_break().chars().count()
                } else if character.is_some() {
                    1
                } else {
                    0
                };
                Range::point(start + inserted)
            })
            .collect::<Vec<_>>();
        let mapped_heads =
            capture_heads.then(|| mapped_ranges.iter().map(|range| range.head).collect());
        let after = Selection::new(mapped_ranges, before.primary_index());
        let mut session = self
            .replace_session
            .take()
            .unwrap_or(super::ReplaceSession {
                buffer: buffer_id,
                steps: Vec::new(),
            });
        if session.buffer != buffer_id {
            session = super::ReplaceSession {
                buffer: buffer_id,
                steps: Vec::new(),
            };
        }
        let changed = self.edit(transaction);
        if changed {
            self.active_mut().replace_selection(after.clone());
            session.steps.push(super::ReplaceStep {
                before,
                after,
                inverse,
            });
        }
        self.replace_session = Some(session);
        changed.then(|| mapped_heads.unwrap_or_default())
    }

    pub(super) fn replace_mode_indentation(&mut self, style: crate::config::IndentStyle) {
        if style == crate::config::IndentStyle::Tabs {
            self.replace_mode_text("\t");
            return;
        }
        let width = self.active_indentation().tab_width.max(1);
        let buffer = self.active_buffer();
        let mut remaining = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                let position = buffer.position_of(range.head);
                let column = visual_column(&buffer.line_string(position.row), position.col, width);
                width - column % width
            })
            .collect::<Vec<_>>();
        while remaining.iter().any(|count| *count > 0) {
            let characters = remaining
                .iter_mut()
                .map(|count| {
                    if *count == 0 {
                        None
                    } else {
                        *count -= 1;
                        Some(' ')
                    }
                })
                .collect::<Vec<_>>();
            let Some(mapped_heads) = self.replace_mode_characters(|index| characters[index], true)
            else {
                break;
            };
            // Selection normalization may coalesce nearby Replace carets.
            // Carry the largest outstanding count to the surviving point,
            // instead of interpreting the next caret's count at the old index.
            let mut by_head = BTreeMap::<usize, usize>::new();
            for (head, count) in mapped_heads.into_iter().zip(remaining) {
                by_head
                    .entry(head)
                    .and_modify(|existing| *existing = (*existing).max(count))
                    .or_insert(count);
            }
            remaining = self
                .active()
                .selection
                .ranges()
                .iter()
                .map(|range| by_head.get(&range.head).copied().unwrap_or(0))
                .collect();
        }
    }

    pub(super) fn restore_replace_step(&mut self) -> bool {
        let buffer_id = self.active().buffer;
        let current = self.active().selection.clone();
        let Some(mut session) = self.replace_session.take() else {
            return false;
        };
        if session.buffer != buffer_id
            || session
                .steps
                .last()
                .is_none_or(|step| step.after != current)
        {
            self.replace_session = Some(session);
            return false;
        }
        let step = session.steps.pop().unwrap();
        let changed = self.edit(step.inverse);
        if changed {
            self.active_mut().replace_selection(step.before);
        }
        self.replace_session = Some(session);
        changed
    }

    pub(super) fn restore_replace_word(&mut self) {
        let target = insert_word_back(self.active_buffer(), self.active().selection.primary().head);
        while self.active().selection.primary().head > target && self.restore_replace_step() {}
    }

    pub(super) fn restore_replace_line(&mut self) {
        let head = self.active().selection.primary().head;
        let row = self.active_buffer().offset_to_row(head);
        let target = self.active_buffer().line_to_offset(row);
        while self.active().selection.primary().head > target && self.restore_replace_step() {}
    }

    pub(super) fn edit_newline(&mut self) {
        if self.counted_insert.is_none() {
            self.edit_newline_unrecorded();
            return;
        }
        self.with_counted_insert_operation(super::counted_insert::Operation::Newline, |app| {
            app.edit_newline_unrecorded()
        });
    }

    fn edit_newline_unrecorded(&mut self) {
        let buffer_id = self.active().buffer;
        let selection = self.active().selection.clone();
        let buffer = &self.buffers[buffer_id];
        let syntax = self.syntax[buffer_id].as_ref();
        let unit = match self.active_indentation().style {
            crate::config::IndentStyle::Spaces => {
                " ".repeat(self.active_indentation().tab_width.max(1))
            }
            crate::config::IndentStyle::Tabs => "\t".to_owned(),
        };
        let smart_newline = self.config.editor.smart_newline;
        let markdown = smart_newline && self.is_markdown_document(buffer_id);
        // Every answer is derived from the same pre-edit text. This matters
        // for multi-caret insertion: an earlier caret must never change the
        // syntax or leading whitespace observed by a later one.
        // Carets that start a new list item, by index into `changes`, with
        // the row they continue and the newline they insert.
        let mut continuations = Vec::new();
        let mut changes = selection
            .ranges()
            .iter()
            .enumerate()
            .map(|(index, range)| {
                // `Selection::change_by` replaces at the normalized start of
                // the range, so indentation must be derived from that same
                // insertion point regardless of selection direction.
                let row = buffer.offset_to_row(range.from());
                let line_start = buffer.line_to_offset(row);
                let before_caret = buffer.slice(line_start, range.from());
                let line = buffer.line_string(row);
                let prefix = before_caret
                    .chars()
                    .take_while(|character| matches!(character, ' ' | '\t'))
                    .collect::<String>();
                let existing_terminator = line_terminator(buffer, row);
                let terminator = buffer.text().line_break();
                if !smart_newline {
                    return Change::new(range.from(), range.to(), format!("{terminator}{prefix}"));
                }
                let list_item = parse_list_item(&before_caret);
                let full_item = markdown.then(|| parse_list_item(&line)).flatten();
                if let Some(item) = &full_item
                    && range.is_empty()
                    && range.from() == line_start + buffer.line_len(row)
                    && item.content_start == line.len()
                {
                    continuations.push((index, row, None));
                    return Change::new(line_start, range.from(), "");
                }
                let list_indent = list_item.as_ref().map(|item| item.hanging_indent(markdown));
                if let Some(item) = &full_item
                    && before_caret.len() >= item.content_start
                    && let Some(next) = next_list_prefix(
                        item,
                        item.marker,
                        roman_style_before(buffer, row, item.indent),
                    )
                {
                    continuations.push((index, row, Some(terminator)));
                    return Change::new(range.from(), range.to(), format!("{terminator}{next}"));
                }
                // The syntax contract answers for an existing newline token,
                // so a mid-line caret deliberately probes its pre-edit row
                // terminator. An unterminated final row has no truthful token
                // to query and falls back to its exact leading prefix.
                let newline_offset = existing_terminator.map(|(_, offset)| offset);
                let syntax_unit = list_indent.is_none().then(|| {
                    syntax
                        .zip(newline_offset)
                        .and_then(|(syntax, newline_offset)| {
                            syntax
                                .newline_indent(buffer.text(), &self.registry, newline_offset)
                                .ok()
                        })
                        // `prefix` already carries every enclosing level, so
                        // only a container opening on this row adds one.
                        .map_or("", |indent| {
                            if indent.opening_tab_levels > 0 {
                                "\t"
                            } else if indent.opening_levels > 0 || indent.ends_with_opener {
                                unit.as_str()
                            } else {
                                ""
                            }
                        })
                });
                Change::new(
                    range.from(),
                    range.to(),
                    format!(
                        "{terminator}{}{}",
                        list_indent.as_deref().unwrap_or(&prefix),
                        syntax_unit.unwrap_or("")
                    ),
                )
            })
            .collect::<Vec<_>>();
        let anchors = continuations.iter().map(|&(_, row, _)| row).collect();
        if !continuations.is_empty()
            && let Some(mut renumbering) =
                Renumbering::new(buffer, selection.ranges(), anchors, &changes)
        {
            let mut unmarked = HashSet::new();
            for (index, row, terminator) in continuations {
                let line = buffer.line_string(row);
                let Some(item) = parse_list_item(&line) else {
                    continue;
                };
                let roman_style = renumbering.roman_style(buffer, row, &item);
                if let Some(terminator) = terminator {
                    // An item renumbered by a caret above this one is followed
                    // by the marker after its new number, not its old one.
                    let marker = renumbering.marker(row, &item);
                    if marker != item.marker
                        && let Some(next) = next_list_prefix(&item, marker, roman_style)
                    {
                        changes[index].text = format!("{terminator}{next}");
                    }
                } else {
                    unmarked.insert(row);
                }
                renumbering.follow(buffer, row, &item, roman_style, terminator.is_some());
            }
            changes.extend(renumbering.changes(buffer, &unmarked));
        }
        self.edit(Transaction::new(changes));
    }

    pub(super) fn edit_backspace(&mut self) {
        if self.counted_insert.is_none() {
            self.edit_backspace_unrecorded();
            return;
        }
        self.with_counted_insert_operation(super::counted_insert::Operation::Backspace, |app| {
            app.edit_backspace_unrecorded()
        });
    }

    fn edit_backspace_unrecorded(&mut self) {
        let buffer_id = self.active().buffer;
        let pending_alignments = std::mem::take(&mut self.list_alignments);
        let buffer = &self.buffers[buffer_id];
        let markdown = self.config.editor.smart_newline && self.is_markdown_document(buffer_id);
        let width = self.indentation_for(buffer_id).tab_width;
        let revision = buffer.revision();
        let pane = self.active_pane;
        let selection_count = self.active().selection.len();
        let mut new_alignments = Vec::new();
        let mut special = Vec::new();
        let mut ordinary = Vec::new();
        // Rows whose item becomes a continuation, top to bottom.
        let mut unmarked = Vec::new();
        for (index, range) in self.active().selection.ranges().iter().enumerate() {
            if !range.is_empty() {
                ordinary.push((range.from(), range.to()));
                continue;
            }
            let head = range.head;
            if head == 0 {
                continue;
            }
            if self.config.editor.auto_close
                && self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
                && buffer.char_at(head - 1).and_then(pair_closer) == buffer.char_at(head)
                && buffer.char_at(head).is_some()
                && !(matches!(buffer.char_at(head - 1), Some('\'' | '"'))
                    && pair_quote_escaped(buffer, head - 1))
            {
                ordinary.push((head - 1, head + 1));
                continue;
            }
            if markdown {
                let row = buffer.offset_to_row(head);
                let start = buffer.line_to_offset(row);
                let line = buffer.line_string(row);
                // Text after the caret does not change what the marker or the
                // alignment before it means: an item split by Enter mid-line
                // unwinds exactly like one started at the end of a line.
                if buffer
                    .slice(start, head)
                    .chars()
                    .all(|character| matches!(character, ' ' | '\t'))
                    && let Some(alignment) = pending_alignments.iter().find(|alignment| {
                        alignment.buffer == buffer_id
                            && alignment.pane == pane
                            && alignment.revision == revision
                            && alignment.head == head
                    })
                {
                    special.push(Change::new(alignment.indent_start, head, ""));
                    continue;
                }
                if let Some(item) = parse_list_item(&line)
                    && line[..item.content_start].chars().count() == head - start
                {
                    let indent_start = start + item.indent.chars().count();
                    special.push(Change::new(
                        indent_start,
                        head,
                        &item.hanging_indent(true)[item.indent.len()..],
                    ));
                    new_alignments.push((index, item.indent.chars().count()));
                    unmarked.push(row);
                    continue;
                }
                if head == start + buffer.line_len(row)
                    && line
                        .chars()
                        .all(|character| matches!(character, ' ' | '\t'))
                {
                    let mut aligned = false;
                    for previous_row in (0..row).rev() {
                        let previous = buffer.line_string(previous_row);
                        if let Some(item) = parse_list_item(&previous) {
                            let next_alignment = next_list_prefix(
                                &item,
                                item.marker,
                                roman_style_before(buffer, previous_row, item.indent),
                            )
                            .and_then(|prefix| {
                                parse_list_item(&prefix).map(|next| next.hanging_indent(true))
                            });
                            if item.hanging_indent(true) == line
                                || next_alignment.as_deref() == Some(line.as_str())
                            {
                                special.push(Change::new(
                                    start + item.indent.chars().count(),
                                    head,
                                    "",
                                ));
                                aligned = true;
                            }
                            break;
                        }
                        if !previous.starts_with(&line) || previous.trim().is_empty() {
                            break;
                        }
                    }
                    if aligned {
                        continue;
                    }
                }
            }
            if self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer {
                let row = buffer.offset_to_row(head);
                let start = buffer.line_to_offset(row);
                if let Some(keep) = crate::indentation::backspace_start(
                    buffer.text().line(row).chars().take(head - start),
                    width,
                ) {
                    // Coalesce overlapping caret deletions with ordinary spans.
                    ordinary.push((start + keep, head));
                    continue;
                }
            }
            ordinary.push((buffer.previous_grapheme(head), head));
        }
        let mut changes = crlf_safe_deletions(buffer, ordinary);
        changes.extend(special);
        let anchors = unmarked.iter().copied().collect();
        if !unmarked.is_empty()
            && let Some(mut renumbering) =
                Renumbering::new(buffer, self.active().selection.ranges(), anchors, &changes)
        {
            for &row in &unmarked {
                let line = buffer.line_string(row);
                let Some(item) = parse_list_item(&line) else {
                    continue;
                };
                let roman_style = renumbering.roman_style(buffer, row, &item);
                renumbering.follow(buffer, row, &item, roman_style, false);
            }
            changes.extend(renumbering.changes(buffer, &unmarked.into_iter().collect()));
        }
        let changed = self.edit(Transaction::new(changes));
        if !changed && self.counted_insert_replay_refused() {
            self.list_alignments = pending_alignments;
            return;
        }
        self.normalize_buffer(buffer_id);
        let revision = self.active_buffer().revision();
        if self.active().selection.len() == selection_count {
            let alignments = new_alignments
                .into_iter()
                .filter_map(|(index, indent)| {
                    self.active()
                        .selection
                        .ranges()
                        .get(index)
                        .map(|range| ListAlignment {
                            buffer: buffer_id,
                            pane,
                            revision,
                            head: range.head,
                            indent_start: self
                                .active_buffer()
                                .line_to_offset(self.active_buffer().offset_to_row(range.head))
                                + indent,
                        })
                })
                .collect();
            self.list_alignments = alignments;
        }
    }

    pub(super) fn edit_delete(&mut self) {
        if self.counted_insert.is_none() {
            self.edit_delete_unrecorded();
            return;
        }
        self.with_counted_insert_operation(
            super::counted_insert::Operation::DeleteForward,
            |app| app.edit_delete_unrecorded(),
        );
    }

    fn edit_delete_unrecorded(&mut self) {
        let buffer_id = self.active().buffer;
        let buffer = self.active_buffer();
        let len = buffer.len_chars();
        let spans = self
            .active()
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                if !range.is_empty() {
                    return Some((range.from(), range.to()));
                }
                (range.head < len).then(|| (range.head, buffer.next_grapheme(range.head)))
            })
            .collect::<Vec<_>>();
        let changes = crlf_safe_deletions(&self.buffers[buffer_id], spans);
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    pub(super) fn delete_word_backward(&mut self) {
        if self.counted_insert.is_none() {
            self.delete_word_backward_unrecorded();
            return;
        }
        self.with_counted_insert_operation(super::counted_insert::Operation::DeleteWord, |app| {
            app.delete_word_backward_unrecorded()
        });
    }

    fn delete_word_backward_unrecorded(&mut self) {
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let spans = self
            .active()
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                let line_start = buffer.line_to_offset(buffer.offset_to_row(range.head));
                let mut start = insert_word_back(buffer, range.head);
                // Clearing indentation stops here; joining lines requires a
                // separate press from column zero.
                if range.head > line_start {
                    start = start.max(line_start);
                }
                (start < range.head).then_some((start, range.head))
            })
            .collect::<Vec<_>>();
        let changes = crlf_safe_deletions(buffer, spans);
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    pub(super) fn delete_word_forward(&mut self) {
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let changes = self
            .active()
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                let end = insert_word_forward(buffer, range.head);
                (range.head < end).then(|| Change::new(range.head, end, ""))
            })
            .collect();
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    pub(super) fn delete_to_line_start(&mut self) {
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let spans = self
            .active()
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                let start = buffer.line_to_offset(buffer.offset_to_row(range.head));
                (start < range.head).then_some((start, range.head))
            })
            .collect::<Vec<_>>();
        let changes = crlf_safe_deletions(buffer, spans);
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    pub(super) fn delete_to_line_end(&mut self) {
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let changes = self
            .active()
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                let row = buffer.offset_to_row(range.head);
                let end = buffer.line_to_offset(row) + buffer.line_len(row);
                (range.head < end).then(|| Change::new(range.head, end, ""))
            })
            .collect();
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    pub(super) fn insert_indentation(&mut self, style: crate::config::IndentStyle) {
        if self.counted_insert.is_none() {
            self.insert_indentation_unrecorded(style);
            return;
        }
        self.with_counted_insert_operation(super::counted_insert::Operation::Tab(style), |app| {
            app.insert_indentation_unrecorded(style)
        });
    }

    fn insert_indentation_unrecorded(&mut self, style: crate::config::IndentStyle) {
        let width = self.active_indentation().tab_width.max(1);
        // Shift-Tab requests the other style explicitly and stays literal.
        let markdown = style == self.active_indentation().style
            && self.config.editor.smart_newline
            && self.is_markdown_document(self.active().buffer);
        let buffer = self.active_buffer();
        let selection = self.active().selection.clone();
        let indents: Vec<String> = selection
            .ranges()
            .iter()
            .map(|range| {
                let position = buffer.position_of(range.head);
                let line = buffer.line_string(position.row);
                let column = visual_column(&line, position.col, width);
                if markdown
                    && range.is_empty()
                    && position.col == line.len()
                    && line
                        .chars()
                        .all(|character| matches!(character, ' ' | '\t'))
                    && let Some(target) = preceding_list_column(buffer, position.row, width)
                    && target > column
                {
                    // Alignment can fall between tab stops even with tabs as
                    // the configured style, so use spaces to reach it exactly.
                    return " ".repeat(target - column);
                }
                match style {
                    crate::config::IndentStyle::Spaces => " ".repeat(width - column % width),
                    crate::config::IndentStyle::Tabs => "\t".to_owned(),
                }
            })
            .collect();
        let mut index = 0;
        let transaction = selection.change_by(|_| {
            let text = indents[index].clone();
            index += 1;
            Some(text)
        });
        self.edit(transaction);
    }

    pub(super) fn open_line(&mut self, above: bool) {
        let buffer_id = self.active().buffer;
        self.buffers[buffer_id].begin_undo_group();
        let buffer = &self.buffers[buffer_id];
        let mut rows: Vec<usize> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| buffer.offset_to_row(range.head))
            .collect();
        rows.sort_unstable();
        rows.dedup();

        let points: Vec<Offset> = rows
            .iter()
            .map(|row| {
                if above {
                    buffer.line_to_offset(*row)
                } else {
                    buffer.line_to_offset(*row) + buffer.line_len(*row)
                }
            })
            .collect();

        let insertions = points
            .iter()
            .zip(&rows)
            .map(|(point, row)| {
                let indent: String = buffer
                    .line_string(*row)
                    .chars()
                    .take_while(|character| matches!(character, ' ' | '\t'))
                    .collect();
                let terminator = buffer.text().line_break();
                let text = if above {
                    format!("{indent}{terminator}")
                } else {
                    format!("{terminator}{indent}")
                };
                let caret = indent.chars().count() + usize::from(!above) * terminator.len();
                (*point, text, caret)
            })
            .collect::<Vec<_>>();
        // Each caret lands after the inherited prefix, with preceding edits
        // accounted for in character offsets (including both CRLF characters).
        let mut inserted = 0;
        let heads: Vec<Offset> = insertions
            .iter()
            .map(|(point, text, caret)| {
                let head = point + inserted + caret;
                inserted += text.chars().count();
                head
            })
            .collect();

        let changes = insertions
            .into_iter()
            .map(|(point, text, _)| Change::new(point, point, text))
            .collect();
        if !self.edit(Transaction::new(changes)) {
            return;
        }
        let selection = Selection::new(heads.into_iter().map(Range::point).collect(), 0);
        self.active_mut().replace_selection(selection);
        self.append_insert = None;
        self.set_editing_role(Mode::Insert);
    }

    /// Walks the moving edge of a line selection up one row per press, for
    /// `select-line-up`.
    ///
    /// The first press only snaps each range to the lines it already touches.
    /// Every press after that moves the head row up by one. `x` and `X` do not
    /// use this: they grow the outer edges through `extend_line`.
    pub(super) fn select_line_up(&mut self) {
        let original = if self.active().selection_semantics().is_half_open() {
            self.half_open_to_inclusive(self.active().selection.clone())
        } else {
            self.active().selection.clone()
        };
        let buffer = self.active_buffer();
        let live = self.active().selection.is_linewise();
        let selection = original.transform(|range| {
            let anchor_row = buffer.offset_to_row(range.anchor);
            let mut head_row = buffer.offset_to_row(range.head);
            if live {
                head_row = head_row.saturating_sub(1);
            }
            // The anchor sits at the outer edge of its own row, so the span
            // always covers both rows in full whichever way it points.
            if head_row >= anchor_row {
                Range::new(
                    buffer.line_to_offset(anchor_row),
                    buffer.row_end_offset(head_row, false),
                )
            } else {
                Range::new(
                    buffer.row_end_offset(anchor_row, false),
                    buffer.line_to_offset(head_row),
                )
            }
        });
        self.active_mut()
            .replace_selection(selection.with_extent(SelectionExtent::Linewise));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }

    /// The operand of a doubled operator or of an operator's `j` or `k`: each
    /// caret's row with `above` rows over it and `below` rows under it. A
    /// caret with no such row is dropped. When none has one, the operator
    /// fails, as in Vim.
    pub(super) fn select_rows_for_operator(&mut self, above: usize, below: usize) {
        self.counted_insert = None;
        let original = if self.active().selection_semantics().is_half_open() {
            self.half_open_to_inclusive(self.active().selection.clone())
        } else {
            self.active().selection.clone()
        };
        let buffer = self.active_buffer();
        let Some((spans, primary)) = super::movement::grow_row_spans(
            original.ranges().iter().map(|range| {
                (
                    buffer.offset_to_row(range.from()),
                    buffer.offset_to_row(range.to()),
                )
            }),
            original.primary_index(),
            above,
            below,
            self.last_caret_row(buffer),
        ) else {
            self.fail_without_row(above > 0);
            return;
        };
        let ranges = spans
            .into_iter()
            .map(|(first, last)| {
                let start = buffer.line_to_offset(first);
                let end = buffer.row_end_offset(last, false);
                if above > 0 {
                    Range::new(end, start)
                } else {
                    Range::new(start, end)
                }
            })
            .collect();
        let selection = Selection::new(ranges, primary).with_extent(SelectionExtent::Linewise);
        // Vim's operator starts where its motion or its caret does.
        let operand_rows = selection
            .ranges()
            .iter()
            .map(|rows| {
                let first = buffer.offset_to_row(rows.from());
                let start = original
                    .ranges()
                    .iter()
                    .map(|range| range.from())
                    .find(|from| buffer.offset_to_row(*from) >= first);
                OperandRows {
                    first,
                    last: buffer.offset_to_row(rows.to()),
                    column: match start {
                        Some(start) if above > 0 => self.vertical_goal_column(start, first),
                        Some(start) => buffer.position_of(start).col,
                        None => 0,
                    },
                }
            })
            .collect();
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        pane.operand_rows = operand_rows;
        self.grammar.note_binding_effect();
    }

    /// Fails a command that needs a row above or below the caret, so that the
    /// rest of its binding does not run.
    pub(super) fn fail_without_row(&mut self, above: bool) {
        self.status(if above {
            "no line above"
        } else {
            "no line below"
        });
        self.sequence_halted = true;
    }

    /// Grow at an outer line boundary, never retract the existing selection.
    pub(super) fn extend_line(&mut self, down: bool) {
        let original = if self.active().selection_semantics().is_half_open() {
            self.half_open_to_inclusive(self.active().selection.clone())
        } else {
            self.active().selection.clone()
        };
        let buffer = self.active_buffer();
        let live = self.active().selection.is_linewise();
        let last_caret_row = self.last_caret_row(buffer);
        let selection = original.transform(|range| {
            let mut first = buffer.offset_to_row(range.from());
            let mut last = buffer.offset_to_row(range.to());
            let full = (live || !range.is_empty())
                && range.from() == buffer.line_to_offset(first)
                && range.to() == buffer.row_end_offset(last, false);
            if full {
                if down {
                    last = (last + 1).min(last_caret_row.max(last));
                } else {
                    first = first.saturating_sub(1);
                }
            }
            let start = buffer.line_to_offset(first);
            let end = buffer.row_end_offset(last, false);
            if down {
                Range::new(start, end)
            } else {
                Range::new(end, start)
            }
        });
        self.active_mut()
            .replace_selection(selection.with_extent(SelectionExtent::Linewise));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }

    pub(super) fn select_all(&mut self) {
        let buffer = self.active_buffer();
        let end = buffer.row_end_offset(buffer.last_row(), false);
        self.active_mut()
            .replace_selection(Selection::single(Range::new(0, end)));
    }

    /// `operand` if it still describes the selection.
    fn operand_rows<'a>(
        &self,
        operand: &'a [OperandRows],
        wanted: bool,
    ) -> Option<&'a [OperandRows]> {
        let buffer = self.active_buffer();
        let selection = &self.active().selection;
        let ranges = selection.ranges();
        let matches = wanted
            && selection.is_linewise()
            && operand.len() == ranges.len()
            && operand.iter().zip(ranges).all(|(rows, range)| {
                rows.first == buffer.offset_to_row(range.from())
                    && rows.last == buffer.offset_to_row(range.to())
            });
        matches.then_some(operand)
    }

    pub(super) fn collapse_selection_raw(&mut self, start: bool) {
        self.line_select = None;
        let operand = std::mem::take(&mut self.active_mut().operand_rows);
        let pane = self.active();
        let buffer = self.active_buffer();
        let operand = self.operand_rows(&operand, start);
        let mut columns = operand.iter().copied().flatten().map(|rows| rows.column);
        let selection = pane.selection.transform(|range| {
            Range::point(match columns.next() {
                Some(column) => {
                    let row = buffer.offset_to_row(range.from());
                    let column = column.min(buffer.line_len(row));
                    buffer.clamp_offset(buffer.line_to_offset(row) + column, false)
                }
                None if start => range.from(),
                None => range.head,
            })
        });
        self.active_mut().replace_selection(selection);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }

    pub(super) fn collapse_selection(&mut self) {
        // Half-open endpoints sit beyond the last selected grapheme.
        let selection = if self.active().selection_semantics().is_half_open() {
            self.half_open_to_inclusive(self.active().selection.clone())
        } else {
            self.active().selection.clone()
        };
        self.active_mut().replace_selection(selection.collapse());
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }

    pub(super) fn flip_selection(&mut self) {
        let selection = self.active().selection.flip();
        self.active_mut().replace_selection(selection);
    }

    pub(super) fn expand_syntax_selection(&mut self) -> Result<()> {
        let buffer_id = self.active().buffer;
        let pane_id = self.active_pane;
        let selection = self.active().selection.clone();
        let mode = self.mode;
        let semantics = self.active().selection_semantics();
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax is unavailable for this buffer");
            return Ok(());
        };
        let expanded = self
            .panes
            .get_mut(&pane_id)
            .unwrap()
            .syntax_history
            .expand(
                syntax,
                self.buffers[buffer_id].text(),
                &self.registry,
                &selection,
                mode,
                semantics,
            )?;
        let Some(expanded) = expanded else {
            self.status("no larger syntax selection");
            return Ok(());
        };
        let name = self.binding_mode_name();
        self.active_mut().syntax_history.remember_binding_mode(name);
        self.active_mut().replace_selection(expanded);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::HalfOpen);
        Ok(())
    }

    pub(super) fn shrink_syntax_selection(&mut self) -> Result<()> {
        let buffer_id = self.active().buffer;
        let pane_id = self.active_pane;
        let selection = self.active().selection.clone();
        let semantics = self.active().selection_semantics();
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax is unavailable for this buffer");
            return Ok(());
        };
        let binding_mode = self
            .active()
            .syntax_history
            .binding_mode()
            .map(str::to_owned);
        let result = self
            .panes
            .get_mut(&pane_id)
            .unwrap()
            .syntax_history
            .shrink(
                syntax,
                self.buffers[buffer_id].text(),
                &selection,
                semantics,
            )?;
        match result {
            ShrinkResult::Restored {
                selection,
                mode,
                semantics,
            } => {
                self.active_mut().replace_selection(selection);
                self.active_mut().mark_selection_semantics(semantics);
                self.restore_binding_mode(mode, binding_mode.as_deref());
            }
            ShrinkResult::Empty => self.status("no syntax expansion to shrink"),
            ShrinkResult::Reset(HistoryReset::Stale) => {
                self.status("syntax expansion history reset after syntax changed")
            }
            ShrinkResult::Reset(HistoryReset::Mismatch) => {
                self.status("syntax expansion history reset after selection changed")
            }
        }
        Ok(())
    }

    pub(super) fn transform_syntax_selection(
        &mut self,
        transform: SyntaxSelectionTransform,
    ) -> Result<()> {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax is unavailable for this buffer");
            return Ok(());
        };
        let selection = if self.active().selection_semantics() == SelectionSemantics::Runyte {
            self.inclusive_to_half_open(self.active().selection.clone(), true)
        } else {
            self.active().selection.clone()
        };
        let selection = transform_selection(
            syntax,
            self.buffers[buffer_id].text(),
            &self.registry,
            &selection,
            transform,
        )?;
        let Some(selection) = selection else {
            self.status(match transform {
                SyntaxSelectionTransform::Expand => "no larger syntax selection",
                SyntaxSelectionTransform::Parent => "no syntax parent",
                SyntaxSelectionTransform::FirstNamedChild => "no syntax child",
                SyntaxSelectionTransform::PreviousNamedSibling => "no previous syntax sibling",
                SyntaxSelectionTransform::NextNamedSibling => "no next syntax sibling",
            });
            return Ok(());
        };
        self.install_inclusive_syntax_selection(selection);
        Ok(())
    }

    pub(super) fn select_syntax_object(
        &mut self,
        object: SyntaxObject,
        part: SyntaxObjectPart,
    ) -> Result<()> {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax is unavailable for this buffer");
            return Ok(());
        };
        let result = select_text_object(
            syntax,
            self.buffers[buffer_id].text(),
            &self.registry,
            &self.active().selection,
            object,
            part,
        );
        let selection = match result {
            Ok(Some(selection)) => selection,
            Ok(None) => {
                self.status(format!(
                    "no enclosing {} {} text object",
                    syntax_object_label(object),
                    syntax_object_part_label(part)
                ));
                return Ok(());
            }
            Err(
                error @ (SyntaxError::UnsupportedTextObject { .. }
                | SyntaxError::TextObjectQueryFailed { .. }),
            ) => {
                self.mark_unavailable(error.to_string());
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        self.install_inclusive_syntax_selection(selection);
        Ok(())
    }

    pub(super) fn select_delimiter(
        &mut self,
        pair: Option<DelimiterPair>,
        part: SyntaxObjectPart,
    ) -> Result<()> {
        let buffer_id = self.active().buffer;
        let selection = select_delimiter(
            self.syntax[buffer_id].as_ref(),
            self.buffers[buffer_id].text(),
            &self.registry,
            &self.half_open_object_selection(),
            pair,
            part,
        )?;
        let Some(selection) = selection else {
            self.status("no enclosing delimiter pair");
            return Ok(());
        };
        self.install_inclusive_syntax_selection(selection);
        Ok(())
    }

    pub(super) fn select_tag_object(&mut self, part: TextObjectPart, count: usize) {
        let text = self.active_buffer().text();
        let visual = self.mode == Mode::Select;
        let source = self.active().selection.clone();
        let requests: Vec<_> = source
            .ranges()
            .iter()
            .map(|&range| {
                if visual && source.is_linewise() {
                    Range::point(range.head)
                } else if visual && range.is_empty() {
                    Range::new(range.head, text.next_grapheme(range.head))
                } else {
                    self.half_open_object_range(range)
                }
            })
            .collect();
        // A shared budget prevents many carets multiplying the bounded scan
        // into unbounded input latency. Refuse before installing any result.
        let work = requests.iter().try_fold(0usize, |work, range| {
            let span = text_object::Span::new(range.from(), range.to());
            let cost = text_object::tag_scan_cost(text, span)?;
            work.checked_add(cost)
                .filter(|work| *work <= 3 * text_object::PAIR_REACH)
        });
        if work.is_none() {
            self.action_failed("tag selection exceeds the scan budget");
            return;
        }
        let mut found = false;
        let mut requests = requests.into_iter();
        let selection = source.transform(|original| {
            let range = requests.next().unwrap();
            match text_object::enclosing_tag(
                text,
                text_object::Span::new(range.from(), range.to()),
                part,
                count,
            ) {
                Some(span) => {
                    found = true;
                    if range.anchor > range.head {
                        Range::new(span.to, span.from)
                    } else {
                        Range::new(span.from, span.to)
                    }
                }
                None => {
                    let (from, to) = self.operative_range(&original);
                    if original.anchor > original.head {
                        Range::new(to, from)
                    } else {
                        Range::new(from, to)
                    }
                }
            }
        });
        if !found {
            self.action_failed("no enclosing tag pair");
            return;
        }
        if visual {
            self.enter_mode_preserving_selection(Mode::Select);
        }
        self.install_inclusive_syntax_selection(selection);
    }

    /// Selects the word under each caret, read from the text alone, so it
    /// works in every buffer whether or not a grammar covers it.
    ///
    /// With `keep_indent` it leaves the whitespace a row starts with, unless
    /// the caret is in it.
    pub(super) fn select_word_object(
        &mut self,
        long: bool,
        part: TextObjectPart,
        count: usize,
        keep_indent: bool,
    ) {
        let text = self.active_buffer().text();
        let word = |head: Offset| {
            let mut span = text_object::word(text, head, long, part, count)?;
            let row = text.offset_to_row(head);
            if keep_indent && span.from == text.line_to_offset(row) {
                let word = super::movement::first_non_blank(self.active_buffer(), row);
                if head >= word {
                    span.from = word;
                }
            }
            Some(span)
        };
        let mut found = false;
        // The word is looked up under the caret the person sees, which for a
        // range holding text is its last character rather than the offset one
        // past it that the half-open reading ends at; reading it from there
        // would make asking again step onto the run after the word. A range
        // with no word under its caret is kept in its half-open reading so it
        // survives the conversion back to Runyte's inclusive ranges.
        let selection = self
            .active()
            .selection
            .transform(|range| match word(range.head) {
                Some(span) => {
                    found = true;
                    Range::new(span.from, span.to)
                }
                None => self.half_open_object_range(range),
            });
        if !found {
            self.status("no word under the cursor");
            self.sequence_halted = true;
            return;
        }
        self.install_inclusive_syntax_selection(selection);
    }

    /// Selects the paragraph under each caret as whole lines, the way `x`
    /// selects them, so `d`, `y`, and `p` treat it as lines rather than as the
    /// characters between its first and last. Read from the text alone, so it
    /// works in every buffer.
    pub(super) fn select_paragraph(&mut self, part: TextObjectPart) {
        let buffer = self.active_buffer();
        let text = buffer.text();
        let mut found = false;
        let selection = self.active().selection.transform(|range| {
            let row = buffer.offset_to_row(range.head);
            let Some((first, last)) = text_object::paragraph_rows(text, row, part) else {
                return range;
            };
            found = true;
            Range::new(
                buffer.line_to_offset(first),
                buffer.row_end_offset(last, false),
            )
        });
        if !found {
            self.status("no paragraph in an empty buffer");
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection.with_extent(SelectionExtent::Linewise));
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        self.grammar.note_binding_effect();
    }

    /// The active selection as the half-open spans a text object compares
    /// itself against.
    ///
    /// A range holding text is inclusive under Runyte semantics, so its last
    /// character is added back; without that, an object already selected would
    /// read as smaller than itself and asking again could not grow past it. A
    /// bare caret stays empty, which object lookups read as "the character
    /// under the caret" rather than as a one-character selection to grow from.
    fn half_open_object_selection(&self) -> Selection {
        self.active()
            .selection
            .transform_coordinates(|range| self.half_open_object_range(range))
    }

    fn half_open_object_range(&self, range: Range) -> Range {
        if range.is_empty() || self.active().selection_semantics() != SelectionSemantics::Runyte {
            return range;
        }
        let buffer = self.active_buffer();
        if range.anchor <= range.head {
            Range::new(range.anchor, buffer.next_grapheme(range.head))
        } else {
            Range::new(buffer.next_grapheme(range.anchor), range.head)
        }
    }

    /// Installs exact half-open syntax bounds using Runyte's visible inclusive
    /// cursor convention whenever the range contains text. An empty range must
    /// remain half-open: a Runyte point denotes the character under the caret
    /// rather than an empty operative span.
    fn install_inclusive_syntax_selection(&mut self, selection: Selection) {
        let nonempty = selection.ranges().iter().all(|range| !range.is_empty());
        let (selection, semantics) = if nonempty {
            (
                self.half_open_to_inclusive(selection),
                SelectionSemantics::Runyte,
            )
        } else {
            (selection, SelectionSemantics::HalfOpen)
        };
        self.active_mut().replace_selection(selection);
        self.active_mut().mark_selection_semantics(semantics);
        // Finding an object succeeds even when it is already selected (a
        // one-character word is represented by the same inclusive point).
        // Do not confuse that outcome with a boundary motion or failed lookup.
        self.grammar.note_binding_effect();
    }

    pub(super) fn navigate_syntax_object(
        &mut self,
        object: SyntaxObject,
        forward: bool,
    ) -> Result<()> {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax is unavailable for this buffer");
            return Ok(());
        };
        let result = navigate_text_object(
            syntax,
            self.buffers[buffer_id].text(),
            &self.registry,
            &self.active().selection,
            object,
            forward,
            self.motion_extends(),
        );
        let selection = match result {
            Ok(Some(selection)) => selection,
            Ok(None) => {
                self.status(format!(
                    "no {} syntax {}",
                    if forward { "next" } else { "previous" },
                    syntax_object_label(object)
                ));
                return Ok(());
            }
            Err(
                error @ (SyntaxError::UnsupportedTextObject { .. }
                | SyntaxError::TextObjectQueryFailed { .. }),
            ) => {
                self.mark_unavailable(error.to_string());
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        self.active_mut().replace_selection(selection);
        Ok(())
    }

    /// Opens the immediate Tree-sitter outline through the shared picker.
    ///
    /// Picker actions retain only Runyte-owned, revision-tagged ranges. The
    /// parser is consulted again on activation, so an intervening edit cannot
    /// turn an old result into a jump to unrelated text.
    pub(super) fn toggle_syntax_fold(&mut self) {
        let pane_id = self.active_pane;
        let buffer_id = self.panes[&pane_id].buffer;
        let cursor_row = self.panes[&pane_id].cursor(&self.buffers[buffer_id]).row;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax folds are unavailable for this buffer");
            return;
        };
        let list = match syntax.folds(self.buffers[buffer_id].text(), &self.registry) {
            Ok(list) => list,
            Err(error) => {
                self.mark_unavailable(format!("syntax folds are unavailable: {error}"));
                return;
            }
        };
        let candidates = list
            .items
            .iter()
            .filter_map(|item| {
                let range = syntax
                    .resolve_fold_range(self.buffers[buffer_id].text(), item.range)
                    .ok()?;
                let from = self.buffers[buffer_id].position_of(range.from);
                let to = self.buffers[buffer_id].position_of(range.to);
                (cursor_row >= from.row && cursor_row < to.row).then_some((
                    item.range,
                    from.row,
                    to.row.saturating_sub(from.row),
                ))
            })
            .collect::<Vec<_>>();
        let collapsed = self.panes[&pane_id]
            .folds
            .collapsed
            .iter()
            .copied()
            .collect::<HashSet<_>>();
        // When nested ranges share one visible anchor, the widest collapsed
        // range is the effective fold the user can see. Opening a smaller
        // hidden child first would leave the screen unchanged.
        let candidate = candidates
            .iter()
            .copied()
            .filter(|(range, _, _)| collapsed.contains(range))
            .min_by_key(|(_, anchor, size)| {
                (usize::from(*anchor != cursor_row), std::cmp::Reverse(*size))
            })
            .or_else(|| {
                candidates
                    .into_iter()
                    .min_by_key(|(_, anchor, size)| (usize::from(*anchor != cursor_row), *size))
            });
        let Some((candidate, anchor_row, _)) = candidate else {
            self.status(format!(
                "no syntax fold at the cursor{}",
                fold_degradation_suffix(list.issues.len(), list.truncated)
            ));
            return;
        };
        let pane = self.panes.get_mut(&pane_id).unwrap();
        if let Some(index) = pane
            .folds
            .collapsed
            .iter()
            .position(|fold| *fold == candidate)
        {
            pane.folds.collapsed.remove(index);
            self.status(format!(
                "syntax fold opened{}",
                fold_degradation_suffix(list.issues.len(), list.truncated)
            ));
        } else {
            pane.folds.collapsed.push(candidate);
            let head = self.buffers[buffer_id].line_to_offset(anchor_row);
            self.panes
                .get_mut(&pane_id)
                .unwrap()
                .replace_selection(Selection::point(head));
            self.status(format!(
                "syntax fold closed{}",
                fold_degradation_suffix(list.issues.len(), list.truncated)
            ));
        }
    }

    pub(super) fn fold_all_syntax(&mut self) {
        let pane_id = self.active_pane;
        let buffer_id = self.panes[&pane_id].buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("syntax folds are unavailable for this buffer");
            return;
        };
        let list = match syntax.folds(self.buffers[buffer_id].text(), &self.registry) {
            Ok(list) => list,
            Err(error) => {
                self.mark_unavailable(format!("syntax folds are unavailable: {error}"));
                return;
            }
        };
        let count = list.items.len();
        let issue_count = list.issues.len();
        let truncated = list.truncated;
        self.panes.get_mut(&pane_id).unwrap().folds.collapsed =
            list.items.into_iter().map(|item| item.range).collect();
        let cursor_row = self.cursor_position().row;
        if let Some(anchor) = self
            .resolved_folds(pane_id)
            .into_iter()
            .filter(|fold| fold.hides(cursor_row))
            .map(|fold| fold.anchor_row)
            .max()
        {
            let head = self.buffers[buffer_id].line_to_offset(anchor);
            self.panes
                .get_mut(&pane_id)
                .unwrap()
                .replace_selection(Selection::point(head));
        }
        self.status(format!(
            "folded {count} syntax region(s){}",
            fold_degradation_suffix(issue_count, truncated)
        ));
    }

    pub(super) fn unfold_all_syntax(&mut self) {
        let count = self.active().folds.collapsed.len();
        self.active_mut().folds.clear();
        self.status(format!("unfolded {count} syntax region(s)"));
    }

    pub(super) fn open_document_outline(&mut self) -> Result<()> {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.mark_unavailable("document outline is unavailable for this buffer");
            return Ok(());
        };
        let outline = match syntax.outline(self.buffers[buffer_id].text(), &self.registry) {
            Ok(outline) => outline,
            Err(
                error @ (SyntaxError::UnsupportedOutline { .. }
                | SyntaxError::OutlineQueryFailed { .. }),
            ) => {
                self.mark_unavailable(error.to_string());
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        let status = outline_status(&outline);
        if outline.items.is_empty() {
            self.status(status.unwrap_or_else(|| "document outline is empty".to_owned()));
            return Ok(());
        }

        // Outline parents precede their children. Retain each row's depth
        // even when filtering hides its ancestors, and bound padding so deep
        // source nesting still leaves room for the name.
        let mut depths = Vec::with_capacity(outline.items.len());
        let items = outline
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let depth = item.parent.map_or(0, |parent| depths[parent] + 1);
                depths.push(depth);
                let label = format!("{}{}", "  ".repeat(depth.min(16)), item.name);
                let detail = outline_item_detail(&outline.items, index);
                PickerItem::searchable(label, &detail, format!("{} {detail}", item.name), index)
            })
            .collect();
        self.list_actions = outline
            .items
            .iter()
            .map(|item| ListAction::SyntaxOutline {
                buffer: buffer_id,
                target: item.target,
            })
            .collect();
        self.list = Some(ListPicker::new("Document outline", items).with_primary_action("jump"));
        if let Some(status) = status {
            self.status(status);
        }
        Ok(())
    }

    pub(crate) fn active_syntax_outline(&self) -> Result<Option<Outline>, SyntaxError> {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            return Ok(None);
        };
        syntax
            .outline(self.buffers[buffer_id].text(), &self.registry)
            .map(Some)
    }

    pub(super) fn jump_to_syntax_outline(&mut self, buffer: usize, target: SyntaxSelectionRange) {
        if self.closed_buffers.contains(&buffer) {
            self.mark_unavailable("document outline is stale; its buffer was closed");
            return;
        }
        let Some(syntax) = self.syntax.get(buffer).and_then(Option::as_ref) else {
            self.mark_unavailable("document outline is stale; syntax is unavailable");
            return;
        };
        let range = match syntax.resolve_selection_range(self.buffers[buffer].text(), target) {
            Ok(range) => range,
            Err(SyntaxError::StaleRevision { .. } | SyntaxError::ForeignDocument) => {
                self.mark_unavailable("document outline is stale; reopen it");
                return;
            }
            Err(error) => {
                self.action_failed(error.to_string());
                return;
            }
        };
        self.push_jump();
        let selection = if range.to > range.from {
            Selection::single(Range::new(range.from, range.to - 1))
        } else {
            Selection::point(range.from)
        };
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        pane.preserve_scroll = false;
    }

    /// Moves each caret to the bracket matching the one under it.
    pub(super) fn match_bracket(&mut self) {
        let buffer_id = self.active().buffer;
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.action_failed("no syntax tree for this buffer");
            return;
        };
        let text = self.buffers[buffer_id].text();
        let extend = self.motion_extends();
        let mut matched = false;
        let selection = self.active().selection.transform(|range| {
            let Some(target) = syntax.matching_bracket(text, range.head) else {
                return range;
            };
            matched = true;
            if extend {
                range.extend_to(target)
            } else {
                Range::point(target)
            }
        });
        if !matched {
            self.action_failed("no matching bracket");
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.preserve_scroll = false;
    }

    /// Text-only bracket motion, available even without a syntax tree.
    pub(super) fn match_pair(&mut self) {
        let text = self.buffers[self.active().buffer].text();
        let extend = self.motion_extends();
        let mut matched = false;
        let selection = self.active().selection.transform(|range| {
            let Some(target) = crate::text_object::matching_pair(text, range.head) else {
                return range;
            };
            let target = text.grapheme_floor(target);
            matched = true;
            if extend {
                range.extend_to(target)
            } else {
                Range::point(target)
            }
        });
        if !matched {
            self.action_failed("no matching delimiter");
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.preserve_scroll = false;
    }

    // -- Multi-selection commands -----------------------------------------

    pub(super) fn keep_primary_selection(&mut self) {
        let selection = self.active().selection.keep_primary();
        self.active_mut().replace_selection(selection);
        self.status("kept primary selection");
    }

    pub(super) fn remove_primary_selection(&mut self) {
        if self.active().selection.len() == 1 {
            self.action_failed("only one selection");
            return;
        }
        let selection = self.active().selection.remove_primary();
        self.active_mut().replace_selection(selection);
    }

    /// `(` and `)`: choose which of the ranges leads.
    ///
    /// Rotating does not change what the ranges are, so a pristine search
    /// result is still one: the presentation is re-stamped onto the new
    /// revision instead of being let go, and the matches stay drawn as
    /// matches with one of them primary. Every other selection change is a
    /// motion, where the ranges really have stopped being the search's.
    pub(super) fn rotate_selection(&mut self, forward: bool) {
        let pristine = self.pristine_search_selection(self.active_pane);
        let selection = self.active().selection.rotate(forward);
        self.active_mut().replace_selection(selection);
        if !pristine {
            return;
        }
        self.search_selection = Some(SearchSelectionPresentation {
            pane: self.active_pane,
            revision: self.active().selection_revision,
        });
        let index = self.active().selection.primary_index();
        let count = self.active().selection.len();
        self.status(format!(
            "match {}/{count} (all selected): {}",
            index + 1,
            self.search.pattern
        ));
    }

    /// Rotates the text held by the selections as one transaction.
    pub(super) fn rotate_selection_contents(&mut self, forward: bool) {
        let spans = self.operative_edit_spans();
        if spans.len() < 2 {
            self.action_failed("rotating contents needs at least two selections");
            return;
        }
        let buffer = self.active_buffer();
        let values: Vec<String> = spans
            .iter()
            .map(|(from, to)| buffer.slice(*from, *to))
            .collect();
        let changes = spans
            .iter()
            .enumerate()
            .map(|(index, (from, to))| {
                let source = if forward {
                    (index + values.len() - 1) % values.len()
                } else {
                    (index + 1) % values.len()
                };
                Change::new(*from, *to, values[source].clone())
            })
            .collect();
        self.edit(Transaction::new(changes));
    }

    /// Leaves one bare cursor per selected line, at the line's start or end.
    ///
    /// This is the select-lines-then-type gesture: the cursors are collapsed
    /// rather than covering their lines, so the `i` or `a` that follows edits
    /// every line at once instead of replacing them.
    pub(super) fn split_selection_at_line_edges(&mut self, at_end: bool) {
        let buffer = self.active_buffer();
        let Some(selection) = self.active().selection.flat_transform(|range| {
            let (from, to) = self.inclusive_operative_range(&range);
            if from == to {
                return vec![range];
            }
            let first = buffer.offset_to_row(from);
            let last = buffer.offset_to_row(to.saturating_sub(1));
            (first..=last)
                .map(|row| {
                    let start = buffer.line_to_offset(row);
                    Range::point(if at_end {
                        start + buffer.line_len(row)
                    } else {
                        start
                    })
                })
                .collect()
        }) else {
            return;
        };
        self.active_mut().replace_selection(selection);
    }

    /// Adds a caret on the nearest row above or below every current caret that
    /// holds a character at the caret's own column.
    ///
    /// A row qualifies only when the column is *occupied*, not merely reachable:
    /// a row exactly as long as the column ends one character short, and putting
    /// the caret there would silently slide it left onto the last character.
    /// That shifted column then seeded the next `C`, so one short row bent every
    /// caret after it. Requiring an occupied column keeps the column exact, and
    /// rows that cannot hold it are skipped rather than approximated —
    /// `copy_selection_padded` is the command that widens them instead.
    pub(super) fn copy_selection(&mut self, down: bool) {
        let buffer = self.active_buffer();
        let last_row = buffer.last_row();
        let mut added = Vec::new();
        for range in self.active().selection.ranges() {
            let position = buffer.position_of(range.head);
            // Skip past rows too short to hold the column, rather than giving
            // up at the first one.
            let candidate = if down {
                (position.row + 1..=last_row).find(|row| buffer.line_len(*row) > position.col)
            } else {
                (0..position.row)
                    .rev()
                    .find(|row| buffer.line_len(*row) > position.col)
            };
            let Some(row) = candidate else {
                continue;
            };
            // In range by construction: the row is longer than the column, so
            // the caret lands on a character and needs no clamping.
            added.push(Range::point(buffer.line_to_offset(row) + position.col));
        }
        if added.is_empty() {
            self.action_failed("no room for another cursor");
            return;
        }
        let mut ranges = self.active().selection.ranges().to_vec();
        let primary = self.active().selection.primary_index();
        ranges.extend(added);
        self.active_mut()
            .replace_selection(Selection::new(ranges, primary));
    }

    /// Adds a caret on the adjacent row for every current caret, extending
    /// short rows with spaces so the new caret reaches the same display column.
    ///
    /// Padding is collected per row before any edit is applied, so several
    /// carets landing on one short row widen it once rather than compounding,
    /// and the whole thing stays a single undo step.
    pub(super) fn copy_selection_padded(&mut self, down: bool) {
        let buffer = self.active_buffer();
        let last_row = buffer.last_row();
        let tab_width = self.active_indentation().tab_width;
        let mut additions = Vec::new();
        let mut padding: BTreeMap<usize, usize> = BTreeMap::new();

        for range in self.active().selection.ranges() {
            let position = buffer.position_of(range.head);
            let Some(row) = (if down {
                (position.row < last_row).then(|| position.row + 1)
            } else {
                position.row.checked_sub(1)
            }) else {
                continue;
            };
            let target = visual_column(&buffer.line_string(position.row), position.col, tab_width);
            let line = buffer.line_string(row);
            let width = visual_column(&line, line.chars().count(), tab_width);
            if width <= target {
                padding
                    .entry(row)
                    .and_modify(|existing| *existing = (*existing).max(target + 1 - width))
                    .or_insert(target + 1 - width);
            }
            additions.push((row, target));
        }

        if additions.is_empty() {
            self.action_failed("no room for another cursor");
            return;
        }

        let changes = padding
            .into_iter()
            .map(|(row, spaces)| {
                let end = buffer.line_to_offset(row) + buffer.line_len(row);
                Change::new(end, end, " ".repeat(spaces))
            })
            .collect();
        self.edit(Transaction::new(changes));

        let buffer = self.active_buffer();
        let mut ranges = self.active().selection.ranges().to_vec();
        let primary = self.active().selection.primary_index();
        ranges.extend(additions.into_iter().map(|(row, target)| {
            let line = buffer.line_string(row);
            let column = column_at_visual_column(&line, target, tab_width);
            Range::point(buffer.line_to_offset(row) + column)
        }));
        self.active_mut()
            .replace_selection(Selection::new(ranges, primary));
    }

    /// Keeps or removes ranges whose text matches `pattern`.
    ///
    /// The pattern is typed at the command's own prompt rather than inherited
    /// from the last search: filtering an existing multi-selection and finding
    /// text are separate questions, and tying them together meant the answer to
    /// one silently decided the other.
    pub(super) fn filter_selections(&mut self, keep: bool, pattern: &str) {
        let pattern = match Regex::new(pattern) {
            Ok(pattern) => pattern,
            Err(error) => {
                self.action_failed(format!("invalid regular expression: {error}"));
                return;
            }
        };
        let buffer = self.active_buffer();
        let filtered = self.active().selection.retain(|range| {
            let (from, to) = self.inclusive_operative_range(range);
            pattern.is_match(&buffer.slice(from, to)) == keep
        });
        match filtered {
            Some(selection) => {
                let count = selection.len();
                self.active_mut().replace_selection(selection);
                self.status(format!("{count} selections"));
            }
            None => self.action_failed("that would remove every selection"),
        }
    }

    /// Trims leading and trailing whitespace from every selection.
    pub(super) fn trim_selections(&mut self) {
        let buffer = self.active_buffer();
        let selection = self.active().selection.transform(|range| {
            let (from, to) = self.inclusive_operative_range(&range);
            let mut start = from;
            let mut end = to;
            while start < end && buffer.char_at(start).is_some_and(char::is_whitespace) {
                start += 1;
            }
            while end > start && buffer.char_at(end - 1).is_some_and(char::is_whitespace) {
                end -= 1;
            }
            if start >= end {
                // Nothing but whitespace: there is no span left to select, so
                // the range collapses to a caret rather than staying as it was.
                return Range::point(from);
            }
            Range::new(start, end.saturating_sub(1).max(start))
        });
        self.active_mut().replace_selection(selection);
    }

    /// Deletes trailing spaces and tabs from every line the selection touches.
    ///
    /// Unlike [`Self::trim_selections`] this changes the text, and it works a
    /// line at a time rather than a range at a time: what the selection picks
    /// out is which lines to trim, not which characters to remove. That is
    /// what makes `%` then `_` strip the whole buffer. Leading whitespace is
    /// left alone so indentation survives, which also means a line holding
    /// nothing but whitespace is emptied outright.
    pub(super) fn trim_trailing_whitespace_in_selection(&mut self) {
        let buffer = self.active_buffer();
        let half_open = self.active().selection_semantics().is_half_open();
        let mut rows: Vec<usize> = self
            .active()
            .selection
            .ranges()
            .iter()
            .flat_map(|range| {
                let last = if half_open && !range.is_empty() {
                    range.to() - 1
                } else {
                    range.to()
                };
                buffer.offset_to_row(range.from())..=buffer.offset_to_row(last)
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let changes = trailing_whitespace_changes(buffer, rows.into_iter());
        let count = changes.len();
        if self.edit(Transaction::new(changes)) {
            self.status(format!(
                "trimmed trailing whitespace from {count} line{}",
                if count == 1 { "" } else { "s" }
            ));
        } else {
            self.status("no trailing whitespace in the selected lines");
        }
    }

    pub(super) fn hard_wrap_selections(&mut self, width: usize) {
        let buffer = self.active_buffer();
        let ending = buffer.text().line_ending().unwrap_or(LineEnding::Lf);
        let changes = self
            .operative_edit_spans()
            .into_iter()
            .filter_map(|(from, to)| {
                let original = buffer.slice(from, to);
                let wrapped = crate::wrap::hard_wrap(&original, width, ending);
                (wrapped != original).then(|| Change::new(from, to, wrapped))
            })
            .collect();
        if self.edit(Transaction::new(changes)) {
            self.status(format!("hard-wrapped selection to {width} characters"));
        } else {
            self.status("selection already fits the hard-wrap width");
        }
    }

    pub(super) fn reflow_selections(&mut self, width: usize) {
        let kind = match buffer_language(self.active_buffer(), &self.registry)
            .map(|language| self.registry.language_name(language))
        {
            Some("markdown") => crate::wrap::ReflowKind::Markdown,
            Some(_) => crate::wrap::ReflowKind::Source,
            // A scratchpad that names no language reads as Markdown when
            // `editor.scratch_markdown` is on. The same question decides what
            // `?` renders, so reflow and rendering cannot disagree about what
            // the scratchpad is.
            None if self.scratch_reads_as_markdown(self.active().buffer) => {
                crate::wrap::ReflowKind::Markdown
            }
            None => crate::wrap::ReflowKind::Plain,
        };
        let buffer = self.active_buffer();
        let ending = buffer.text().line_ending().unwrap_or(LineEnding::Lf);
        let changes = self
            .operative_edit_spans()
            .into_iter()
            .filter_map(|(from, to)| {
                let original = buffer.slice(from, to);
                let reflowed = crate::wrap::reflow(&original, width, kind, ending);
                (reflowed != original).then(|| Change::new(from, to, reflowed))
            })
            .collect();
        if self.edit(Transaction::new(changes)) {
            self.status(format!("reflowed selection to {width} characters"));
        } else {
            self.status("selection is already reflowed");
        }
    }

    /// Replaces every line break inside every selection with `delimiter`.
    ///
    /// Acts strictly on what is selected, as the other selection-wide text
    /// transforms do: a selection covering one line has no break to remove and
    /// is left alone rather than reaching for the line below it. Deciding which
    /// breaks those are is this function's job rather than `join_lines`'s,
    /// because it needs the selection the span came from:
    ///
    /// - Under Runyte semantics a span carries no line terminator of its own, so
    ///   one at the end can only be the break before a selected empty last row,
    ///   and joining it is the whole point. The exception is a bare caret on an
    ///   empty row, whose span `operative_span` widens over that row's
    ///   terminator so `d` can delete the row; nothing is selected there to
    ///   join, so those ranges are dropped.
    /// - A half-open span, which a pointer drag produces, ends *at* the row
    ///   after it. Its final terminator belongs to the last selected row, and
    ///   removing it would pull up a row nobody selected, so it is held back
    ///   out of the change.
    pub(super) fn join_selections(&mut self, delimiter: &str) {
        let buffer = self.active_buffer();
        let half_open = self.active().selection_semantics().is_half_open();
        // `operative_spans` maps the ranges one for one and in order, so the two
        // stay aligned.
        let spans = self
            .active()
            .selection
            .ranges()
            .iter()
            .zip(self.operative_spans())
            .filter(|(range, _)| !range.is_empty())
            .map(|(_, span)| span)
            .collect();
        let spans = if self.active().selection.mode_imposed_linewise() {
            merge_operative_spans(spans)
        } else {
            spans
        };
        let changes = spans
            .into_iter()
            .filter_map(|(from, to)| {
                let to = if half_open {
                    without_trailing_line_terminator(buffer, from, to)
                } else {
                    to
                };
                let original = buffer.slice(from, to);
                let joined = crate::wrap::join_lines(&unpaired(buffer, &original), delimiter);
                (joined != original).then(|| Change::new(from, to, joined))
            })
            .collect();
        if self.edit(Transaction::new(changes)) {
            if delimiter.is_empty() {
                self.status("joined the selected lines");
            } else {
                self.status(format!("joined the selected lines with {delimiter:?}"));
            }
        } else {
            self.status("selection holds no line break to join");
        }
    }

    /// Joins the rows each selection touches with a single space, the way Vim's
    /// and Helix's `J` do.
    ///
    /// Unlike `join_selections`, a selection that touches one row — a bare
    /// caret included — pulls up the row below it, because that is what `J` is
    /// pressed for. The rows a selection touches are read as `join_selections`
    /// reads its span, so the two commands agree on which breaks a multi-row
    /// selection covers. Joining whole rows rather than the span itself changes
    /// nothing in the result, since only the whitespace against a removed break
    /// is touched; it is what lets overlapping row runs from several cursors be
    /// merged into one change instead of conflicting.
    pub(super) fn join_lines(&mut self) {
        let buffer = self.active_buffer();
        let changes = self
            .joined_rows(1)
            .into_iter()
            .filter_map(|(first, last)| {
                let from = buffer.line_to_offset(first);
                let to = buffer.line_to_offset(last) + buffer.line_len(last);
                let original = buffer.slice(from, to);
                let joined = crate::wrap::join_lines_with_space(&unpaired(buffer, &original));
                (joined != original).then(|| Change::new(from, to, joined))
            })
            .collect();
        if self.edit(Transaction::new(changes)) {
            self.status("joined the lines");
        } else {
            self.note_change_refused();
            self.status("no line below to join");
        }
    }

    /// Vim's `J`: as `join_lines`, with a count as the number of rows to join
    /// where the selection is within one row, blanks at the end of a row kept,
    /// and each caret left where the last row was joined.
    pub(super) fn join_lines_down(&mut self, count: usize) {
        let buffer = self.active_buffer();
        let runs = self.joined_rows(count);
        let joins: Vec<Vec<Change>> = runs
            .iter()
            .map(|&(first, last)| vim_join(buffer, first, last))
            .collect();
        let transaction = Transaction::new(joins.iter().flatten().cloned().collect());
        let selection = self.active().selection.transform(|range| {
            let row = buffer.offset_to_row(range.from());
            let run = runs.partition_point(|(_, last)| *last < row);
            let joined = runs.get(run).is_some_and(|(first, _)| *first <= row);
            match joined.then(|| joins[run].last()).flatten() {
                Some(join) => Range::point(transaction.map_offset(join.from, Assoc::Before)),
                None => range.map(&transaction),
            }
        });
        if !self.edit(transaction) {
            self.note_change_refused();
            self.status("no line below to join");
            return;
        }
        let buffer = self.active_buffer();
        let selection = selection.transform(|range| {
            if range.is_empty() {
                Range::point(buffer.clamp_offset(range.head, false))
            } else {
                range
            }
        });
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        self.status("joined the lines");
    }

    /// The runs of rows a join takes: those each selection touches, or where
    /// that is one row, `count` rows from it, two at least. Runs that share a
    /// row are one run.
    ///
    /// The empty row after a final line terminator is not a row to pull up:
    /// joining it would take the file's last newline away.
    fn joined_rows(&self, count: usize) -> Vec<(usize, usize)> {
        let below = count.max(2) - 1;
        let buffer = self.active_buffer();
        let half_open = self.active().selection_semantics().is_half_open();
        let last_row = buffer.last_row();
        let last_joinable_row = if last_row > 0 && buffer.line_len(last_row) == 0 {
            last_row - 1
        } else {
            last_row
        };
        let mut runs: Vec<(usize, usize)> = self
            .active()
            .selection
            .ranges()
            .iter()
            .zip(self.operative_spans())
            .filter_map(|(range, (from, to))| {
                let (first, last) = if range.is_empty() {
                    let row = buffer.offset_to_row(range.head);
                    (row, row)
                } else {
                    let to = if half_open {
                        without_trailing_line_terminator(buffer, from, to)
                    } else {
                        to
                    };
                    let last = buffer.offset_to_row(to).min(last_joinable_row);
                    (buffer.offset_to_row(from), last)
                };
                if first < last {
                    Some((first, last))
                } else {
                    (first < last_joinable_row)
                        .then_some((first, first.saturating_add(below).min(last_joinable_row)))
                }
            })
            .collect();
        runs.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(runs.len());
        for (first, last) in runs {
            match merged.last_mut() {
                Some((_, previous_last)) if first <= *previous_last => {
                    *previous_last = (*previous_last).max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        merged
    }

    /// Aligns the columns of the table each selection covers.
    ///
    /// Alone among the selection-wide text transforms this widens each span to
    /// whole rows first, and folds together the spans that widening brings onto
    /// the same rows. A table row is a row from its opening `|` to its close, so
    /// a selection landing mid-row would otherwise be read as prose and refused
    /// — and `x` is not the only way people reach for a run of lines. Widening
    /// never reaches past the last selected row, so the rest of a table below
    /// the selection stays as it was.
    ///
    /// Nothing is edited unless every selection holds a table. A partial success
    /// would leave the person guessing which of their selections the status line
    /// was talking about, and the refusal is the whole point of the command
    /// noticing that a table is not there.
    pub(super) fn format_selected_tables(&mut self) {
        let tab_width = self.active_indentation().tab_width;
        let formatted = {
            let buffer = self.active_buffer();
            merged_line_spans(buffer, self.operative_edit_spans())
                .into_iter()
                .map(|(from, to)| {
                    let original = buffer.slice(from, to);
                    crate::table::format_table(&original, tab_width)
                        .map(|formatted| (from, to, original, formatted))
                })
                // Short-circuits on the first span that is not a table, so a
                // refusal costs nothing further.
                .collect::<Option<Vec<_>>>()
        };
        let Some(formatted) = formatted else {
            self.action_failed("no table detected in the selected lines");
            return;
        };
        let changes = formatted
            .into_iter()
            .filter(|(_, _, original, formatted)| formatted != original)
            .map(|(from, to, _, formatted)| Change::new(from, to, formatted))
            .collect();
        if self.edit(Transaction::new(changes)) {
            self.status("aligned the table columns");
        } else {
            self.status("the table columns are already aligned");
        }
    }

    /// Pads every selection's line so all selections start at the same column.
    pub(super) fn align_selections(&mut self) {
        let buffer = self.active_buffer();
        let columns: Vec<usize> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                let position = buffer.position_of(range.from());
                visual_column(
                    &buffer.line_string(position.row),
                    position.col,
                    self.active_indentation().tab_width,
                )
            })
            .collect();
        let Some(target) = columns.iter().copied().max() else {
            return;
        };
        let changes: Vec<Change> = self
            .active()
            .selection
            .ranges()
            .iter()
            .zip(&columns)
            .filter(|(_, column)| **column < target)
            .map(|(range, column)| {
                let padding = " ".repeat(target - column);
                Change::new(range.from(), range.from(), padding)
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        self.edit(Transaction::new(changes));
    }

    /// Concatenated text of every operative span, with `separator` between
    /// them when there is more than one selection.
    pub(super) fn selection_text(&self, separator: &str) -> String {
        let buffer = self.active_buffer();
        self.text_spans()
            .into_iter()
            .map(|(from, to)| buffer.slice(from, to))
            .collect::<Vec<_>>()
            .join(separator)
    }

    /// The selections as a register holds them. The line break between two is
    /// the buffer's own, so that a return one of them ends with stays apart
    /// from it.
    fn yanked_text(&self) -> String {
        self.selection_text(self.active_buffer().text().line_break())
    }

    fn directory_register(
        &self,
        mode: TransferMode,
        allow_caret: bool,
    ) -> Result<Option<DirectoryRegister>> {
        if !self.active_buffer().is_directory() {
            return Ok(None);
        }
        let buffer = self.active_buffer();
        let mut rows = Vec::new();
        for range in self.active().selection.ranges() {
            if range.is_empty() {
                if allow_caret {
                    rows.push(buffer.offset_to_row(range.head));
                }
                continue;
            }
            let (from, to) = self.inclusive_operative_range(range);
            let first = buffer.offset_to_row(from);
            let last = buffer.offset_to_row(to.saturating_sub(1));
            if from != buffer.line_to_offset(first)
                || to != buffer.line_to_offset(last) + buffer.line_len(last)
            {
                return Ok(None);
            }
            rows.extend(first..=last);
        }
        rows.sort_unstable();
        rows.dedup();
        let entries = rows
            .into_iter()
            .map(|row| buffer.directory_transfer_at(row))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        Ok((!entries.is_empty()).then_some(DirectoryRegister { entries, mode }))
    }

    /// Delete without writing a register, retaining delete/change caret semantics.
    pub(super) fn delete_selection_or_char(&mut self, for_change: bool, linewise_extent: bool) {
        self.delete_selection_inner(for_change, linewise_extent, false);
    }

    pub(super) fn cut_selection(&mut self, for_change: bool, linewise_extent: bool) {
        self.delete_selection_inner(for_change, linewise_extent, true);
    }

    /// With `linewise_extent` a delete takes the selected rows whole, while a
    /// change empties them and keeps the last one's line break. A motion that
    /// turned linewise is changed that way whichever change runs.
    fn delete_selection_inner(&mut self, for_change: bool, linewise_extent: bool, yank: bool) {
        let buffer_id = self.active().buffer;
        let linewise_extent = linewise_extent
            || for_change
                && self.active().selection.is_linewise()
                && self.active().selection_semantics() == SelectionSemantics::ExclusiveMotion;
        // In Visual mode a caret on an empty last row holds nothing to delete,
        // and the register keeps what it held, as in Vim.
        let holds_nothing = !linewise_extent
            && self.takes_empty_row_breaks()
            && self.text_spans().iter().all(|(from, to)| from == to);
        if yank && !holds_nothing && !self.empty_exclusive_selection(linewise_extent) {
            // This is not `[yank, delete-selection]`, and the difference is
            // what a directory buffer does with the register. `yank` records
            // its entries as a copy, so pasting them elsewhere reviews as a
            // copy and leaves the source row's deletion to trash the original
            // as a separate plan. Nothing then orders the two saves, and a
            // copy whose source the same plan deletes is refused outright.
            // Recording a move instead makes the paste one move owned by the
            // destination, and `pending_move_sources` keeps the source
            // listing from saving its deletion first.
            let text = if linewise_extent {
                self.line_register().text
            } else {
                self.yanked_text()
            };
            let directory = match self.directory_register(TransferMode::Move, false) {
                Ok(directory) => directory,
                Err(error) => {
                    self.action_failed(error.to_string());
                    return;
                }
            };
            self.write_selected_register(Register {
                literal_returns: Register::literal_returns_in(self.active_buffer()),
                text,
                linewise: linewise_extent,
                directory,
                block: None,
            });
        }
        let buffer = self.active_buffer();
        if !linewise_extent {
            let changes = self
                .text_spans()
                .into_iter()
                .filter(|(from, to)| from < to)
                .map(|(from, to)| Change::new(from, to, ""))
                .collect();
            self.finish_delete(buffer_id, changes, for_change);
            return;
        }
        // Rows are read from each range the way `line_register` reads them.
        // A character span cannot say that a line selection ends on an empty
        // row: that row holds no character, so the span stops at the break
        // before it and the row would be left behind while the register
        // still recorded it.
        let half_open = self.active().selection_semantics().is_half_open();
        let mut runs: Vec<(usize, usize)> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                let last = if half_open && !range.is_empty() {
                    range.to() - 1
                } else {
                    range.to()
                };
                (
                    buffer.offset_to_row(range.from()),
                    buffer.offset_to_row(last),
                )
            })
            .collect();
        runs.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(runs.len());
        for (first, last) in runs {
            match merged.last_mut() {
                Some((_, previous_last)) if first <= *previous_last => {
                    *previous_last = (*previous_last).max(last);
                }
                _ => merged.push((first, last)),
            }
        }
        if for_change {
            let changes = merged
                .into_iter()
                .map(|(first_row, last_row)| {
                    Change::new(
                        buffer.line_to_offset(first_row),
                        buffer.row_end_offset(last_row, true),
                        "",
                    )
                })
                .filter(|change| change.from < change.to)
                .collect();
            // Insert begins where each range's rows did, not after the line
            // break that stays.
            let selection = self.active().selection.transform(|range| {
                Range::point(buffer.line_to_offset(buffer.offset_to_row(range.from())))
            });
            self.active_mut().replace_selection(selection);
            self.finish_delete(buffer_id, changes, true);
            return;
        }
        let changes = merged
            .iter()
            .map(|&(first_row, last_row)| {
                if last_row < buffer.last_row() {
                    Change::new(
                        buffer.line_to_offset(first_row),
                        buffer.line_to_offset(last_row + 1),
                        "",
                    )
                } else if first_row > 0 {
                    Change::new(
                        buffer.line_to_offset(first_row - 1) + buffer.line_len(first_row - 1),
                        buffer.len_chars(),
                        "",
                    )
                } else {
                    Change::new(0, buffer.len_chars(), "")
                }
            })
            .collect();
        let ended = merged
            .last()
            .filter(|(first, last)| {
                *first > 0 && *last >= super::movement::last_document_row(buffer)
            })
            .map(|(first, _)| buffer.line_to_offset(*first));
        let visual_deleted = ended.is_some_and(|start| {
            buffer
                .visual_mark()
                .is_some_and(|mark| mark.anchor.min(mark.head) >= start)
        });
        let revision = buffer.revision();
        let panes = self.panes_on_text_rows(buffer_id);
        self.finish_delete(buffer_id, changes, for_change);
        self.keep_carets_on_text_rows(buffer_id, &panes);
        if visual_deleted && self.buffers[buffer_id].revision() != revision {
            self.buffers[buffer_id].visual_mark_deleted();
        }
    }

    fn finish_delete(&mut self, buffer_id: usize, changes: Vec<Change>, for_change: bool) {
        self.edit(Transaction::new(changes));
        let selection = self.active().selection.collapse();
        self.active_mut().replace_selection(selection);
        self.normalize_buffer_for_insert(buffer_id, for_change);
    }

    /// A count is a forward grapheme extent on each caret's logical line.
    /// Build it once so a cut writes the whole extent to its register and a
    /// case conversion cannot revisit a character it has already changed.
    fn counted_character_selection(&self, count: usize, complete: bool) -> Option<Selection> {
        let buffer = self.active_buffer();
        let mut ranges = Vec::new();
        for range in self.active().selection.ranges() {
            let from = range.head;
            let row = buffer.offset_to_row(from);
            let end = buffer.line_to_offset(row) + buffer.line_len(row);
            let mut to = from.min(end);
            let mut remaining = count.max(1);
            while remaining > 0 && to < end {
                to = buffer.next_grapheme(to).min(end);
                remaining -= 1;
            }
            if complete && remaining != 0 {
                return None;
            }
            ranges.push(Range::new(from.min(end), to));
        }
        Some(Selection::new(
            ranges,
            self.active().selection.primary_index(),
        ))
    }

    pub(super) fn cut_characters(&mut self, count: usize, for_change: bool) {
        let selection = self.counted_character_selection(count, false).unwrap();
        let buffer = self.active_buffer();
        let spans: Vec<_> = selection
            .ranges()
            .iter()
            .filter(|r| !r.is_empty())
            .collect();
        if spans.is_empty() {
            self.sequence_halted = !for_change;
            return;
        }
        let text = spans
            .iter()
            .map(|r| buffer.slice(r.from(), r.to()))
            .collect::<Vec<_>>()
            .join(buffer.text().line_break());
        let changes = spans
            .iter()
            .map(|r| Change::new(r.from(), r.to(), ""))
            .collect();
        self.write_selected_register(Register {
            literal_returns: Register::literal_returns_in(buffer),
            text,
            linewise: false,
            directory: None,
            block: None,
        });
        self.finish_delete(self.active().buffer, changes, for_change);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }

    pub(super) fn replace_characters(&mut self, count: usize, replacement: char) {
        let Some(selection) = self.counted_character_selection(count, true) else {
            self.action_failed("not enough characters on the line");
            return;
        };
        let buffer = self.active_buffer();
        let changes = selection
            .ranges()
            .iter()
            .map(|range| {
                let mut at = range.from();
                let mut text = String::new();
                while at < range.to() {
                    text.push(replacement);
                    at = buffer.next_grapheme(at);
                }
                Change::new(range.from(), range.to(), text)
            })
            .collect();
        let transaction = Transaction::new(changes);
        let ends = selection
            .transform(|range| Range::point(transaction.map_offset(range.to(), Assoc::After)));
        if self.edit(transaction) {
            let buffer = self.active_buffer();
            let selection =
                ends.transform(|range| Range::point(buffer.previous_grapheme(range.head)));
            self.active_mut().replace_selection(selection);
            self.active_mut()
                .mark_selection_semantics(SelectionSemantics::Runyte);
            self.normalize_buffer(self.active().buffer);
        }
    }

    pub(super) fn toggle_case_characters(&mut self, count: usize) {
        let selection = self.counted_character_selection(count, false).unwrap();
        if selection.ranges().iter().all(Range::is_empty) {
            self.note_change_refused();
        }
        let buffer = self.active_buffer();
        let changes = selection
            .ranges()
            .iter()
            .filter(|range| !range.is_empty())
            .map(|range| {
                let text = buffer
                    .slice(range.from(), range.to())
                    .chars()
                    .flat_map(|ch| {
                        if ch.is_lowercase() {
                            ch.to_uppercase().collect::<Vec<_>>()
                        } else {
                            ch.to_lowercase().collect::<Vec<_>>()
                        }
                    })
                    .collect::<String>();
                Change::new(range.from(), range.to(), text)
            })
            .collect();
        let transaction = Transaction::new(changes);
        let carets = selection
            .transform(|range| Range::point(transaction.map_offset(range.to(), Assoc::After)));
        self.edit(transaction);
        self.active_mut().replace_selection(carets);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.normalize_buffer(self.active().buffer);
    }

    /// Yank a counted run of lines from each caret without changing selection.
    /// With a count above one, a caret on the last line yanks nothing, and the
    /// command fails when every caret is there, as in Vim.
    pub(super) fn yank_lines(&mut self, count: usize) {
        let buffer = self.active_buffer();
        let last = super::movement::last_document_row(buffer);
        let selection = &self.active().selection;
        let carets = selection.ranges().iter().map(|range| {
            let row = buffer.offset_to_row(range.head).min(last);
            (row, row)
        });
        let Some((spans, _)) = super::movement::grow_row_spans(
            carets,
            selection.primary_index(),
            0,
            count.saturating_sub(1),
            last,
        ) else {
            self.fail_without_row(false);
            return;
        };
        let rows = spans
            .into_iter()
            .flat_map(|(first, last)| first..=last)
            .collect::<Vec<_>>();
        let directory = if buffer.is_directory() {
            let entries = rows
                .iter()
                .map(|&row| buffer.directory_transfer_at(row))
                .collect::<Result<Vec<_>>>();
            match entries {
                Ok(entries) => {
                    let entries = entries.into_iter().flatten().collect::<Vec<_>>();
                    (!entries.is_empty()).then_some(DirectoryRegister {
                        entries,
                        mode: TransferMode::Copy,
                    })
                }
                Err(error) => {
                    self.action_failed(error.to_string());
                    return;
                }
            }
        } else {
            None
        };
        let text: String = rows
            .into_iter()
            .map(|row| {
                format!(
                    "{}{}",
                    buffer.line_string(row),
                    line_terminator(buffer, row)
                        .map(|(terminator, _)| terminator)
                        .unwrap_or_else(|| buffer.text().line_break())
                )
            })
            .collect();
        self.write_selected_register(Register {
            literal_returns: Register::literal_returns_in(buffer),
            text,
            linewise: true,
            directory,
            block: None,
        });
        self.status("yanked");
    }

    pub(super) fn replace_with_char(&mut self, replacement: char) {
        // Replace characters one for one, leaving line structure alone.
        self.rewrite_selected_characters(|buffer, offset, character, text| {
            let line_break = character == '\n'
                || character == '\r'
                    && buffer.text().pairs_returns()
                    && buffer.char_at(offset + 1) == Some('\n');
            text.push(if line_break { character } else { replacement });
        });
    }

    pub(super) fn toggle_case(&mut self) {
        self.change_case(None);
    }

    pub(super) fn change_case(&mut self, uppercase: Option<bool>) {
        self.rewrite_selected_characters(|_, _, character, text| {
            if uppercase.unwrap_or_else(|| character.is_lowercase()) {
                text.extend(character.to_uppercase());
            } else {
                text.extend(character.to_lowercase());
            }
        });
    }

    /// Rewrites each selected character where it stands. `rewrite` appends
    /// what becomes of the character at an offset.
    ///
    /// An inclusive range ends on its last character, inside the rewritten
    /// span, and a position inside a change moves to the change's end. Each
    /// span is therefore split into changes at the positions this buffer's
    /// panes hold in it, so that selections, the last Visual area and undo
    /// keep covering the same characters.
    fn rewrite_selected_characters(
        &mut self,
        rewrite: impl Fn(&Buffer, Offset, char, &mut String),
    ) {
        let buffer_id = self.active().buffer;
        let buffer = self.active_buffer();
        let positions: std::collections::BTreeSet<Offset> = self
            .panes
            .values()
            .filter(|pane| pane.buffer == buffer_id)
            .flat_map(|pane| pane.selection.ranges())
            .flat_map(|range| [range.anchor, range.head])
            .collect();
        let mut spans = self.operative_edit_spans();
        spans.sort_unstable();
        let mut changes = Vec::new();
        let mut covered = 0;
        for (from, to) in spans {
            // A transaction drops a change that overlaps an earlier one. Drop
            // the whole span here, or some of its pieces would be kept.
            if from >= to || from < covered {
                continue;
            }
            covered = to;
            let mut stops = positions.range(from + 1..to).copied().peekable();
            let mut cuts: Vec<(Offset, usize)> = Vec::new();
            let mut text = String::new();
            for (offset, character) in (from..).zip(buffer.slice(from, to).chars()) {
                if let Some(stop) = stops.next_if_eq(&offset) {
                    cuts.push((stop, text.len()));
                }
                rewrite(buffer, offset, character, &mut text);
            }
            // The last character may become several, as ß becomes SS. A range
            // ending on it has to end on the last of them.
            if let Some((stop, cut)) = cuts.last_mut()
                && *stop == buffer.previous_grapheme(to)
            {
                *cut += last_cluster(&text[*cut..]);
            }
            changes.extend(split_change(from, to, &text, &cuts));
        }
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    /// Replace only leading whitespace, using one pre-edit syntax snapshot.
    pub(super) fn reindent(&mut self) {
        const MAX_OUTPUT: usize = 1_048_576;
        let buffer_id = self.active().buffer;
        let buffer = self.active_buffer();
        let Some(syntax) = self.syntax[buffer_id].as_ref() else {
            self.action_failed("reindentation needs supported syntax");
            return;
        };
        let mut rows = std::collections::BTreeSet::new();
        for (from, to) in self.operative_edit_spans() {
            for row in
                buffer.offset_to_row(from)..=buffer.offset_to_row(to.saturating_sub(1).max(from))
            {
                rows.insert(row);
                if rows.len() > crate::syntax::MAX_REINDENT_ROWS {
                    self.action_failed("reindentation exceeds its row bound");
                    return;
                }
            }
        }
        let answer = match syntax.line_indents(
            buffer.text(),
            &self.registry,
            &rows.into_iter().collect::<Vec<_>>(),
        ) {
            Ok(answer) => answer,
            Err(error) => {
                self.action_failed(error.to_string());
                return;
            }
        };
        let rows = syntax
            .resolve_line_indents(&answer)
            .expect("same synchronous syntax revision");
        let indentation = self.active_indentation();
        let width = match indentation.style {
            crate::config::IndentStyle::Spaces => indentation.tab_width.max(1),
            crate::config::IndentStyle::Tabs => 1,
        };
        let mut output = 0usize;
        let mut changes = Vec::new();
        for &(row, level) in rows {
            let Some(level) = level else { continue };
            let Some(size) = width.checked_mul(level as usize) else {
                self.action_failed("reindentation exceeds its output bound");
                return;
            };
            output = output.saturating_add(size);
            if output > MAX_OUTPUT {
                self.action_failed("reindentation exceeds its output bound");
                return;
            }
            let desired = match indentation.style {
                crate::config::IndentStyle::Spaces => " ".repeat(size),
                crate::config::IndentStyle::Tabs => "\t".repeat(size),
            };
            let start = buffer.line_to_offset(row);
            let length = buffer
                .text()
                .line(row)
                .chars()
                .take_while(|ch| matches!(ch, ' ' | '\t'))
                .count();
            if buffer.slice(start, start + length) != desired {
                changes.push(Change::new(start, start + length, desired));
            }
        }
        if changes.is_empty() {
            return;
        }
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    /// Shifts the selected rows by `count` levels. In Insert the count is
    /// ignored: a shift there goes to the next indentation boundary.
    pub(super) fn indent(&mut self, unindent: bool, count: usize) {
        if self.counted_insert.is_none() {
            self.indent_unrecorded(unindent, count);
            return;
        }
        self.with_counted_insert_operation(
            super::counted_insert::Operation::Indent(unindent),
            |app| app.indent_unrecorded(unindent, count),
        );
    }

    fn indent_unrecorded(&mut self, unindent: bool, count: usize) {
        /// The most columns a count may add to one row, and to all of them.
        const MAX_ROW_COLUMNS: usize = 1 << 16;
        const MAX_COLUMNS: usize = 64 << 20;
        let levels = if self.mode == Mode::Insert {
            1
        } else {
            count.max(1)
        };
        let buffer_id = self.active().buffer;
        let indentation = self.active_indentation();
        let width = indentation.tab_width.max(1);
        let buffer = &self.buffers[buffer_id];

        let mut rows: Vec<usize> = self
            .operative_edit_spans()
            .into_iter()
            .flat_map(|(from, to)| {
                buffer.offset_to_row(from)..=buffer.offset_to_row(to.saturating_sub(1).max(from))
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        // Checked before building: a large count must not allocate first. One
        // level is never refused, however many rows it shifts.
        let added = indentation.shift_columns(levels);
        if !unindent
            && levels > 1
            && (added > MAX_ROW_COLUMNS || added.saturating_mul(rows.len()) > MAX_COLUMNS)
        {
            self.action_failed("indent exceeds its output bound");
            return;
        }

        let mut row_endpoints: std::collections::BTreeMap<usize, Vec<usize>> =
            std::collections::BTreeMap::new();
        if self.mode == Mode::Insert
            && self.active_indentation().style == crate::config::IndentStyle::Tabs
        {
            for offset in self
                .active()
                .selection
                .ranges()
                .iter()
                .flat_map(|range| [range.anchor, range.head])
            {
                let row = buffer.offset_to_row(offset);
                row_endpoints
                    .entry(row)
                    .or_default()
                    .push(offset - buffer.line_to_offset(row));
            }
        }
        // Each shifted row's old length, old and new columns, and new blanks.
        let mut rewritten = std::collections::BTreeMap::new();
        let changes: Vec<Change> = rows
            .into_iter()
            .filter_map(|row| {
                let start = buffer.line_to_offset(row);
                if self.mode == Mode::Insert {
                    let line = buffer.line_string(row);
                    let leading = line
                        .chars()
                        .take_while(|ch| matches!(ch, ' ' | '\t'))
                        .count();
                    let columns = visual_column(&line, leading, width);
                    let target = if unindent {
                        columns.saturating_sub(1) / width * width
                    } else {
                        (columns / width + 1) * width
                    };
                    let replacement = match self.active_indentation().style {
                        crate::config::IndentStyle::Spaces => " ".repeat(target),
                        crate::config::IndentStyle::Tabs => {
                            // Preserve representable insertion seams inside a tab
                            // by spelling that segment with spaces before the tab.
                            let seams: std::collections::BTreeSet<_> = row_endpoints
                                .get(&row)
                                .into_iter()
                                .flatten()
                                .copied()
                                .filter(|&col| col <= leading)
                                .map(|col| {
                                    (visual_column(&line, col, width) + target)
                                        .saturating_sub(columns)
                                })
                                .collect();
                            let mut result = String::new();
                            let mut column = 0;
                            while column < target {
                                let next = (column / width + 1) * width;
                                if seams
                                    .range((
                                        std::ops::Bound::Excluded(column),
                                        std::ops::Bound::Excluded(next),
                                    ))
                                    .next()
                                    .is_none()
                                {
                                    result.push('\t');
                                    column = next;
                                } else {
                                    result.push(' ');
                                    column += 1;
                                }
                            }
                            result
                        }
                    };
                    rewritten.insert(row, (leading, columns, target, replacement.clone()));
                    let old: String = line.chars().take(leading).collect();
                    return (replacement != old)
                        .then(|| Change::new(start, start + leading, replacement));
                }
                // An empty row stays empty, as in Vim; a row of blanks shifts.
                if !unindent && buffer.line_len(row) == 0 && !self.accepts_text_input() {
                    return None;
                }
                let old: String = buffer
                    .text()
                    .line(row)
                    .chars()
                    .take_while(|ch| matches!(ch, ' ' | '\t'))
                    .collect();
                let new = indentation.shifted(&old, unindent, levels);
                if new == old {
                    return None;
                }
                // Blanks are ASCII, so bytes are characters. Leaving the tail
                // both spellings share keeps positions there from collapsing.
                let kept = old
                    .bytes()
                    .rev()
                    .zip(new.bytes().rev())
                    .take_while(|(old, new)| old == new)
                    .count();
                let change = Change::new(start, start + old.len() - kept, &new[..new.len() - kept]);
                rewritten.insert(
                    row,
                    (
                        old.len(),
                        indentation.columns(&old),
                        indentation.columns(&new),
                        new,
                    ),
                );
                Some(change)
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        let transaction = Transaction::new(changes);
        let selection = self.active().selection.clone();
        // A caret inside replaced indentation follows the change in visual
        // width; ordinary transaction mapping would put it at the prefix end.
        let positions: Vec<_> = selection
            .ranges()
            .iter()
            .map(|range| {
                let position = |offset| {
                    let row = buffer.offset_to_row(offset);
                    let col = offset - buffer.line_to_offset(row);
                    let override_col =
                        rewritten
                            .get(&row)
                            .and_then(|(leading, old, new, replacement)| {
                                (col <= *leading).then(|| {
                                    let visual =
                                        visual_column(&buffer.line_string(row), col, width);
                                    let target = (visual + *new).saturating_sub(*old);
                                    let column = if target == *new {
                                        replacement.chars().count()
                                    } else {
                                        column_at_visual_column(replacement, target, width)
                                    };
                                    (row, column)
                                })
                            });
                    (transaction.map_offset(offset, Assoc::After), override_col)
                };
                (position(range.anchor), position(range.head))
            })
            .collect();
        if self.edit(transaction) {
            let buffer = self.active_buffer();
            let mut positions = positions.into_iter();
            let selection = selection.transform_coordinates(|_| {
                let (anchor, head) = positions.next().expect("one position per range");
                let resolve = |(offset, position): (usize, Option<(usize, usize)>)| {
                    position.map_or(offset, |(row, col)| buffer.line_to_offset(row) + col)
                };
                Range::new(resolve(anchor), resolve(head))
            });
            self.active_mut().replace_selection(selection);
        }
        self.normalize_buffer(buffer_id);
    }

    /// Comments or uncomments every line the selection touches, using the
    /// marker the buffer's language declares.
    ///
    /// The marker goes at the shared minimum indent of the block rather than
    /// at each line's own indent, so a nested line keeps its relative
    /// indentation across the round trip. Blank lines are left alone in both
    /// directions: commenting one would only add trailing whitespace, and an
    /// empty line says nothing about whether the block is already commented.
    ///
    /// The gesture uncomments only when *every* non-blank line is already
    /// commented. A partly commented block therefore commutes to fully
    /// commented first, which is what makes a second press always the inverse
    /// of the first.
    ///
    /// Uncommenting consumes the marker and at most one space after it, so
    /// `// x` and `//x` both yield `x`. That rule is deliberately blunt about
    /// markers that merely begin with the language's own: under `//` a Rust
    /// doc comment `/// x` reads as commented and uncomments to `/ x`. Helix
    /// behaves the same way, and special-casing doc comments would trade one
    /// stray slash for a rule nobody can predict.
    ///
    /// A recognized shebang is left alone when it is the document's only
    /// language signal. Changing that first row would make an extensionless
    /// script lose both its syntax and its comment marker, so the next press
    /// could not invert the first one. Rows selected alongside it still
    /// toggle normally.
    pub(super) fn toggle_comments(&mut self) {
        /// One non-blank row the toggle acts on.
        struct CommentRow {
            row: usize,
            /// Character index of the row's first non-whitespace character.
            indent: usize,
            /// How many characters an uncomment would remove at `indent`, or
            /// `None` when the row is not commented.
            commented: Option<usize>,
        }

        let language = buffer_language(self.active_buffer(), &self.registry);
        let Some(marker) = language.and_then(|language| self.registry.line_comment(language))
        else {
            self.status(match language {
                Some(language) => format!(
                    "{} has no line comment",
                    self.registry.language_name(language)
                ),
                None => "no language for this buffer".to_owned(),
            });
            return;
        };

        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let preserve_shebang = buffer
            .path
            .as_deref()
            .and_then(|path| self.registry.language_for_path(path))
            .is_none()
            && buffer.line_string(0).starts_with("#!");

        let mut rows: Vec<usize> = self
            .operative_edit_spans()
            .into_iter()
            .flat_map(|(from, to)| {
                buffer.offset_to_row(from)..=buffer.offset_to_row(to.saturating_sub(1).max(from))
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();

        // Each surviving row keeps only what the edit needs: where its text
        // starts, and how much an uncomment would remove there. Blank rows
        // have no text start and drop out.
        let lines: Vec<CommentRow> = rows
            .into_iter()
            .filter_map(|row| {
                if row == 0 && preserve_shebang {
                    return None;
                }
                let line = buffer.line_string(row);
                let content = line.trim_start();
                if content.is_empty() {
                    return None;
                }
                let indent = line[..line.len() - content.len()].chars().count();
                let commented = content
                    .strip_prefix(marker)
                    .map(|rest| marker.chars().count() + usize::from(rest.starts_with(' ')));
                Some(CommentRow {
                    row,
                    indent,
                    commented,
                })
            })
            .collect();

        let Some(column) = lines.iter().map(|line| line.indent).min() else {
            return;
        };
        let uncomment = lines.iter().all(|line| line.commented.is_some());

        let changes: Vec<Change> = lines
            .iter()
            .map(|line| {
                let start = buffer.line_to_offset(line.row);
                if let Some(width) = line.commented.filter(|_| uncomment) {
                    let from = start + line.indent;
                    Change::new(from, from + width, "")
                } else {
                    let at = start + column;
                    Change::new(at, at, format!("{marker} "))
                }
            })
            .collect();
        self.edit(Transaction::new(changes));
        self.normalize_buffer(buffer_id);
    }

    fn empty_exclusive_selection(&self, linewise_extent: bool) -> bool {
        !linewise_extent
            && self.active().selection_semantics() == SelectionSemantics::ExclusiveMotion
            && self.active().selection.ranges().iter().all(Range::is_empty)
    }

    /// Writes the selection, or the character under each caret, to the
    /// selected register and leaves the selection and mode as they were, so
    /// a bound sequence can act on what it just copied. Reports whether the
    /// register was written: a motion that could not move leaves nothing to
    /// copy, and the register keeps what it held.
    pub(super) fn yank(&mut self, linewise_extent: bool) -> bool {
        if self.grammar.has_empty_operand() && self.empty_exclusive_selection(linewise_extent) {
            return false;
        }
        let register = self.yank_value(linewise_extent);
        self.write_yank(register)
    }

    /// `yank-line` takes the whole lines rather than the characters, so that
    /// one command covers what `x y` covers without walking the selection
    /// through line mode first. Like `yank` it leaves the selection and mode
    /// alone; `Y` follows it with collapse and Normal mode entry.
    pub(super) fn yank_line(&mut self) -> bool {
        let register = self.line_register();
        self.write_yank(register)
    }

    fn write_yank(&mut self, mut register: Register) -> bool {
        register.directory = match self.directory_register(TransferMode::Copy, true) {
            Ok(directory) => directory,
            Err(error) => {
                self.action_failed(error.to_string());
                return false;
            }
        };
        self.write_selected_register(register);
        self.status("yanked");
        true
    }

    pub(super) fn yank_value(&self, linewise_extent: bool) -> Register {
        // An explorer caret names the entry on its row rather than the
        // character under it, which is how `directory_register` already reads
        // it. Yank the row so the text beside those entries agrees with them.
        if self.active_buffer().is_directory()
            && self.active().selection.ranges().iter().all(Range::is_empty)
        {
            return self.line_register();
        }
        let linewise = linewise_extent;
        if linewise {
            return self.line_register();
        }
        let text = self.yanked_text();
        Register {
            literal_returns: Register::literal_returns_in(self.active_buffer()),
            text,
            linewise: false,
            directory: None,
            block: None,
        }
    }

    /// Every row any range touches, terminated by newlines so the register
    /// pastes as whole lines.
    fn line_register(&self) -> Register {
        let buffer = self.active_buffer();
        let half_open = self.active().selection_semantics().is_half_open();
        let mut rows: Vec<usize> = self
            .active()
            .selection
            .ranges()
            .iter()
            .flat_map(|range| {
                let last = if half_open && !range.is_empty() {
                    range.to() - 1
                } else {
                    range.to()
                };
                buffer.offset_to_row(range.from())..=buffer.offset_to_row(last)
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let text: String = rows
            .into_iter()
            .map(|row| {
                format!(
                    "{}{}",
                    buffer.line_string(row),
                    line_terminator(buffer, row)
                        .map(|(terminator, _)| terminator)
                        .unwrap_or_else(|| buffer.text().line_break())
                )
            })
            .collect();
        Register {
            literal_returns: Register::literal_returns_in(buffer),
            text,
            linewise: true,
            directory: None,
            block: None,
        }
    }

    pub(super) fn paste_count(&mut self, paste: Paste, linewise_extent: bool, count: usize) {
        self.last_paste = None;
        let register = self.read_selected_register();
        if register.text.is_empty() {
            self.sequence_halted = true;
            return;
        }
        if paste == Paste::AfterOrReplace
            && self.active_buffer().is_directory()
            && register.directory.is_some()
        {
            self.action_failed("use directory-paste to stage directory entries");
            return;
        }
        // A blockwise register pastes as a rectangle beside a lone caret.
        if register.block.is_some()
            && paste != Paste::Replace
            && self.active_terminal().is_none()
            && !self.active_buffer().is_directory()
            && self.active().selection.len() == 1
            && (self.active().selection.primary().is_empty()
                || self.motion_policy() != crate::keymap::mode_graph::Motions::Extend)
            && self.paste_block(&register, paste.before(), count)
        {
            return;
        }
        // Copies of text within a row that replace rows are rows themselves.
        let mut register = register;
        if paste == Paste::Replace
            && linewise_extent
            && count > 1
            && !register.linewise
            && register.directory.is_none()
        {
            register.text.push('\n');
            register.linewise = true;
        }
        let Some(register) = self.counted_register(register, count) else {
            return;
        };
        self.paste_register(&register, paste, linewise_extent);
    }

    pub(super) fn directory_paste_count(&mut self, linewise_extent: bool, count: usize) {
        if !self.active_buffer().is_directory() || self.active_terminal().is_some() {
            self.action_failed("this action needs a directory listing");
            return;
        }
        let register = self.read_selected_register();
        if register.text.is_empty() {
            self.sequence_halted = true;
            return;
        }
        let Some(register) = self.counted_register(register, count) else {
            return;
        };
        self.paste_register(&register, Paste::AfterOrReplace, linewise_extent);
    }

    /// Moves each caret to where Vim's `p` leaves it: the first non-blank of
    /// the first row for rows, the last character for text within a row, and
    /// the first one for other text.
    pub(super) fn move_to_pasted_text(&mut self) {
        let paste = self.last_paste.take();
        let buffer = self.active_buffer();
        let Some(paste) = paste.filter(|paste| {
            paste.pane == self.active_pane
                && paste.buffer == self.active().buffer
                && paste.revision == buffer.revision()
        }) else {
            return;
        };
        let last = buffer.len_chars();
        let ranges = paste
            .puts
            .iter()
            .map(|put| {
                let from = (put.from + put.lead).min(last);
                Range::point(if put.rows {
                    super::movement::first_non_blank(buffer, buffer.offset_to_row(from))
                } else if put.several_rows || put.len == 0 {
                    buffer.clamp_offset(from, false)
                } else {
                    buffer.grapheme_floor((from + put.len - 1).min(last))
                })
            })
            .collect();
        let primary = self.active().selection.primary_index();
        let pane = self.active_mut();
        pane.replace_selection(Selection::new(ranges, primary));
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
    }

    /// Counted paste expands once, before choosing each range's insertion or
    /// replacement. Bound the aggregate payload before allocating any copies.
    pub(super) fn counted_register(
        &mut self,
        mut register: Register,
        count: usize,
    ) -> Option<Register> {
        const MAX_PASTE_BYTES: usize = 64 * 1024 * 1024;
        let terminal = self.active_terminal().is_some();
        let ranges = if terminal {
            1
        } else {
            self.active().selection.ranges().len()
        };
        let directory_bytes = register.directory.as_ref().map_or(0, |d| {
            d.entries.iter().fold(0usize, |n, e| {
                n.saturating_add(e.source.as_os_str().len())
                    .saturating_add(e.label.len())
                    .saturating_add(std::mem::size_of_val(e))
            })
        });
        let bytes = register
            .text
            .len()
            .saturating_add(directory_bytes)
            .checked_mul(count)
            .and_then(|n| n.checked_mul(ranges));
        let limit = if terminal {
            1024 * 1024
        } else {
            MAX_PASTE_BYTES
        };
        if bytes.is_none_or(|bytes| bytes > limit) {
            self.action_failed(if terminal {
                "terminal paste exceeds 1 MiB"
            } else {
                "counted paste exceeds 64 MiB"
            });
            return None;
        }
        if !terminal {
            // Before the copies meet: a return ending one is not part of a
            // line break that starts the next.
            register = register.for_buffer(self.active_buffer());
        }
        register.text = register.text.repeat(count);
        if let Some(directory) = &mut register.directory {
            directory.entries = directory
                .entries
                .iter()
                .cycle()
                .take(directory.entries.len() * count)
                .cloned()
                .collect();
        }
        Some(register)
    }

    /// Pastes the register beside every caret, over every selection, or both,
    /// as `paste` says.
    ///
    /// `p` and `P` on a range that holds text replace it, because with something
    /// selected "paste here" means "put this there instead"; the register is
    /// left alone, so the same content can be pasted over one range after
    /// another. They differ at a caret. [`Paste::After`], [`Paste::Before`] and
    /// [`Paste::Replace`] are their parts on their own: each makes one kind of
    /// edit whatever is selected, and leaves the mode alone so a bound sequence
    /// can go on from where it left the selection.
    pub(super) fn paste_register(
        &mut self,
        register: &Register,
        paste: Paste,
        linewise_extent: bool,
    ) {
        let before = paste.before();
        if self.active_buffer().is_directory()
            && let Some(directory) = &register.directory
        {
            // Entries are transferred beside the caret's row; there is no
            // span of a directory listing for them to replace.
            if paste == Paste::Replace {
                self.action_failed("directory entries cannot replace a selection; paste them");
                return;
            }
            if let Err(error) = self.paste_directory_register(directory, paste) {
                self.action_failed(error.to_string());
            }
            return;
        }
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let ending = register.line_ending_in(buffer);
        let register = &register.for_buffer(buffer);
        let clipboard = register.text.clone();
        let half_open = self.active().selection_semantics().is_half_open();
        let line_selection = linewise_extent;
        let empty_row_breaks = self.takes_empty_row_breaks();
        // In Runyte's inclusive grammar a selected single character and a
        // Normal-mode caret both have equal endpoints. Select mode is what
        // distinguishes the former, including one-character search matches.
        let replace_point_ranges =
            self.motion_policy() == crate::keymap::mode_graph::Motions::Extend;

        // Spans first, changes after: the replaced ones have to be found again
        // once the text has moved under them, and that needs their widths.
        let spans: Vec<(Offset, Offset, String, bool)> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                let replace = match paste {
                    Paste::Before | Paste::After => false,
                    Paste::Replace => true,
                    Paste::AfterOrReplace | Paste::BeforeOrReplace => {
                        !range.is_empty()
                            || replace_point_ranges
                            || (line_selection && register.linewise)
                            || self.active().selection.mode_imposed_linewise()
                    }
                };
                if replace {
                    let (mut from, mut to, text) = replaced_span(
                        buffer,
                        range,
                        register,
                        half_open,
                        line_selection,
                        self.active().selection.mode_imposed_linewise(),
                    );
                    if empty_row_breaks {
                        (from, to) =
                            super::movement::operative_span_with_empty_row_break(buffer, range);
                    }
                    return (from, to, text, true);
                }
                let mut text = clipboard.clone();
                // After a range is after its last character. Only a range that
                // holds text gets here for `Paste::After`; before it, a caret
                // was the only thing pasted after, and its head is that end.
                let last = if before {
                    range.head
                } else if half_open && !range.is_empty() {
                    range.to() - 1
                } else {
                    range.to()
                };
                let at = if register.linewise {
                    let row = buffer.offset_to_row(last);
                    if before {
                        buffer.line_to_offset(row)
                    } else {
                        let line_end = buffer.line_to_offset(row) + buffer.line_len(row);
                        if line_end == buffer.len_chars() && line_end > 0 {
                            text.insert_str(0, ending.unwrap_or(LineEnding::Lf).as_str());
                        }
                        if row < buffer.last_row() {
                            buffer.line_to_offset(row + 1)
                        } else {
                            buffer.len_chars()
                        }
                    }
                } else if self.active().selection.mode_imposed_linewise() {
                    let last = if half_open && !range.is_empty() {
                        range.to() - 1
                    } else {
                        range.to()
                    };
                    if before {
                        buffer.line_to_offset(buffer.offset_to_row(range.from()))
                    } else {
                        buffer.row_end_offset(buffer.offset_to_row(last), true)
                    }
                } else if before {
                    range.from()
                } else if half_open && !range.is_empty() {
                    range.to()
                } else {
                    // The end of the span `d` and `c` act on. It stays on the
                    // range's last row, so text pasted after a range that ends
                    // on an empty row goes on that row, as it would at a caret.
                    let row = buffer.offset_to_row(range.to());
                    let row_end = buffer.line_to_offset(row) + buffer.line_len(row);
                    buffer.next_grapheme(range.to()).min(row_end)
                };
                (at, at, text, false)
            })
            .collect();

        let pasted_len = clipboard.chars().count();
        let puts: Vec<Put> = spans
            .iter()
            .map(|(from, _, text, replace)| {
                let len = text.chars().count();
                Put {
                    from: *from,
                    lead: if *replace { 0 } else { len - pasted_len },
                    len,
                    rows: if *replace {
                        line_selection
                    } else {
                        register.linewise
                    },
                    several_rows: text.contains('\n'),
                }
            })
            .collect();
        // An empty final line has no text to span, so keep the replacement
        // decision separately from the transaction's offsets.
        let replaced: Vec<Option<Offset>> = spans
            .iter()
            .map(|(from, _, _, replace)| replace.then_some(*from))
            .collect();

        // Whole-row projection can overlap raw-disjoint selections. Replace
        // the union once, while retaining each original start for caret mapping.
        let mut projected: Vec<(Offset, Offset, String, bool)> = Vec::new();
        for (from, to, text, replace) in spans {
            match projected.last_mut() {
                Some((previous_from, previous_to, previous_text, previous_replace))
                    if self.active().selection.mode_imposed_linewise()
                        && replace
                        && *previous_replace
                        && (from < *previous_to
                            || (from, to) == (*previous_from, *previous_to)) =>
                {
                    if to > *previous_to {
                        *previous_to = to;
                        *previous_text = text;
                    }
                }
                _ => projected.push((from, to, text, replace)),
            }
        }
        let transaction = Transaction::new(
            projected
                .into_iter()
                .map(|(from, to, text, _)| Change::new(from, to, text))
                .collect(),
        );
        let primary = self.active().selection.primary_index();
        // A caret keeps whatever position the edit maps it to; only a range
        // that was replaced moves onto the text that replaced it.
        let carets: Vec<Range> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                // A half-open range ends where text pasted after it begins,
                // and that end must stay before the text rather than take it in.
                if paste == Paste::After && half_open && !range.is_empty() {
                    let end = transaction.map_offset(range.to(), Assoc::Before);
                    let start = transaction.map_offset(range.from(), Assoc::After);
                    return if range.anchor <= range.head {
                        Range::new(start, end)
                    } else {
                        Range::new(end, start)
                    };
                }
                range.map(&transaction)
            })
            .collect();
        // Read replacement positions from the normalized transaction: multiple
        // original selections can belong to one projected replacement union.
        let pasted: Vec<Option<(Offset, usize)>> = replaced
            .into_iter()
            .map(|replaced_from| {
                replaced_from.and_then(|from| {
                    // Every original selection in a projected union points at
                    // that replacement, not at the mapped end of the union.
                    let changes = transaction.changes();
                    let index =
                        changes.partition_point(|change| change.to <= from && change.from < from);
                    changes
                        .get(index)
                        .filter(|change| {
                            (change.from < change.to && change.from <= from && from < change.to)
                                || (change.from == change.to && change.from == from)
                        })
                        .map(|change| {
                            (
                                transaction.map_offset(change.from, Assoc::Before),
                                change.text.chars().count(),
                            )
                        })
                })
            })
            .collect();
        // A line of text that replaces part of a row brings no line break.
        if let Some(ending) = ending
            && transaction
                .changes()
                .iter()
                .any(|change| change.text.contains('\n'))
        {
            self.buffers[buffer_id].decide_line_ending(ending);
        }
        let panes = self.panes_on_text_rows(buffer_id);
        let puts: Vec<Put> = puts
            .into_iter()
            .map(|put| Put {
                from: transaction.map_offset(put.from, Assoc::Before),
                ..put
            })
            .collect();
        if self.edit(transaction) {
            self.last_paste = Some(LastPaste {
                pane: self.active_pane,
                buffer: buffer_id,
                revision: self.buffers[buffer_id].revision(),
                puts,
            });
            let buffer = &self.buffers[buffer_id];
            let ranges = pasted
                .into_iter()
                .zip(carets)
                .map(|(pasted, caret)| match pasted {
                    Some((start, len)) => pasted_range(buffer, start, len, half_open),
                    None => caret,
                })
                .collect();
            self.active_mut()
                .replace_selection(Selection::new(ranges, primary));
            self.keep_carets_on_text_rows(buffer_id, &panes);
        }
        self.normalize_buffer(buffer_id);
    }

    fn paste_directory_register(
        &mut self,
        register: &DirectoryRegister,
        paste: Paste,
    ) -> Result<()> {
        let before = paste.before();
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let half_open = self.active().selection_semantics().is_half_open();
        let mut clipboard = register
            .entries
            .iter()
            .map(|entry| entry.label.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        clipboard.push('\n');
        let clipboard_chars = clipboard.chars().count();
        let mut insertions = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                // `p` has always gone by the head's row; `paste-after` goes
                // after the last row the range touches, as it does for text.
                let row = if paste == Paste::After {
                    let last = if half_open && !range.is_empty() {
                        range.to() - 1
                    } else {
                        range.to()
                    };
                    buffer.offset_to_row(last)
                } else {
                    buffer.offset_to_row(range.head)
                };
                if before {
                    buffer.line_to_offset(row)
                } else {
                    (buffer.line_to_offset(row) + buffer.line_len(row) + 1).min(buffer.len_chars())
                }
            })
            .collect::<Vec<_>>();
        insertions.sort_unstable();
        let changes = insertions
            .iter()
            .map(|at| Change::new(*at, *at, clipboard.clone()))
            .collect();
        if !self.edit(Transaction::new(changes)) {
            return Ok(());
        }
        for (index, at) in insertions.into_iter().enumerate() {
            let final_at = at + index * clipboard_chars;
            let start_row = self.buffers[buffer_id].offset_to_row(final_at);
            self.buffers[buffer_id].assign_directory_transfers(
                start_row,
                &register.entries,
                register.mode,
            )?;
        }
        self.normalize_buffer(buffer_id);
        self.status(format!(
            "pasted {} entr{}; :write to review filesystem changes",
            register.entries.len(),
            if register.entries.len() == 1 {
                "y"
            } else {
                "ies"
            }
        ));
        Ok(())
    }

    /// Lets a register about to be put in the active buffer bring it its first
    /// line break, and with it the ending the buffer keeps.
    pub(super) fn decide_line_ending(&mut self, register: &Register) {
        let buffer = self.active().buffer;
        if let Some(ending) = register.line_ending_in(&self.buffers[buffer]) {
            self.buffers[buffer].decide_line_ending(ending);
        }
    }

    pub(super) fn insert_register(&mut self, name: char) {
        if !crate::keymap::admission::admits_command(
            self.key_binding_scope(),
            crate::command::EditorCommand::InsertRegister,
        ) {
            self.action_failed("register insertion needs a text buffer");
            return;
        }
        if name.is_control() {
            self.action_failed("register name must be printable");
            return;
        }
        let Some(register) = self.registers.get(&name.to_ascii_lowercase()) else {
            self.action_failed(format!("register {name} is empty"));
            return;
        };
        let register = register.clone();
        self.decide_line_ending(&register);
        let text = register.for_buffer(self.active_buffer()).text;
        if !text.is_empty() {
            self.insert_literal_at_carets(&text);
        }
    }

    pub(super) fn select_register(&mut self, name: char) {
        if name.is_control() {
            self.action_failed("register name must be printable");
            return;
        }
        self.selected_register = name;
        self.change_register_prefix = Some(name);
        // The register, and a count kept with it, belong to this pane and buffer.
        self.carried_prefix_owner = Some(self.temporary_mode_origin());
        self.grammar.set_pending_register(name);
        self.status(format!("register {name} selected"));
    }

    /// Forgets the register chosen for the next command. It lasts as long as a
    /// count typed for that command would.
    pub(super) fn drop_register_prefix(&mut self) {
        self.selected_register = '"';
        self.change_register_prefix = None;
    }

    pub(super) fn write_selected_register(&mut self, mut value: Register) {
        let selected = std::mem::replace(&mut self.selected_register, '"');
        if selected == '_' {
            return;
        }
        self.registers.insert('"', value.clone());
        if selected == '"' {
            return;
        }
        if selected.is_ascii_uppercase() {
            let name = selected.to_ascii_lowercase();
            let target = self.registers.entry(name).or_default();
            if target.literal_returns != value.literal_returns
                || target.text.ends_with('\r') && value.text.starts_with('\n')
            {
                target.make_returns_literal();
                value.make_returns_literal();
            }
            target.text.push_str(&value.text);
            target.linewise |= value.linewise;
            // Appending makes the register characterwise; its rows no longer
            // describe one rectangle.
            target.block = None;
            match (&mut target.directory, value.directory) {
                (Some(target), Some(value)) if target.mode == value.mode => {
                    target.entries.extend(value.entries);
                }
                (None, None) => {}
                _ => target.directory = None,
            }
        } else {
            self.registers.insert(selected, value);
        }
    }

    pub(super) fn read_selected_register(&mut self) -> Register {
        let selected = std::mem::replace(&mut self.selected_register, '"');
        self.registers.get(&selected).cloned().unwrap_or_default()
    }
}

/// Existing line terminator and the offset of its `\n` token.
/// The span a non-empty range gives up to a paste, and the text taking its
/// place.
///
/// Characterwise content substitutes exactly what `d` would have deleted.
/// Linewise selections project to rows even when their raw endpoints are
/// carets. A linewise register replaces their final separator too; a
/// characterwise register preserves it. Other selections keep their exact span
/// and drop only a linewise register's final terminator.
fn replaced_span(
    buffer: &Buffer,
    range: &Range,
    register: &Register,
    half_open: bool,
    line_selection: bool,
    mode_linewise: bool,
) -> (Offset, Offset, String) {
    if register.linewise && line_selection {
        let first = buffer.offset_to_row(range.from());
        let last_offset = if half_open && !range.is_empty() {
            range.to() - 1
        } else {
            range.to()
        };
        let last = buffer.offset_to_row(last_offset);
        let start = buffer.line_to_offset(first);
        if last < buffer.last_row() {
            return (
                start,
                buffer.line_to_offset(last + 1),
                register.text.clone(),
            );
        }
        let mut text = register.text.clone();
        trim_final_line_terminator(&mut text, register.literal_returns);
        return (start, buffer.len_chars(), text);
    }
    let (from, to) = super::movement::selection_span(
        buffer,
        range,
        if half_open {
            SelectionSemantics::HalfOpen
        } else {
            SelectionSemantics::Runyte
        },
        mode_linewise,
    );
    if !register.linewise {
        return (from, to, register.text.clone());
    }
    let mut text = register.text.clone();
    trim_final_line_terminator(&mut text, register.literal_returns);
    (from, to, text)
}

fn trim_final_line_terminator(text: &mut String, literal_returns: bool) {
    if text.ends_with('\n') {
        text.pop();
        if !literal_returns && text.ends_with('\r') {
            text.pop();
        }
    }
}

/// The changes that join rows `first` to `last` as Vim's `J` does.
///
/// A row keeps the blanks it ends with, and the one below loses those it starts
/// with. A space goes between them unless the first is empty or ends in a
/// blank, or the second is empty or starts with `)`.
fn vim_join(buffer: &Buffer, first: usize, last: usize) -> Vec<Change> {
    let blank = |offset: Offset| matches!(buffer.char_at(offset), Some(' ' | '\t'));
    let mut changes: Vec<Change> = Vec::new();
    let mut spaced = false;
    for row in first..=last {
        let mut start = buffer.line_to_offset(row);
        let end = buffer.row_end_offset(row, true);
        if row > first {
            let from = buffer.row_end_offset(row - 1, true);
            while start < end && blank(start) {
                start += 1;
            }
            let space = spaced && start < end && buffer.char_at(start) != Some(')');
            let text = if space { " " } else { "" };
            match changes.last_mut() {
                // The row above added no text.
                Some(previous) if previous.to == from => {
                    *previous = Change::new(previous.from, start, text);
                }
                _ => changes.push(Change::new(from, start, text)),
            }
        }
        if start < end {
            spaced = !blank(end - 1);
        }
    }
    changes
}

/// What the last paste put in, for `move-to-pasted-text`.
#[derive(Clone, Debug)]
pub(super) struct LastPaste {
    pane: usize,
    buffer: usize,
    revision: u64,
    puts: Vec<Put>,
}

/// One paste's text in the buffer.
#[derive(Clone, Copy, Debug)]
struct Put {
    from: Offset,
    /// Characters before the pasted rows: the break that ends the row above.
    lead: usize,
    len: usize,
    /// It was pasted as whole rows.
    rows: bool,
    several_rows: bool,
}

/// The range covering `len` characters just pasted at `start`.
///
/// Under Runyte's inclusive selection the head sits on the last character
/// rather than past it, and a linewise paste ends in a terminator no selection
/// should point at, so the head stops where `x` would leave it.
fn pasted_range(buffer: &Buffer, start: Offset, len: usize, half_open: bool) -> Range {
    // Clamped because a range whose change the transaction dropped is still
    // asked where it went, and the answer is somebody else's text.
    let start = start.min(buffer.len_chars());
    let end = start.saturating_add(len).min(buffer.len_chars());
    if end == start {
        return Range::point(start);
    }
    if half_open {
        return Range::new(start, end);
    }
    let end = without_trailing_line_terminator(buffer, start, end);
    Range::new(start, end.saturating_sub(1).max(start))
}

/// `text` from `buffer` with each of its line endings a line feed alone.
fn unpaired<'a>(buffer: &Buffer, text: &'a str) -> Cow<'a, str> {
    if buffer.text().pairs_returns() {
        Cow::Owned(LineEnding::Lf.convert(text, false))
    } else {
        Cow::Borrowed(text)
    }
}

fn line_terminator(buffer: &Buffer, row: usize) -> Option<(&'static str, Offset)> {
    let end = buffer.line_to_offset(row) + buffer.line_len(row);
    if buffer.char_at(end) == Some('\r') && buffer.char_at(end + 1) == Some('\n') {
        Some(("\r\n", end + 1))
    } else if buffer.char_at(end) == Some('\n') {
        Some(("\n", end))
    } else {
        None
    }
}

/// Expands deletions at either side of a CRLF ending and unions any expansions
/// that now overlap. A selection or insert caret must never leave half a line
/// terminator behind.
fn crlf_safe_deletions(
    buffer: &Buffer,
    spans: impl IntoIterator<Item = (Offset, Offset)>,
) -> Vec<Change> {
    let pairs = buffer.text().pairs_returns();
    let mut spans = spans
        .into_iter()
        .filter(|(from, to)| from < to)
        .map(|(mut from, mut to)| {
            if !pairs {
                return (from, to);
            }
            if from > 0
                && buffer.char_at(from) == Some('\n')
                && buffer.char_at(from - 1) == Some('\r')
            {
                from -= 1;
            }
            if buffer.char_at(to - 1) == Some('\r') && buffer.char_at(to) == Some('\n') {
                to += 1;
            }
            (from, to)
        })
        .collect::<Vec<_>>();
    spans.sort_unstable();

    let mut merged: Vec<(Offset, Offset)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        if let Some((_, previous_to)) = merged.last_mut()
            && from <= *previous_to
        {
            *previous_to = (*previous_to).max(to);
        } else {
            merged.push((from, to));
        }
    }
    merged
        .into_iter()
        .map(|(from, to)| Change::new(from, to, ""))
        .collect()
}

fn pair_closer(character: char) -> Option<char> {
    match character {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '\'' | '"' => Some(character),
        _ => None,
    }
}

/// A bounded scan; a longer backslash run conservatively disables pairing.
fn pair_quote_escaped(buffer: &Buffer, offset: Offset) -> bool {
    let mut slashes = 0;
    for before in (offset.saturating_sub(64)..offset).rev() {
        if buffer.char_at(before) != Some('\\') {
            break;
        }
        slashes += 1;
    }
    slashes == 64 || slashes % 2 == 1
}

/// The byte index where the last user-perceived character of `text` starts.
pub(super) fn last_cluster(text: &str) -> usize {
    let start = crate::grapheme::str_previous(text, text.chars().count());
    text.char_indices().nth(start).map_or(0, |(index, _)| index)
}

/// The replacement of `[from, to)` with `text`, as adjacent changes. Each cut
/// pairs an offset inside the span with the byte index in `text` that a
/// position there moves to. Cuts are in ascending order.
pub(super) fn split_change(
    from: Offset,
    to: Offset,
    text: &str,
    cuts: &[(Offset, usize)],
) -> Vec<Change> {
    let mut start = (from, 0);
    cuts.iter()
        .copied()
        .chain([(to, text.len())])
        .map(|end| {
            let change = Change::new(start.0, end.0, &text[start.1..end.1]);
            start = end;
            change
        })
        .collect()
}

/// Merge overlapping projections without joining distinct adjacent selections.
fn merge_operative_spans(mut spans: Vec<(Offset, Offset)>) -> Vec<(Offset, Offset)> {
    spans.sort_unstable();
    let mut merged: Vec<(Offset, Offset)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        match merged.last_mut() {
            Some(previous) if from < previous.1 || (from, to) == *previous => {
                previous.1 = previous.1.max(to)
            }
            _ => merged.push((from, to)),
        }
    }
    merged
}
