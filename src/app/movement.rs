// SPDX-License-Identifier: MPL-2.0

//! Pure character-offset movement and selection-span calculations.
//!
//! Offsets count code points, but every caret this module produces rests at
//! the start of a user-perceived character: stepping crosses a whole emoji
//! sequence or base-and-marks cluster at once, and a selection's inclusive end
//! covers its cluster entirely.

// Application-module dependencies:
use super::{
    Buffer, Change, DiffProjection, Motion, Offset, Position, Range, ResolvedFold, Selection,
    UnicodeWidthChar, next_visible_row, previous_visible_row, project_visible_rows,
};
use crate::word_class::{self, WordClass};

/// Whether a character can be part of an identifier, which is what completion
/// and rename ask. Word motions and the rest read `word_class` instead.
pub(super) fn is_identifier(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// True when a character occupies exactly one terminal cell.
///
/// A jump label is drawn in place of the character underneath it, so it can
/// only cover characters that are the same width it is.
pub(super) fn is_single_cell(ch: char) -> bool {
    UnicodeWidthChar::width(ch) == Some(1)
}

/// Starts of the characters after the one at `offset`, skipping line feeds.
///
/// Characters are streamed from one boundary rather than found one search at
/// a time, so a long scan such as a missed `f` costs about what reading the
/// code points does.
pub(super) fn offsets_after(buffer: &Buffer, offset: Offset) -> impl Iterator<Item = Offset> + '_ {
    let mut position = buffer.next_grapheme(offset);
    crate::grapheme::clusters(buffer.text().rope().chars_at(position)).filter_map(move |cluster| {
        let start = position;
        position += cluster.chars;
        (cluster.first != '\n').then_some(start)
    })
}

/// Starts of the characters before the one at `offset`, nearest first,
/// skipping line feeds.
pub(super) fn offsets_before(buffer: &Buffer, offset: Offset) -> impl Iterator<Item = Offset> + '_ {
    let start = buffer.grapheme_floor(offset);
    std::iter::successors(
        (start > 0).then(|| buffer.previous_grapheme(start)),
        |candidate| (*candidate > 0).then(|| buffer.previous_grapheme(*candidate)),
    )
    .filter(move |candidate| buffer.char_at(*candidate) != Some('\n'))
}

pub(super) fn next_offset(buffer: &Buffer, offset: Offset) -> Option<Offset> {
    offsets_after(buffer, offset).next()
}

pub(super) fn previous_offset(buffer: &Buffer, offset: Offset) -> Option<Offset> {
    offsets_before(buffer, offset).next()
}

/// The first code point of the user-perceived character containing `offset`.
pub(super) fn base_char(buffer: &Buffer, offset: Offset) -> Option<char> {
    buffer.char_at(buffer.grapheme_floor(offset))
}

pub(super) fn class_at(buffer: &Buffer, offset: Offset) -> Option<WordClass> {
    base_char(buffer, offset).filter(|ch| *ch != '\n')?;
    word_class_at(buffer, offset, false)
}

/// Character class for word motion, where a line terminator is a blank rather
/// than nothing at all.
///
/// `class_at` hides newlines because the Normal-mode cursor cannot rest on
/// one, and the offset walk it pairs with skips them for the same reason.
/// Word motion needs the opposite: a line break has to break a run of word
/// characters, or the last word of a row and the first word of the next row
/// read as one word and `w`, `b`, and `e` all step over the boundary.
pub(super) fn word_class_at(buffer: &Buffer, offset: Offset, long: bool) -> Option<WordClass> {
    match word_class::at(buffer.text(), offset)? {
        WordClass::LineEnding => Some(WordClass::Blank),
        class => Some(class.long(long)),
    }
}

/// Whether the half-open span is a whole word: its class ends at both sides.
pub(super) fn is_whole_word(buffer: &Buffer, from: Offset, to: Offset) -> bool {
    let class = |offset| word_class_at(buffer, offset, false);
    from < to
        && (from == 0 || class(from - 1) != class(from))
        && (to >= buffer.len_chars() || class(to) != class(to - 1))
}

/// Next offset for a word scan, line terminators included.
pub(super) fn word_scan_next(buffer: &Buffer, offset: Offset) -> Option<Offset> {
    (offset + 1 < buffer.len_chars()).then_some(offset + 1)
}

/// Previous offset for a word scan, line terminators included.
pub(super) fn word_scan_previous(offset: Offset) -> Option<Offset> {
    offset.checked_sub(1)
}

/// Offset of the last character in the document, for Normal-mode motion.
pub(super) fn document_end(buffer: &Buffer) -> Offset {
    buffer.row_end_offset(buffer.last_row(), false)
}

/// Where a forward word motion that runs out of words stops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WordMotionEnd {
    /// On the last row's last character, or on that row when it is empty.
    Caret,
    /// Just past that character, so an exclusive operand still takes it, as
    /// Vim's operators do at the end of the buffer.
    Exclusive,
}

/// The stop for a forward word motion that finds no further word.
///
/// Unlike `document_end`, this never reaches the empty row after a final
/// line break, which is not a Normal-mode caret position. An offset already
/// past it stays put, so a forward motion never moves back.
fn word_motion_end(buffer: &Buffer, offset: Offset, end: WordMotionEnd) -> Offset {
    buffer
        .row_end_offset(last_document_row(buffer), end == WordMotionEnd::Exclusive)
        .max(offset)
}

/// True when `offset` begins a word: it is non-whitespace and the preceding
/// character position has a different class.
pub(super) fn is_word_start(buffer: &Buffer, offset: Offset, long: bool) -> bool {
    let Some(class) = word_class_at(buffer, offset, long) else {
        return false;
    };
    if class.is_blank() {
        return false;
    }
    word_scan_previous(offset).and_then(|previous| word_class_at(buffer, previous, long))
        != Some(class)
}

pub(super) fn word_forward_kind(
    buffer: &Buffer,
    offset: Offset,
    long: bool,
    end: WordMotionEnd,
) -> Offset {
    let mut previous_class = word_class_at(buffer, offset, long);
    let mut candidate = offset;
    while let Some(next) = word_scan_next(buffer, candidate) {
        let class = word_class_at(buffer, next, long);
        if class.is_some_and(|class| !class.is_blank()) && previous_class != class {
            return next;
        }
        previous_class = class;
        candidate = next;
    }
    word_motion_end(buffer, offset, end)
}

pub(super) fn word_back_kind(buffer: &Buffer, offset: Offset, long: bool) -> Offset {
    let mut candidate = offset;
    while let Some(previous) = word_scan_previous(candidate) {
        if is_word_start(buffer, previous, long) {
            return previous;
        }
        candidate = previous;
    }
    0
}

/// Where a selecting word motion stops, as `editor.selecting_motions` reads
/// `w`, `e`, and `b` and their long-word variants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WordTarget {
    NextStart,
    NextEnd,
    PreviousStart,
}

