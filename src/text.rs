// SPDX-License-Identifier: MPL-2.0

//! Rope-backed text storage, coordinates, and transactional edits.
//!
//! Character offsets are the single internal coordinate. [`Position`] is a
//! derived view coordinate: it exists so rendering and user-facing commands can
//! speak in rows and columns, and it is converted at that boundary rather than
//! stored.
//!
//! Every mutation of buffer text goes through a [`Transaction`]. Applying one
//! returns a [`Revert`], which is the inverse transaction. Undo history is a
//! stack of those inverses, so its memory cost is proportional to the size of
//! each edit rather than to the size of the document.
//!
//! Ropey is configured for LF-only line breaks so that line indexing matches
//! the `split('\n')` semantics the durable formats and tests already assume.
//!
//! A row therefore always ends at a line feed. Whether a carriage return
//! directly before it belongs to the ending or is the row's last character is
//! the document's [`LineEnding`], which is fixed when the text is loaded.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use ropey::{Rope, RopeSlice};

/// A character offset into a document.
pub type Offset = usize;

/// A derived view coordinate. `col` is a character index within the row, not a
/// byte index and not a display column.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Position {
    pub row: usize,
    pub col: usize,
}

impl Position {
    pub fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }
}

/// How a document ends its rows.
///
/// A line feed is always a row break. This decides only what a carriage return
/// directly before one is: part of the ending in a [`LineEnding::Crlf`]
/// document, and an ordinary character in a [`LineEnding::Lf`] one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }

    /// The ending most of `value`'s rows have, LF when it is a tie, or `None`
    /// when it holds no line break.
    pub fn of(value: &str) -> Option<Self> {
        let breaks = value.bytes().filter(|byte| *byte == b'\n').count();
        Self::majority(breaks, [value])
    }

    /// Decides from a break count the caller already has, which leaves only
    /// the carriage returns to look for. Text without any is one search for a
    /// byte, and CRLF text is settled halfway through.
    fn majority<'a>(breaks: usize, pieces: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        if breaks == 0 {
            return None;
        }
        let mut pairs = 0;
        for piece in pieces {
            for (index, _) in piece.match_indices('\r') {
                if piece.as_bytes().get(index + 1) == Some(&b'\n') {
                    pairs += 1;
                    if pairs > breaks / 2 {
                        return Some(Self::Crlf);
                    }
                }
            }
        }
        Some(Self::Lf)
    }

    /// `text` with its line breaks written the way this ending writes them.
    ///
    /// `literal_returns` says the text came from a document where a carriage
    /// return before a line feed is a character, so only the line feed is a
    /// break. Otherwise the pair is one. A carriage return anywhere else is
    /// never a break and is kept.
    pub fn convert(self, text: &str, literal_returns: bool) -> String {
        let text = if literal_returns {
            text.to_owned()
        } else {
            text.replace("\r\n", "\n")
        };
        match self {
            Self::Lf => text,
            Self::Crlf => text.replace('\n', "\r\n"),
        }
    }
}

/// Which side of a replaced region an offset should land on when it is mapped
/// through a transaction that deleted the text it pointed into.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Assoc {
    /// Collapse to the start of the replacement.
    Before,
    /// Collapse to the end of the replacement.
    After,
}

/// Replacement of the half-open character range `[from, to)` with `text`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub from: Offset,
    pub to: Offset,
    pub text: String,
}

impl Change {
    pub fn new(from: Offset, to: Offset, text: impl Into<String>) -> Self {
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        Self {
            from,
            to,
            text: text.into(),
        }
    }

    fn inserted_len(&self) -> usize {
        self.text.chars().count()
    }

    fn removed_len(&self) -> usize {
        self.to - self.from
    }
}

/// An ordered set of non-overlapping changes applied as a single unit.
///
/// A transaction is the only way to mutate buffer text, and it is also the unit
/// of undo: a multi-cursor edit touching twenty ranges is one transaction and
/// therefore one undo step.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Transaction {
    changes: Vec<Change>,
    // Changes are immutable once normalized. Large prepared replacements must
    // not rescan their text for every selection, jump or search endpoint.
    inserted_chars: Vec<usize>,
    // Cumulative character delta after each normalized change, so each mapped
    // endpoint can locate its change without walking the transaction prefix.
    cumulative_deltas: Vec<isize>,
    /// What the text's line ending becomes, for a transaction that replaces
    /// the text from its source and for the inverse of one. An ordinary edit
    /// leaves the ending alone and has `None`.
    line_ending: Option<Option<LineEnding>>,
}

