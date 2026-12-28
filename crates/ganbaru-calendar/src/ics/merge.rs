//! Edited values written back into the preserved source component of an event.

use std::collections::VecDeque;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;

use super::component::{Component, Property};

/// Properties of an event that Calendar owns. All others of a preserved event stay as they were.
const EVENT_PROPERTIES: [&str; 25] = [
    "uid",
    "dtstamp",
    "dtstart",
    "dtend",
    "duration",
    "recurrence-id",
    "summary",
    "description",
    "location",
    "url",
    "rrule",
    "exdate",
    "rdate",
    "status",
    "transp",
    "class",
    "priority",
    "sequence",
    "categories",
    "geo",
    "organizer",
    "attendee",
    "x-google-guest-can-modify",
    "x-google-guest-can-invite-others",
    "x-google-guest-can-see-other-guests",
];
const ALARM_PROPERTIES: [&str; 3] = ["action", "trigger", "description"];

/// Parameters that Calendar owns, which are dropped when the new property has none.
fn owned_params(property: &str) -> &'static [&'static str] {
    match property {
        "attendee" => &["cn", "role", "partstat", "rsvp"],
        "organizer" => &["cn"],
        "dtstart" | "dtend" | "exdate" | "rdate" | "recurrence-id" => &["tzid"],
        _ => &[],
    }
}

/// Merges a generated event into its preserved source, which keeps its order and unknown parts.
pub(super) fn merge_event(mut preserved: Component, mut generated: Component) -> Component {
    if preserved.first("duration").is_some() && preserved.first("dtend").is_none() {
        end_as_duration(&mut generated);
    }
    let extended: Vec<String> = generated
        .properties
        .iter()
        .filter(|property| property.name.starts_with("x-"))
        .map(|property| property.name.clone())
        .collect();
    merge_properties(&mut preserved, generated.properties, |name| {
        EVENT_PROPERTIES.contains(&name) || extended.iter().any(|item| item == name)
    });

    let mut alarms = VecDeque::from(generated.components);
    let mut components = Vec::new();
    for mut child in preserved.components {
        if child.name != "valarm" {
            components.push(child);
        } else if let Some(alarm) = alarms.pop_front() {
            merge_properties(&mut child, alarm.properties, |name| {
                ALARM_PROPERTIES.contains(&name)
            });
            components.push(child);
        }
    }
    components.extend(alarms);
    preserved.components = components;
    preserved
}

/// Replaces the owned properties of `preserved` in place, one by one, and appends the rest.
fn merge_properties(
    preserved: &mut Component,
    generated: Vec<Property>,
    is_owned: impl Fn(&str) -> bool,
) {
    let mut generated: Vec<Option<Property>> = generated.into_iter().map(Some).collect();
    let mut merged = Vec::with_capacity(preserved.properties.len().max(generated.len()));
    for property in std::mem::take(&mut preserved.properties) {
        if !is_owned(&property.name) {
            merged.push(property);
            continue;
        }
        let replacement = generated
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|item| item.name == property.name))
            .and_then(Option::take);
        if let Some(replacement) = replacement {
            merged.push(with_source_params(property.params, replacement));
        }
    }
    merged.extend(generated.into_iter().flatten());
    preserved.properties = merged;
}

fn with_source_params(source: Vec<(String, Value)>, mut property: Property) -> Property {
    let owned = owned_params(&property.name);
    let mut params: Vec<(String, Value)> = source
        .into_iter()
        .filter(|(name, _)| !owned.contains(&name.as_str()) || property.param(name).is_some())
        .collect();
    for (name, value) in std::mem::take(&mut property.params) {
        match params.iter_mut().find(|(key, _)| *key == name) {
            Some(slot) => slot.1 = value,
            None => params.push((name, value)),
        }
    }
    property.params = params;
    property
}

/// Reports whether the source start is a date-time without a zone.
pub(super) fn is_floating(preserved: &Component) -> bool {
    preserved.first("dtstart").is_some_and(|start| {
        start.value_type == "date-time"
            && !start.params.iter().any(|(name, _)| name == "tzid")
            && start.text().is_some_and(|text| !text.ends_with('Z'))
    })
}

/// Replaces the end with the time since the start, for a source that wrote it as a duration.
fn end_as_duration(event: &mut Component) {
    let value = |name| event.first(name).and_then(Property::text);
    let Some(duration) = value("dtstart")
        .zip(value("dtend"))
        .and_then(|(start, end)| duration_between(&start, &end))
    else {
        return;
    };
    for property in &mut event.properties {
        if property.name == "dtend" {
            *property = Property::new("duration", "duration", vec![Value::from(duration.clone())]);
        }
    }
}

/// The duration between two jCal dates or date-times of the same form.
fn duration_between(start: &str, end: &str) -> Option<String> {
    if let (Ok(start), Ok(end)) = (start.parse::<NaiveDate>(), end.parse::<NaiveDate>()) {
        let days = (end - start).num_days();
        return (days >= 0).then(|| format!("P{days}D"));
    }
    let time = |text: &str| text.trim_end_matches('Z').parse::<NaiveDateTime>().ok();
    let seconds = (time(end)? - time(start)?).num_seconds();
    if seconds <= 0 {
        return Some("PT0S".to_string());
    }
    let mut text = "P".to_string();
    if seconds >= 86_400 {
        text.push_str(&format!("{}D", seconds / 86_400));
    }
    if seconds % 86_400 > 0 {
        text.push('T');
        for (size, unit) in [
            (seconds % 86_400 / 3_600, 'H'),
            (seconds % 3_600 / 60, 'M'),
            (seconds % 60, 'S'),
        ] {
            if size > 0 {
                text.push_str(&format!("{size}{unit}"));
            }
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_use_the_largest_units() {
        for (start, end, duration) in [
            ("2026-06-01", "2026-06-02", Some("P1D")),
            ("2026-06-01", "2026-06-01", Some("P0D")),
            ("2026-06-02", "2026-06-01", None),
            (
                "2026-06-01T14:00:00Z",
                "2026-06-01T16:30:00Z",
                Some("PT2H30M"),
            ),
            ("2026-06-01T14:00:00", "2026-06-03T14:00:05", Some("P2DT5S")),
            ("2026-06-01T14:00:00", "2026-06-01T14:00:00", Some("PT0S")),
            ("2026-06-01T14:00:00", "2026-06-01T13:00:00", Some("PT0S")),
        ] {
            assert_eq!(duration_between(start, end).as_deref(), duration);
        }
    }
}
