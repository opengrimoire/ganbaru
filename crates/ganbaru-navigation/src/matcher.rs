//! Scores how well one folded query token matches one folded text.
//!
//! A token can match as a prefix of the whole text, as a substring that starts a word, as a substring inside a word,
//! or as an ordered subsequence whose first character starts a word. Each kind scores lower than the one before, and a
//! subsequence scores higher when its characters run together or start words.
//!
//! A token can also match the start of a word with a typo or two. The caller asks for that only when no text contains
//! the token, so a correct word never brings look-alikes.

use crate::fold::FoldedText;

/// Score of a token that starts the text, with or without the marks before its first word.
const TEXT_PREFIX_SCORE: f64 = 1.0;
/// Score of a token that starts a later word.
const WORD_PREFIX_SCORE: f64 = 0.85;
/// Score of a token found inside a word.
const INNER_SUBSTRING_SCORE: f64 = 0.55;
/// Lowest score of a subsequence match; its runs and word starts add up to [`SUBSEQUENCE_SPREAD`] more.
const SUBSEQUENCE_BASE_SCORE: f64 = 0.2;
const SUBSEQUENCE_SPREAD: f64 = 0.25;
/// Score of a whole word typed with one typo; each further typo takes [`TYPO_PENALTY`] off.
const TYPO_WORD_SCORE: f64 = 0.5;
/// Score of the start of a word typed with one typo.
const TYPO_PREFIX_SCORE: f64 = 0.4;
const TYPO_PENALTY: f64 = 0.1;
/// Shortest tokens that may hold one typo and two, as established search engines set them.
const MIN_ONE_TYPO_CHARS: usize = 4;
const MIN_TWO_TYPO_CHARS: usize = 8;
/// Longest token checked for typos, so pasted text stays cheap to search.
const MAX_TYPO_TOKEN_CHARS: usize = 32;
/// Shortest token matched inside a word or as a subsequence; shorter tokens only match where words start.
const MIN_LOOSE_TOKEN_CHARS: usize = 2;
const MIN_SUBSEQUENCE_TOKEN_CHARS: usize = 3;
/// A subsequence may spread over at most this many characters per token character, so scattered letters do not match.
const MAX_SUBSEQUENCE_SPREAD_PER_CHAR: usize = 6;
/// How many word starts a subsequence search tries as its first character.
const MAX_SUBSEQUENCE_STARTS: usize = 8;

/// A token matched in a text: its score and the folded positions it covered.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenMatch {
    pub score: f64,
    pub positions: Vec<usize>,
}

impl TokenMatch {
    /// Whether the text contains the token as typed.
    pub fn is_contained(&self) -> bool {
        self.score >= INNER_SUBSTRING_SCORE
    }
}

/// A query token with how many typos it may hold.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryToken {
    pub chars: Vec<char>,
    typos: usize,
}

impl QueryToken {
    /// A token that matches only as typed.
    pub fn exact(chars: Vec<char>) -> Self {
        Self { chars, typos: 0 }
    }

    /// The same token with the typos its length allows, or `None` when it allows none. A token with a digit allows
    /// none, because another number is another thing.
    pub fn with_typos(&self) -> Option<Self> {
        if self.chars.len() > MAX_TYPO_TOKEN_CHARS
            || self.chars.iter().any(|value| value.is_numeric())
        {
            return None;
        }
        let letters = self
            .chars
            .iter()
            .filter(|value| value.is_alphabetic())
            .count();
        let typos = match letters {
            MIN_TWO_TYPO_CHARS.. => 2,
            MIN_ONE_TYPO_CHARS.. => 1,
            _ => return None,
        };
        Some(Self {
            chars: self.chars.clone(),
            typos,
        })
    }

    /// Find the best match in `text`, or `None` when it does not match.
    pub fn find(&self, text: &FoldedText) -> Option<TokenMatch> {
        better_match(match_token(&self.chars, text), self.find_corrected(text))
    }

    /// Find the best match that needs the typos the token may hold.
    pub fn find_corrected(&self, text: &FoldedText) -> Option<TokenMatch> {
        if self.typos == 0 {
            return None;
        }
        match_with_typos(&self.chars, text, self.typos)
    }
}

fn better_match(left: Option<TokenMatch>, right: Option<TokenMatch>) -> Option<TokenMatch> {
    left.into_iter()
        .chain(right)
        .max_by(|left, right| left.score.total_cmp(&right.score))
}