/// The inverse of an applied [`Transaction`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Revert {
    changes: Vec<Change>,
    line_ending: Option<Option<LineEnding>>,
}

impl Revert {
    pub fn into_transaction(self) -> Transaction {
        Transaction {
            line_ending: self.line_ending,
            ..Transaction::from_ordered(self.changes)
        }
    }
}

impl Transaction {
    /// Builds a transaction from arbitrary changes.
    ///
    /// Changes are sorted by position. Overlapping changes are merged by
    /// dropping the later one, because two cursors editing the same region is a
    /// selection-model bug rather than a text-model one, and silently
    /// corrupting the document is the worse failure.
    pub fn new(mut changes: Vec<Change>) -> Self {
        changes.sort_by_key(|change| (change.from, change.to));
        let mut ordered: Vec<Change> = Vec::with_capacity(changes.len());
        for change in changes {
            match ordered.last() {
                Some(previous) if change.from < previous.to => continue,
                Some(previous) if change.from == previous.to && change.from == previous.from => {
                    // Two pure insertions at the same point: keep both, in order.
                    ordered.push(change);
                }
                _ => ordered.push(change),
            }
        }
        Self::from_ordered(ordered)
    }

    fn from_ordered(changes: Vec<Change>) -> Self {
        let inserted_chars = changes.iter().map(Change::inserted_len).collect::<Vec<_>>();
        let mut delta = 0isize;
        let cumulative_deltas = changes
            .iter()
            .zip(&inserted_chars)
            .map(|(change, inserted)| {
                // Public raw changes can still be invalid here. Keep their
                // endpoints intact for the application boundary to reject;
                // constructing derived lookup metadata must not panic first.
                let removed = change.to.saturating_sub(change.from);
                let removed = isize::try_from(removed).unwrap_or(isize::MAX);
                let inserted = isize::try_from(*inserted).unwrap_or(isize::MAX);
                delta = delta.saturating_add(inserted.saturating_sub(removed));
                delta
            })
            .collect();
        Self {
            changes,
            inserted_chars,
            cumulative_deltas,
            line_ending: None,
        }
    }

    /// Makes this also change how the text it is applied to ends its rows,
    /// which undoing it takes back.
    pub(crate) fn with_line_ending(mut self, ending: Option<LineEnding>) -> Self {
        self.line_ending = Some(ending);
        self
    }

    pub fn change(from: Offset, to: Offset, text: impl Into<String>) -> Self {
        Self::new(vec![Change::new(from, to, text)])
    }

    pub fn insert(at: Offset, text: impl Into<String>) -> Self {
        Self::change(at, at, text)
    }

    pub fn delete(from: Offset, to: Offset) -> Self {
        Self::change(from, to, "")
    }

