// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn scoped_matching_preserves_individual_regions_with_unordered_and_overlapping_bounds() {
    let text = "αabcβabcγ";
    let regions = [(5, 7), (2, 4), (0, 2), (1, 3), (5, 8), (9, 9)];
    for pattern in ["a", "abc", "αa", "αabc", "βabc", "(?m)^|$", ".*"] {
        let all = text_matches(text, pattern, SearchMode::Regex, None).unwrap();
        let expected = SearchMode::Regex
            .compile(pattern)
            .unwrap()
            .find_iter(text)
            .zip(all)
            .filter_map(|(found, range)| {
                let from = text[..found.start()].chars().count();
                let to = text[..found.end()].chars().count();
                regions
                    .iter()
                    .any(|(start, end)| *start <= from && to <= *end)
                    .then_some(range)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            text_matches(text, pattern, SearchMode::Regex, Some(&regions)).unwrap(),
            expected,
            "{pattern}"
        );
        assert!(
            text_matches(text, pattern, SearchMode::Regex, Some(&[]))
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn scoped_matching_handles_many_disjoint_selections() {
    let count = 20_000;
    let text = "aa ".repeat(count);
    let regions = (0..count).map(|i| (i * 3, i * 3 + 2)).collect::<Vec<_>>();
    let matches = text_matches(&text, "a", SearchMode::Sensitive, Some(&regions)).unwrap();
    assert_eq!(matches.len(), count * 2);
    for (i, pair) in matches.chunks_exact(2).enumerate() {
        assert_eq!(pair, [Range::point(i * 3), Range::point(i * 3 + 1)]);
    }
}

/// A word search drops matches on the bytes around them alone, so those bytes
/// must never place a boundary inside a word where the word classes see one.
#[test]
fn a_boundary_judged_inside_an_ascii_word_divides_no_word_classes() {
    let alphabet = [
        'a', '1', ' ', '\u{301}', '\u{FE0F}', '\u{20E3}', '\u{600}', '日',
    ];
    let mut inside = 0;
    for mut index in 0..alphabet.len().pow(5) {
        let source = (0..5)
            .map(|_| {
                let character = alphabet[index % alphabet.len()];
                index /= alphabet.len();
                character
            })
            .collect::<String>();
        let text = crate::text::Text::from_str(&source);
        for (offset, (byte, _)) in source.char_indices().enumerate().skip(1) {
            if inside_ascii_word(&source, byte) {
                inside += 1;
                assert_eq!(
                    crate::word_class::at(&text, offset - 1),
                    crate::word_class::at(&text, offset),
                    "{offset} in {source:?}"
                );
            }
        }
    }
    assert!(inside > 0);
    assert!(inside_ascii_word("ab", 1));
    assert!(inside_ascii_word("xa_1", 2));
    for at in [0, 2] {
        assert!(!inside_ascii_word("ab", at), "an end of the text");
    }
}