/// Find the word of `text` that starts most like `token`, within `max_typos`. A typo is a wrong, missing, extra, or
/// swapped letter; the first letter must be right, which keeps look-alikes out.
fn match_with_typos(token: &[char], text: &FoldedText, max_typos: usize) -> Option<TokenMatch> {
    let haystack = text.chars();
    let mut best: Option<(usize, usize, f64)> = None;
    for start in (0..haystack.len())
        .filter(|&index| text.is_word_start(index) && Some(&haystack[index]) == token.first())
    {
        let end = haystack.len().min(start + token.len() + max_typos);
        for (length, typos) in prefix_typos(token, &haystack[start..end])
            .into_iter()
            .enumerate()
            .skip(1)
        {
            if typos > max_typos || !haystack[start + length - 1].is_alphanumeric() {
                continue;
            }
            let whole_word = haystack
                .get(start + length)
                .is_none_or(|next| !next.is_alphanumeric());
            let base = if whole_word {
                TYPO_WORD_SCORE
            } else {
                TYPO_PREFIX_SCORE
            };
            let score = base - TYPO_PENALTY * typos.saturating_sub(1) as f64;
            if best.is_none_or(|(_, _, current)| score > current) {
                best = Some((start, length, score));
            }
        }
    }
    best.map(|(start, length, score)| contiguous(start, length, score))
}

/// How many typos turn `token` into each prefix of `text`, indexed by the prefix length (optimal string alignment).
fn prefix_typos(token: &[char], text: &[char]) -> Vec<usize> {
    let mut before: Vec<usize> = Vec::new();
    let mut previous: Vec<usize> = (0..=text.len()).collect();
    for (row, &typed) in token.iter().enumerate() {
        let mut current = Vec::with_capacity(previous.len());
        current.push(row + 1);
        for (column, &wanted) in text.iter().enumerate() {
            let mut typos = (previous[column] + usize::from(typed != wanted))
                .min(previous[column + 1] + 1)
                .min(current[column] + 1);
            if row > 0 && column > 0 && typed == text[column - 1] && token[row - 1] == wanted {
                typos = typos.min(before[column - 1] + 1);
            }
            current.push(typos);
        }
        before = std::mem::replace(&mut previous, current);
    }
    previous
}

/// Find the best match of `token` in `text`, or `None` when it does not match.
pub fn match_token(token: &[char], text: &FoldedText) -> Option<TokenMatch> {
    let haystack = text.chars();
    if token.is_empty() || token.len() > haystack.len() {
        return None;
    }
    let name_start = text.name_start();
    let mut inner: Option<usize> = None;
    for start in 0..=haystack.len() - token.len() {
        if haystack[start..start + token.len()] != *token {
            continue;
        }
        if start == 0 || start == name_start {
            return Some(contiguous(start, token.len(), TEXT_PREFIX_SCORE));
        }
        if text.is_word_start(start) {
            return Some(contiguous(start, token.len(), WORD_PREFIX_SCORE));
        }
        if inner.is_none() {
            inner = Some(start);
        }
    }
    if let Some(start) = inner.filter(|_| token.len() >= MIN_LOOSE_TOKEN_CHARS) {
        return Some(contiguous(start, token.len(), INNER_SUBSTRING_SCORE));
    }
    if token.len() < MIN_SUBSEQUENCE_TOKEN_CHARS {
        return None;
    }
    best_subsequence(token, text)
}

fn contiguous(start: usize, length: usize, score: f64) -> TokenMatch {
    TokenMatch {
        score,
        positions: (start..start + length).collect(),
    }
}

fn best_subsequence(token: &[char], text: &FoldedText) -> Option<TokenMatch> {
    let haystack = text.chars();
    let max_span = token.len() * MAX_SUBSEQUENCE_SPREAD_PER_CHAR;
    let mut best: Option<TokenMatch> = None;
    let starts = (0..haystack.len())
        .filter(|&index| haystack[index] == token[0] && text.is_word_start(index))
        .take(MAX_SUBSEQUENCE_STARTS);
    for start in starts {
        let Some(positions) = subsequence_from(token, text, start, max_span) else {
            continue;
        };
        let score = subsequence_score(&positions, text);
        if best.as_ref().is_none_or(|current| score > current.score) {
            best = Some(TokenMatch { score, positions });
        }
    }
    best
}

/// Place the token's characters in order from `start`, preferring for each the next word start when no run continues.
fn subsequence_from(
    token: &[char],
    text: &FoldedText,
    start: usize,
    max_span: usize,
) -> Option<Vec<usize>> {
    let haystack = text.chars();
    let end = haystack.len().min(start + max_span);
    let mut positions = Vec::with_capacity(token.len());
    positions.push(start);
    let mut cursor = start + 1;
    for &wanted in &token[1..] {
        if cursor < end && haystack[cursor] == wanted {
            positions.push(cursor);
            cursor += 1;
            continue;
        }
        let next = (cursor..end)
            .find(|&index| haystack[index] == wanted && text.is_word_start(index))
            .or_else(|| (cursor..end).find(|&index| haystack[index] == wanted))?;
        positions.push(next);
        cursor = next + 1;
    }
    Some(positions)
}

