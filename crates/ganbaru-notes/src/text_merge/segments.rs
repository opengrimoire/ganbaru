//! Splits plain text into words, whitespace, and punctuation.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Space,
    /// Punctuation that separates words wherever it stands, for scripts written without spaces.
    Separator,
    /// Punctuation that separates only at the edge of a word, so `10:30`, `3.14`, and `don't` stay
    /// whole and two edits inside one of them never combine.
    EdgePunctuation,
    Word,
}

/// Marks and joiners that belong to the character before them.
fn extends_previous(character: char) -> bool {
    matches!(
        character,
        '\u{300}'..='\u{36f}'
            | '\u{200c}'..='\u{200d}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{3099}'..='\u{309a}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

/// Fixed ranges keep the classes independent of the Unicode version of the toolchain.
fn classify(character: char) -> CharClass {
    match character {
        _ if character.is_whitespace() => CharClass::Space,
        '\u{3001}'..='\u{3003}'
        | '\u{3008}'..='\u{3011}'
        | '\u{3014}'..='\u{301f}'
        | '\u{ff01}'..='\u{ff0f}'
        | '\u{ff1a}'..='\u{ff20}'
        | '\u{ff3b}'..='\u{ff40}'
        | '\u{ff5b}'..='\u{ff65}' => CharClass::Separator,
        '\u{a1}'
        | '\u{a7}'
        | '\u{ab}'
        | '\u{b6}'..='\u{b7}'
        | '\u{bb}'
        | '\u{bf}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205e}' => CharClass::EdgePunctuation,
        _ if character.is_ascii_punctuation() => CharClass::EdgePunctuation,
        _ => CharClass::Word,
    }
}

/// Byte ranges of consecutive segments that cover the whole text.
pub(super) fn segments(text: &str) -> Vec<Range<usize>> {
    let mut classes: Vec<(usize, CharClass)> = Vec::with_capacity(text.len());
    for (start, character) in text.char_indices() {
        let class = match classes.last() {
            Some((_, previous)) if extends_previous(character) => *previous,
            _ => classify(character),
        };
        classes.push((start, class));
    }
    join_inner_punctuation(&mut classes);

    let mut output: Vec<Range<usize>> = Vec::new();
    let mut previous = None;
    for (start, class) in classes {
        if previous != Some(class) {
            if let Some(last) = output.last_mut() {
                last.end = start;
            }
            output.push(start..text.len());
        }
        previous = Some(class);
    }
    output
}

/// Turns edge punctuation between two word characters into word characters.
fn join_inner_punctuation(classes: &mut [(usize, CharClass)]) {
    let mut last_word = None;
    for index in 0..classes.len() {
        match classes[index].1 {
            CharClass::EdgePunctuation => {}
            CharClass::Word => {
                if let Some(word) = last_word {
                    for (_, class) in &mut classes[word + 1..index] {
                        *class = CharClass::Word;
                    }
                }
                last_word = Some(index);
            }
            CharClass::Space | CharClass::Separator => last_word = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> Vec<&str> {
        let parts: Vec<&str> = segments(text)
            .into_iter()
            .map(|range| &text[range])
            .collect();
        assert_eq!(parts.concat(), text);
        parts
    }

    #[test]
    fn splits_words_whitespace_and_edge_punctuation() {
        assert_eq!(split(""), Vec::<&str>::new());
        assert_eq!(
            split("(Hello,  world)...\n"),
            ["(", "Hello", ",", "  ", "world", ")...", "\n"]
        );
        assert_eq!(split("a - b"), ["a", " ", "-", " ", "b"]);
    }

    #[test]
    fn punctuation_inside_a_word_does_not_split_it() {
        assert_eq!(
            split("at 10:30, don't pay $3.14 to https://a.example/b?c=1."),
            [
                "at",
                " ",
                "10:30",
                ",",
                " ",
                "don't",
                " ",
                "pay",
                " ",
                "$",
                "3.14",
                " ",
                "to",
                " ",
                "https://a.example/b?c=1",
                "."
            ]
        );
    }

    #[test]
    fn marks_and_joiners_stay_with_their_character() {
        assert_eq!(split("cafe\u{301} x"), ["cafe\u{301}", " ", "x"]);
        assert_eq!(
            split("#\u{fe0f}\u{20e3} x"),
            ["#\u{fe0f}\u{20e3}", " ", "x"]
        );
        let family = "\u{1f468}\u{200d}\u{1f469}";
        assert_eq!(split(&format!("{family}.")), [family, "."]);
        assert_eq!(split("\u{301}a"), ["\u{301}a"]);
    }

    #[test]
    fn full_width_punctuation_separates_without_spaces() {
        assert_eq!(
            split("\u{4f60}\u{597d}\u{ff0c}\u{4e16}\u{754c}\u{3002}"),
            [
                "\u{4f60}\u{597d}",
                "\u{ff0c}",
                "\u{4e16}\u{754c}",
                "\u{3002}"
            ]
        );
    }
}
