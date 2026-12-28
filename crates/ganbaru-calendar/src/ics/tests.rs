//! Tests that read whole files, from text to import rows.

mod export;
mod fields;
pub(super) mod import;
mod people;
mod preservation;
mod reading;
mod recurrence;
mod round_trip;
mod times;

use serde_json::Value;

use crate::import::CalendarImportEvent;

use super::import_file::{FileRows, IcsFileImport, IcsSourceKind, read_file};
use super::import_payload::ImportIds;

/// What the reader made of a file.
struct Read {
    rows: Option<FileRows>,
    warnings: Vec<String>,
}

impl Read {
    fn events(&self) -> &[CalendarImportEvent] {
        self.rows.as_ref().map_or(&[], |rows| &rows.events)
    }

    /// The only event of the file.
    fn event(&self) -> &CalendarImportEvent {
        let [event] = self.events() else {
            panic!("expected one event, warnings: {:?}", self.warnings);
        };
        event
    }

    fn has_warning(&self, part: &str) -> bool {
        self.warnings.iter().any(|warning| warning.contains(part))
    }
}

/// Wraps parts in a `VCALENDAR`.
fn calendar(parts: &[&str]) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR",
        "PRODID:-//Ganbaru//Test//EN",
        "VERSION:2.0",
    ];
    lines.extend(parts);
    lines.push("END:VCALENDAR");
    lines.join("\r\n")
}

fn vevent(lines: &[&str]) -> String {
    format!("BEGIN:VEVENT\r\n{}\r\nEND:VEVENT", lines.join("\r\n"))
}

/// A one hour UTC event with more lines.
fn meeting(uid: &str, lines: &[&str]) -> String {
    let uid = format!("UID:{uid}");
    let mut all = vec![
        uid.as_str(),
        "DTSTAMP:20260101T000000Z",
        "DTSTART:20260601T140000Z",
        "DTEND:20260601T150000Z",
    ];
    all.extend(lines);
    vevent(&all)
}

fn read_in(device_zone: &str, text: &str) -> Read {
    let file = IcsFileImport {
        file_name: "test.ics".to_string(),
        contents: text.to_string(),
        source_kind: IcsSourceKind::File,
        device_zone: device_zone.to_string(),
    };
    let (rows, warnings) =
        read_file(&file, &mut ImportIds::new("seed".to_string())).expect("read file");
    Read {
        rows,
        warnings: warnings.iter().map(ToString::to_string).collect(),
    }
}

fn read(text: &str) -> Read {
    read_in("UTC", text)
}

/// Reads a file that holds one event with these lines.
fn read_event(lines: &[&str]) -> Read {
    read(&calendar(&[&vevent(lines)]))
}

fn json(text: Option<&String>) -> Value {
    text.map_or(Value::Null, |text| {
        serde_json::from_str(text).expect("stored JSON")
    })
}
