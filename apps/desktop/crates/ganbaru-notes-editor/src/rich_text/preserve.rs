//! Typed text over styled text.

use super::RichText;

/// A styled span or an inline object that must survive a new plain text.
struct Kept {
    index: usize,
    start: usize,
    end: usize,
}

impl RichText {
    /// Gives the block a new plain text and keeps the spans whose text did not change.
    ///
    /// This is the rule of the Tauri editor: a styled span or an inline object survives when its
    /// whole text is still there, and becomes plain text when an edit changes it inside.
    #[must_use]
    pub fn with_plain_text(&self, next: &str) -> Self {
        let kept: Vec<Kept> = self
            .ranges()
            .enumerate()
            .filter(|(_, (range, span))| {
                span.content.is_atom() || (!range.is_empty() && !span.style.is_plain())
            })
            .map(|(index, (range, _))| Kept {
                index,
                start: range.start,
                end: range.end,
            })
            .collect();
        if kept.is_empty() {
            return self.with_only_text(next);
        }

        let source = self.text.as_str();
        let prefix = common_prefix(source, next);
        let suffix = common_suffix(&source[prefix..], &next[prefix..]);
        let source_end = source.len() - suffix;
        let next_end = next.len() - suffix;

        let mut output = Self::default();
        let mut cursor = 0;
        for Kept { index, start, end } in kept {
            let label = &source[start..end];
            let moved = if end <= prefix {
                Some(start)
            } else if start >= source_end {
                Some(next_end + (start - source_end))
            } else {
                None
            };
            let found = moved
                .filter(|at| *at >= cursor && next.get(*at..).is_some_and(|t| t.starts_with(label)))
                .or_else(|| {
                    // An object without a label has no text to find.
                    if label.is_empty() {
                        return None;
                    }
                    find_moved(source, next, start, end, cursor)
                });
            let Some(at) = found else { continue };
            output.push_plain(&next[cursor..at]);
            output.push_merged(label, &self.spans[index]);
            cursor = at + label.len();
        }
        output.push_plain(&next[cursor..]);
        output.or_empty()
    }

    /// Keeps the unknown fields of a block that is one unstyled span.
    fn with_only_text(&self, next: &str) -> Self {
        match self.spans.as_slice() {
            [span] => {
                let mut output = Self::default();
                output.push_raw(next, span.style.clone(), span.content.clone());
                output
            }
            _ => Self {
                text: next.to_owned(),
                spans: Self::plain(next).spans,
            },
        }
    }
}

fn common_prefix(left: &str, right: &str) -> usize {
    left.chars()
        .zip(right.chars())
        .take_while(|(left, right)| left == right)
        .map(|(character, _)| character.len_utf8())
        .sum()
}

fn common_suffix(left: &str, right: &str) -> usize {
    left.chars()
        .rev()
        .zip(right.chars().rev())
        .take_while(|(left, right)| left == right)
        .map(|(character, _)| character.len_utf8())
        .sum()
}

/// The place where the text of a span went, for a change that touches the span or its order.
fn find_moved(source: &str, next: &str, start: usize, end: usize, cursor: usize) -> Option<usize> {
    let label = &source[start..end];
    let mut best: Option<(usize, usize)> = None;
    let mut search = cursor;
    while let Some(at) = next
        .get(search..)
        .and_then(|rest| rest.find(label))
        .map(|at| at + search)
    {
        search = at + next[at..].chars().next().map_or(1, char::len_utf8);
        if !is_whole_label(next, label, at) {
            continue;
        }
        let before = common_suffix(&source[..start], &next[..at]);
        let after = common_prefix(&source[end..], &next[at + label.len()..]);
        let score = before + after;
        let better = best.is_none_or(|(best_at, best_score)| {
            score > best_score
                || (score == best_score && at.abs_diff(start) < best_at.abs_diff(start))
        });
        if better {
            best = Some((at, score));
        }
    }
    best.map(|(at, _)| at)
}

/// Whether the label at `at` is not a part of a longer word.
fn is_whole_label(text: &str, label: &str, at: usize) -> bool {
    let is_word = |character: Option<char>| {
        character.is_some_and(|character| character.is_alphanumeric() || character == '_')
    };
    // A label at the start compares with the last character, as in the TypeScript editor.
    let previous = text[..at]
        .chars()
        .next_back()
        .or_else(|| text.chars().next_back());
    let next = text[at + label.len()..].chars().next();
    !(is_word(label.chars().next()) && is_word(previous))
        && !(is_word(label.chars().next_back()) && is_word(next))
}