/// The class a selecting word motion reads. Unlike `word_class_at`, a line
/// terminator keeps a class of its own rather than being a blank, so trailing
/// spaces and the break after them are different runs and a selection never
/// swallows a line break.
fn selecting_class_at(buffer: &Buffer, offset: Offset, long: bool) -> Option<WordClass> {
    word_class::at(buffer.text(), offset).map(|class| class.long(long))
}

fn is_line_ending(character: char) -> bool {
    matches!(character, '\n' | '\r')
}

/// Whether a selecting word motion stops between `previous` and `next`, which
/// are adjacent in the direction of travel rather than in the document.
fn reached_word_target(target: WordTarget, previous: WordClass, next: WordClass) -> bool {
    previous != next
        && match target {
            WordTarget::NextStart => next != WordClass::Blank,
            WordTarget::NextEnd | WordTarget::PreviousStart => {
                !previous.is_blank() || next == WordClass::LineEnding
            }
        }
}

/// The range a selecting word motion leaves: the text it crosses, selected,
/// in the shape Helix gives its word motions.
///
/// `w` selects from the cursor through the whitespace after the word, stopping
/// before the next word starts, so `w d` deletes a word and the space that
/// followed it. `e` selects through the end of the next word and `b` back to
/// the start of the previous one. Each press starts a fresh range rather than
/// extending the last, and a run of line terminators is stepped over before
/// the range begins, so no selection contains a line break. Growing a
/// selection stays the job of Select mode.
///
/// The walk is Helix's own, done in its half-open coordinates, where a
/// forward range ends one past the character under the cursor. Runyte's
/// inclusive range is converted in and back out, which is why the head of a
/// forward result is one less than where the walk stopped. A walk that finds
/// nothing to cross, at either end of the document, leaves the range as it
/// was.
pub(super) fn select_word_motion(
    buffer: &Buffer,
    range: Range,
    target: WordTarget,
    long: bool,
) -> Range {
    let len = buffer.len_chars();
    let (anchor, head) = if range.anchor <= range.head {
        (range.anchor, buffer.next_grapheme(range.head))
    } else {
        (buffer.next_grapheme(range.anchor), range.head)
    };
    let backward = target == WordTarget::PreviousStart;
    if (backward && head == 0) || (!backward && head >= len) {
        return range;
    }
    // The walk starts from the one character under the cursor, never from the
    // whole of a previous selection.
    let start = match (backward, anchor < head) {
        (false, true) => (head - 1, head),
        (false, false) => (head, buffer.next_grapheme(head)),
        (true, true) => (head, buffer.grapheme_floor(head - 1)),
        (true, false) => (head + 1, head),
    };
    let (anchor, head) = if backward {
        walk_word_backward(buffer, start, target, long)
    } else {
        walk_word_forward(buffer, start, target, long)
    };
    // The walk reads code points; the range it leaves rests on characters.
    match anchor.cmp(&head) {
        std::cmp::Ordering::Less => Range::new(
            buffer.grapheme_floor(anchor),
            buffer.grapheme_floor(head - 1),
        ),
        std::cmp::Ordering::Greater => Range::new(
            buffer.grapheme_floor(anchor - 1),
            buffer.grapheme_floor(head),
        ),
        std::cmp::Ordering::Equal => range,
    }
}

fn walk_word_forward(
    buffer: &Buffer,
    (mut anchor, mut head): (Offset, Offset),
    target: WordTarget,
    long: bool,
) -> (Offset, Offset) {
    let len = buffer.len_chars();
    let mut previous = head
        .checked_sub(1)
        .and_then(|at| selecting_class_at(buffer, at, long));
    while head < len && buffer.char_at(head).is_some_and(is_line_ending) {
        previous = Some(WordClass::LineEnding);
        head += 1;
    }
    if previous == Some(WordClass::LineEnding) {
        anchor = head;
    }
    let head_start = head;
    while head < len
        && let Some(next) = selecting_class_at(buffer, head, long)
    {
        if previous.is_none_or(|previous| reached_word_target(target, previous, next)) {
            if head == head_start {
                anchor = head;
            } else {
                break;
            }
        }
        previous = Some(next);
        head += 1;
    }
    (anchor, head)
}

fn walk_word_backward(
    buffer: &Buffer,
    (mut anchor, mut head): (Offset, Offset),
    target: WordTarget,
    long: bool,
) -> (Offset, Offset) {
    let mut previous = selecting_class_at(buffer, head, long);
    while head > 0 && buffer.char_at(head - 1).is_some_and(is_line_ending) {
        previous = Some(WordClass::LineEnding);
        head -= 1;
    }
    if previous == Some(WordClass::LineEnding) {
        anchor = head;
    }
    let head_start = head;
    while head > 0
        && let Some(next) = selecting_class_at(buffer, head - 1, long)
    {
        if previous.is_none_or(|previous| reached_word_target(target, previous, next)) {
            if head == head_start {
                anchor = head;
            } else {
                break;
            }
        }
        previous = Some(next);
        head -= 1;
    }
    (anchor, head)
}

/// Where Vim's `ge` or `gE` leaves the caret: on the previous word end, or on
/// the previous empty row, which Vim counts as a word. A scan that reaches the
/// start of the text stops there.
pub(super) fn word_end_backward(buffer: &Buffer, offset: Offset, long: bool) -> Offset {
    VimRows::new(buffer, long).backward_end_word(buffer.grapheme_floor(offset))
}

pub(super) fn word_end(buffer: &Buffer, offset: Offset, long: bool, end: WordMotionEnd) -> Offset {
    // The end found must lie past the whole character under the caret, not
    // on a mark of its own that reads as the end of its word.
    let past = buffer.next_grapheme(offset);
    let mut candidate = offset;
    loop {
        let class = word_class_at(buffer, candidate, long).unwrap_or(WordClass::Blank);
        if !class.is_blank() && candidate >= past {
            let next_class = word_scan_next(buffer, candidate)
                .and_then(|next| word_class_at(buffer, next, long));
            if next_class != Some(class) {
                return candidate;
            }
        }
        match word_scan_next(buffer, candidate) {
            Some(next) => candidate = next,
            None => return word_motion_end(buffer, offset, end),
        }
    }
}

/// Where Vim's `e` or `E` leaves the caret: on the next word end, crossing
/// empty rows, which `e` does not count as words.
///
/// A motion that runs out of words stops on the last row's last character, or
/// on that row when it is empty, as `WordMotionEnd::Caret` describes, or just
/// past that character for `WordMotionEnd::Exclusive`. Words are read with
/// Vim's blanks, as `VimRows` reads them.
pub(super) fn word_end_forward(
    buffer: &Buffer,
    offset: Offset,
    long: bool,
    end: WordMotionEnd,
) -> Offset {
    let rows = VimRows::new(buffer, long);
    rows.caret_end(offset, rows.end_word(offset, 1, false), end)
}