fn subsequence_score(positions: &[usize], text: &FoldedText) -> f64 {
    let length = positions.len() as f64;
    let runs = positions
        .windows(2)
        .filter(|pair| pair[1] == pair[0] + 1)
        .count() as f64;
    let word_starts = positions
        .iter()
        .filter(|&&index| text.is_word_start(index))
        .count() as f64;
    let quality = (runs + word_starts) / (2.0 * length - 1.0).max(1.0);
    SUBSEQUENCE_BASE_SCORE + SUBSEQUENCE_SPREAD * quality.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::fold_tokens;

    fn score(query: &str, text: &str) -> Option<f64> {
        let token = fold_tokens(query, 64, 1).remove(0);
        match_token(&token, &FoldedText::new(text, 512)).map(|found| found.score)
    }

    fn positions(query: &str, text: &str) -> Option<Vec<usize>> {
        let token = fold_tokens(query, 64, 1).remove(0);
        match_token(&token, &FoldedText::new(text, 512)).map(|found| found.positions)
    }

    #[test]
    fn match_kinds_rank_prefix_then_word_then_inner_then_subsequence() {
        let prefix = score("plan", "Planning").unwrap();
        let word = score("plan", "Q3 planning").unwrap();
        let inner = score("plan", "Replanning").unwrap();
        let subsequence = score("pln", "Planning").unwrap();
        assert!(prefix > word && word > inner && inner > subsequence);
    }

    #[test]
    fn marks_before_the_first_word_are_optional() {
        assert_eq!(score("plan", "#planning"), score("plan", "Planning"));
        assert_eq!(positions("#plan", "#planning"), Some(vec![0, 1, 2, 3, 4]));
        assert_eq!(positions("#", "#planning"), Some(vec![0]));
        assert!(score("#plan", "Planning").is_none());
    }

    #[test]
    fn a_word_start_occurrence_beats_an_earlier_inner_one() {
        assert_eq!(positions("an", "Plan and"), Some(vec![5, 6]));
    }

    #[test]
    fn short_tokens_only_match_where_words_start() {
        assert!(score("a", "Plan").is_none());
        assert!(score("a", "Plan a trip").is_some());
        assert!(score("la", "Plan").is_some());
        assert!(score("pn", "Plan").is_none());
    }

    #[test]
    fn subsequences_must_start_a_word_and_stay_close() {
        assert_eq!(positions("mtg", "Meeting notes"), Some(vec![0, 3, 6]));
        assert!(score("eng", "Meeting").is_none());
        assert!(score("mns", "Meeting xxxxxxxxxxxxxxxxxx notes").is_none());
        assert!(score("tng", "Meeting").is_none());
    }

    #[test]
    fn subsequences_prefer_word_starts() {
        assert_eq!(positions("wpn", "Weekly plan notes"), Some(vec![0, 7, 12]));
        let initials = score("wpn", "Weekly plan notes").unwrap();
        let scattered = score("wkn", "Weekly plan notes").unwrap();
        assert!(initials > scattered);
    }

    fn corrected(query: &str, text: &str) -> Option<TokenMatch> {
        QueryToken::exact(fold_tokens(query, 64, 1).remove(0))
            .with_typos()?
            .find(&FoldedText::new(text, 512))
    }

    #[test]
    fn a_wrong_missing_extra_or_swapped_letter_still_matches() {
        for query in ["meetign", "meeeting", "meetimg", "meting", "meetig"] {
            assert!(corrected(query, "Weekly meeting").is_some(), "{query}");
        }
        assert_eq!(
            corrected("chta", "The chat room").unwrap().positions,
            vec![4, 5, 6, 7]
        );
        assert!(corrected("#planing", "#planning").is_some());
        assert!(corrected("standup", "Stand up").is_some());
    }

    #[test]
    fn typos_stay_below_what_the_text_contains_and_prefer_whole_words() {
        let word = corrected("chta", "Chat").unwrap();
        let start = corrected("chta", "Champion").unwrap();
        assert!(word.score > start.score);
        assert!(!word.is_contained());
        assert!(corrected("chat", "Chat").unwrap().is_contained());
        let twice = corrected("intervwei", "Interview").unwrap();
        assert!(twice.score < word.score);
    }

    #[test]
    fn short_words_numbers_and_first_letters_allow_no_typos() {
        assert!(corrected("pln", "Plum").is_none());
        assert!(corrected("2025", "2026").is_none());
        assert!(corrected("neeting", "Meeting").is_none());
        assert!(corrected("mxxting", "Meeting").is_none());
    }

    #[test]
    fn folded_tokens_match_accented_text() {
        assert!(score("nandu", "Ñandú").is_some());
        assert!(score("strasse", "Straße 5").is_some());
        assert!(score("ÉL", "el plan").is_some());
    }

    #[test]
    fn tokens_longer_than_the_text_never_match() {
        assert!(score("planning", "Plan").is_none());
    }
}
