// SPDX-License-Identifier: MPL-2.0
//! Bounded, syntax-independent tag blocks. This is a text scanner, not an HTML DOM.

use std::collections::HashMap;

use super::{PAIR_REACH, Part, Span};
use crate::text::Text;

struct Tag {
    name: String,
    span: Span,
    closing: bool,
    empty: bool,
}

/// Maximum characters read for one request; shared by the action budget.
pub fn tag_scan_cost(text: &Text, range: Span) -> Option<usize> {
    if range.from > range.to || range.to > text.len_chars() || range.len() > PAIR_REACH {
        return None;
    }
    Some(
        range.to.saturating_add(PAIR_REACH).min(text.len_chars())
            - range.from.saturating_sub(PAIR_REACH),
    )
}

/// The counted enclosing tag pair. Names are case-insensitive; quoted
/// attributes, comments, CDATA and declarations do not contribute tag pairs.
/// A repeated inside selection includes its tags before growing outwards.
/// Work and allocation are bounded independently of document/selection size.
pub fn enclosing_tag(text: &Text, range: Span, part: Part, count: usize) -> Option<Span> {
    tag_scan_cost(text, range)?;
    if count == 0 {
        return None;
    }
    let start = range.from.saturating_sub(PAIR_REACH);
    let end = range.to.saturating_add(PAIR_REACH).min(text.len_chars());
    let chars: Vec<_> = text.rope().chars_at(start).take(end - start).collect();
    let mut at = 0;
    let mut openings: Vec<Tag> = Vec::new();
    let mut names: HashMap<String, Vec<usize>> = HashMap::new();
    let mut candidates = Vec::new();
    while at < chars.len() {
        let Some(mut tag) = next_tag(&chars, &mut at) else {
            continue;
        };
        tag.span.from += start;
        tag.span.to += start;
        if tag.empty {
            continue;
        }
        if !tag.closing {
            names
                .entry(tag.name.clone())
                .or_default()
                .push(openings.len());
            openings.push(tag);
            continue;
        }
        let Some(index) = names
            .get(&tag.name)
            .and_then(|entries| entries.last())
            .copied()
        else {
            continue;
        };
        // Each opening is removed once. Stray closing tags cannot force
        // repeated scans of a deep opening stack.
        let mut opening = None;
        while openings.len() > index {
            let item = openings.pop().unwrap();
            let entries = names.get_mut(&item.name).unwrap();
            entries.pop();
            if entries.is_empty() {
                names.remove(&item.name);
            }
            opening = Some(item);
        }
        let opening = opening.unwrap();
        let around = whole_graphemes(text, Span::new(opening.span.from, tag.span.to));
        if around.from <= range.from
            && range.to <= around.to
            && (!range.is_empty() || range.from < around.to)
            && around != range
        {
            let inside = whole_graphemes(text, Span::new(opening.span.to, tag.span.from));
            candidates.push((around, inside, whole_graphemes(text, opening.span)));
        }
    }
    candidates.sort_unstable_by_key(|(around, _, _)| around.len());
    let &(around, inside, opening) = candidates.get(count - 1)?;
    Some(match part {
        Part::Around => around,
        Part::Inside if inside == range && !range.is_empty() => around,
        Part::Inside if inside.is_empty() => opening,
        Part::Inside => inside,
    })
}

// Markup boundaries can lie inside a Unicode cluster (for example a Prepend
// before '<', or an accent after '>'). Select whole clusters at both ends.
fn whole_graphemes(text: &Text, span: Span) -> Span {
    if span.is_empty() {
        return span;
    }
    let end_floor = text.grapheme_floor(span.to);
    Span::new(
        text.grapheme_floor(span.from),
        if end_floor == span.to {
            span.to
        } else {
            text.next_grapheme(end_floor)
        },
    )
}

fn next_tag(chars: &[char], at: &mut usize) -> Option<Tag> {
    if chars[*at] != '<' {
        *at += 1;
        return None;
    }
    let from = *at;
    *at += 1;
    for (prefix, suffix) in [("!--", "-->"), ("![CDATA[", "]]>")] {
        if starts_with(chars, *at, prefix) {
            *at += prefix.len();
            while *at < chars.len() && !starts_with(chars, *at, suffix) {
                *at += 1;
            }
            *at = (*at + suffix.len()).min(chars.len());
            return None;
        }
    }
    if matches!(chars.get(*at), Some('!' | '?')) {
        skip_end(chars, at, chars.get(*at) == Some(&'!'));
        return None;
    }
    let closing = chars.get(*at) == Some(&'/');
    *at += usize::from(closing);
    let name_start = *at;
    if !chars.get(*at).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }
    while chars
        .get(*at)
        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
    {
        *at += 1;
    }
    let name: String = chars[name_start..*at]
        .iter()
        .map(char::to_ascii_lowercase)
        .collect();
    if !matches!(chars.get(*at), Some('>' | '/'))
        && !chars.get(*at).is_some_and(|c| c.is_ascii_whitespace())
    {
        skip_end(chars, at, false);
        return None;
    }
    let end = skip_end(chars, at, false)?;
    let empty = chars.get(end.saturating_sub(1)) == Some(&'/');
    Some(Tag {
        name,
        span: Span::new(from, *at),
        closing,
        empty,
    })
}