/// The half-open operand of an operator's `e` or `E` from one range, as
/// Vim's inclusive motion takes it: through the character the motion reaches.
///
/// A caret with no word end left to reach stays where it is, and the operand
/// still takes the character under it, so `de` on the text's last character
/// deletes it. A caret on an empty last row has no character to take, and its
/// operand is empty.
pub(super) fn word_end_for_operator(buffer: &Buffer, range: Range, long: bool) -> Range {
    let head = word_end_forward(buffer, range.head, long, WordMotionEnd::Caret);
    // The scan reads code points; the end rests on a character.
    let range = range.extend_to(buffer.grapheme_floor(head));
    let row = buffer.offset_to_row(range.head);
    if range.is_empty() && range.head == buffer.row_end_offset(row, true) {
        return range;
    }
    let (from, to) = operative_span(buffer, &range);
    Range::new(from, to)
}

/// Where Vim's Normal-mode `w` or `W` leaves the caret: on the next word
/// start, or on the next empty row, which Vim counts as a word. A row holding
/// only spaces or tabs is not empty and is crossed like other whitespace.
///
/// A motion that runs out of words stops on the last row's last character,
/// as `WordMotionEnd::Caret` describes, or just past it for
/// `WordMotionEnd::Exclusive`, so an exclusive operand still takes it. That
/// is Vim's `adjust_cursor`, which steps a caret off a row's terminator
/// position only after it has moved forward.
pub(super) fn word_or_empty_row_forward(
    buffer: &Buffer,
    offset: Offset,
    long: bool,
    end: WordMotionEnd,
) -> Offset {
    let rows = VimRows::new(buffer, long);
    rows.caret_end(offset, rows.forward_word(offset, 1, false), end)
}

/// Where Vim's Normal-mode `b` or `B` leaves the caret: on the previous word
/// start, or on the previous empty row. Rows holding only spaces or tabs are
/// crossed like other whitespace.
pub(super) fn word_or_empty_row_backward(buffer: &Buffer, offset: Offset, long: bool) -> Offset {
    VimRows::new(buffer, long).backward_word(offset, 1)
}

/// The half-open operand of `cw` or `cW` from one caret, as Vim computes it.
///
/// On a word this is Vim's `end_word` with its `cw` flag: the counted word
/// end, where a caret already on a word's last character stays there. On a
/// space, a tab or an empty row it is Vim's `fwd_word` for an operator: the
/// counted next word start, stopping on empty rows and at the end of the row
/// where the last counted word ends. A count that runs past the last word
/// takes the operand to the end of the last row it reached, as Vim does,
/// rather than over the final line break. When that scan ends at the start
/// of a later row and only indentation precedes the caret, Vim changes whole
/// rows, so the operand starts at the caret row's first column.
pub(super) fn words_for_change(buffer: &Buffer, start: Offset, long: bool, count: usize) -> Range {
    let rows = VimRows::new(buffer, long);
    let count = count.max(1);
    let start_row = buffer.offset_to_row(start);
    // Vim reads only a space or a tab as the whitespace that makes `cw` move
    // like `w`; any other character, other whitespace included, uses `ce`.
    let on_word =
        start < rows.row_end(start_row) && !matches!(base_char(buffer, start), Some(' ' | '\t'));
    let (mut end, mut inclusive) = if on_word {
        (rows.end_word(start, count, true), true)
    } else {
        (rows.forward_word(start, count, true), false)
    };
    let row = buffer.offset_to_row(end);
    let row_start = buffer.line_to_offset(row);
    // Vim never leaves an operator's end on a row's terminator once it has
    // moved forward: it steps back onto the row's last character instead.
    if end > start && end > row_start && end == rows.row_end(row) {
        end = rows.retreat(end);
        inclusive = true;
    }
    // An exclusive end at the start of a later row ends the previous row.
    // Vim then makes the change linewise when nothing but indentation comes
    // before the caret, so the indentation goes too, as it does for `cc`.
    let mut start = start;
    if !inclusive && row > start_row && end == row_start {
        end = rows.row_end(row - 1);
        let line_start = buffer.line_to_offset(start_row);
        if (line_start..start).all(|offset| matches!(buffer.char_at(offset), Some(' ' | '\t'))) {
            start = line_start;
        }
    }
    if inclusive && end < rows.row_end(buffer.offset_to_row(end)) {
        end = buffer.next_grapheme(end);
    }
    Range::new(start, end.max(start))
}

/// What an operator other than `c` takes from `w` or `W` at one caret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct WordOperand {
    /// Half-open. Whole rows, with their terminators, when `linewise`.
    pub(super) range: Range,
    pub(super) linewise: bool,
}

/// The operand of `dw`, `yw`, `>w` and the other operators' `w` or `W` from
/// one caret, as Vim computes it.
///
/// This is Vim's `fwd_word` for an operator: the counted next word start,
/// where the last counted word stops at the end of its row rather than
/// reaching into the next one, and each empty row counts as a word. Vim then
/// steps an end on a row's terminator back onto the row's last character and
/// includes it, so a scan that runs out of text takes the operand to the end
/// of the last row, keeping its line break. An exclusive end at the start of
/// a later row ends the previous row instead, and the operator becomes
/// linewise when only indentation precedes the caret.
///
/// `delete` adds the rule Vim's delete operator keeps from Vi: a delete that
/// spans rows, starts in indentation and leaves nothing but blanks after its
/// end deletes the rows whole.
pub(super) fn words_for_operator(
    buffer: &Buffer,
    start: Offset,
    long: bool,
    count: usize,
    delete: bool,
) -> WordOperand {
    let rows = VimRows::new(buffer, long);
    let start_row = buffer.offset_to_row(start);
    let mut end = rows.forward_word(start, count.max(1), true);
    let mut inclusive = false;
    let mut end_row = buffer.offset_to_row(end);
    let row_start = buffer.line_to_offset(end_row);
    if end > start && end > row_start && end == rows.row_end(end_row) {
        end = rows.retreat(end);
        inclusive = true;
    }
    let line_start = buffer.line_to_offset(start_row);
    let blank = |offset: Offset| matches!(buffer.char_at(offset), Some(' ' | '\t'));
    let in_indent = (line_start..start).all(blank);
    let whole_rows = |last: usize| WordOperand {
        range: Range::new(
            line_start,
            if last < buffer.last_row() {
                buffer.line_to_offset(last + 1)
            } else {
                buffer.len_chars()
            },
        ),
        linewise: true,
    };
    if !inclusive && end_row > start_row && end == row_start {
        end_row -= 1;
        if in_indent {
            return whole_rows(end_row);
        }
        end = rows.row_end(end_row);
    }
    if inclusive && end < rows.row_end(end_row) {
        end = buffer.next_grapheme(end);
    }
    if delete && end_row > start_row && in_indent && (end..rows.row_end(end_row)).all(blank) {
        return whole_rows(end_row);
    }
    WordOperand {
        range: Range::new(start, end.max(start)),
        linewise: false,
    }
}

