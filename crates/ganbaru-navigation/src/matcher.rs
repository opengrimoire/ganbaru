//! Scores how well one folded query token matches one folded text.
//!
//! A token can match as a prefix of the whole text, as a substring that starts a word, as a substring inside a word,
//! or as an ordered subsequence whose first character starts a word. Each kind scores lower than the one before, and a
//! subsequence scores higher when its characters run together or start words.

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
