use serde_json::{Value, json};

use crate::notes_people::{
    MAX_NOTES_PEOPLE_ENTRIES, NotesPersonEntry, imported_notes_people, notes_people_entries,
};

const PERSON: &str = "person:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const AGENT: &str = "agent:0123456789abcdef0123456789abcdef";

#[test]
fn people_values_hold_references_outside_names_and_imported_entries() {
    let value = json!([
        { "id": PERSON },
        { "id": AGENT },
        { "name": "Ada" },
        { "object": "user", "id": "u1", "name": "Grace Hopper" },
    ]);
    assert_eq!(
        notes_people_entries(&value).unwrap(),
        vec![
            NotesPersonEntry::Member(PERSON),
            NotesPersonEntry::Agent(AGENT),
            NotesPersonEntry::Outside("Ada"),
            NotesPersonEntry::Imported {
                id: "u1",
                name: Some("Grace Hopper")
            },
        ]
    );
    assert_eq!(notes_people_entries(&json!([])).unwrap(), vec![]);
}

#[test]
fn people_references_never_carry_a_copied_name() {
    for value in [
        json!([{ "id": PERSON, "name": "Bob" }]),
        json!([{ "id": AGENT, "name": "Helper" }]),
    ] {
        assert!(notes_people_entries(&value).is_err(), "{value}");
    }
}

#[test]
fn people_values_refuse_malformed_entries() {
    for value in [
        json!({}),
        json!(["person"]),
        json!([{}]),
        json!([{ "id": 7 }]),
        json!([{ "id": "" }]),
        json!([{ "name": "" }]),
        json!([{ "name": " Ada" }]),
        json!([{ "name": "Ada\nLovelace" }]),
        json!([{ "name": "a".repeat(201) }]),
        json!([{ "name": "Ada", "email": "ada@example.com" }]),
        json!([{ "id": "u1", "name": 3 }]),
    ] {
        assert!(notes_people_entries(&value).is_err(), "{value}");
    }
}

#[test]
fn people_values_refuse_repeats_and_too_many_entries() {
    assert!(notes_people_entries(&json!([{ "id": PERSON }, { "id": PERSON }])).is_err());
    assert!(notes_people_entries(&json!([{ "name": "Ada" }, { "name": "Ada" }])).is_err());
    assert!(notes_people_entries(&json!([{ "id": "Ada" }, { "name": "Ada" }])).is_ok());
    let names = |count: usize| {
        Value::Array(
            (0..count)
                .map(|index| json!({ "name": format!("P{index}") }))
                .collect(),
        )
    };
    assert!(notes_people_entries(&names(MAX_NOTES_PEOPLE_ENTRIES)).is_ok());
    assert!(notes_people_entries(&names(MAX_NOTES_PEOPLE_ENTRIES + 1)).is_err());
}

#[test]
fn imported_people_keep_valid_entries_and_drop_the_rest() {
    let raw = json!([
        { "object": "user", "id": "u1", "name": "Ada Lovelace" },
        { "object": "user", "id": "u1", "name": "Ada again" },
        { "id": PERSON, "name": "Copied" },
        "not an entry",
        { "name": "Outside" },
    ]);
    assert_eq!(
        imported_notes_people(&raw),
        json!([
            { "object": "user", "id": "u1", "name": "Ada Lovelace" },
            { "id": PERSON },
            { "name": "Outside" },
        ])
    );
    let many = Value::Array(
        (0..150)
            .map(|index| json!({ "id": format!("u{index}") }))
            .collect(),
    );
    let kept = imported_notes_people(&many);
    assert_eq!(kept.as_array().unwrap().len(), MAX_NOTES_PEOPLE_ENTRIES);
    assert!(notes_people_entries(&kept).is_ok());
    assert_eq!(imported_notes_people(&json!(null)), json!([]));
}