/// Whitespace as Vim's word classes read it. A carriage return, a vertical
/// tab, a form feed and a next-line character are punctuation to Vim, and a
/// zero-width space is blank, so a scan that ports Vim's must not use
/// `char::is_whitespace` alone.
fn is_vim_blank(ch: char) -> bool {
    match ch {
        '\r' | '\u{0b}' | '\u{0c}' | '\u{85}' => false,
        '\u{200b}' => true,
        _ => ch.is_whitespace(),
    }
}

/// How one step of [`VimRows::advance`] moved, as Vim's `inc_cursor` reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    /// To another character of the same row.
    Within,
    /// Onto the row's terminator position.
    OntoRowEnd,
    /// To the start of the next row.
    NextRow,
    /// Nowhere: already on the last row's terminator position.
    Stuck,
}

impl Step {
    fn crossed(self) -> bool {
        matches!(self, Self::OntoRowEnd | Self::NextRow)
    }
}

/// Rows as Vim's word scans see them. A caret may stand on a row's terminator
/// position, which reads as whitespace, as Vim's cursor stands on a line's
/// trailing NUL, and the empty row after a final line terminator does not
/// exist.
struct VimRows<'a> {
    buffer: &'a Buffer,
    long: bool,
    last: usize,
}

impl<'a> VimRows<'a> {
    fn new(buffer: &'a Buffer, long: bool) -> Self {
        let mut last = buffer.last_row();
        if last > 0 && buffer.line_to_offset(last) == buffer.len_chars() {
            last -= 1;
        }
        Self { buffer, long, last }
    }

    fn row_end(&self, row: usize) -> Offset {
        self.buffer.line_to_offset(row) + self.buffer.line_len(row)
    }

    fn class(&self, offset: Offset) -> WordClass {
        let row = self.buffer.offset_to_row(offset);
        if offset >= self.row_end(row) {
            return WordClass::Blank;
        }
        let start = self.buffer.grapheme_floor(offset);
        if self.buffer.char_at(start).is_none_or(is_vim_blank) {
            return WordClass::Blank;
        }
        match word_class::classify(start, |at| self.buffer.char_at(at)) {
            // Vim reads what is left of Runyte's blanks as punctuation.
            None | Some(WordClass::LineEnding | WordClass::Blank) => WordClass::Punctuation,
            Some(class) => class,
        }
        .long(self.long)
    }

    fn on_empty_row(&self, offset: Offset) -> bool {
        self.buffer.line_len(self.buffer.offset_to_row(offset)) == 0
    }

    fn advance(&self, offset: &mut Offset) -> Step {
        let row = self.buffer.offset_to_row(*offset);
        let end = self.row_end(row);
        if *offset < end {
            *offset = self.buffer.next_grapheme(*offset).min(end);
            if *offset < end {
                Step::Within
            } else {
                Step::OntoRowEnd
            }
        } else if row < self.last {
            *offset = self.buffer.line_to_offset(row + 1);
            Step::NextRow
        } else {
            Step::Stuck
        }
    }

    fn retreat(&self, offset: Offset) -> Offset {
        let row = self.buffer.offset_to_row(offset);
        if offset > self.buffer.line_to_offset(row) {
            self.buffer.previous_grapheme(offset)
        } else {
            row.checked_sub(1).map_or(offset, |row| self.row_end(row))
        }
    }

    /// Vim's `adjust_cursor` after a forward motion from `origin` to
    /// `target`: a caret that moved onto a row's terminator position steps
    /// back onto the row's last character. An exclusive end stays there, just
    /// past that character.
    fn caret_end(&self, origin: Offset, target: Offset, end: WordMotionEnd) -> Offset {
        let row = self.buffer.offset_to_row(target);
        if end == WordMotionEnd::Caret
            && target > origin
            && target > self.buffer.line_to_offset(row)
            && target == self.row_end(row)
        {
            self.retreat(target)
        } else {
            target
        }
    }

    /// Vim's `fwd_word`: each count moves to the next word start or empty
    /// row. With `eol`, as an operator calls it, the last count stops at the
    /// end of the row it starts on, whether the row ends inside a word or in
    /// the whitespace after it. A scan that runs out of text stops where it
    /// ran out, which may be the last row's terminator position.
    fn forward_word(&self, mut offset: Offset, count: usize, eol: bool) -> Offset {
        for remaining in (0..count).rev() {
            let row_end_stops = eol && remaining == 0;
            let class = self.class(offset);
            let last_row = self.buffer.offset_to_row(offset) >= self.last;
            let step = self.advance(&mut offset);
            if step == Step::Stuck || (step.crossed() && last_row) {
                return offset;
            }
            if step.crossed() && row_end_stops {
                return offset;
            }
            if !class.is_blank() {
                while self.class(offset) == class {
                    let step = self.advance(&mut offset);
                    if step == Step::Stuck || (step.crossed() && row_end_stops) {
                        return offset;
                    }
                }
            }
            while self.class(offset).is_blank() && !self.on_empty_row(offset) {
                let step = self.advance(&mut offset);
                if step == Step::Stuck || (step.crossed() && (last_row || row_end_stops)) {
                    return offset;
                }
            }
        }
        offset
    }

    /// Vim's `bck_word` as `b` and `B` call it: each count moves to the
    /// previous word start, or to an empty row, which counts as a word. A scan
    /// that reaches the start of the text stops there.
    fn backward_word(&self, mut offset: Offset, count: usize) -> Offset {
        'counts: for _ in 0..count {
            if !self.back(&mut offset) {
                return offset;
            }
            while self.class(offset).is_blank() {
                if self.on_empty_row(offset) {
                    continue 'counts;
                }
                if !self.back(&mut offset) {
                    return offset;
                }
            }
            let class = self.class(offset);
            while self.class(offset) == class {
                if !self.back(&mut offset) {
                    return offset;
                }
            }
            // The scan overshot the word's first character by one.
            self.advance(&mut offset);
        }
        offset
    }

    /// Vim's `dec_cursor`: one step back, onto the previous row's terminator
    /// position from a row's start. False, without moving, at the start.
    fn back(&self, offset: &mut Offset) -> bool {
        if *offset == 0 {
            return false;
        }
        *offset = self.retreat(*offset);
        true
    }

    /// Vim's `bckend_word` as `ge` and `gE` call it: one step back to the
    /// previous word end, or to an empty row, which counts as a word. A scan
    /// that reaches the start of the text stops there.
    fn backward_end_word(&self, mut offset: Offset) -> Offset {
        let class = self.class(offset);
        if !self.back(&mut offset) {
            return offset;
        }
        if !class.is_blank() {
            while self.class(offset) == class {
                if !self.back(&mut offset) {
                    return offset;
                }
            }
        }
        while self.class(offset).is_blank() && !self.on_empty_row(offset) {
            if !self.back(&mut offset) {
                return offset;
            }
        }
        offset
    }

    /// Vim's `end_word`: each count moves to the next word end, skipping
    /// blanks and empty rows. With `stop`, as `cw` calls it, a caret at a
    /// word's end stays there for the first count. A scan that runs out of
    /// text stops where it ran out.
    fn end_word(&self, mut offset: Offset, count: usize, mut stop: bool) -> Offset {
        for _ in 0..count {
            let class = self.class(offset);
            if self.advance(&mut offset) == Step::Stuck {
                return offset;
            }
            if !class.is_blank() && self.class(offset) == class {
                if !self.skip_class(&mut offset, class) {
                    return offset;
                }
            } else if !stop || class.is_blank() {
                while self.class(offset).is_blank() {
                    if self.advance(&mut offset) == Step::Stuck {
                        return offset;
                    }
                }
                let class = self.class(offset);
                if !self.skip_class(&mut offset, class) {
                    return offset;
                }
            }
            offset = self.retreat(offset);
            stop = false;
        }
        offset
    }

    /// Moves past a run of `class`; false when the text ends inside it.
    fn skip_class(&self, offset: &mut Offset, class: WordClass) -> bool {
        while self.class(*offset) == class {
            if self.advance(offset) == Step::Stuck {
                return false;
            }
        }
        true
    }
}

