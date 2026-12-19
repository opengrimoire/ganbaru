//! Entries of a Notes People property value.
//!
//! A People value is a JSON array. Each entry is one of:
//!
//! - A member reference, `{"id": "person:..."}`: a person by contact id, with no name, so the
//!   name always comes from the person's current card.
//! - An agent reference, `{"id": "agent:..."}` or `{"id": "agent-of:..."}`: a Chat agent by
//!   participant id, with no name.
//! - An outside name, `{"name": "..."}`: someone who is not a person of the vault.
//! - An imported entry: an object whose `id` is neither a person nor an agent id, such as a
//!   Notion user, kept as imported so it keeps displaying under its imported name.
//!
//! The Notes writes and sync admission both read these rules, so a value one replica seals is a
//! value every replica accepts.

use std::collections::HashSet;

use serde_json::Value;

use crate::chat_agents::{is_agent_participant_key, is_person_participant_key};

/// Most entries one People value holds.
pub const MAX_NOTES_PEOPLE_ENTRIES: usize = 100;
/// Most characters of an outside name, and of an imported entry's id or name.
pub const MAX_NOTES_PERSON_NAME_CHARS: usize = 200;

/// One entry of a People value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesPersonEntry<'a> {
    /// A person, by contact id.
    Member(&'a str),
    /// A Chat agent, by participant id.
    Agent(&'a str),
    /// Someone outside the vault, by the name typed for them.
    Outside(&'a str),
    /// An imported person, by the imported id and the imported name when it has one.
    Imported {
        /// The id the import carried.
        id: &'a str,
        /// The name the import carried.
        name: Option<&'a str>,
    },
}

impl<'a> NotesPersonEntry<'a> {
    /// The key two entries repeat each other under: the id, or the name of an outside entry.
    fn repeat_key(&self) -> (bool, &'a str) {
        match self {
            Self::Member(id) | Self::Agent(id) | Self::Imported { id, .. } => (true, id),
            Self::Outside(name) => (false, name),
        }
    }
}

/// Reads one entry of a People value, or names the rule it breaks.
pub fn notes_person_entry(value: &Value) -> Result<NotesPersonEntry<'_>, &'static str> {
    let object = value
        .as_object()
        .ok_or("a People entry must be an object")?;
    match object.get("id") {
        Some(id) => {
            let id = id.as_str().ok_or("a People entry id must be text")?;
            if is_person_participant_key(id) || is_agent_participant_key(id) {
                if object.len() != 1 {
                    return Err("a People member or agent entry holds only its id");
                }
                return Ok(if is_person_participant_key(id) {
                    NotesPersonEntry::Member(id)
                } else {
                    NotesPersonEntry::Agent(id)
                });
            }
            if !is_bounded_text(id) {
                return Err("an imported People entry id must be short text");
            }
            let name = match object.get("name") {
                None | Some(Value::Null) => None,
                Some(Value::String(name))
                    if name.chars().count() <= MAX_NOTES_PERSON_NAME_CHARS =>
                {
                    Some(name.as_str())
                }
                Some(_) => return Err("an imported People entry name must be short text"),
            };
            Ok(NotesPersonEntry::Imported { id, name })
        }
        None => {
            let name = object
                .get("name")
                .and_then(Value::as_str)
                .ok_or("a People entry needs an id or a name")?;
            if object.len() != 1 {
                return Err("a People outside name entry holds only its name");
            }
            if name.trim() != name || !is_bounded_text(name) {
                return Err("a People outside name must be trimmed, short text");
            }
            Ok(NotesPersonEntry::Outside(name))
        }
    }
}

/// Reads every entry of the People value `value`, or names the rule it breaks: an array of at
/// most [`MAX_NOTES_PEOPLE_ENTRIES`] valid entries with no id or outside name twice.
pub fn notes_people_entries(value: &Value) -> Result<Vec<NotesPersonEntry<'_>>, &'static str> {
    let items = value.as_array().ok_or("a People value must be an array")?;
    if items.len() > MAX_NOTES_PEOPLE_ENTRIES {
        return Err("a People value holds at most 100 entries");
    }
    let mut seen = HashSet::with_capacity(items.len());
    items
        .iter()
        .map(|item| {
            let entry = notes_person_entry(item)?;
            if !seen.insert(entry.repeat_key()) {
                return Err("a People value names an entry twice");
            }
            Ok(entry)
        })
        .collect()
}

/// Whether `text` is non-empty, at most [`MAX_NOTES_PERSON_NAME_CHARS`] characters, and free
/// of control characters.
fn is_bounded_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= MAX_NOTES_PERSON_NAME_CHARS
        && !text.chars().any(char::is_control)
}

/// The People value an import carries in `raw`, made valid: entries that are not objects, that
/// break an entry rule, or that repeat an earlier entry are dropped, and the rest are cut to
/// [`MAX_NOTES_PEOPLE_ENTRIES`]. An imported reference that also carries a name keeps only its
/// id.
pub fn imported_notes_people(raw: &Value) -> Value {
    let Some(items) = raw.as_array() else {
        return Value::Array(Vec::new());
    };
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for item in items {
        if kept.len() == MAX_NOTES_PEOPLE_ENTRIES {
            break;
        }
        let item = match item.get("id").and_then(Value::as_str) {
            Some(id) if is_person_participant_key(id) || is_agent_participant_key(id) => {
                serde_json::json!({ "id": id })
            }
            _ => item.clone(),
        };
        let Ok(entry) = notes_person_entry(&item) else {
            continue;
        };
        let (is_id, key) = entry.repeat_key();
        if seen.insert((is_id, key.to_string())) {
            kept.push(item);
        }
    }
    Value::Array(kept)
}
