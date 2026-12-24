//! Rich text as token ids, and back as canonical runs.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::AbstainReason;
use super::canonical::{canonical_json, canonical_object};
use super::diff::Sequence;
use super::segments::segments;

/// One mergeable unit of rich text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Token {
    /// A segment of text under one format, by its index in [`TokenTable::formats`].
    Text { format: usize, text: String },
    /// A mention, an equation, or any run that cannot be cut, as canonical JSON.
    Atom(String),
}

/// Assigns one id to each distinct token, so equal content has equal ids on all sides of a merge.
#[derive(Default)]
pub(super) struct TokenTable {
    ids: HashMap<Token, u32>,
    tokens: Vec<Token>,
    format_ids: HashMap<String, usize>,
    /// Text runs without their content: annotations, link, and any other field.
    formats: Vec<Map<String, Value>>,
}

/// A run of text under one format, with adjacent equal formats already joined.
struct FormattedText {
    format: usize,
    text: String,
}

impl TokenTable {
    /// Splits validated rich text items into token ids.
    ///
    /// Adjacent text runs with the same format count as one, and empty text runs disappear.
    /// Segments are found across format changes, so a word stays one word for the purpose of
    /// splitting and is then cut where its format changes. The pieces of one segment are one unit
    /// of the sequence.
    pub(super) fn tokenize(&mut self, items: &[Value]) -> Result<Sequence, AbstainReason> {
        let mut sequence = Sequence::default();
        let mut pending: Vec<FormattedText> = Vec::new();
        for item in items {
            match splittable_text(item) {
                Some((_, "")) => {}
                Some((object, content)) => {
                    let format = self.format_id(object)?;
                    match pending.last_mut() {
                        Some(last) if last.format == format => last.text.push_str(content),
                        _ => pending.push(FormattedText {
                            format,
                            text: content.to_string(),
                        }),
                    }
                }
                None => {
                    self.flush(&mut pending, &mut sequence)?;
                    let atom = self.intern(Token::Atom(canonical_json(item)?))?;
                    sequence.ids.push(atom);
                    sequence.continues.push(false);
                }
            }
        }
        self.flush(&mut pending, &mut sequence)?;
        Ok(sequence)
    }

    /// Encodes token ids as a canonical JSON array of runs, joining text under one format.
    pub(super) fn render(&self, ids: &[u32]) -> Result<String, AbstainReason> {
        let mut runs: Vec<String> = Vec::new();
        let mut pending: Option<FormattedText> = None;
        for id in ids {
            let token = usize::try_from(*id)
                .ok()
                .and_then(|index| self.tokens.get(index))
                .ok_or(AbstainReason::Malformed)?;
            match token {
                Token::Text { format, text } => match &mut pending {
                    Some(run) if run.format == *format => run.text.push_str(text),
                    _ => {
                        if let Some(run) = pending.take() {
                            runs.push(self.encode_run(run)?);
                        }
                        pending = Some(FormattedText {
                            format: *format,
                            text: text.clone(),
                        });
                    }
                },
                Token::Atom(encoded) => {
                    if let Some(run) = pending.take() {
                        runs.push(self.encode_run(run)?);
                    }
                    runs.push(encoded.clone());
                }
            }
        }
        if let Some(run) = pending {
            runs.push(self.encode_run(run)?);
        }
        Ok(format!("[{}]", runs.join(",")))
    }

    fn encode_run(&self, run: FormattedText) -> Result<String, AbstainReason> {
        let mut object = self.formats[run.format].clone();
        if let Some(Value::Object(text)) = object.get_mut("text") {
            text.insert("content".to_string(), Value::String(run.text.clone()));
        }
        object.insert("plain_text".to_string(), Value::String(run.text));
        canonical_object(&object)
    }

    /// Cuts the collected text into tokens and empties it.
    fn flush(
        &mut self,
        pending: &mut Vec<FormattedText>,
        sequence: &mut Sequence,
    ) -> Result<(), AbstainReason> {
        let text: String = pending.iter().map(|run| run.text.as_str()).collect();
        let mut runs = pending.drain(..);
        let mut run = runs.next().map(|run| (run.format, run.text.len()));
        for segment in segments(&text) {
            let mut start = segment.start;
            while let Some((format, run_end)) = run {
                let end = segment.end.min(run_end);
                if start < end {
                    let piece = self.intern(Token::Text {
                        format,
                        text: text[start..end].to_string(),
                    })?;
                    sequence.ids.push(piece);
                    sequence.continues.push(start > segment.start);
                }
                start = end;
                if run_end >= segment.end {
                    break;
                }
                run = runs
                    .next()
                    .map(|run| (run.format, run_end + run.text.len()));
            }
        }
        Ok(())
    }

    fn intern(&mut self, token: Token) -> Result<u32, AbstainReason> {
        if let Some(id) = self.ids.get(&token) {
            return Ok(*id);
        }
        let id = u32::try_from(self.tokens.len()).map_err(|_| AbstainReason::TooManyTokens)?;
        self.tokens.push(token.clone());
        self.ids.insert(token, id);
        Ok(id)
    }

    fn format_id(&mut self, run: &Map<String, Value>) -> Result<usize, AbstainReason> {
        let mut format: Map<String, Value> = run
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "text" | "plain_text"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let mut text: Map<String, Value> = run
            .get("text")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(key, _)| *key != "content")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        // An absent link and a null link are the same content.
        text.entry("link").or_insert(Value::Null);
        format.entry("href").or_insert(Value::Null);
        format.insert("text".to_string(), Value::Object(text));
        let key = canonical_object(&format)?;
        if let Some(id) = self.format_ids.get(&key) {
            return Ok(*id);
        }
        let id = self.formats.len();
        self.formats.push(format);
        self.format_ids.insert(key, id);
        Ok(id)
    }
}

/// The content of a text run that can be cut. A run whose `plain_text` differs from its content
/// cannot, because no cut of one would say where to cut the other.
fn splittable_text(item: &Value) -> Option<(&Map<String, Value>, &str)> {
    let object = item.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    let content = object.get("text")?.get("content")?.as_str()?;
    (object.get("plain_text").and_then(Value::as_str) == Some(content)).then_some((object, content))
}
