// SPDX-License-Identifier: MPL-2.0

//! Word classes: which neighbouring characters read as one word.
//!
//! Word motions, word objects, word deletion, word search and jump labels all
//! stop where the class changes. Every preset and terminal review share these
//! classes, so a word is the same thing wherever one is asked for.
//!
//! Letters, digits and `_` of most scripts are one class, as Unicode reads
//! them. Text that puts no spaces between its words would be one long word that
//! way, so ideographs, hiragana, katakana, hangul and emoji have a class each,
//! along the lines of Vim's `utf_class`.
//!
//! A class belongs to a user-perceived character, not to a code point: an
//! accent, a voiced mark, a skin tone or the rest of a joined emoji takes the
//! class of the character it continues.
//!
//! Identifiers are a different question. Completion, rename and the word index
//! keep `変数名カウント` whole and do not read these classes.

use crate::text::{Offset, Text};

/// How far back a kana mark looks for the kana it follows. Only a run of marks
/// this long, which is not Japanese, can notice.
const KANA_MARK_REACH: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WordClass {
    LineEnding,
    Blank,
    Punctuation,
    /// Letters, digits and `_` of every script without a class of its own.
    Word,
    Hiragana,
    Katakana,
    Ideograph,
    Hangul,
    Emoji,
}

impl WordClass {
    /// Whitespace, line endings included: what separates words.
    pub const fn is_blank(self) -> bool {
        matches!(self, Self::LineEnding | Self::Blank)
    }

    /// Letters and digits of any script, as opposed to punctuation and emoji.
    pub const fn is_word(self) -> bool {
        matches!(
            self,
            Self::Word | Self::Hiragana | Self::Katakana | Self::Ideograph | Self::Hangul
        )
    }

    /// The class a long word reads: everything between blanks is one word.
    pub const fn long(self, long: bool) -> Self {
        if long && !self.is_blank() {
            Self::Word
        } else {
            self
        }
    }
}

/// The class of the user-perceived character containing `offset`.
pub fn at(text: &Text, offset: Offset) -> Option<WordClass> {
    classify(text.grapheme_floor(offset), |at| text.char_at(at))
}

/// The class of the user-perceived character starting at `start` in text read
/// through `char_at`. `None` past the end of the text.
///
/// One code point decides it, except where a digit or a sign is a keycap or
/// emoji only because of what follows, and where a kana mark takes the class of
/// the kana before it.
pub fn classify(start: usize, char_at: impl Fn(usize) -> Option<char>) -> Option<WordClass> {
    let first = char_at(start)?;
    Some(match first {
        '\n' | '\r' => WordClass::LineEnding,
        '0'..='9' | '#' | '*' if is_keycap(start, &char_at) => WordClass::Emoji,
        '©' | '®' if char_at(start + 1) == Some('\u{FE0F}') => WordClass::Emoji,
        _ if is_kana_mark(first) => kana_mark_class(start, &char_at),
        _ => character_class(first),
    })
}

/// The half-open spans of the words among characters with these classes: the
/// runs of one class that holds letters or digits.
pub fn words(classes: &[WordClass]) -> impl Iterator<Item = (usize, usize)> {
    let mut end = 0;
    classes
        .chunk_by(|left, right| left == right)
        .filter_map(move |run| {
            let start = end;
            end += run.len();
            run[0].is_word().then_some((start, end))
        })
}

/// The class of one code point read alone.
fn character_class(character: char) -> WordClass {
    if character.is_whitespace() {
        return WordClass::Blank;
    }
    // Nothing below Hangul Jamo has a class of its own.
    if character >= '\u{1100}' {
        if let Some(class) = script_class(character) {
            return class;
        }
        if is_emoji(character) {
            return WordClass::Emoji;
        }
    }
    if character.is_alphanumeric() || character == '_' {
        WordClass::Word
    } else {
        WordClass::Punctuation
    }
}

/// `1️⃣`: a digit or sign, perhaps a variation selector, and the keycap mark.
fn is_keycap(start: usize, char_at: &impl Fn(usize) -> Option<char>) -> bool {
    match char_at(start + 1) {
        Some('\u{20E3}') => true,
        Some('\u{FE0F}') => char_at(start + 2) == Some('\u{20E3}'),
        _ => false,
    }
}

/// Marks either kana syllabary uses: the prolonged sound mark of `ラーメン` and
/// `らーめん`, the voiced sound marks, and the vertical repeat marks.
const fn is_kana_mark(character: char) -> bool {
    matches!(
        character,
        '\u{30FC}' | '\u{3099}'..='\u{309C}' | '\u{3031}'..='\u{3035}'
    )
}

