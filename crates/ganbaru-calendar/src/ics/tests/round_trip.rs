//! Files that are imported, exported, and imported again.

use serde_json::Value;

use super::import::pool;
use crate::ics::export::calendar_text;
use crate::ics::{IcsFileImport, IcsSourceKind, export_ics, import_ics};
use crate::test_support::block_on;

macro_rules! fixture {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../apps/client/test-fixtures/ics/",
                $name
            )),
        )
    };
}

const CORE: (&str, &str) = fixture!("rfc5545/core-events.ics");
const RECURRENCE: (&str, &str) = fixture!("rfc5545/recurrence-timezones.ics");
const SCHEDULING: (&str, &str) = fixture!("rfc5545/scheduling.ics");
const COMPONENTS: (&str, &str) = fixture!("rfc5545/components.ics");
const EXTENSIONS: (&str, &str) = fixture!("rfc5545/attachments-extensions.ics");
const GOOGLE: (&str, &str) = fixture!("google-calendar-sample.ics");
const OUTLOOK: (&str, &str) = fixture!("outlook-sample.ics");
const EDGE_CASES: (&str, &str) = fixture!("edge-cases.ics");

struct Stored {
    /// Event rows by UID without the values that are new in each import.
    events: Vec<Value>,
    /// The unfolded export.
    text: String,
    warnings: Vec<Value>,
}

/// Imports a file into an empty vault and exports it again.
async fn store(contents: &str, device_zone: &str) -> Stored {
    let pool = pool().await;
    let file = IcsFileImport {
        file_name: "fixture.ics".to_string(),
        contents: contents.to_string(),
        source_kind: IcsSourceKind::File,
        device_zone: device_zone.to_string(),
    };
    let imported = serde_json::to_value(import_ics(&pool, file).await.unwrap()).unwrap();
    let id = imported["calendar"]["id"].as_str().unwrap().to_string();
    let mut warnings = imported["fileWarnings"].as_array().unwrap().clone();
    warnings.extend(
        imported["summary"]["warnings"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    let snapshot = crate::reads::load_export_snapshot(&pool, id.clone())
        .await
        .unwrap();
    let mut snapshot = serde_json::to_value(snapshot).unwrap();
    let mut events = snapshot["events"].as_array_mut().unwrap().split_off(0);
    events.iter_mut().for_each(without_identity);
    events.sort_by_key(|rows| rows["event"]["source_uid"].to_string());
    let export = export_ics(&pool, id, device_zone).await.unwrap();
    assert!(export.text.split("\r\n").all(|line| line.len() <= 75));
    Stored {
        events,
        text: export.text.replace("\r\n ", ""),
        warnings,
    }
}

/// Removes row ids, import times, and links, and the zone of a single event, which is exported in UTC.
fn without_identity(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|name, _| {
                !matches!(
                    name.as_str(),
                    "id" | "event_id" | "parent_event_id" | "calendar_id" | "created_at"
                ) && !name.starts_with("icalendar_")
            });
            if fields.get("rrule").is_some_and(Value::is_null) && fields["all_day"] == 0 {
                fields.remove("timezone");
            }
            fields.values_mut().for_each(without_identity);
        }
        Value::Array(items) => items.iter_mut().for_each(without_identity),
        _ => {}
    }
}

/// Lines in one order, with their parts in one order: edited parameters are written first.
fn sorted_lines(text: &str) -> Vec<Vec<&str>> {
    let mut lines: Vec<Vec<&str>> = text
        .split("\r\n")
        .filter(|line| !line.starts_with("DTSTAMP:"))
        .map(|line| {
            let mut parts: Vec<&str> = line.split([';', ':']).collect();
            parts.sort_unstable();
            parts
        })
        .collect();
    lines.sort_unstable();
    lines
}

fn exported(fixture: (&str, &str)) -> String {
    block_on(async { store(fixture.1, "UTC").await.text })
}

#[track_caller]
fn assert_parts(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "missing {part} in\n{text}");
    }
}