pub(super) fn insert_word_back(buffer: &Buffer, offset: Offset) -> Offset {
    let Some(mut candidate) = previous_offset(buffer, offset) else {
        return 0;
    };
    while buffer.char_at(candidate).is_some_and(char::is_whitespace) {
        let Some(previous) = previous_offset(buffer, candidate) else {
            return 0;
        };
        candidate = previous;
    }
    let class = class_at(buffer, candidate).unwrap_or(WordClass::Blank);
    while let Some(previous) = previous_offset(buffer, candidate) {
        if class_at(buffer, previous) != Some(class) {
            break;
        }
        candidate = previous;
    }
    candidate
}

pub(super) fn insert_word_forward(buffer: &Buffer, offset: Offset) -> Offset {
    let len = buffer.len_chars();
    if offset >= len {
        return len;
    }
    let mut candidate = offset;
    while buffer.char_at(candidate).is_some_and(char::is_whitespace) {
        let Some(next) = next_offset(buffer, candidate) else {
            return len;
        };
        candidate = next;
    }
    let class = class_at(buffer, candidate).unwrap_or(WordClass::Blank);
    while let Some(next) = next_offset(buffer, candidate) {
        if class_at(buffer, next) != Some(class) {
            break;
        }
        candidate = next;
    }
    buffer.next_grapheme(candidate).min(len)
}

/// Inclusive-start, exclusive-end bounds of the word under `offset`, confined
/// to a single row.
pub(super) fn word_bounds(buffer: &Buffer, offset: Offset) -> (Offset, Offset) {
    run_bounds(buffer, offset, |offset| class_at(buffer, offset))
}

/// `word_bounds` for an identifier, which may mix scripts: `変数名カウント` is
/// one name.
pub(super) fn identifier_bounds(buffer: &Buffer, offset: Offset) -> (Offset, Offset) {
    run_bounds(buffer, offset, |offset| {
        class_at(buffer, offset).map(|class| match base_char(buffer, offset) {
            Some(ch) if is_identifier(ch) => WordClass::Word,
            _ => class,
        })
    })
}

fn run_bounds(
    buffer: &Buffer,
    offset: Offset,
    class_at: impl Fn(Offset) -> Option<WordClass>,
) -> (Offset, Offset) {
    let Some(class) = class_at(offset) else {
        return (offset, offset);
    };
    let row = buffer.offset_to_row(offset);
    let mut start = offset;
    let mut end = offset;
    while let Some(previous) = previous_offset(buffer, start) {
        if buffer.offset_to_row(previous) != row || class_at(previous) != Some(class) {
            break;
        }
        start = previous;
    }
    while let Some(next) = next_offset(buffer, end) {
        if buffer.offset_to_row(next) != row || class_at(next) != Some(class) {
            break;
        }
        end = next;
    }
    (start, buffer.next_grapheme(end))
}

/// The half-open span an operation acts on: the range plus the character under
/// the caret. A non-empty row stops before its line terminator, while an empty
/// row acts on the terminator itself so commands such as `d` can remove it.
/// Whether a periodic Git refresh replaces this buffer's whole text.
///
/// These are the projections rebuilt from provider output. A tracked source
/// file is not one of them: a refresh reconciles its gutter, not its text.
pub(super) fn is_refreshed_projection(buffer: &Buffer) -> bool {
    buffer.is_git_status()
        || buffer.is_git_branches()
        || buffer.is_git_worktrees()
        || buffer.is_git_log()
        || buffer.is_git_blame()
        || buffer.is_git_stash()
        // The review's diff follows the file by itself and waits for a
        // selection by itself.
        || buffer.is_diff()
            && !matches!(
                buffer.generated_view_identity(),
                Some(crate::buffer::GeneratedViewIdentity::AgentReviewFile { .. })
            )
}

/// Whether a selection represents something the person chose rather than
/// where their cursor happens to sit.
///
/// This is the rule `App::scoping_region` already uses to decide whether a
/// search should narrow: a bare caret is a one-character range in this
/// grammar, so several ranges or a range of two or more characters is what
/// distinguishes a deliberate selection, such as the one `s` leaves behind
/// on every search match.
pub(super) fn selection_is_deliberate(buffer: &Buffer, selection: &Selection) -> bool {
    selection.ranges().len() > 1
        || selection.ranges().iter().any(|range| {
            let (from, to) = operative_span(buffer, range);
            to.saturating_sub(from) >= 2
        })
}

/// `spans` widened to whole rows, with those that then cover one run of rows
/// folded into a single span.
///
/// Two selections sitting on different columns of one row do not overlap until
/// they are widened, and `Transaction::new` drops a change overlapping an
/// earlier one — deliberately, since two cursors editing one region is a
/// selection-model bug. Leaving them apart would therefore skip rows the status
/// line had just reported as formatted.
///
/// Spans divided by nothing but a single line terminator are folded too. Their
/// rows are consecutive and every one of them is selected, so they are one run
/// of rows rather than two, and formatting them apart would give one table two
/// sets of column widths. A wider gap holds a row nobody selected, which stays
/// outside the change and keeps the two spans apart.
pub(super) fn merged_line_spans(
    buffer: &Buffer,
    spans: Vec<(Offset, Offset)>,
) -> Vec<(Offset, Offset)> {
    let mut spans: Vec<(Offset, Offset)> = spans
        .into_iter()
        .map(|(from, to)| whole_line_span(buffer, from, to))
        .collect();
    spans.sort_unstable();
    let mut merged: Vec<(Offset, Offset)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        match merged.last_mut() {
            Some(previous)
                if from <= previous.1
                    || matches!(buffer.slice(previous.1, from).as_str(), "\n" | "\r\n") =>
            {
                previous.1 = previous.1.max(to);
            }
            _ => merged.push((from, to)),
        }
    }
    merged
}

