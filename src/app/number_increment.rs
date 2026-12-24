// SPDX-License-Identifier: MPL-2.0
//! Adding to the number under or after a caret, as Vim's `Ctrl-a` and
//! `Ctrl-x` do with `nrformats=bin,hex`.
//!
//! A row is read left to right as number tokens: decimal digits with an
//! immediately preceding `-`, `0x` hexadecimal and `0b` binary. A caret uses
//! the first token that ends after it on its row. A selection reads only the
//! part of each row it covers, as Vim's Visual mode does: the number is the
//! first one there, cut at the area's edges, and a sign counts only when it
//! is selected too. Hexadecimal and binary keep their digit count, decimal
//! keeps it when written with a leading zero, and hexadecimal keeps the case
//! of its last letter. Hexadecimal and binary wrap as unsigned 64-bit values;
//! decimal numbers keep a sign and are refused beyond 38 digits.

use super::App;
use crate::jumplist::SelectionSemantics;
use crate::selection::{Range, Selection};
use crate::text::{Change, Text, Transaction};

/// Rows longer than this are not scanned for numbers.
const MAX_ROW_CHARS: usize = 65_536;
const MAX_DECIMAL_DIGITS: usize = 38;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Radix {
    Decimal,
    Hex,
    Binary,
}

/// One number on a row, in character indexes of that row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Token {
    /// Includes a decimal sign.
    start: usize,
    /// First digit after any sign or prefix.
    digits: usize,
    end: usize,
    radix: Radix,
    negative: bool,
}

fn tokens(row: &[char]) -> Vec<Token> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < row.len() {
        let ch = row[index];
        if !ch.is_ascii_digit() {
            index += 1;
            continue;
        }
        let prefixed = |marker: [char; 2], digit: fn(&char) -> bool| {
            ch == '0'
                && row.get(index + 1).is_some_and(|next| marker.contains(next))
                && row.get(index + 2).is_some_and(digit)
        };
        let (radix, digits) = if prefixed(['x', 'X'], char::is_ascii_hexdigit) {
            (Radix::Hex, index + 2)
        } else if prefixed(['b', 'B'], |ch| matches!(ch, '0' | '1')) {
            (Radix::Binary, index + 2)
        } else {
            (Radix::Decimal, index)
        };
        let mut end = digits;
        while end < row.len()
            && match radix {
                Radix::Decimal => row[end].is_ascii_digit(),
                Radix::Hex => row[end].is_ascii_hexdigit(),
                Radix::Binary => matches!(row[end], '0' | '1'),
            }
        {
            end += 1;
        }
        let negative = radix == Radix::Decimal && index > 0 && row[index - 1] == '-';
        found.push(Token {
            start: if negative { index - 1 } else { index },
            digits,
            end,
            radix,
            negative,
        });
        index = end;
    }
    found
}

/// The replacement text, or why the number cannot change.
fn adjusted(row: &[char], token: Token, delta: i128) -> Result<String, &'static str> {
    let digits: String = row[token.digits..token.end].iter().collect();
    // Hexadecimal and binary always keep their digit count, as Vim does;
    // decimal keeps it only when written with a leading zero.
    let width = if token.radix != Radix::Decimal || digits.len() > 1 && digits.starts_with('0') {
        digits.len()
    } else {
        0
    };
    match token.radix {
        Radix::Decimal => {
            if digits.len() > MAX_DECIMAL_DIGITS {
                return Err("number exceeds 38 digits");
            }
            let magnitude: i128 = digits.parse().map_err(|_| "number exceeds 38 digits")?;
            let value = if token.negative {
                -magnitude
            } else {
                magnitude
            };
            let result = value.checked_add(delta).ok_or("number exceeds 38 digits")?;
            let sign = if result < 0 { "-" } else { "" };
            Ok(format!("{sign}{:0width$}", result.unsigned_abs()))
        }
        Radix::Hex | Radix::Binary => {
            let base = if token.radix == Radix::Hex { 16 } else { 2 };
            let significant = digits.trim_start_matches('0');
            if significant.len() > if base == 16 { 16 } else { 64 } {
                return Err("number exceeds 64 bits");
            }
            let value = if significant.is_empty() {
                0
            } else {
                u64::from_str_radix(significant, base).map_err(|_| "number exceeds 64 bits")?
            };
            // Unsigned wrap, as Vim's hexadecimal and binary numbers do.
            let result = value.wrapping_add(delta as i64 as u64);
            let prefix: String = row[token.start..token.digits].iter().collect();
            let body = if base == 16 {
                let upper = digits
                    .chars()
                    .rev()
                    .find(char::is_ascii_alphabetic)
                    .is_some_and(|ch| ch.is_ascii_uppercase());
                if upper {
                    format!("{result:0width$X}")
                } else {
                    format!("{result:0width$x}")
                }
            } else {
                format!("{result:0width$b}")
            };
            Ok(format!("{prefix}{body}"))
        }
    }
}