fn starts_with(chars: &[char], at: usize, value: &str) -> bool {
    chars
        .get(at..at.saturating_add(value.len()))
        .is_some_and(|s| s.iter().copied().eq(value.chars()))
}

/// Consume once through an unquoted `>`, including declaration subsets.
fn skip_end(chars: &[char], at: &mut usize, declaration: bool) -> Option<usize> {
    let mut quote = None;
    let mut brackets = 0usize;
    while let Some(&c) = chars.get(*at) {
        let index = *at;
        *at += 1;
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else {
            match c {
                '\'' | '"' => quote = Some(c),
                '[' if declaration => brackets += 1,
                ']' if declaration => brackets = brackets.saturating_sub(1),
                '>' if brackets == 0 => return Some(index),
                _ => {}
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(source: &str, from: usize, to: usize, part: Part, count: usize) -> Option<String> {
        let text = Text::from(source);
        enclosing_tag(&text, Span::new(from, to), part, count)
            .map(|span| text.slice_string(span.from, span.to))
    }

    #[test]
    fn tag_objects_nest_count_and_grow() {
        let s = "<a><b>xy</b></a>";
        assert_eq!(selected(s, 6, 6, Part::Inside, 1).as_deref(), Some("xy"));
        assert_eq!(
            selected(s, 6, 6, Part::Inside, 2).as_deref(),
            Some("<b>xy</b>")
        );
        assert_eq!(selected(s, 6, 6, Part::Inside, 3), None);
        assert_eq!(
            selected(s, 6, 8, Part::Inside, 1).as_deref(),
            Some("<b>xy</b>")
        );
        assert_eq!(selected(s, 3, 12, Part::Inside, 1).as_deref(), Some(s));
        assert_eq!(
            selected("<a></a>", 0, 0, Part::Inside, 1).as_deref(),
            Some("<a>")
        );
    }

    #[test]
    fn tag_objects_skip_markup_and_handle_case_and_attributes() {
        assert_eq!(
            selected("<a data-x=[>text</a>", 12, 12, Part::Inside, 1).as_deref(),
            Some("text")
        );
        let s = "<A title='> <x>'><br><x/><!-- <q> --><![CDATA[</a>]]>ok</a>";
        assert_eq!(selected(s, 0, 0, Part::Around, 1).as_deref(), Some(s));
        assert_eq!(
            selected("<a></stray>x</a>", 10, 10, Part::Inside, 1).as_deref(),
            Some("</stray>x")
        );
        assert_eq!(
            selected("<a><unclosed>x</a>", 13, 13, Part::Inside, 1).as_deref(),
            Some("<unclosed>x")
        );
        assert_eq!(
            selected("<?xml?><ns:a>é</NS:A>", 13, 13, Part::Inside, 1).as_deref(),
            Some("é")
        );
        assert_eq!(
            selected(
                "<!DOCTYPE a [<!ENTITY x '<b>'>]><a>x</a>",
                35,
                35,
                Part::Inside,
                1
            )
            .as_deref(),
            Some("x")
        );
    }

    #[test]
    fn tag_objects_refuse_missing_malformed_and_out_of_budget_pairs() {
        for s in [
            "text",
            "<a>",
            "</a>",
            "<a x='unterminated>x</a>",
            "<a@bad>x</a>",
        ] {
            assert_eq!(selected(s, 0, 0, Part::Inside, 1), None, "{s}");
        }
        let s = format!("<a>{}</a>", "x".repeat(PAIR_REACH + 1));
        assert_eq!(selected(&s, 0, 0, Part::Around, 1), None);
        assert_eq!(selected(&s, 0, s.len(), Part::Around, 1), None);
        assert_eq!(selected("<a>x</a>", 3, 3, Part::Inside, usize::MAX), None);
        assert_eq!(selected("<a>x</a>", 3, 3, Part::Inside, 0), None);
    }
}