    pub fn is_empty(&self) -> bool {
        self.changes
            .iter()
            .all(|change| change.from == change.to && change.text.is_empty())
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Characters of replacement text this transaction carries. Undo history
    /// cost is the sum of this across retained entries, which is what makes it
    /// proportional to edit size rather than document size.
    pub fn footprint(&self) -> usize {
        self.inserted_chars.iter().sum()
    }

    /// Applies the transaction, returning its inverse.
    ///
    /// Forward changes are applied in descending order so that the offsets
    /// recorded against the original document stay valid as the rope shrinks
    /// and grows beneath them.
    pub fn apply(&self, rope: &mut Rope) -> Revert {
        let mut inverse = Vec::with_capacity(self.changes.len());
        let mut delta: isize = 0;
        for (change, &inserted) in self.changes.iter().zip(&self.inserted_chars) {
            let removed = rope
                .get_slice(change.from..change.to)
                .map(|slice| slice.to_string())
                .unwrap_or_default();
            let new_from = (change.from as isize + delta) as usize;
            let new_to = new_from + inserted;
            inverse.push(Change::new(new_from, new_to, removed));
            delta += inserted as isize - change.removed_len() as isize;
        }

        for change in self.changes.iter().rev() {
            if change.to > change.from {
                rope.remove(change.from..change.to);
            }
            if !change.text.is_empty() {
                rope.insert(change.from, &change.text);
            }
        }

        Revert {
            changes: inverse,
            line_ending: None,
        }
    }

    /// Maps an offset in the pre-transaction document to the post-transaction
    /// document.
    pub fn map_offset(&self, offset: Offset, assoc: Assoc) -> Offset {
        // Ends are ordered as well as starts. `Before` excludes every pure
        // insertion exactly at the endpoint; `After` includes all of them.
        let index = self.changes.partition_point(|change| {
            change.to <= offset && (assoc == Assoc::After || change.from < offset)
        });
        let delta = index
            .checked_sub(1)
            .map_or(0, |previous| self.cumulative_deltas[previous]);
        if let Some(change) = self.changes.get(index)
            && change.from < offset
        {
            // The offset pointed inside a replaced region.
            let start = (change.from as isize + delta) as usize;
            return match assoc {
                Assoc::Before => start,
                Assoc::After => start + self.inserted_chars[index],
            };
        }
        (offset as isize + delta).max(0) as usize
    }
}

/// Tickets handed out to every document that comes into being or changes.
///
/// The counter is global rather than per-document on purpose. A revision is
/// used to ask "is this still the text I last looked at", and a document that
/// was replaced wholesale — reloaded from disk, reset to a baseline — has to
/// answer no. Per-document counters would restart at zero and quietly say yes.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// A rope-backed document.
#[derive(Clone, Debug)]
pub struct Text {
    rope: Rope,
    revision: u64,
    /// Fixed once known, so that no edit can turn a character into part of a
    /// line ending or back. `None` until the text has a line break.
    line_ending: Option<LineEnding>,
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

impl Text {
    pub fn new() -> Self {
        Self {
            rope: Rope::new(),
            revision: next_revision(),
            line_ending: None,
        }
    }

    /// Mirrors `Rope::from_str`, which this wraps. Deliberately not
    /// `std::str::FromStr`: construction is infallible, so an associated
    /// `Err` type would only add noise at every call site.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Self {
        let rope = Rope::from_str(value);
        let line_ending = LineEnding::majority(rope.len_lines() - 1, [value]);
        Self {
            rope,
            revision: next_revision(),
            line_ending,
        }
    }

    /// Reads the rows as ending in `ending` instead: for a generated page whose
    /// mixture of endings is not its own, and for pasted text whose source knows
    /// more than its characters tell.
    pub(crate) fn set_line_ending(&mut self, ending: Option<LineEnding>) {
        self.line_ending = ending;
    }

    /// How this document ends its rows, or `None` while it has no line break.
    ///
    /// Most of the rows decide when the text is loaded, and a text loaded
    /// without a line break takes the ending of the first edit to insert one.
    /// Either way it then stays the same until the text is replaced.
    pub fn line_ending(&self) -> Option<LineEnding> {
        self.line_ending
    }

    /// The text a new line break is made of.
    pub fn line_break(&self) -> &'static str {
        self.line_ending.unwrap_or(LineEnding::Lf).as_str()
    }

    /// Whether a carriage return directly before a line feed is part of the
    /// line ending rather than a character.
    pub fn pairs_returns(&self) -> bool {
        self.line_ending == Some(LineEnding::Crlf)
    }

    /// An opaque stamp that changes whenever this text does.
    ///
    /// Two texts with the same revision are the same text. Nothing else about
    /// the value is meaningful: it is not a count of edits, and it is not
    /// comparable in any order that means something.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    /// Whether this text has exactly the same characters as another document.
    ///
    /// A cloned [`Text`] shares Ropey's underlying chunks, so buffers can keep
    /// a saved baseline without copying the whole file. Comparing characters
    /// keeps the check correct after an edit produces the same content through
    /// a different rope shape.
    pub fn same_content(&self, other: &Self) -> bool {
        self.len_chars() == other.len_chars() && self.rope.chars().eq(other.rope.chars())
    }

    /// Number of rows. A document always has at least one row, and a trailing
    /// newline produces a final empty row, matching `split('\n')`.
    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn last_row(&self) -> usize {
        self.len_lines().saturating_sub(1)
    }