/// `from`..`to` widened to cover in full every row it touches, and no other.
///
/// The row a span ends *at* is not one it touches: a span stopping at column
/// zero of the following row, which a pointer drag produces, ends on the row
/// before it. Neither is the row after a trailing terminator, which is why the
/// last selected character rather than the span's end decides the final row.
pub(super) fn whole_line_span(buffer: &Buffer, from: Offset, to: Offset) -> (Offset, Offset) {
    let last = if to > from { to - 1 } else { from };
    (
        buffer.line_to_offset(buffer.offset_to_row(from)),
        buffer.row_end_offset(buffer.offset_to_row(last), true),
    )
}

/// `to` with a trailing line terminator held back, keeping it out of a change
/// that would otherwise pull the following row up.
pub(super) fn without_trailing_line_terminator(
    buffer: &Buffer,
    from: Offset,
    to: Offset,
) -> Offset {
    if to <= from || buffer.char_at(to - 1) != Some('\n') {
        return to;
    }
    let to = to - 1;
    if to > from && buffer.text().pairs_returns() && buffer.char_at(to - 1) == Some('\r') {
        to - 1
    } else {
        to
    }
}

/// Changes that strip trailing spaces and tabs from each of `rows`.
///
/// Shared by the save-time trim and the `_` command so the two cannot disagree
/// about what counts as trailing whitespace. Rows must be unique: two changes
/// covering one line would overlap inside a single transaction.
pub(super) fn trailing_whitespace_changes(
    buffer: &Buffer,
    rows: impl Iterator<Item = usize>,
) -> Vec<Change> {
    trailing_whitespace_changes_iter(buffer, rows).collect()
}

/// Streams the shared trim decisions so retained previews can bound admission.
pub(super) fn trailing_whitespace_changes_iter(
    buffer: &Buffer,
    rows: impl Iterator<Item = usize>,
) -> impl Iterator<Item = Change> {
    rows.filter_map(move |row| {
        let line = buffer.line_string(row);
        let trimmed = line.trim_end_matches([' ', '\t']);
        let trimmed_len = trimmed.chars().count();
        let line_len = line.chars().count();
        (trimmed_len < line_len).then(|| {
            let start = buffer.line_to_offset(row);
            Change::new(start + trimmed_len, start + line_len, "")
        })
    })
}

/// Vim's opt-in exclusive motion rule for an operand that ends at the start
/// of a later row than it starts on: the end moves back to the end of the
/// previous row, and the operand becomes linewise when nothing but spaces or
/// tabs precede its start. The end is the target of a forward motion and the
/// origin of a backward one. Ordinary half-open selections never pass
/// through this projection, nor do the ranges of `origin`, which the motion
/// left where they were.
pub(super) fn exclusive_motion_selection(
    buffer: &Buffer,
    origin: &Selection,
    selection: &Selection,
) -> Selection {
    let mut all_linewise = true;
    let mut adjusted = selection.transform(|range| {
        if origin
            .ranges()
            .binary_search_by_key(&range.from(), |range| range.from())
            .is_ok_and(|index| origin.ranges()[index] == range)
        {
            all_linewise = false;
            return range;
        }
        let (from, to) = (range.from(), range.to());
        let from_row = buffer.offset_to_row(from);
        let to_row = buffer.offset_to_row(to);
        if to_row <= from_row || to != buffer.line_to_offset(to_row) {
            all_linewise = false;
            return range;
        }
        let start = buffer.line_to_offset(from_row);
        let end = start + buffer.line_len(from_row);
        let first = (start..end)
            .find(|offset| {
                buffer
                    .char_at(*offset)
                    .is_some_and(|ch| !matches!(ch, ' ' | '\t'))
            })
            .unwrap_or(end);
        let previous_row_end = buffer.line_to_offset(to_row - 1) + buffer.line_len(to_row - 1);
        match (from <= first, range.anchor <= range.head) {
            (true, true) => Range::new(start, range.head),
            // A backward operand keeps its start, where Vim leaves the caret
            // after a yank; a change still takes the first row whole.
            (true, false) => range,
            (false, forward) => {
                all_linewise = false;
                if forward {
                    Range::new(range.anchor, previous_row_end)
                } else {
                    Range::new(previous_row_end, range.head)
                }
            }
        }
    });
    if all_linewise {
        adjusted = adjusted.with_extent(crate::selection::SelectionExtent::Linewise);
    }
    adjusted
}

/// An operative span without changing the selection's reversible endpoints.
/// The final row separator belongs to linewise delete/register policy, rather
/// than this content projection. Half-open endpoints retain their exclusivity.
pub(super) fn selection_span(
    buffer: &Buffer,
    range: &Range,
    semantics: super::SelectionSemantics,
    mode_linewise: bool,
) -> (Offset, Offset) {
    let half_open = semantics.is_half_open();
    if mode_linewise {
        let last = if half_open && !range.is_empty() {
            range.to() - 1
        } else {
            range.to()
        };
        let first_row = buffer.offset_to_row(range.from());
        let last_row = buffer.offset_to_row(last);
        return (
            buffer.line_to_offset(first_row),
            buffer.row_end_offset(last_row, true),
        );
    }
    if half_open {
        (range.from(), range.to())
    } else {
        operative_span(buffer, range)
    }
}

/// The operative span of a range that also takes the line break of an empty
/// row it ends on, as Vim's Visual mode does. `operative_span` stops before
/// that break, since the row holds no character. The last row's break stays:
/// Vim cannot join past it. A caret on an empty last row takes nothing, not
/// even the break before it.
pub(super) fn operative_span_with_empty_row_break(
    buffer: &Buffer,
    range: &Range,
) -> (Offset, Offset) {
    let row = buffer.offset_to_row(range.to());
    let empty_row = buffer.line_len(row) == 0;
    if empty_row && row < last_document_row(buffer) {
        (range.from(), buffer.line_to_offset(row + 1))
    } else if empty_row && range.is_empty() {
        (range.from(), range.from())
    } else {
        operative_span(buffer, range)
    }
}

pub(super) fn operative_span(buffer: &Buffer, range: &Range) -> (Offset, Offset) {
    let from = range.from();
    let to = range.to();
    let row = buffer.offset_to_row(to);
    if range.is_empty() && buffer.line_len(row) == 0 {
        if row < buffer.last_row() {
            return (from, buffer.line_to_offset(row + 1));
        }
        if row > 0 {
            let previous_end = buffer.line_to_offset(row - 1) + buffer.line_len(row - 1);
            return (previous_end, from);
        }
    }
    let row_end = buffer.line_to_offset(row) + buffer.line_len(row);
    (from, buffer.next_grapheme(to).min(row_end).max(from))
}