#[test]
fn every_fixture_reads_the_same_after_an_export() {
    block_on(async {
        for (name, contents) in [
            CORE, RECURRENCE, SCHEDULING, COMPONENTS, EXTENSIONS, GOOGLE, OUTLOOK, EDGE_CASES,
        ] {
            for device_zone in ["UTC", "America/New_York", "Asia/Kolkata"] {
                let first = store(contents, device_zone).await;
                assert!(!first.events.is_empty(), "{name}");
                assert!(first.text.starts_with(
                    "BEGIN:VCALENDAR\r\nPRODID:-//Ganbaru//Calendar//EN\r\nVERSION:2.0\r\n"
                ));
                assert!(first.text.ends_with("END:VCALENDAR\r\n"));
                let second = store(&first.text, device_zone).await;
                assert_eq!(second.events, first.events, "{name} in {device_zone}");
                assert_eq!(
                    sorted_lines(&second.text),
                    sorted_lines(&first.text),
                    "{name} in {device_zone}"
                );
                if name == EDGE_CASES.0 {
                    assert!(!first.warnings.is_empty());
                }
            }
        }
    });
}

#[test]
fn scheduling_metadata_survives() {
    assert_parts(
        &exported(SCHEDULING),
        &[
            "METHOD:REQUEST",
            "REQUEST-STATUS:2.0;Success",
            "SENT-BY=\"mailto:assistant@example.com\"",
            "DIR=\"https://example.com/alice\"",
            "DELEGATED-FROM=\"mailto:manager@example.com\"",
            "DELEGATED-TO=\"mailto:delegate@example.com\"",
            "MEMBER=\"mailto:team@example.com\"",
            "PARTSTAT=ACCEPTED",
            "PARTSTAT=TENTATIVE",
        ],
    );
}

#[test]
fn ranges_zones_and_recurrence_exceptions_survive() {
    assert_parts(
        &exported(RECURRENCE),
        &[
            "BEGIN:VTIMEZONE",
            "TZID:America/New_York",
            "RANGE=THISANDFUTURE",
            "EXDATE;TZID=America/New_York:20260309T090000",
            "RDATE:20260320T130000Z",
        ],
    );
}

#[test]
fn components_other_than_events_survive() {
    assert_parts(
        &exported(COMPONENTS),
        &[
            "BEGIN:VTODO",
            "PERCENT-COMPLETE:40",
            "BEGIN:VJOURNAL",
            "BEGIN:VFREEBUSY",
            "FREEBUSY;FBTYPE=BUSY:20260601T100000Z/20260601T110000Z,20260601T140000Z/PT30M",
        ],
    );
}

#[test]
fn unsupported_properties_survive() {
    assert_parts(
        &exported(EXTENSIONS),
        &[
            "ATTACH;FMTTYPE=application/pdf:https://example.com/brief.pdf",
            "ATTACH;ENCODING=BASE64;FMTTYPE=text/plain;VALUE=BINARY:SGVsbG8=",
            "IMAGE;FMTTYPE=image/png;VALUE=URI:https://example.com/image.png",
            "CONFERENCE;FEATURE=\"AUDIO,VIDEO\";LABEL=Call;VALUE=URI:https://meet.example.com/fixture",
            "X-COMPONENT-FIELD;X-PARAM=alpha:beta",
        ],
    );
}

/// An event without its preserved source is written from the calendar rows only.
#[test]
fn an_event_without_a_source_reads_the_same_after_an_export() {
    block_on(async {
        for (name, contents) in [GOOGLE, OUTLOOK, EDGE_CASES] {
            let pool = pool().await;
            let file = IcsFileImport {
                file_name: "fixture.ics".to_string(),
                contents: contents.to_string(),
                source_kind: IcsSourceKind::File,
                device_zone: "UTC".to_string(),
            };
            let imported = serde_json::to_value(import_ics(&pool, file).await.unwrap()).unwrap();
            let id = imported["calendar"]["id"].as_str().unwrap().to_string();
            let mut snapshot = crate::reads::load_export_snapshot(&pool, id).await.unwrap();
            for rows in &mut snapshot.events {
                rows.event.as_mut().unwrap().icalendar_raw_jcal = None;
                for row in &mut rows.overrides {
                    row.icalendar_raw_jcal = None;
                }
            }
            let utc = ganbaru_civil_time::zone("UTC").unwrap();
            let export = calendar_text(&snapshot, &utc, 1_767_323_045_000).unwrap();
            let first = store(contents, "UTC").await;
            let second = store(&export, "UTC").await;
            assert_eq!(second.events, first.events, "{name}");
        }
    });
}
