//! Fits recognized words into a text that takes final words and shows pending ones.
//!
//! The rules are the ones of `apps/client/src/lib/dictation/run.ts`, for a text that Ganbaru can
//! add to but not edit.

use crate::{Language, Word};

/// The words of one dictation, on their way into the texts the user visits while they speak.
#[derive(Debug, Default)]
pub struct Phrasing {
    /// Final words that no text has yet.
    waiting: Vec<Word>,
    pending: Vec<Word>,
    run: Run,
}

/// Dictated words that stand together before one caret.
#[derive(Debug, Clone, Default, PartialEq)]
struct Run {
    visit: Option<u64>,
    /// The pending words the text shows.
    shown: String,
    /// What separates the next word from the text before it.
    gap: &'static str,
    /// The character before the pending words, when it is known.
    last: Option<char>,
    /// Whether the next word starts in lowercase.
    lower: bool,
    /// Words said before this time, in seconds, stand somewhere else.
    from: f32,
    /// When the last written word ended, in seconds.
    until: f32,
}

/// One change of the text before the caret.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    /// Text that is final.
    pub commit: String,
    /// The words that can still change, which replace the ones of the passage before.
    pub pending: String,
    run: Run,
}

impl Phrasing {
    /// Takes new final words, and the words after them that can still change.
    pub fn receive(&mut self, committed: Vec<Word>, pending: Vec<Word>) {
        self.waiting.extend(committed);
        self.pending = pending;
    }

    /// What to write now, or nothing when the text is up to date. `visit` identifies the caret
    /// position, and `before` is the text before it when the app of the text tells it.
    pub fn next(&self, visit: u64, before: Option<&str>, language: Language) -> Option<Passage> {
        let mut run = if self.run.visit == Some(visit) {
            self.run.clone()
        } else {
            Run {
                visit: Some(visit),
                shown: String::new(),
                gap: before.map_or_else(
                    // After words of this dictation, a doubled space is better than a missing one.
                    || if self.run.until > 0.0 { " " } else { "" },
                    gap_after,
                ),
                last: before.and_then(|before| before.chars().next_back()),
                lower: before.is_some_and(ends_mid_sentence),
                from: self.run.until,
                until: self.run.until,
            }
        };
        let belongs = |word: &&Word| f32::midpoint(word.start, word.end) >= run.from;
        let committed: Vec<&Word> = self.waiting.iter().filter(belongs).collect();
        let pending: Vec<&Word> = self.pending.iter().filter(belongs).collect();
        let last = pending.last().or(committed.last()).map(|word| word.end);

        let mut commit = String::new();
        let mut shown = String::new();
        let mut previous = run.last;
        for (index, word) in committed.iter().chain(&pending).enumerate() {
            let part = if index < committed.len() {
                &mut commit
            } else {
                &mut shown
            };
            let unspaced = previous.is_some_and(is_unspaced)
                || word.text.chars().next().is_some_and(is_unspaced);
            if !word.join && !unspaced {
                part.push_str(if index == 0 { run.gap } else { " " });
            }
            if index == 0 && run.lower {
                part.push_str(&lower_first_letter(&word.text, language));
            } else {
                part.push_str(&word.text);
            }
            previous = word.text.chars().next_back().or(previous);
        }
        if commit.is_empty() && shown == run.shown {
            return None;
        }
        if !committed.is_empty() {
            run.gap = " ";
            run.last = commit.chars().next_back();
            run.lower = false;
        }
        run.shown.clone_from(&shown);
        if let Some(last) = last {
            run.until = run.until.max(last);
        }
        Some(Passage {
            commit,
            pending: shown,
            run,
        })
    }

    /// Records that `passage`, the last answer of [`Self::next`], is in the text.
    pub fn written(&mut self, passage: Passage) {
        self.waiting.clear();
        self.run = passage.run;
    }

    /// Whether words still have to reach a text.
    pub fn has_waiting(&self) -> bool {
        self.waiting
            .iter()
            .any(|word| f32::midpoint(word.start, word.end) >= self.run.until)
    }
}