/// The column of a caret that vertical motions keep: a screen column where
/// rows are wrapped.
pub(super) fn vertical_column(
    buffer: &Buffer,
    offset: Offset,
    width: usize,
    tab_width: usize,
    soft_wrap: bool,
) -> usize {
    let position = buffer.position_of(offset);
    if soft_wrap {
        crate::wrap::line_screen_column(buffer, position.row, position.col, width, tab_width)
    } else {
        position.col
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn move_offset_projected(
    buffer: &Buffer,
    offset: Offset,
    motion: Motion,
    viewport: (usize, usize, usize),
    width: usize,
    tab_width: usize,
    soft_wrap: bool,
    folds: &[ResolvedFold],
    diff: Option<DiffProjection<'_>>,
    last_row: usize,
    desired: usize,
) -> Offset {
    let (viewport_height, scroll_row, scroll_wrap) = viewport;
    let position = buffer.position_of(offset);
    let move_once = |position: Position, down: bool| {
        let current = if soft_wrap {
            crate::wrap::line_segment_index(buffer, position.row, position.col, width, tab_width)
        } else {
            0
        };
        let (row, segment) = if down {
            if soft_wrap
                && current + 1
                    < crate::wrap::movable_segments(buffer, position.row, width, tab_width)
            {
                (position.row, current + 1)
            } else {
                let row = next_visible_row(folds, position.row, last_row);
                if row == position.row {
                    return position;
                }
                (row, 0)
            }
        } else if soft_wrap && current > 0 {
            (position.row, current - 1)
        } else {
            let row = previous_visible_row(folds, position.row);
            if row == position.row {
                return position;
            }
            let segment = if soft_wrap {
                crate::wrap::movable_segments(buffer, row, width, tab_width).saturating_sub(1)
            } else {
                0
            };
            (row, segment)
        };
        let col = if soft_wrap {
            crate::wrap::line_column_for_screen(buffer, row, segment, desired, width, tab_width)
        } else {
            desired.min(buffer.line_len(row))
        };
        Position::new(row, col)
    };
    let target = match motion {
        Motion::Up | Motion::Down => move_once(position, matches!(motion, Motion::Down)),
        Motion::PageUp | Motion::PageDown | Motion::HalfPageUp | Motion::HalfPageDown => {
            let down = matches!(motion, Motion::PageDown | Motion::HalfPageDown);
            let amount = if matches!(motion, Motion::PageUp | Motion::PageDown) {
                viewport_height
            } else {
                (viewport_height / 2).max(1)
            };
            let mut target = position;
            let mut remaining = amount;
            while remaining > 0 {
                let next = move_once(target, down);
                if next == target {
                    break;
                }
                // Page distances include a table's decorative rule even
                // though the caret skips it when crossing a row boundary.
                let rule = if soft_wrap && next.row != target.row {
                    let row = if down { target.row } else { next.row };
                    crate::wrap::table_layout(buffer, row, width, tab_width)
                        .map_or(0, |layout| layout.segments.len() - layout.height)
                } else {
                    0
                };
                remaining = remaining.saturating_sub(1 + rule);
                target = next;
            }
            target
        }
        Motion::WindowTop | Motion::WindowCenter | Motion::WindowBottom => {
            // Filler is not somewhere a caret can go, so the top, middle,
            // and bottom of the window are the first, middle, and last rows
            // that actually show a line.
            let rows = project_visible_rows(
                buffer,
                folds,
                scroll_row,
                scroll_wrap,
                viewport_height,
                width,
                tab_width,
                soft_wrap,
                diff,
            )
            .into_iter()
            .filter_map(|visual| {
                let row = visual.document_row.filter(|row| *row <= last_row)?;
                if let Some(index) = visual.segment.and_then(|segment| segment.table)
                    && crate::wrap::table_layout(buffer, row, width, tab_width)
                        .is_some_and(|layout| layout.is_separator(index))
                {
                    return None;
                }
                Some((row, visual.segment))
            })
            .collect::<Vec<_>>();
            if rows.is_empty() {
                position
            } else {
                let index = match motion {
                    Motion::WindowTop => 0,
                    Motion::WindowCenter => (rows.len() - 1) / 2,
                    Motion::WindowBottom => rows.len() - 1,
                    _ => unreachable!(),
                };
                let (document_row, segment) = rows[index];
                let col = segment.map_or_else(
                    || desired.min(buffer.line_len(document_row)),
                    |segment| {
                        let segment_index = segment.table.unwrap_or_else(|| {
                            crate::wrap::line_segment_index(
                                buffer,
                                document_row,
                                segment.start,
                                width,
                                tab_width,
                            )
                        });
                        crate::wrap::line_column_for_screen(
                            buffer,
                            document_row,
                            segment_index,
                            desired,
                            width,
                            tab_width,
                        )
                    },
                );
                Position::new(document_row, col)
            }
        }
        _ => position,
    };
    buffer.clamp_offset(buffer.offset_of(target), false)
}

pub(super) fn move_offset(
    buffer: &Buffer,
    offset: Offset,
    motion: Motion,
    viewport_height: usize,
    scroll_row: usize,
) -> Offset {
    // Word and line motions scan code points; whatever they land on, the
    // caret rests where the character containing it starts.
    buffer.grapheme_floor(move_offset_unsnapped(
        buffer,
        offset,
        motion,
        viewport_height,
        scroll_row,
    ))
}

fn move_offset_unsnapped(
    buffer: &Buffer,
    offset: Offset,
    motion: Motion,
    viewport_height: usize,
    scroll_row: usize,
) -> Offset {
    let position = buffer.position_of(offset);
    let last_row = buffer.last_row();
    let on_row = |row: usize| {
        let row = row.min(last_row);
        let col = position.col.min(buffer.line_len(row));
        buffer.clamp_offset(buffer.line_to_offset(row) + col, false)
    };
    match motion {
        Motion::Left => {
            if position.col > 0 {
                buffer.previous_grapheme(offset)
            } else if position.row > 0 {
                buffer.row_end_offset(position.row - 1, false)
            } else {
                offset
            }
        }
        Motion::Right => {
            let next = buffer.next_grapheme(offset);
            if next < buffer.line_to_offset(position.row) + buffer.line_len(position.row) {
                next
            } else if position.row < last_row {
                buffer.line_to_offset(position.row + 1)
            } else {
                offset
            }
        }
        Motion::LeftOnLine if position.col > 0 => buffer.previous_grapheme(offset),
        Motion::LeftOnLine => offset,
        Motion::RightOnLine | Motion::RightPastLine => {
            let next = buffer.next_grapheme(offset);
            let end = buffer.row_end_offset(position.row, true);
            if next < end || (next == end && matches!(motion, Motion::RightPastLine)) {
                next
            } else {
                offset
            }
        }
        Motion::Up => on_row(position.row.saturating_sub(1)),
        Motion::Down => on_row(position.row + 1),
        Motion::LineStart => buffer.line_to_offset(position.row),
        Motion::LineEnd => buffer.row_end_offset(position.row, false),
        Motion::FileStart => 0,
        Motion::FileEnd => document_end(buffer),
        Motion::WordForward => word_forward_kind(buffer, offset, false, WordMotionEnd::Caret),
        Motion::WordBack => word_back_kind(buffer, offset, false),
        Motion::WordEnd => word_end(buffer, offset, false, WordMotionEnd::Caret),
        Motion::WordEndBackward => word_end_backward(buffer, offset, false),
        Motion::LongWordEndBackward => word_end_backward(buffer, offset, true),
        Motion::LongWordForward => word_forward_kind(buffer, offset, true, WordMotionEnd::Caret),
        Motion::LongWordBack => word_back_kind(buffer, offset, true),
        Motion::LongWordEnd => word_end(buffer, offset, true, WordMotionEnd::Caret),
        Motion::WordOrEmptyRowForward => {
            word_or_empty_row_forward(buffer, offset, false, WordMotionEnd::Caret)
        }
        Motion::WordOrEmptyRowBack => word_or_empty_row_backward(buffer, offset, false),
        Motion::LongWordOrEmptyRowForward => {
            word_or_empty_row_forward(buffer, offset, true, WordMotionEnd::Caret)
        }
        Motion::LongWordOrEmptyRowBack => word_or_empty_row_backward(buffer, offset, true),
        Motion::WordEndForward => word_end_forward(buffer, offset, false, WordMotionEnd::Caret),
        Motion::LongWordEndForward => word_end_forward(buffer, offset, true, WordMotionEnd::Caret),
        Motion::NextParagraphBoundary => paragraph_boundary(buffer, offset, true),
        Motion::PreviousParagraphBoundary => paragraph_boundary(buffer, offset, false),
        Motion::NextParagraph => next_paragraph(buffer, offset),
        Motion::PreviousParagraph => previous_paragraph(buffer, offset),
        Motion::FirstNonBlank => first_non_blank(buffer, position.row),
        Motion::FirstNonWhitespace => {
            let column = buffer
                .line_string(position.row)
                .chars()
                .position(|character| !character.is_whitespace())
                .unwrap_or(0);
            buffer.clamp_offset(buffer.line_to_offset(position.row) + column, false)
        }
        Motion::PageUp => on_row(position.row.saturating_sub(viewport_height)),
        Motion::PageDown => on_row(position.row + viewport_height),
        Motion::HalfPageUp => on_row(position.row.saturating_sub((viewport_height / 2).max(1))),
        Motion::HalfPageDown => on_row(position.row + (viewport_height / 2).max(1)),
        Motion::WindowTop => on_row(scroll_row),
        Motion::WindowCenter => on_row(scroll_row + viewport_height / 2),
        Motion::WindowBottom => on_row(scroll_row + viewport_height.saturating_sub(1)),
    }
}

pub(super) fn next_paragraph(buffer: &Buffer, offset: Offset) -> Offset {
    let mut row = buffer.offset_to_row(offset);
    let last_row = buffer.last_row();

    while row <= last_row && buffer.line_len(row) > 0 {
        row += 1;
    }
    while row <= last_row && buffer.line_len(row) == 0 {
        row += 1;
    }

    if row <= last_row {
        buffer.line_to_offset(row)
    } else {
        document_end(buffer)
    }
}

pub(super) fn previous_paragraph(buffer: &Buffer, offset: Offset) -> Offset {
    let position = buffer.position_of(offset);
    if buffer.line_len(position.row) > 0 && position.col > 0 {
        return buffer.line_to_offset(position.row);
    }

    let mut row = position.row;
    if row == 0 {
        return 0;
    }
    row -= 1;
    while row > 0 && buffer.line_len(row) == 0 {
        row -= 1;
    }
    while row > 0 && buffer.line_len(row - 1) > 0 {
        row -= 1;
    }
    buffer.line_to_offset(row)
}

/// Last logical line, excluding only the empty sentinel after a final newline.
pub(super) fn last_document_row(buffer: &Buffer) -> usize {
    let last = buffer.last_row();
    if last > 0 && buffer.line_to_offset(last) == buffer.len_chars() {
        last - 1
    } else {
        last
    }
}

/// Grows each span of rows for an operator that takes whole rows: `above` rows
/// up, as far as row 0, and `below` rows down, as far as `last_row` or the
/// span's own last row. A span that should grow and cannot is dropped, and
/// spans that come to share a row are joined.
///
/// The spans are in row order. Returns them with the index of the one that
/// holds the primary, or `None` when none is left.
pub(super) fn grow_row_spans(
    spans: impl IntoIterator<Item = (usize, usize)>,
    primary: usize,
    above: usize,
    below: usize,
    last_row: usize,
) -> Option<(Vec<(usize, usize)>, usize)> {
    let mut grown: Vec<(usize, usize)> = Vec::new();
    let mut grown_primary = 0;
    for (index, (first, last)) in spans.into_iter().enumerate() {
        let top = first.saturating_sub(above);
        let bottom = last.saturating_add(below).min(last_row.max(last));
        if above + below > 0 && (top, bottom) == (first, last) {
            continue;
        }
        match grown.last_mut() {
            Some(previous) if top <= previous.1 => previous.1 = previous.1.max(bottom),
            _ => grown.push((top, bottom)),
        }
        if index <= primary {
            grown_primary = grown.len() - 1;
        }
    }
    (!grown.is_empty()).then_some((grown, grown_primary))
}

/// The first non-blank character of a row, or its last when it has none.
pub(super) fn first_non_blank(buffer: &Buffer, row: usize) -> Offset {
    buffer
        .line_string(row)
        .chars()
        .position(|ch| !ch.is_whitespace())
        .map(|column| buffer.grapheme_floor(buffer.line_to_offset(row) + column))
        .unwrap_or_else(|| buffer.row_end_offset(row, false))
}

/// Paragraph boundaries are empty lines, not whitespace-only lines. Leave
/// the current run of empty lines first, then stop at the next empty line.
pub(super) fn paragraph_boundary(buffer: &Buffer, offset: Offset, forward: bool) -> Offset {
    let last = last_document_row(buffer);
    let mut row = buffer.offset_to_row(offset).min(last);
    let mut in_text = buffer.line_len(row) > 0;
    loop {
        if forward {
            if row == last {
                return buffer.row_end_offset(last, false);
            }
            row += 1;
        } else {
            if row == 0 {
                return 0;
            }
            row -= 1;
        }
        if buffer.line_len(row) == 0 {
            if in_text {
                return buffer.line_to_offset(row);
            }
        } else {
            in_text = true;
        }
    }
}