fn row_chars(text: &Text, row: usize) -> Option<Vec<char>> {
    let len = text.line_len(row);
    (len <= MAX_ROW_CHARS).then(|| text.line(row).chars().take(len).collect())
}

impl App {
    /// `Ctrl-a` / `Ctrl-x`. A caret changes the number under or after it;
    /// a selection changes the first number starting inside it on each row,
    /// by an increasing multiple when `progressive`, as `g Ctrl-a` does.
    pub(super) fn add_to_numbers(&mut self, amount: i128, progressive: bool) {
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return;
        }
        // A mode whose motions extend selects areas, as Visual does.
        let select = self.motion_policy() == crate::keymap::mode_graph::Motions::Extend;
        let linewise = select && self.active().selection.is_linewise();
        let half_open = self.active().selection_semantics().is_half_open();
        let text = self.active_buffer().text();
        let primary = self.active().selection.primary_index();
        // Character areas: one per caret in Normal, the covered characters
        // (whole rows when linewise) in Visual.
        let areas: Vec<(usize, usize)> = self
            .active()
            .selection
            .ranges()
            .iter()
            .map(|range| {
                if !select {
                    (range.head, range.head + 1)
                } else if linewise {
                    // The rows the area touches, whole: an inclusive range
                    // ends on its last character, a half-open one before it.
                    let end = if half_open && !range.is_empty() {
                        range.to() - 1
                    } else {
                        range.to()
                    };
                    let first = text.offset_to_row(range.from().min(text.len_chars()));
                    let last = text.offset_to_row(end.min(text.len_chars()));
                    (
                        text.line_to_offset(first),
                        text.line_to_offset(last) + text.line_len(last),
                    )
                } else if half_open || range.is_empty() {
                    (range.from(), range.to().max(range.from() + 1))
                } else {
                    (range.from(), range.to() + 1)
                }
            })
            .collect();
        // Vim leaves Visual at the area's start, whatever was found. No
        // change starts before it, so the offset survives the edit.
        let area_start = areas.iter().map(|(from, _)| *from).min().unwrap_or(0);
        let mut changes: Vec<Change> = Vec::new();
        let mut carets = Vec::new();
        let mut primary_caret = 0;
        let mut step = 0i128;
        let mut refused = None;
        for (index, &(from, to)) in areas.iter().enumerate() {
            let first = text.offset_to_row(from.min(text.len_chars()));
            let last = text.offset_to_row(to.saturating_sub(1).max(from).min(text.len_chars()));
            for row in first..=last {
                let start = text.line_to_offset(row);
                let Some(chars) = row_chars(text, row) else {
                    refused = Some("row exceeds the number scan bound");
                    continue;
                };
                let low = from.saturating_sub(start).min(chars.len());
                let high = to.saturating_sub(start).min(chars.len());
                // A selection sees only its own characters; a caret sees
                // its row and takes the first number ending after it.
                let (base, scanned) = if select {
                    (low, &chars[low..high])
                } else {
                    (0, &chars[..])
                };
                let Some(token) = tokens(scanned)
                    .into_iter()
                    .find(|token| select || token.end > low)
                else {
                    continue;
                };
                let at = start + base + token.start;
                if changes.last().is_some_and(|change| change.from >= at) {
                    // A caret sharing the previous caret's number: that
                    // number's caret becomes the primary if this was.
                    if index == primary && !carets.is_empty() {
                        primary_caret = carets.len() - 1;
                    }
                    continue;
                }
                let delta = if progressive {
                    amount * (step + 1)
                } else {
                    amount
                };
                match adjusted(scanned, token, delta) {
                    Ok(replacement) => {
                        step += 1;
                        if index == primary {
                            primary_caret = carets.len();
                        }
                        let len = replacement.chars().count();
                        carets.push((at, len));
                        changes.push(Change::new(at, start + base + token.end, replacement));
                    }
                    Err(reason) => refused = Some(reason),
                }
            }
        }
        if changes.is_empty() {
            match refused {
                Some(reason) => self.action_failed(reason),
                None if select => {
                    self.status("no number in the selection");
                    self.place_after_numbers(Selection::point(area_start));
                }
                None => {
                    self.status("no number under or after the cursor");
                    self.sequence_halted = true;
                }
            }
            return;
        }
        let transaction = Transaction::new(changes);
        // Positions after the edit, accounting for earlier changes' growth.
        let mut shift = 0isize;
        let mut placed = Vec::with_capacity(carets.len());
        for ((start, len), change) in carets.iter().zip(transaction.changes()) {
            let start = start.checked_add_signed(shift).unwrap_or(*start);
            placed.push((start, *len));
            shift += *len as isize - (change.to - change.from) as isize;
        }
        self.edit(transaction);
        // Carets rest on each number's last character.
        let selection = if select {
            Selection::point(area_start)
        } else {
            // Carets without a number are dropped; the primary stays the
            // primary caret's number, or the first when it had none.
            Selection::new(
                placed
                    .iter()
                    .map(|(start, len)| Range::point(start + len.saturating_sub(1)))
                    .collect(),
                primary_caret,
            )
        };
        self.place_after_numbers(selection);
        if let Some(reason) = refused {
            self.status(reason);
        }
    }

    fn place_after_numbers(&mut self, selection: Selection) {
        self.active_mut().replace_selection(selection);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(row: &str, at: usize, delta: i128) -> Option<String> {
        let chars: Vec<char> = row.chars().collect();
        let token = tokens(&chars).into_iter().find(|token| token.end > at)?;
        let mut result = chars.clone();
        let replacement = adjusted(&chars, token, delta).ok()?;
        result.splice(token.start..token.end, replacement.chars());
        Some(result.into_iter().collect())
    }

    #[test]
    fn numbers_follow_vims_bin_hex_rules() {
        for (row, at, delta, expected) in [
            ("x 41 y", 0, 1, "x 42 y"),
            ("x -3 y", 0, 5, "x 2 y"),
            ("x 3 y", 0, -5, "x -2 y"),
            ("x 1234 y", 4, 1, "x 1235 y"),
            ("007", 0, 1, "008"),
            ("010", 0, -1, "009"),
            ("-01", 0, 1, "00"),
            ("0xff", 0, 1, "0x100"),
            ("0xFE", 1, 1, "0xFF"),
            ("0b101", 0, 1, "0b110"),
            ("abc9", 0, 1, "abc10"),
            ("a-5", 0, 1, "a-4"),
            ("9223372036854775807", 0, 1, "9223372036854775808"),
            ("0x0", 0, -1, "0xffffffffffffffff"),
            ("12abc34", 3, 1, "12abc35"),
            ("0x10", 0, -1, "0x0f"),
            ("0b100", 0, -1, "0b011"),
            ("0x00000000000000000001", 0, 1, "0x00000000000000000002"),
        ] {
            assert_eq!(change(row, at, delta).as_deref(), Some(expected), "{row}");
        }
        assert_eq!(change("x 12 y", 5, 1), None);
        assert_eq!(change(&"9".repeat(39), 0, 1), None);
    }
}