/// A kana mark's class: hiragana after hiragana, and katakana otherwise.
fn kana_mark_class(start: usize, char_at: &impl Fn(usize) -> Option<char>) -> WordClass {
    let before = (1..=KANA_MARK_REACH)
        .map_while(|back| start.checked_sub(back).and_then(char_at))
        .find(|character| !is_kana_mark(*character));
    match before.and_then(script_class) {
        Some(WordClass::Hiragana) => WordClass::Hiragana,
        _ => WordClass::Katakana,
    }
}

/// The class of a script that has its own. The middle dot `・` and the double
/// hyphen `゠` join katakana in Vim; here they separate words, as punctuation.
const fn script_class(character: char) -> Option<WordClass> {
    Some(match character {
        '\u{3041}'..='\u{3096}'
        | '\u{309D}'..='\u{309F}'
        | '\u{1B001}'..='\u{1B11F}'
        | '\u{1B132}'
        | '\u{1B150}'..='\u{1B152}' => WordClass::Hiragana,
        '\u{30A1}'..='\u{30FA}'
        | '\u{30FD}'..='\u{30FF}'
        | '\u{31F0}'..='\u{31FF}'
        // Halfwidth, with its prolonged and voiced sound marks.
        | '\u{FF66}'..='\u{FF9F}'
        | '\u{1AFF0}'..='\u{1AFFE}'
        | '\u{1B000}'
        | '\u{1B120}'..='\u{1B122}'
        | '\u{1B155}'
        | '\u{1B164}'..='\u{1B167}' => WordClass::Katakana,
        // Radicals.
        '\u{2E80}'..='\u{2FDF}'
        // The marks 々 and 〆, the numeral 〇, and Hangzhou numerals.
        | '\u{3005}'..='\u{3007}'
        | '\u{3021}'..='\u{3029}'
        | '\u{3038}'..='\u{303C}'
        // Squared forms such as ㍻ through the unified ideographs.
        | '\u{3300}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{16FE2}'..='\u{16FE3}'
        | '\u{16FF0}'..='\u{16FF6}'
        // The ideographic planes, for extensions yet to come too.
        | '\u{20000}'..='\u{3FFFD}' => WordClass::Ideograph,
        // Jamo, compatibility jamo, syllables and halfwidth jamo.
        '\u{1100}'..='\u{11FF}'
        | '\u{3131}'..='\u{318E}'
        | '\u{A960}'..='\u{A97F}'
        | '\u{AC00}'..='\u{D7FB}'
        | '\u{FFA0}'..='\u{FFDC}' => WordClass::Hangul,
        _ => return None,
    })
}

fn is_emoji(character: char) -> bool {
    let after = EMOJI.partition_point(|(first, _)| *first <= character);
    after > 0 && character <= EMOJI[after - 1].1
}

