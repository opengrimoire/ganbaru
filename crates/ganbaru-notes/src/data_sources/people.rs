//! People property values: member and agent references by id, outside names, and imported
//! entries, as [`ganbaru_sync_contracts::notes_people`] defines them.
//!
//! A value stores ids, never a copied person or agent name, so the name shown, sorted, filtered,
//! grouped, and exported always comes from the current card of the person or agent. Callers
//! that know names pass them in as [`PeopleNames`].

use std::collections::HashMap;

use ganbaru_sync_contracts::notes_people::{NotesPersonEntry, notes_people_entries};
use serde_json::Value;

/// The People value `value` after checking every entry rule.
pub fn people_payload(value: &Value) -> Result<Value, String> {
    notes_people_entries(value)
        .map(|_| value.clone())
        .map_err(|error| format!("row people property: {error}"))
}

/// The ids of the people and agents the People value `value` references, in order. An invalid
/// value references no one.
pub fn referenced_ids(value: &Value) -> Vec<String> {
    notes_people_entries(value)
        .map(|entries| {
            entries
                .into_iter()
                .filter_map(|entry| match entry {
                    NotesPersonEntry::Member(id) | NotesPersonEntry::Agent(id) => {
                        Some(id.to_string())
                    }
                    NotesPersonEntry::Outside(_) | NotesPersonEntry::Imported { .. } => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Names this device knows people and agents by, keyed by person or agent id. A reference with
/// no known name shows its id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeopleNames(HashMap<String, String>);

impl PeopleNames {
    /// Names keyed by person or agent id.
    pub fn new(names: HashMap<String, String>) -> Self {
        Self(names)
    }

    /// The `(id, name)` pairs, for queries that resolve names in SQL.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(id, name)| (id.as_str(), name.as_str()))
    }

    /// The SQL expression the name of the entry `entry_sql` shows under: its stored name, else
    /// the known name of its id, else its id. The known names are an inline JSON literal, so the
    /// expression needs no bound parameter and no table.
    pub(crate) fn entry_text_sql(&self, entry_sql: &str) -> String {
        let names = serde_json::to_string(&self.0)
            .unwrap_or_else(|_| "{}".to_string())
            .replace('\'', "''");
        format!(
            "COALESCE(NULLIF(json_extract({entry_sql}, '$.name'), ''), \
             (SELECT known.value FROM json_each('{names}') AS known \
              WHERE known.key = json_extract({entry_sql}, '$.id')), \
             json_extract({entry_sql}, '$.id'), '')"
        )
    }

    /// The text one entry shows: the known name of a reference, the typed or imported name, or
    /// the id when no name is known.
    pub fn entry_text(&self, entry: &Value) -> String {
        let id = entry.get("id").and_then(Value::as_str);
        let stored = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty());
        stored
            .or_else(|| id.and_then(|id| self.0.get(id).map(String::as_str)))
            .or(id)
            .unwrap_or_default()
            .to_string()
    }
}

/// Writes the known name onto each reference of the People values in `rows`, so in-memory
/// filters, sorts, and exports read the current name. The rows are copies for one read and are
/// never written back.
pub(crate) fn hydrate_row_names(
    rows: &mut [crate::models::NotePageRow],
    schema: &[crate::data_sources::layouts::table::TableProperty],
    names: &PeopleNames,
) -> Result<(), String> {
    let people = schema
        .iter()
        .filter(|property| property.property_type == "people")
        .collect::<Vec<_>>();
    if people.is_empty() || names.0.is_empty() {
        return Ok(());
    }
    for row in rows {
        let mut properties: Value = serde_json::from_str(&row.properties)
            .map_err(|error| format!("parse row page properties: {error}"))?;
        for property in &people {
            let Some(items) = properties
                .get_mut(&property.key)
                .and_then(|value| value.get_mut("people"))
                .and_then(Value::as_array_mut)
            else {
                continue;
            };
            for item in items {
                let Some(object) = item.as_object_mut() else {
                    continue;
                };
                if object.contains_key("name") {
                    continue;
                }
                let known = object
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|id| names.0.get(id))
                    .cloned();
                if let Some(name) = known {
                    object.insert("name".to_string(), Value::String(name));
                }
            }
        }
        row.properties = properties.to_string();
    }
    Ok(())
}
