//! Import rows built from projected events and their preserved components.

use chrono::NaiveDateTime;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::description::sanitize_calendar_description_html;
use crate::import::{
    CalendarImportAlarm, CalendarImportAttendee, CalendarImportEvent, CalendarImportOverride,
    CalendarImportPreservation, CalendarImportPreservedComponent,
};

use super::number::MAX_SAFE_INTEGER;
use super::project::{GuestPermissions, ParsedEvent, ParsedOverride, SourcePosition};
use super::time::date_text;
use super::zones::utc_text;

/// Row ids of one import, derived from one random seed.
pub(super) struct ImportIds {
    seed: String,
    count: u64,
}

impl ImportIds {
    pub(super) fn new(seed: String) -> Self {
        Self { seed, count: 0 }
    }

    /// The next id in the form Calendar gives generated rows.
    pub(super) fn next(&mut self) -> String {
        self.count += 1;
        let digest = Sha256::digest(format!("{}:{}", self.seed, self.count));
        digest[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Bounds a SEQUENCE to whole numbers that every reader holds exactly.
pub(super) fn clamp_sequence(sequence: f64) -> i64 {
    sequence.clamp(0.0, MAX_SAFE_INTEGER) as i64
}

/// Builds the import row of an event, linked to its preserved component.
pub(super) fn import_event(
    event: ParsedEvent,
    preservation: &CalendarImportPreservation,
    device_zone: &TimeZone,
    ids: &mut ImportIds,
) -> Result<CalendarImportEvent, String> {
    let source = component_at(preservation, event.source);
    let component_id = source.map(|component| component.id.clone());
    let all_day = event.all_day;
    let meeting_enabled = !event.attendees.is_empty()
        || event.organizer.is_some()
        || event.location.is_some()
        || event.url.is_some()
        || event.geo.is_some()
        || event.guests != GuestPermissions::default();
    Ok(CalendarImportEvent {
        candidate_id: ids.next(),
        title: event.title,
        start_time: stored_time(event.start, device_zone, all_day)?,
        end_time: stored_time(event.end, device_zone, all_day)?,
        timezone: event.time_zone.name,
        color: None,
        description: sanitize_calendar_description_html(&event.description.unwrap_or_default()),
        rrule: event.recurrence.as_ref().map(ToString::to_string),
        notifications: None,
        exceptions: list_text(&event.exceptions),
        repeat_until: event
            .recurrence
            .as_ref()
            .and_then(super::recur::RecurRule::repeat_until),
        all_day,
        location: event.location.unwrap_or_default(),
        url: event.url.unwrap_or_default(),
        transparency: event.transparency.unwrap_or("opaque").to_string(),
        status: event.status.unwrap_or("confirmed").to_string(),
        source_uid: event.uid,
        visibility: event.visibility.unwrap_or("public").to_string(),
        priority: event.priority.map(|priority| priority as i64),
        categories: list_text(&event.categories),
        geo: event
            .geo
            .map(|(latitude, longitude)| json!({"lat": latitude, "lng": longitude}).to_string()),
        sequence: clamp_sequence(event.sequence.unwrap_or(0.0)),
        rdate: list_text(&event.added_dates),
        extended_properties: object_text(&event.extended_properties),
        organizer: event.organizer.and_then(|organizer| {
            let name = organizer.name.map(|name| ("name".to_string(), name));
            let email = ("email".to_string(), organizer.email);
            object_text(&name.into_iter().chain([email]).collect::<Vec<_>>())
        }),
        meeting_enabled,
        guest_can_modify: event.guests.can_modify,
        guest_can_invite_others: event.guests.can_invite_others,
        guest_can_see_other_guests: event.guests.can_see_other_guests,
        attendees: event
            .attendees
            .into_iter()
            .map(|attendee| CalendarImportAttendee {
                id: ids.next(),
                icalendar_component_id: component_id.clone(),
                icalendar_property_index: i64::try_from(attendee.property_index).ok(),
                name: attendee.name,
                email: attendee.email,
                role: attendee.role.to_string(),
                status: attendee.status.to_string(),
                rsvp: attendee.rsvp,
            })
            .collect(),
        alarms: event
            .alarms
            .into_iter()
            .map(|alarm| CalendarImportAlarm {
                id: ids.next(),
                icalendar_component_id: source
                    .and_then(|component| component.components.get(alarm.component_index))
                    .map(|component| component.id.clone()),
                action: alarm.action.to_string(),
                trigger_type: alarm.trigger_type.to_string(),
                trigger_value: alarm.trigger_value,
                description: alarm.description,
            })
            .collect(),
        overrides: event
            .overrides
            .into_iter()
            .map(|instance| import_override(instance, preservation, device_zone, all_day, ids))
            .collect::<Result<_, _>>()?,
        icalendar_component_id: component_id,
    })
}

fn import_override(
    instance: ParsedOverride,
    preservation: &CalendarImportPreservation,
    device_zone: &TimeZone,
    all_day: bool,
    ids: &mut ImportIds,
) -> Result<CalendarImportOverride, String> {
    let time = |wall: Option<NaiveDateTime>| {
        wall.map(|wall| stored_time(wall, device_zone, all_day))
            .transpose()
    };
    Ok(CalendarImportOverride {
        id: ids.next(),
        icalendar_component_id: component_at(preservation, instance.source)
            .map(|component| component.id.clone()),
        recurrence_id: instance.recurrence_id,
        recurrence_range: instance
            .this_and_future
            .then(|| "this-and-future".to_string()),
        title: instance.title,
        start_time: time(instance.start)?,
        end_time: time(instance.end)?,
        description: instance
            .description
            .as_deref()
            .map(sanitize_calendar_description_html),
        location: instance.location,
        url: instance.url,
        color: None,
        status: instance.status.map(str::to_string),
        transparency: instance.transparency.map(str::to_string),
        visibility: instance.visibility.map(str::to_string),
        extended_properties: object_text(&instance.extended_properties),
    })
}

fn component_at(
    preservation: &CalendarImportPreservation,
    source: SourcePosition,
) -> Option<&CalendarImportPreservedComponent> {
    preservation
        .objects
        .get(source.calendar)?
        .components
        .get(source.component)
}

/// Writes a device wall clock as stored: a date at UTC midnight, or the instant.
fn stored_time(
    wall: NaiveDateTime,
    device_zone: &TimeZone,
    all_day: bool,
) -> Result<String, String> {
    if all_day {
        return Ok(format!("{}T00:00:00Z", date_text(wall.date())));
    }
    utc_text(ganbaru_civil_time::explicit_instant(wall, device_zone)?)
}

fn list_text(items: &[String]) -> Option<String> {
    (!items.is_empty()).then(|| json!(items).to_string())
}

/// JSON object text with its entries in source order.
fn object_text(entries: &[(String, String)]) -> Option<String> {
    let entries: Vec<String> = entries
        .iter()
        .map(|(name, value)| {
            let (name, value) = (Value::from(name.as_str()), Value::from(value.as_str()));
            format!("{name}:{value}")
        })
        .collect();
    (!entries.is_empty()).then(|| format!("{{{}}}", entries.join(",")))
}