/// Whether `before` ends inside a sentence.
fn ends_mid_sentence(before: &str) -> bool {
    let line = before.trim_end_matches(|c: char| c.is_whitespace() && c != '\n');
    if line.ends_with('\n') {
        return false;
    }
    let text =
        before.trim_end_matches(|c: char| c.is_whitespace() || "\"'”’»)]}([{¿¡“«‘".contains(c));
    !text.is_empty() && !text.ends_with(['.', '!', '?', '…', ':', '։'])
}

/// Whether `c` belongs to Chinese or Japanese text, which has no spaces.
fn is_unspaced(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}')
}

fn gap_after(before: &str) -> &'static str {
    match before.chars().next_back() {
        Some(last) if !last.is_whitespace() && !"([{¿¡“«‘/#@".contains(last) => " ",
        _ => "",
    }
}

/// Language that writes every noun with a capital, which therefore says nothing about sentences.
const CAPITAL_NOUNS: &str = "de";

/// Lowercases the first letter of a word the recognizer capitalized as the start of a sentence.
fn lower_first_letter(text: &str, language: Language) -> String {
    let keep = || text.to_owned();
    if language.code() == CAPITAL_NOUNS {
        return keep();
    }
    let Some((at, first)) = text.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return keep();
    };
    let rest = &text[at + first.len_utf8()..];
    let second = rest.chars().next();
    let pronoun = language == Language::ENGLISH
        && at == 0
        && first == 'I'
        && second.is_none_or(|c| !c.is_alphabetic());
    // A second capital marks an acronym.
    if !first.is_uppercase() || pronoun || second.is_some_and(char::is_uppercase) {
        return keep();
    }
    format!("{}{}{rest}", &text[..at], first.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language(code: &str) -> Language {
        Language::from_code(code).expect("is listed")
    }

    /// Words of 0.4 seconds each, one after another from `start`. A leading `+` joins a word to the
    /// one before it.
    fn words(text: &str, start: f32) -> Vec<Word> {
        let mut at = start;
        text.split_whitespace()
            .map(|part| {
                let word = Word {
                    text: part.trim_start_matches('+').into(),
                    join: part.starts_with('+'),
                    start: at,
                    end: at + 0.4,
                };
                at += 0.4;
                word
            })
            .collect()
    }

    /// A text field that keeps the pending words when the caret leaves.
    struct Page {
        phrasing: Phrasing,
        language: Language,
        visit: u64,
        text: String,
        pending: String,
        at: f32,
    }

    impl Page {
        fn new(text: &str, language: Language) -> Self {
            Self {
                phrasing: Phrasing::default(),
                language,
                visit: 1,
                text: text.into(),
                pending: String::new(),
                at: 0.0,
            }
        }

        fn write(&mut self) {
            let Some(passage) = self
                .phrasing
                .next(self.visit, Some(&self.text), self.language)
            else {
                return;
            };
            self.text.push_str(&passage.commit);
            self.pending.clone_from(&passage.pending);
            self.phrasing.written(passage);
        }

        fn hear(&mut self, committed: &str, pending: &str) -> &mut Self {
            let committed = words(committed, self.at);
            self.at = committed.last().map_or(self.at, |word| word.end);
            self.phrasing.receive(committed, words(pending, self.at));
            self.write();
            self
        }

        fn leave(&mut self, text: &str) -> String {
            self.visit += 1;
            let left = std::mem::replace(&mut self.text, text.into());
            left + &std::mem::take(&mut self.pending)
        }

        fn shown(&self) -> String {
            format!("{}{}", self.text, self.pending)
        }
    }

    #[test]
    fn final_words_replace_the_pending_ones() {
        let mut page = Page::new("", Language::ENGLISH);
        page.hear("", "The whether");
        assert_eq!(
            (page.text.as_str(), page.pending.as_str()),
            ("", "The whether")
        );
        page.hear("The weather", "is");
        assert_eq!(
            (page.text.as_str(), page.pending.as_str()),
            ("The weather", " is")
        );
        page.hear("is good +.", "");
        assert_eq!(
            (page.text.as_str(), page.pending.as_str()),
            ("The weather is good.", "")
        );
    }

    #[test]
    fn an_unchanged_text_needs_no_write() {
        let mut page = Page::new("", Language::ENGLISH);
        assert_eq!(page.phrasing.next(1, None, Language::ENGLISH), None);
        page.hear("", "Hello");
        assert_eq!(page.phrasing.next(1, None, Language::ENGLISH), None);
        // Taking a pending word back is a change.
        page.hear("", "");
        assert_eq!(page.shown(), "");
    }

    #[test]
    fn a_space_separates_the_first_word_only_where_one_belongs() {
        for (before, after) in [
            ("Done.", "Done. Next"),
            ("Done. ", "Done. Next"),
            ("(", "(Next"),
            ("", "Next"),
            ("One\n", "One\nNext"),
        ] {
            assert_eq!(
                Page::new(before, Language::ENGLISH)
                    .hear("", "Next")
                    .shown(),
                after
            );
        }
    }

    #[test]
    fn chinese_and_japanese_text_gets_no_spaces() {
        let mut page = Page::new("你好。", language("zh-Hans"));
        assert_eq!(page.hear("世界", "再见").shown(), "你好。世界再见");
        assert_eq!(
            page.hear("再见", "Hello world").shown(),
            "你好。世界再见Hello world"
        );
        assert_eq!(
            Page::new("Hi", language("ja")).hear("", "世界").shown(),
            "Hi世界"
        );
    }

    #[test]
    fn the_first_word_fits_the_sentence_it_continues() {
        let mut page = Page::new("mañana voy", language("es"));
        assert_eq!(page.hear("", "Al").shown(), "mañana voy al");
        assert_eq!(
            page.hear("Al mercado.", "Luego").shown(),
            "mañana voy al mercado. Luego"
        );
        for (before, language, said, after) in [
            (
                "and then",
                Language::ENGLISH,
                "I'm sure",
                "and then I'm sure",
            ),
            ("the", Language::ENGLISH, "NASA launch", "the NASA launch"),
            ("poi", language("it"), "I ragazzi", "poi i ragazzi"),
            ("und", language("de"), "Hunde bellen", "und Hunde bellen"),
            ("y", language("es"), "¿Él viene?", "y ¿él viene?"),
        ] {
            assert_eq!(Page::new(before, language).hear(said, "").text, after);
        }
    }

    #[test]
    fn words_that_stayed_in_one_text_do_not_repeat_in_the_next() {
        let mut page = Page::new("", Language::ENGLISH);
        page.hear("One", "two");
        assert_eq!(page.leave("Dear"), "One two");
        // `two` becomes final after the caret left.
        page.hear("Two three", "Four");
        assert_eq!(page.shown(), "Dear three Four");
        assert!(!page.phrasing.has_waiting());
    }

    #[test]
    fn words_said_without_a_text_wait_for_one() {
        let mut phrasing = Phrasing::default();
        phrasing.receive(words("Hello", 0.0), Vec::new());
        phrasing.receive(words("there", 0.4), words("friend", 0.8));
        assert!(phrasing.has_waiting());
        let passage = phrasing
            .next(3, None, Language::ENGLISH)
            .expect("has words");
        assert_eq!(
            (passage.commit.as_str(), passage.pending.as_str()),
            ("Hello there", " friend")
        );
        phrasing.written(passage);
        assert!(!phrasing.has_waiting());
    }

    #[test]
    fn an_app_that_tells_nothing_gets_a_space_after_earlier_words() {
        let mut phrasing = Phrasing::default();
        for (visit, expected) in [(1, "Hello"), (2, " Hello")] {
            #[allow(clippy::cast_precision_loss)]
            phrasing.receive(words("Hello", visit as f32), Vec::new());
            let passage = phrasing
                .next(visit, None, Language::ENGLISH)
                .expect("has words");
            assert_eq!(passage.commit, expected);
            phrasing.written(passage);
        }
    }

    #[test]
    fn a_sentence_is_open_until_its_end() {
        for before in ["I went", "He said, "] {
            assert!(ends_mid_sentence(before), "{before}");
        }
        for before in ["", "  ", "Done.", "Really?\" ", "One\n", "One\n  ", "List:"] {
            assert!(!ends_mid_sentence(before), "{before}");
        }
    }
}
