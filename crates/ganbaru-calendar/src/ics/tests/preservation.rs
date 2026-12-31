//! Source components kept for export.

use super::*;
use crate::import::{CalendarImportPreservedComponent, CalendarImportPreservedObject};

fn object(read: &Read) -> &CalendarImportPreservedObject {
    &read.rows.as_ref().expect("rows").preservation.objects[0]
}

fn warnings(component: &CalendarImportPreservedComponent) -> Value {
    json(Some(&component.projection_warnings))
}

#[test]
fn a_file_without_events_keeps_its_components() {
    let read = read(&calendar(&[
        "BEGIN:VTODO\r\nUID:task@example.com\r\nSUMMARY:Task\r\nX-CUSTOM-TODO:kept\r\nEND:VTODO",
        "BEGIN:VJOURNAL\r\nUID:journal@example.com\r\nDTSTART;VALUE=DATE:20260601\r\nEND:VJOURNAL",
        "BEGIN:VFREEBUSY\r\nUID:freebusy@example.com\r\nFREEBUSY:20260601T120000Z/20260601T130000Z\r\nEND:VFREEBUSY",
    ]));
    assert!(read.events().is_empty());
    let components = &object(&read).components;
    let types: Vec<&str> = components
        .iter()
        .map(|component| &*component.component_type)
        .collect();
    assert_eq!(types, ["vtodo", "vjournal", "vfreebusy"]);
    assert_eq!(components[0].uid.as_deref(), Some("task@example.com"));
    assert_eq!(components[0].preservation_status, "unsupported");
    assert!(components[0].raw_jcal.contains("x-custom-todo"));
}

#[test]
fn an_object_keeps_its_calendar_properties_and_source() {
    let read = read(&calendar(&["CALSCALE:GREGORIAN", "METHOD:PUBLISH"]));
    let preservation = &read.rows.as_ref().unwrap().preservation;
    assert_eq!(preservation.source_name, "test.ics");
    assert_eq!(preservation.source_kind, "import-file");
    let object = object(&read);
    assert_eq!(object.prodid.as_deref(), Some("-//Ganbaru//Test//EN"));
    assert_eq!(object.version.as_deref(), Some("2.0"));
    assert_eq!(object.method.as_deref(), Some("PUBLISH"));
    assert_eq!(object.calendar_scale.as_deref(), Some("GREGORIAN"));
}

#[test]
fn nested_components_are_stored_once_under_their_parent() {
    let read = read(&calendar(&[
        "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:DAYLIGHT\r\nDTSTART:19700308T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE",
        &meeting(
            "nested@example.com",
            &["BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM"],
        ),
    ]));
    let object = object(&read);
    let [zone, event] = object.components.as_slice() else {
        panic!("expected two components");
    };
    assert_eq!(zone.components[0].component_type, "daylight");
    assert_eq!(event.components[0].component_type, "valarm");
    assert!(event.components[0].raw_jcal.contains("-PT10M"));
    assert!(event.raw_jcal.contains("nested@example.com"));
    for raw in [&object.raw_jcal, &zone.raw_jcal, &event.raw_jcal] {
        assert_eq!(json(Some(raw))[2], serde_json::json!([]));
    }
}

#[test]
fn parts_without_a_projection_are_named() {
    let read = read(&calendar(&[&meeting(
        "diag@example.com",
        &[
            "SUMMARY;LANGUAGE=en:Diagnostics",
            "CONTACT:desk@example.com",
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nREPEAT:2\r\nDURATION:PT5M\r\nEND:VALARM",
        ],
    )]));
    let event = &object(&read).components[0];
    assert_eq!(
        warnings(event),
        serde_json::json!([
            "VEVENT property SUMMARY parameter LANGUAGE is preserved but not projected.",
            "VEVENT property CONTACT is preserved but not projected.",
        ])
    );
    assert_eq!(
        warnings(&event.components[0]),
        serde_json::json!([
            "VALARM property REPEAT is preserved but not projected.",
            "VALARM property DURATION is preserved but not projected.",
        ])
    );
}
