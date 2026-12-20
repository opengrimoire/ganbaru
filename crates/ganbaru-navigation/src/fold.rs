//! Case and accent folding that remembers where each folded character came from.
//!
//! Folding lowercases text, drops combining marks, and maps the precomposed Latin letters of the Latin-1 Supplement
//! and Latin Extended-A blocks to their base letters, so `Ñandú`, `nandu`, and `NANDU` match each other. Letters
//! outside those blocks keep their lowercase form; decomposed input still folds because its marks are dropped.

/// Text folded for matching, with the UTF-16 span of the source character behind each folded character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoldedText {
    chars: Vec<char>,
    /// UTF-16 offset in the source text where the character behind each folded character starts.
    starts: Vec<u32>,
    /// UTF-16 length of the source character behind each folded character.
    lengths: Vec<u8>,
    /// Whether each folded character begins a word.
    word_starts: Vec<bool>,
}

impl FoldedText {
    /// Fold `source`, keeping at most `max_chars` folded characters.
    pub fn new(source: &str, max_chars: usize) -> Self {
        let mut folded = Self::default();
        let mut offset: u32 = 0;
        for source_char in source.chars() {
            let length = source_char.len_utf16() as u8;
            if !is_combining_mark(source_char) {
                for lower in source_char.to_lowercase() {
                    if is_combining_mark(lower) {
                        continue;
                    }
                    match latin_base(lower) {
                        Some(base) => {
                            for base_char in base.chars() {
                                folded.push(base_char, offset, length);
                            }
                        }
                        None => folded.push(lower, offset, length),
                    }
                }
            }
            if folded.chars.len() >= max_chars {
                folded.truncate(max_chars);
                break;
            }
            offset = offset.saturating_add(u32::from(length));
        }
        folded
    }

    fn push(&mut self, folded_char: char, start: u32, length: u8) {
        let word_start =
            self.chars.last().is_none_or(|previous| {
                !previous.is_alphanumeric() && folded_char.is_alphanumeric()
            }) || (self
                .chars
                .last()
                .is_some_and(|previous| previous.is_alphabetic())
                && folded_char.is_numeric());
        self.chars.push(folded_char);
        self.starts.push(start);
        self.lengths.push(length);
        self.word_starts.push(word_start);
    }

    fn truncate(&mut self, length: usize) {
        self.chars.truncate(length);
        self.starts.truncate(length);
        self.lengths.truncate(length);
        self.word_starts.truncate(length);
    }

    /// The folded characters.
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    /// Where the first word starts, past marks such as the `#` of a channel name; the start of a text without words.
    pub fn name_start(&self) -> usize {
        self.chars
            .iter()
            .position(|value| value.is_alphanumeric())
            .unwrap_or(0)
    }

    /// Whether the folded character at `index` begins a word.
    pub fn is_word_start(&self, index: usize) -> bool {
        self.word_starts.get(index).copied().unwrap_or(false)
    }

    /// Turn folded character positions, in ascending order, into merged UTF-16 ranges of the source text.
    pub fn source_ranges(&self, positions: &[usize]) -> Vec<[u32; 2]> {
        let mut ranges: Vec<[u32; 2]> = Vec::new();
        for &position in positions {
            let (Some(&start), Some(&length)) =
                (self.starts.get(position), self.lengths.get(position))
            else {
                continue;
            };
            let end = start + u32::from(length);
            match ranges.last_mut() {
                Some(last) if start <= last[1] => last[1] = last[1].max(end),
                _ => ranges.push([start, end]),
            }
        }
        ranges
    }
}

/// Fold a query into its whitespace-separated tokens, dropping empty ones and keeping at most `max_tokens`.
pub fn fold_tokens(query: &str, max_chars: usize, max_tokens: usize) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .map(|token| FoldedText::new(token, max_chars).chars)
        .filter(|chars| !chars.is_empty())
        .take(max_tokens)
        .collect()
}

fn is_combining_mark(value: char) -> bool {
    matches!(
        value,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Base letters of the lowercase precomposed letters in Latin-1 Supplement and Latin Extended-A.
fn latin_base(value: char) -> Option<&'static str> {
    Some(match value {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ð' | 'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĳ' => "ij",
        'ĵ' => "j",
        'ķ' | 'ĸ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' | 'ŋ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(source: &str) -> String {
        FoldedText::new(source, 512).chars().iter().collect()
    }

    #[test]
    fn folding_ignores_case_and_accents() {
        assert_eq!(folded("Ñandú Él"), "nandu el");
        assert_eq!(folded("Straße"), "strasse");
        assert_eq!(folded("Œuvre Æsir"), "oeuvre aesir");
        assert_eq!(folded("İstanbul"), "istanbul");
        assert_eq!(folded("Cafe\u{0301}"), "cafe");
    }

    #[test]
    fn folding_keeps_other_scripts_and_symbols() {
        assert_eq!(folded("日本 Notes"), "日本 notes");
        assert_eq!(folded("🚀 Launch"), "🚀 launch");
        assert_eq!(folded("Ωμέγα"), "ωμέγα");
    }

    #[test]
    fn source_ranges_point_at_the_original_utf16_text() {
        let text = FoldedText::new("🚀 Straße", 512);
        // "🚀" is two UTF-16 units, so "s" of "straße" starts at 3, and "ß" at 7 folds to two characters.
        assert_eq!(text.source_ranges(&[2]), vec![[3, 4]]);
        assert_eq!(text.source_ranges(&[6, 7]), vec![[7, 8]]);
        assert_eq!(
            FoldedText::new("İx", 512).source_ranges(&[0, 1]),
            vec![[0, 2]]
        );
        assert_eq!(
            FoldedText::new("Cafe\u{0301}", 512).source_ranges(&[3]),
            vec![[3, 4]]
        );
    }

    #[test]
    fn word_starts_follow_separators_and_digits() {
        let text = FoldedText::new("q3-plan notes", 512);
        let starts: Vec<usize> = (0..text.chars().len())
            .filter(|&index| text.is_word_start(index))
            .collect();
        assert_eq!(starts, vec![0, 1, 3, 8]);
    }

    #[test]
    fn folding_stops_at_the_character_limit() {
        assert_eq!(FoldedText::new("abcdef", 3).chars(), &['a', 'b', 'c']);
        assert_eq!(FoldedText::new("ßß", 3).chars().len(), 3);
    }

    #[test]
    fn query_tokens_split_on_whitespace() {
        let tokens = fold_tokens("  Plan  Q3 ", 64, 8);
        assert_eq!(tokens, vec![vec!['p', 'l', 'a', 'n'], vec!['q', '3']]);
        assert_eq!(fold_tokens("a b c", 64, 2).len(), 2);
        assert!(fold_tokens("\u{0301}", 64, 8).is_empty());
    }
}