    pub fn line(&self, row: usize) -> RopeSlice<'_> {
        self.rope.line(row.min(self.last_row()))
    }

    /// Character length of a row, excluding its line terminator.
    pub fn line_len(&self, row: usize) -> usize {
        if row >= self.len_lines() {
            return 0;
        }
        let line = self.rope.line(row);
        let mut len = line.len_chars();
        if len > 0 && line.char(len - 1) == '\n' {
            len -= 1;
            if self.pairs_returns() && len > 0 && line.char(len - 1) == '\r' {
                len -= 1;
            }
        }
        len
    }

    pub fn line_string(&self, row: usize) -> String {
        if row >= self.len_lines() {
            return String::new();
        }
        let len = self.line_len(row);
        let start = self.rope.line_to_char(row);
        self.slice_string(start, start + len)
    }

    pub fn line_to_offset(&self, row: usize) -> Offset {
        self.rope.line_to_char(row.min(self.last_row()))
    }

    pub fn offset_to_row(&self, offset: Offset) -> usize {
        self.rope.char_to_line(offset.min(self.len_chars()))
    }

    /// Converts a view coordinate to an offset, clamping both axes.
    pub fn offset_of(&self, position: Position) -> Offset {
        let row = position.row.min(self.last_row());
        let col = position.col.min(self.line_len(row));
        self.rope.line_to_char(row) + col
    }

    /// Converts an offset to a view coordinate.
    pub fn position_of(&self, offset: Offset) -> Position {
        let offset = offset.min(self.len_chars());
        let row = self.rope.char_to_line(offset);
        Position {
            row,
            col: offset - self.rope.line_to_char(row),
        }
    }

    pub fn char_at(&self, offset: Offset) -> Option<char> {
        if offset >= self.len_chars() {
            return None;
        }
        Some(self.rope.char(offset))
    }

    pub fn slice_string(&self, from: Offset, to: Offset) -> String {
        let len = self.len_chars();
        let from = from.min(len);
        let to = to.min(len);
        if from >= to {
            return String::new();
        }
        self.rope.slice(from..to).to_string()
    }

    /// Clamps an offset to the document.
    ///
    /// In Normal mode the caret sits *on* a character, so it may not rest on a
    /// row's terminator unless the row is empty. In Insert mode it may. In
    /// either mode it rests at the start of a user-perceived character, never
    /// between the code points of an emoji sequence or a base and its marks.
    pub fn clamp_offset(&self, offset: Offset, insert: bool) -> Offset {
        let offset = offset.min(self.len_chars());
        if insert {
            return self.grapheme_floor(offset);
        }
        let row = self.offset_to_row(offset);
        let start = self.line_to_offset(row);
        let len = self.line_len(row);
        let max = start + len.saturating_sub(1);
        if len == 0 {
            start
        } else {
            self.grapheme_floor(offset.min(max))
        }
    }

    /// The start of the user-perceived character containing `offset`.
    pub fn grapheme_floor(&self, offset: Offset) -> Offset {
        let start = crate::grapheme::floor(self.rope.slice(..), offset);
        if start < offset && self.splits_pair(start) {
            offset
        } else {
            start
        }
    }

    /// The offset just past the user-perceived character at `offset`.
    pub fn next_grapheme(&self, offset: Offset) -> Offset {
        let end = crate::grapheme::next(self.rope.slice(..), offset);
        if end == offset + 2 && self.splits_pair(offset) {
            offset + 1
        } else {
            end
        }
    }

    /// The start of the user-perceived character before the one containing
    /// `offset`.
    pub fn previous_grapheme(&self, offset: Offset) -> Offset {
        let start = self.grapheme_floor(offset);
        if start == 0 {
            return 0;
        }
        self.grapheme_floor(start - 1)
    }

    /// Whether `offset` begins a CR LF cluster that is two characters here: a
    /// carriage return the row ends with and the line feed ending the row.
    /// No other cluster holds either of them.
    fn splits_pair(&self, offset: Offset) -> bool {
        !self.pairs_returns()
            && self.char_at(offset) == Some('\r')
            && self.char_at(offset + 1) == Some('\n')
    }

    pub fn apply(&mut self, transaction: &Transaction) -> Revert {
        self.revision = next_revision();
        let replaced = transaction
            .line_ending
            .map(|ending| std::mem::replace(&mut self.line_ending, ending));
        if replaced.is_none() && self.line_ending.is_none() {
            // The inserted text alone decides. Pressing Enter after a carriage
            // return must not make that return part of the new ending.
            let inserted = || transaction.changes().iter().map(|change| &*change.text);
            let breaks = inserted()
                .map(|text| text.bytes().filter(|byte| *byte == b'\n').count())
                .sum();
            self.line_ending = LineEnding::majority(breaks, inserted());
        }
        Revert {
            line_ending: replaced,
            ..transaction.apply(&mut self.rope)
        }
    }

    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        (0..self.len_lines()).map(|row| self.line_string(row))
    }

    /// The one change that turns `self` into `after`, or `None` if the two
    /// already hold the same text.
    ///
    /// Found by trimming the common prefix and suffix, which leaves the single
    /// contiguous span that differs. Applying the result to `self` reproduces
    /// `after` exactly, which is the whole contract: it is used where the
    /// individual transactions that produced the difference are no longer
    /// available, and their separate boundaries would tell a consumer nothing
    /// this does not.
    ///
    /// Both scans walk characters in order from one end, so the cost is the
    /// size of the matching run rather than a comparison of whole documents.
    pub fn change_to(&self, after: &Self) -> Option<Transaction> {
        let before_len = self.len_chars();
        let after_len = after.len_chars();
        let shortest = before_len.min(after_len);

        let mut prefix = 0;
        let mut before_head = self.rope.chars();
        let mut after_head = after.rope.chars();
        while prefix < shortest && before_head.next() == after_head.next() {
            prefix += 1;
        }
        if prefix == before_len && prefix == after_len {
            return None;
        }

        // Never past the prefix from the other end, so the two spans cannot
        // overlap and claim the same character twice.
        let mut suffix = 0;
        let limit = shortest - prefix;
        let mut before_tail = self.rope.chars_at(before_len);
        let mut after_tail = after.rope.chars_at(after_len);
        while suffix < limit && before_tail.prev() == after_tail.prev() {
            suffix += 1;
        }

        Some(Transaction::change(
            prefix,
            before_len - suffix,
            after.slice_string(prefix, after_len - suffix),
        ))
    }

    /// Bytes in the longest line, as an upper bound on its character count.
    ///
    /// Read straight from the rope's chunks instead of line by line: the
    /// answer only decides whether a document is cheap enough to soft-wrap,
    /// and a byte count can only overstate a character count, so a scan that
    /// never indexes a line or allocates one is enough to make that call.
    pub fn longest_line_bytes(&self) -> usize {
        let mut longest = 0;
        let mut current = 0;
        for chunk in self.rope.chunks() {
            let mut rest = chunk.as_bytes();
            while let Some(index) = rest.iter().position(|byte| *byte == b'\n') {
                longest = longest.max(current + index);
                current = 0;
                rest = &rest[index + 1..];
            }
            current += rest.len();
        }
        longest.max(current)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.rope)
    }
}

impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self::from_str(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_has_one_row() {
        let text = Text::new();
        assert_eq!(text.len_lines(), 1);
        assert_eq!(text.line_len(0), 0);
        assert_eq!(text.line_string(0), "");
    }

    #[test]
    fn trailing_newline_produces_a_final_empty_row() {
        let text = Text::from_str("a\nb\n");
        assert_eq!(text.len_lines(), 3);
        assert_eq!(text.line_string(2), "");
    }

    #[test]
    fn positions_round_trip_through_offsets() {
        let text = Text::from_str("aβc\n🦀d\n");
        for offset in 0..=text.len_chars() {
            let position = text.position_of(offset);
            assert_eq!(text.offset_of(position), offset, "offset {offset}");
        }
    }

    #[test]
    fn line_len_excludes_the_terminator() {
        let text = Text::from_str("abc\nde");
        assert_eq!(text.line_len(0), 3);
        assert_eq!(text.line_len(1), 2);
    }

    #[test]
    fn most_rows_decide_the_line_ending_and_a_tie_is_lf() {
        use LineEnding::{Crlf, Lf};
        for (text, expected) in [
            ("", None),
            ("abc\r", None),
            ("\n", Some(Lf)),
            ("\r\n", Some(Crlf)),
            ("a\r\nb", Some(Crlf)),
            ("a\r\nb\n", Some(Lf)),
            ("a\nb\r\n", Some(Lf)),
            ("a\r\nb\r\nc\n", Some(Crlf)),
            ("a\nb\r\nc\r\n", Some(Crlf)),
            ("a\r\nb\nc\n", Some(Lf)),
            ("a\rb\rc\r\r\n", Some(Crlf)),
            ("a\rb\rc\r\nd\n", Some(Lf)),
        ] {
            assert_eq!(Text::from_str(text).line_ending(), expected, "{text:?}");
            assert_eq!(LineEnding::of(text), expected, "{text:?}");
        }
    }

    #[test]
    fn the_line_ending_survives_every_edit() {
        let mut crlf = Text::from_str("a\r\nb\r\n");
        crlf.apply(&Transaction::change(0, 6, "x\ny\nz\n"));
        assert_eq!(crlf.line_ending(), Some(LineEnding::Crlf));
        crlf.apply(&Transaction::delete(0, crlf.len_chars()));
        assert_eq!(crlf.line_ending(), Some(LineEnding::Crlf));
        assert_eq!(crlf.line_break(), "\r\n");

        let mut lf = Text::from_str("a\r\nb\n");
        let revert = lf.apply(&Transaction::delete(3, 5)).into_transaction();
        assert_eq!(lf.to_string(), "a\r\n");
        assert_eq!(lf.line_len(0), 2);
        lf.apply(&revert);
        assert_eq!(lf.line_ending(), Some(LineEnding::Lf));
    }

    #[test]
    fn the_first_inserted_break_decides_a_text_without_one() {
        for (before, at, inserted, expected) in [
            ("", 0, "a\r\nb", LineEnding::Crlf),
            ("", 0, "a\r\nb\n", LineEnding::Lf),
            // Only what is inserted counts, so the return stays a character.
            ("a\r", 2, "\n", LineEnding::Lf),
        ] {
            let mut text = Text::from_str(before);
            text.apply(&Transaction::insert(0, "\r"));
            assert_eq!(text.line_ending(), None);
            text.apply(&Transaction::delete(0, 1));
            text.apply(&Transaction::insert(at, inserted));
            assert_eq!(text.line_ending(), Some(expected), "{inserted:?}");
        }
    }

    #[test]
    fn a_return_before_a_break_is_a_character_in_lf_text_only() {
        let lf = Text::from_str("ab\r\ncd\n");
        assert_eq!(lf.line_len(0), 3);
        assert_eq!(lf.line_string(0), "ab\r");
        assert_eq!(lf.clamp_offset(3, false), 2);
        assert_eq!(lf.clamp_offset(3, true), 3);
        assert_eq!(
            [1, 2, 3, 4].map(|offset| lf.grapheme_floor(offset)),
            [1, 2, 3, 4]
        );
        assert_eq!(
            [1, 2, 3, 4].map(|offset| lf.next_grapheme(offset)),
            [2, 3, 4, 5]
        );
        assert_eq!(
            [1, 2, 3, 4].map(|offset| lf.previous_grapheme(offset)),
            [0, 1, 2, 3]
        );

        let crlf = Text::from_str("ab\r\ncd\r\n");
        assert_eq!(crlf.line_string(0), "ab");
        assert_eq!(crlf.clamp_offset(3, false), 1);
        assert_eq!(crlf.clamp_offset(3, true), 2);
        assert_eq!(crlf.grapheme_floor(3), 2);
        assert_eq!(crlf.next_grapheme(2), 4);
        assert_eq!(crlf.previous_grapheme(4), 2);

        // Only the return next to the break belongs to it.
        let doubled = Text::from_str("ab\r\r\n");
        assert_eq!(doubled.line_string(0), "ab\r");
    }

    #[test]
    fn line_breaks_convert_both_ways_and_other_returns_stay() {
        let mixed = "a\r\nb\nc\rd\r\r\n\r";
        assert_eq!(LineEnding::Lf.convert(mixed, false), "a\nb\nc\rd\r\n\r");
        assert_eq!(
            LineEnding::Crlf.convert(mixed, false),
            "a\r\nb\r\nc\rd\r\r\n\r"
        );
        // Copied out of an LF document, each return is a character.
        assert_eq!(LineEnding::Lf.convert(mixed, true), mixed);
        assert_eq!(LineEnding::Crlf.convert("a\r\nb", true), "a\r\r\nb");
    }

    #[test]
    fn transactions_invert_exactly() {
        let mut text = Text::from_str("hello world");
        let transaction = Transaction::change(0, 5, "goodbye");
        let revert = text.apply(&transaction);
        assert_eq!(text.to_string(), "goodbye world");
        text.apply(&revert.into_transaction());
        assert_eq!(text.to_string(), "hello world");
    }

    #[test]
    fn multi_range_transactions_apply_and_invert() {
        let mut text = Text::from_str("a b c d");
        let transaction = Transaction::new(vec![
            Change::new(0, 1, "X"),
            Change::new(2, 3, "Y"),
            Change::new(6, 7, "Z"),
        ]);
        let revert = text.apply(&transaction);
        assert_eq!(text.to_string(), "X Y c Z");
        text.apply(&revert.into_transaction());
        assert_eq!(text.to_string(), "a b c d");
    }

    #[test]
    fn multi_range_transactions_handle_uneven_lengths() {
        let mut text = Text::from_str("aa bb cc");
        let transaction = Transaction::new(vec![
            Change::new(0, 2, "LONGER"),
            Change::new(3, 5, ""),
            Change::new(6, 8, "x"),
        ]);
        let revert = text.apply(&transaction);
        assert_eq!(text.to_string(), "LONGER  x");
        text.apply(&revert.into_transaction());
        assert_eq!(text.to_string(), "aa bb cc");
    }

    #[test]
    fn overlapping_changes_are_dropped_rather_than_corrupting() {
        let transaction =
            Transaction::new(vec![Change::new(0, 5, "abc"), Change::new(3, 8, "def")]);
        assert_eq!(transaction.changes().len(), 1);
    }

    #[test]
    fn offsets_map_through_insertions() {
        let transaction = Transaction::insert(3, "xx");
        assert_eq!(transaction.map_offset(0, Assoc::After), 0);
        assert_eq!(transaction.map_offset(4, Assoc::After), 6);
    }

    #[test]
    fn an_insertion_at_the_offset_moves_only_an_after_association() {
        let transaction = Transaction::insert(3, "xx");
        assert_eq!(transaction.map_offset(3, Assoc::After), 5);
        assert_eq!(transaction.map_offset(3, Assoc::Before), 3);
    }

    #[test]
    fn offsets_inside_a_deletion_collapse_by_association() {
        let transaction = Transaction::change(2, 6, "ab");
        assert_eq!(transaction.map_offset(4, Assoc::Before), 2);
        assert_eq!(transaction.map_offset(4, Assoc::After), 4);
        assert_eq!(transaction.map_offset(6, Assoc::After), 4);
    }

    #[test]
    fn indexed_offset_mapping_preserves_all_normalized_boundary_associations() {
        fn reference(transaction: &Transaction, offset: usize, assoc: Assoc) -> usize {
            let mut delta = 0isize;
            for change in transaction.changes() {
                let inserted = change.text.chars().count();
                let adjustment = inserted as isize - (change.to - change.from) as isize;
                if change.from == change.to && change.from == offset {
                    if assoc == Assoc::After {
                        delta += adjustment;
                    }
                } else if change.to <= offset {
                    delta += adjustment;
                } else if change.from >= offset {
                    break;
                } else {
                    return (change.from as isize + delta) as usize
                        + if assoc == Assoc::After { inserted } else { 0 };
                }
            }
            (offset as isize + delta).max(0) as usize
        }

        let candidates = (0..=4)
            .flat_map(|from| {
                (from..=4)
                    .flat_map(move |to| ["", "x", "αβ"].map(|text| Change::new(from, to, text)))
            })
            .collect::<Vec<_>>();
        for first in &candidates {
            for second in &candidates {
                let transaction =
                    Transaction::new(vec![first.clone(), Change::new(2, 2, "界"), second.clone()]);
                let mut text = Text::from_str("abcdef");
                let inverse = text.apply(&transaction).into_transaction();
                for candidate in [&transaction, &inverse] {
                    for offset in 0..=text.len_chars().max(6) {
                        for assoc in [Assoc::Before, Assoc::After] {
                            assert_eq!(
                                candidate.map_offset(offset, assoc),
                                reference(candidate, offset, assoc),
                                "{candidate:?}, {offset}, {assoc:?}"
                            );
                        }
                    }
                }
                text.apply(&inverse);
                assert_eq!(text.to_string(), "abcdef");
            }
        }
    }

    #[test]
    fn many_cursor_offsets_map_through_one_large_transaction() {
        let count = 20_000;
        let transaction =
            Transaction::new((0..count).map(|i| Change::new(i * 2, i * 2, "α")).collect());
        for i in 0..count {
            assert_eq!(transaction.map_offset(i * 2, Assoc::After), i * 3 + 1);
            assert_eq!(transaction.map_offset(i * 2, Assoc::Before), i * 3);
        }
    }

    #[test]
    fn clamping_respects_normal_and_insert_modes() {
        let text = Text::from_str("abc\n\ndef");
        // Row 0 spans offsets 0..3, terminator at 3.
        assert_eq!(text.clamp_offset(3, false), 2);
        assert_eq!(text.clamp_offset(3, true), 3);
        // Row 1 is empty; the caret may rest on its start.
        assert_eq!(text.clamp_offset(4, false), 4);
    }

    /// The contract is that the returned change reproduces `after` exactly,
    /// so every case is checked by applying it rather than by inspecting it.
    #[track_caller]
    fn assert_change_round_trips(before: &str, after: &str) {
        let start = Text::from_str(before);
        let end = Text::from_str(after);
        let mut result = start.clone();
        match start.change_to(&end) {
            Some(transaction) => {
                result.apply(&transaction);
            }
            None => assert_eq!(before, after, "no change reported for differing texts"),
        }
        assert_eq!(result.to_string(), after);
    }

    #[test]
    fn a_change_between_two_texts_reproduces_the_second() {
        assert_change_round_trips("", "");
        assert_change_round_trips("abc", "abc");
        assert_change_round_trips("", "inserted");
        assert_change_round_trips("removed", "");
        // Insertions at each end and in the middle.
        assert_change_round_trips("bc", "abc");
        assert_change_round_trips("ab", "abc");
        assert_change_round_trips("ac", "abc");
        // Deletions at each end and in the middle.
        assert_change_round_trips("abc", "bc");
        assert_change_round_trips("abc", "ab");
        assert_change_round_trips("abc", "ac");
        // Replacements, including ones that change length in both directions.
        assert_change_round_trips("alpha beta", "alpha gamma");
        assert_change_round_trips("alpha gamma", "alpha beta");
        assert_change_round_trips("one\ntwo\nthree", "one\ntwo two\nthree");
        assert_change_round_trips("one\ntwo\nthree", "one\nthree");
        // A repeated run: the prefix and suffix scans must not overlap and
        // consume the same characters twice.
        assert_change_round_trips("aaaa", "aaaaa");
        assert_change_round_trips("aaaaa", "aaaa");
        assert_change_round_trips("aaaa", "aa");
        // Multibyte, where character and byte offsets disagree.
        assert_change_round_trips("zażółć gęślą", "zażółć jaźń gęślą");
        assert_change_round_trips("zażółć gęślą", "zażółć");
        assert_change_round_trips("界界界", "界x界界");
    }

    #[test]
    fn identical_texts_report_no_change() {
        let text = Text::from_str("alpha\nbeta");
        assert!(text.change_to(&text.clone()).is_none());
        assert!(Text::new().change_to(&Text::new()).is_none());
    }

    #[test]
    fn a_change_between_two_texts_covers_only_what_differs() {
        let before = Text::from_str("keep this alpha and this");
        let after = Text::from_str("keep this beta and this");
        let transaction = before.change_to(&after).unwrap();
        let [change] = transaction.changes() else {
            panic!("expected exactly one change, got {transaction:?}");
        };
        // Minimal on both sides: "alpha" and "beta" share their final "a", so
        // the trailing scan claims it and the change stops short of it.
        assert_eq!((change.from, change.to), (10, 14));
        assert_eq!(change.text, "bet");
    }
}