/// Unicode's `Emoji` property past Latin-1, which is also Vim's emoji class,
/// with two stretches reserved for new emoji taken whole.
#[rustfmt::skip]
const EMOJI: &[(char, char)] = &[
    ('\u{203C}', '\u{203C}'), ('\u{2049}', '\u{2049}'), ('\u{2122}', '\u{2122}'),
    ('\u{2139}', '\u{2139}'), ('\u{2194}', '\u{2199}'), ('\u{21A9}', '\u{21AA}'),
    ('\u{231A}', '\u{231B}'), ('\u{2328}', '\u{2328}'), ('\u{23CF}', '\u{23CF}'),
    ('\u{23E9}', '\u{23F3}'), ('\u{23F8}', '\u{23FA}'), ('\u{24C2}', '\u{24C2}'),
    ('\u{25AA}', '\u{25AB}'), ('\u{25B6}', '\u{25B6}'), ('\u{25C0}', '\u{25C0}'),
    ('\u{25FB}', '\u{25FE}'), ('\u{2600}', '\u{2604}'), ('\u{260E}', '\u{260E}'),
    ('\u{2611}', '\u{2611}'), ('\u{2614}', '\u{2615}'), ('\u{2618}', '\u{2618}'),
    ('\u{261D}', '\u{261D}'), ('\u{2620}', '\u{2620}'), ('\u{2622}', '\u{2623}'),
    ('\u{2626}', '\u{2626}'), ('\u{262A}', '\u{262A}'), ('\u{262E}', '\u{262F}'),
    ('\u{2638}', '\u{263A}'), ('\u{2640}', '\u{2640}'), ('\u{2642}', '\u{2642}'),
    ('\u{2648}', '\u{2653}'), ('\u{265F}', '\u{2660}'), ('\u{2663}', '\u{2663}'),
    ('\u{2665}', '\u{2666}'), ('\u{2668}', '\u{2668}'), ('\u{267B}', '\u{267B}'),
    ('\u{267E}', '\u{267F}'), ('\u{2692}', '\u{2697}'), ('\u{2699}', '\u{2699}'),
    ('\u{269B}', '\u{269C}'), ('\u{26A0}', '\u{26A1}'), ('\u{26A7}', '\u{26A7}'),
    ('\u{26AA}', '\u{26AB}'), ('\u{26B0}', '\u{26B1}'), ('\u{26BD}', '\u{26BE}'),
    ('\u{26C4}', '\u{26C5}'), ('\u{26C8}', '\u{26C8}'), ('\u{26CE}', '\u{26CF}'),
    ('\u{26D1}', '\u{26D1}'), ('\u{26D3}', '\u{26D4}'), ('\u{26E9}', '\u{26EA}'),
    ('\u{26F0}', '\u{26F5}'), ('\u{26F7}', '\u{26FA}'), ('\u{26FD}', '\u{26FD}'),
    ('\u{2702}', '\u{2702}'), ('\u{2705}', '\u{2705}'), ('\u{2708}', '\u{270D}'),
    ('\u{270F}', '\u{270F}'), ('\u{2712}', '\u{2712}'), ('\u{2714}', '\u{2714}'),
    ('\u{2716}', '\u{2716}'), ('\u{271D}', '\u{271D}'), ('\u{2721}', '\u{2721}'),
    ('\u{2728}', '\u{2728}'), ('\u{2733}', '\u{2734}'), ('\u{2744}', '\u{2744}'),
    ('\u{2747}', '\u{2747}'), ('\u{274C}', '\u{274C}'), ('\u{274E}', '\u{274E}'),
    ('\u{2753}', '\u{2755}'), ('\u{2757}', '\u{2757}'), ('\u{2763}', '\u{2764}'),
    ('\u{2795}', '\u{2797}'), ('\u{27A1}', '\u{27A1}'), ('\u{27B0}', '\u{27B0}'),
    ('\u{27BF}', '\u{27BF}'), ('\u{2934}', '\u{2935}'), ('\u{2B05}', '\u{2B07}'),
    ('\u{2B1B}', '\u{2B1C}'), ('\u{2B50}', '\u{2B50}'), ('\u{2B55}', '\u{2B55}'),
    ('\u{3030}', '\u{3030}'), ('\u{303D}', '\u{303D}'), ('\u{3297}', '\u{3297}'),
    ('\u{3299}', '\u{3299}'), ('\u{1F004}', '\u{1F004}'), ('\u{1F0CF}', '\u{1F0CF}'),
    ('\u{1F170}', '\u{1F171}'), ('\u{1F17E}', '\u{1F17F}'), ('\u{1F18E}', '\u{1F18E}'),
    ('\u{1F191}', '\u{1F19A}'), ('\u{1F1E6}', '\u{1F1FF}'), ('\u{1F201}', '\u{1F202}'),
    ('\u{1F21A}', '\u{1F21A}'), ('\u{1F22F}', '\u{1F22F}'), ('\u{1F232}', '\u{1F23A}'),
    ('\u{1F250}', '\u{1F251}'), ('\u{1F300}', '\u{1F321}'), ('\u{1F324}', '\u{1F393}'),
    ('\u{1F396}', '\u{1F397}'), ('\u{1F399}', '\u{1F39B}'), ('\u{1F39E}', '\u{1F3F0}'),
    ('\u{1F3F3}', '\u{1F3F5}'), ('\u{1F3F7}', '\u{1F4FD}'), ('\u{1F4FF}', '\u{1F53D}'),
    ('\u{1F549}', '\u{1F54E}'), ('\u{1F550}', '\u{1F567}'), ('\u{1F56F}', '\u{1F570}'),
    ('\u{1F573}', '\u{1F57A}'), ('\u{1F587}', '\u{1F587}'), ('\u{1F58A}', '\u{1F58D}'),
    ('\u{1F590}', '\u{1F590}'), ('\u{1F595}', '\u{1F596}'), ('\u{1F5A4}', '\u{1F5A5}'),
    ('\u{1F5A8}', '\u{1F5A8}'), ('\u{1F5B1}', '\u{1F5B2}'), ('\u{1F5BC}', '\u{1F5BC}'),
    ('\u{1F5C2}', '\u{1F5C4}'), ('\u{1F5D1}', '\u{1F5D3}'), ('\u{1F5DC}', '\u{1F5DE}'),
    ('\u{1F5E1}', '\u{1F5E1}'), ('\u{1F5E3}', '\u{1F5E3}'), ('\u{1F5E8}', '\u{1F5E8}'),
    ('\u{1F5EF}', '\u{1F5EF}'), ('\u{1F5F3}', '\u{1F5F3}'), ('\u{1F5FA}', '\u{1F64F}'),
    ('\u{1F680}', '\u{1F6C5}'), ('\u{1F6CB}', '\u{1F6D2}'), ('\u{1F6D5}', '\u{1F6E5}'),
    ('\u{1F6E9}', '\u{1F6E9}'), ('\u{1F6EB}', '\u{1F6EC}'), ('\u{1F6F0}', '\u{1F6F0}'),
    ('\u{1F6F3}', '\u{1F6FC}'), ('\u{1F7E0}', '\u{1F7EB}'), ('\u{1F7F0}', '\u{1F7F0}'),
    ('\u{1F90C}', '\u{1F93A}'), ('\u{1F93C}', '\u{1F945}'), ('\u{1F947}', '\u{1F9FF}'),
    ('\u{1FA70}', '\u{1FAFF}'),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{WordClass::*, *};

    fn class(text: &str) -> WordClass {
        let characters = text.chars().collect::<Vec<_>>();
        classify(0, |at| characters.get(at).copied()).unwrap()
    }

    /// The classes of the user-perceived characters of `text`.
    fn classes(text: &str) -> Vec<WordClass> {
        let text = Text::from_str(text);
        let mut offset = 0;
        let mut classes = Vec::new();
        while offset < text.len_chars() {
            let next = text.next_grapheme(offset);
            // Every code point reads the class of its character.
            for inside in offset..next {
                assert_eq!(at(&text, inside), at(&text, offset));
            }
            classes.push(at(&text, offset).unwrap());
            offset = next;
        }
        classes
    }

    /// The characters from `first` to `last` with a Unicode property.
    fn with_property(name: &str, first: char, last: char) -> HashSet<char> {
        let all = (first..=last).collect::<String>();
        regex::Regex::new(&format!(r"\p{{{name}}}"))
            .unwrap()
            .find_iter(&all)
            .filter_map(|found| found.as_str().chars().next())
            .collect()
    }

    #[test]
    fn ascii_and_latin_keep_their_unicode_reading() {
        for character in '\0'..='\u{10FF}' {
            let expected = if matches!(character, '\n' | '\r') {
                LineEnding
            } else if character.is_whitespace() {
                Blank
            } else if character.is_alphanumeric() || character == '_' {
                Word
            } else {
                Punctuation
            };
            assert_eq!(class(&character.to_string()), expected, "{character:?}");
        }
        // Vim's `iskeyword` default reads these three the other way about.
        assert_eq!(classes("×²ª"), [Punctuation, Word, Word]);
    }

    #[test]
    fn spaceless_scripts_have_a_class_each() {
        assert_eq!(
            classes("漢字かなカナ한글"),
            [
                Ideograph, Ideograph, Hiragana, Hiragana, Katakana, Katakana, Hangul, Hangul,
            ]
        );
        // Marks and numerals that are written among ideographs.
        assert_eq!(classes("々〆〇〡"), [Ideograph; 4]);
        // Radicals, compatibility forms, squared forms and extension planes.
        assert_eq!(classes("⺀豈㍻𠀀𫠠𰀀"), [Ideograph; 6]);
        assert_eq!(classes("ㇰﾊﾝｶｸ"), [Katakana; 5]);
        assert_eq!(classes("\u{1100}ㅋﾡ"), [Hangul; 3]);
        // Fullwidth Latin reads as Latin, and Japanese punctuation as such.
        assert_eq!(
            classes("Ａ１＿、。「」・゠〜"),
            [
                Word,
                Word,
                Punctuation,
                Punctuation,
                Punctuation,
                Punctuation,
                Punctuation,
                Punctuation,
                Punctuation,
                Punctuation,
            ]
        );
        assert_eq!(class("\u{3000}"), Blank);
    }

    #[test]
    fn marks_take_the_class_of_the_character_they_continue() {
        // Decomposed kana, hangul and Latin; an ideographic variation.
        assert_eq!(
            classes("か\u{3099}カ\u{3099}ﾊ\u{FF9E}"),
            [Hiragana, Katakana, Katakana]
        );
        assert_eq!(classes("\u{1112}\u{1161}\u{11AB}"), [Hangul]);
        assert_eq!(classes("e\u{301}葛\u{E0100}"), [Word, Ideograph]);
    }

    #[test]
    fn kana_marks_join_the_kana_before_them() {
        assert_eq!(classes("らーめん"), [Hiragana; 4]);
        assert_eq!(classes("ラーメン"), [Katakana; 4]);
        assert_eq!(
            classes("ねーカー"),
            [Hiragana, Hiragana, Katakana, Katakana]
        );
        assert_eq!(classes("あーー゛"), [Hiragana; 4]);
        assert_eq!(classes("は\u{3099}ー"), [Hiragana, Hiragana]);
        assert_eq!(
            classes("ー漢ーaー"),
            [Katakana, Ideograph, Katakana, Word, Katakana]
        );
        // A run of marks no text has costs a bounded look back.
        let run = format!("あ{}", "ー".repeat(40));
        assert_eq!(classes(&run)[KANA_MARK_REACH], Hiragana);
        assert_eq!(classes(&run)[KANA_MARK_REACH + 1], Katakana);
    }

    #[test]
    fn an_emoji_is_one_character_of_the_emoji_class() {
        for emoji in [
            "😀",
            "👍🏽",
            "☝🏽",
            "👩‍💻",
            "🤷‍♀️",
            "❤️‍🔥",
            "❤",
            "🇯🇵",
            "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            "1️⃣",
            "1\u{20E3}",
            "#️⃣",
            "*️⃣",
            "©️",
            "™",
            "㊗️",
        ] {
            assert_eq!(classes(emoji), [Emoji], "{emoji}");
        }
        // Without its emoji form each of these is what it always was.
        assert_eq!(
            classes("1#*©"),
            [Word, Punctuation, Punctuation, Punctuation]
        );
        assert_eq!(classes("1\u{FE0F}2"), [Word, Word]);
        assert_eq!(classes("→✓"), [Punctuation, Punctuation]);
    }

    #[test]
    fn a_long_word_is_everything_between_blanks() {
        for class in [
            Punctuation,
            Word,
            Hiragana,
            Katakana,
            Ideograph,
            Hangul,
            Emoji,
        ] {
            assert_eq!(class.long(true), Word);
            assert_eq!(class.long(false), class);
        }
        assert_eq!(Blank.long(true), Blank);
        assert_eq!(LineEnding.long(true), LineEnding);
    }

    #[test]
    fn words_are_the_runs_of_one_class_of_letters() {
        let found = |text: &str| words(&classes(text)).collect::<Vec<_>>();
        assert_eq!(
            found("ab, 日本text😀c"),
            [(0, 2), (4, 6), (6, 10), (11, 12)]
        );
        assert_eq!(found("、 !"), []);
        assert_eq!(found(""), []);
    }

    #[test]
    fn the_emoji_table_is_sorted_and_agrees_with_unicode() {
        assert!(EMOJI.iter().all(|(first, last)| first <= last));
        assert!(EMOJI.windows(2).all(|pair| pair[0].1 < pair[1].0));
        let (first, last) = ('\u{100}', '\u{1FFFF}');
        let emoji = with_property("Emoji", first, last);
        let pictographic = with_property("Extended_Pictographic", first, last);
        for character in first..=last {
            if emoji.contains(&character) {
                assert!(is_emoji(character), "{character:?} is an emoji");
            } else if is_emoji(character) {
                let reserved = pictographic.contains(&character);
                assert!(reserved, "{character:?} is not an emoji");
            }
        }
    }

    #[test]
    fn the_script_ranges_cover_every_letter_unicode_gives_those_scripts() {
        for (name, expected) in [
            ("Script=Hiragana", Hiragana),
            ("Script=Katakana", Katakana),
            ("Script=Han", Ideograph),
            ("Script=Hangul", Hangul),
        ] {
            // Symbols such as ㋐ and ㈀ stay punctuation, and Vim's squared
            // katakana stay ideographs.
            for character in with_property(name, '\u{1100}', '\u{3FFFF}') {
                if character.is_alphabetic() {
                    assert_eq!(class(&character.to_string()), expected, "{character:?}");
                }
            }
        }
    }
}
