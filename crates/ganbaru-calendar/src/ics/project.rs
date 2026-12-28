//! Projection of `VEVENT` components onto Calendar events.
//!
//! Event times are held as wall clock in the device zone, so an instance differs from its series
//! exactly when the user would see a different time.

use std::collections::HashMap;

use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime};
use jiff::tz::TimeZone;
use serde_json::Value;

use super::component::{Component, Property};
use super::jcal::value_text;
use super::number::{json_number, whole_number};
use super::recur::RecurRule;
use super::time::{
    IcsDuration, IcsTime, TimeBase, TypedValue, date_text, first_time, first_value, time_values,
};
use super::warnings::{IcsWarning, WarningLog};
use super::zones::{
    NamedZone, resolve_zone, to_exact_instant, to_instant, to_wall, utc_text, utc_text_with_millis,
};

/// `VEVENT` properties that have a place of their own on an event.
pub(super) const STANDARD_PROPERTIES: [&str; 24] = [
    "uid",
    "summary",
    "description",
    "location",
    "url",
    "dtstart",
    "dtend",
    "duration",
    "rrule",
    "rdate",
    "exdate",
    "recurrence-id",
    "status",
    "class",
    "transp",
    "priority",
    "sequence",
    "categories",
    "geo",
    "organizer",
    "attendee",
    "dtstamp",
    "created",
    "last-modified",
];

/// Where a `VEVENT` is: its `VCALENDAR` index and its index among that calendar's components.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SourcePosition {
    pub(super) calendar: usize,
    pub(super) component: usize,
}

#[derive(Clone, Debug)]
pub(super) struct Attendee {
    /// Index among the properties of the source component.
    pub(super) property_index: usize,
    pub(super) name: Option<String>,
    pub(super) email: String,
    pub(super) role: &'static str,
    pub(super) status: &'static str,
    pub(super) rsvp: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Alarm {
    /// Index among the child components of the source component.
    pub(super) component_index: usize,
    pub(super) action: &'static str,
    pub(super) trigger_type: &'static str,
    pub(super) trigger_value: String,
    pub(super) description: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Organizer {
    pub(super) name: Option<String>,
    pub(super) email: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct GuestPermissions {
    pub(super) can_modify: bool,
    pub(super) can_invite_others: bool,
    pub(super) can_see_other_guests: bool,
}

impl Default for GuestPermissions {
    fn default() -> Self {
        Self {
            can_modify: false,
            can_invite_others: true,
            can_see_other_guests: true,
        }
    }
}

/// One event read from a `VEVENT`. Text fields that are empty in the file are absent.
#[derive(Clone, Debug)]
pub(super) struct ParsedEvent {
    pub(super) source: SourcePosition,
    pub(super) uid: Option<String>,
    pub(super) title: String,
    pub(super) start: NaiveDateTime,
    pub(super) end: NaiveDateTime,
    pub(super) time_zone: NamedZone,
    pub(super) all_day: bool,
    pub(super) description: Option<String>,
    pub(super) location: Option<String>,
    pub(super) url: Option<String>,
    pub(super) status: Option<&'static str>,
    pub(super) transparency: Option<&'static str>,
    pub(super) visibility: Option<&'static str>,
    pub(super) priority: Option<f64>,
    pub(super) sequence: Option<f64>,
    pub(super) categories: Vec<String>,
    /// Latitude and longitude as JSON numbers, or null when unreadable.
    pub(super) geo: Option<(Value, Value)>,
    pub(super) organizer: Option<Organizer>,
    pub(super) attendees: Vec<Attendee>,
    pub(super) alarms: Vec<Alarm>,
    /// Excluded local dates in the event's own zone.
    pub(super) exceptions: Vec<String>,
    /// Added starts in UTC.
    pub(super) added_dates: Vec<String>,
    pub(super) recurrence: Option<RecurRule>,
    pub(super) extended_properties: Vec<(String, String)>,
    pub(super) guests: GuestPermissions,
    pub(super) overrides: Vec<ParsedOverride>,
}

/// One changed or cancelled instance. An absent field is the same as in the series.
#[derive(Clone, Debug)]
pub(super) struct ParsedOverride {
    pub(super) source: SourcePosition,
    pub(super) recurrence_id: String,
    pub(super) this_and_future: bool,
    pub(super) title: Option<String>,
    pub(super) start: Option<NaiveDateTime>,
    pub(super) end: Option<NaiveDateTime>,
    pub(super) description: Option<String>,
    pub(super) location: Option<String>,
    pub(super) url: Option<String>,
    pub(super) status: Option<&'static str>,
    pub(super) transparency: Option<&'static str>,
    pub(super) visibility: Option<&'static str>,
    pub(super) extended_properties: Vec<(String, String)>,
}

struct RawRecurrenceId {
    value: IcsTime,
    zone: Option<NamedZone>,
    this_and_future: bool,
}

struct RecurrenceId {
    instant: String,
    this_and_future: bool,
}

impl RawRecurrenceId {
    /// Resolves the instance start. A floating value is in the zone of the series.
    fn resolve(&self, home_zone: &NamedZone) -> Result<RecurrenceId, String> {
        let zone = self.zone.as_ref().unwrap_or(home_zone);
        Ok(RecurrenceId {
            instant: stored_instant(&self.value, &zone.zone)?,
            this_and_future: self.this_and_future,
        })
    }
}

struct Master {
    event: ParsedEvent,
    sequence: f64,
    revision: String,
}

impl Master {
    fn is_replaced_by(&self, candidate: &Self) -> bool {
        if candidate.sequence != self.sequence {
            return candidate.sequence > self.sequence;
        }
        candidate.revision > self.revision
    }
}

struct Instance {
    uid: String,
    kind: InstanceKind,
}

enum InstanceKind {
    Changed(Box<ParsedEvent>, RecurrenceId),
    Cancelled(SourcePosition, RawRecurrenceId),
}

/// Reads the events of every calendar, with instances attached to their series.
pub(super) fn project_events(
    calendars: &[Component],
    device_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<Vec<ParsedEvent>, String> {
    let mut masters: Vec<Master> = Vec::new();
    let mut index_by_uid: HashMap<String, usize> = HashMap::new();
    let mut instances = Vec::new();
    for (calendar, root) in calendars.iter().enumerate() {
        for (component, vevent) in root.components.iter().enumerate() {
            if vevent.name != "vevent" {
                continue;
            }
            let source = SourcePosition {
                calendar,
                component,
            };
            let parsed = project_event(vevent, source, device_zone, warnings)?;
            let uid = match &parsed {
                Some((event, _)) => event.uid.clone(),
                None => text_value(vevent, "uid")?.filter(|uid| !uid.is_empty()),
            };
            let Some(uid) = uid else {
                warnings.push(IcsWarning::MissingUid);
                continue;
            };
            match parsed {
                Some((event, Some(recurrence_id))) => instances.push(Instance {
                    uid,
                    kind: InstanceKind::Changed(Box::new(event), recurrence_id),
                }),
                Some((event, None)) => {
                    let candidate = Master {
                        sequence: event.sequence.unwrap_or(0.0),
                        event,
                        revision: revision_key(vevent, device_zone, warnings)?,
                    };
                    if let Some(&index) = index_by_uid.get(&uid) {
                        warnings.push(IcsWarning::DuplicateUid(uid));
                        if masters[index].is_replaced_by(&candidate) {
                            masters[index] = candidate;
                        }
                    } else {
                        index_by_uid.insert(uid, masters.len());
                        masters.push(candidate);
                    }
                }
                None => {
                    let recurrence_id = read_recurrence_id(vevent, None, warnings)?;
                    let is_cancelled = status(vevent)? == Some("cancelled");
                    if let Some(recurrence_id) = recurrence_id.filter(|_| is_cancelled) {
                        instances.push(Instance {
                            uid,
                            kind: InstanceKind::Cancelled(source, recurrence_id),
                        });
                    }
                }
            }
        }
    }

    for Instance { uid, kind } in instances {
        let Some(&index) = index_by_uid.get(&uid) else {
            warnings.push(IcsWarning::InstanceWithoutMaster(uid));
            continue;
        };
        let series = &mut masters[index].event;
        let instance = match kind {
            InstanceKind::Changed(event, recurrence_id) => {
                changed_instance(series, *event, recurrence_id, &device_zone.zone, warnings)?
            }
            InstanceKind::Cancelled(source, recurrence_id) => {
                cancelled_instance(source, recurrence_id.resolve(&series.time_zone)?)
            }
        };
        series.overrides.push(instance);
    }
    Ok(masters.into_iter().map(|master| master.event).collect())
}

/// Reads one `VEVENT`. A component without a readable start has no event.
fn project_event(
    vevent: &Component,
    source: SourcePosition,
    device_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<Option<(ParsedEvent, Option<RecurrenceId>)>, String> {
    let Some(start_property) = vevent.first("dtstart") else {
        return Ok(None);
    };
    let Some(start_value) = first_time(start_property)? else {
        return Ok(None);
    };
    let start_zone = parameter_zone(start_property, warnings);
    let all_day = start_value.is_date;
    let home_zone = match (&start_zone, all_day, start_value.base) {
        (_, true, _) => device_zone.clone(),
        (Some(zone), _, _) => zone.clone(),
        (None, _, TimeBase::Utc) => NamedZone::utc(),
        (None, _, TimeBase::Wall) => device_zone.clone(),
    };
    let uid = text_value(vevent, "uid")?;
    let title = text_value(vevent, "summary")?.unwrap_or_default();
    let (start, end) = if all_day {
        let start = start_value.date()?;
        let end = all_day_end(vevent, start)?;
        (start.and_time(NaiveTime::MIN), end.and_time(NaiveTime::MIN))
    } else {
        let zone = start_zone.as_ref().unwrap_or(device_zone);
        let start = to_instant(&start_value, &zone.zone)?;
        let end = timed_end(vevent, start, zone, warnings)?;
        (
            to_wall(start, &device_zone.zone)?,
            to_wall(end, &device_zone.zone)?,
        )
    };

    let conference_url = text_value(vevent, "x-google-conference")?
        .map(|url| url.trim().to_string())
        .filter(|url| is_google_meet_url(url));
    let description = without_meet_block(
        text_value(vevent, "description")?,
        conference_url.as_deref(),
    );
    let location = text_value(vevent, "location")?;
    let url = text_value(vevent, "url")?.or(conference_url);
    let status = status(vevent)?;
    let transparency = keyword(vevent, "transp")?.and_then(|value| match value.as_str() {
        "OPAQUE" => Some("opaque"),
        "TRANSPARENT" => Some("transparent"),
        _ => None,
    });
    let visibility = keyword(vevent, "class")?.and_then(|value| match value.as_str() {
        "PUBLIC" => Some("public"),
        "PRIVATE" | "CONFIDENTIAL" => Some("private"),
        _ => None,
    });
    let organizer = vevent.first("organizer").map(|property| Organizer {
        name: property_name(property),
        email: address(property),
    });
    let attendees = vevent
        .properties
        .iter()
        .enumerate()
        .filter(|(_, property)| property.name == "attendee")
        .map(|(index, property)| attendee(index, property))
        .collect();
    let mut alarms = Vec::new();
    for (index, child) in vevent.components.iter().enumerate() {
        if child.name == "valarm" {
            alarms.extend(alarm(child, index, device_zone, warnings)?);
        }
    }
    let exceptions = excluded_dates(vevent, &home_zone.zone, warnings)?;
    let added_dates = added_dates(vevent, device_zone, warnings)?;
    let recurrence = match vevent.first("rrule") {
        Some(property) if property.value_type == "recur" => property
            .values
            .first()
            .and_then(Value::as_object)
            .map(RecurRule::read)
            .transpose()?,
        _ => None,
    };
    let (extended_properties, guests) = extended_properties(vevent)?;
    let recurrence_id = read_recurrence_id(vevent, start_zone.as_ref(), warnings)?
        .map(|recurrence_id| recurrence_id.resolve(&home_zone))
        .transpose()?;

    let present = |text: Option<String>| text.filter(|text| !text.is_empty());
    let event = ParsedEvent {
        source,
        uid: present(uid),
        title,
        start,
        end,
        time_zone: home_zone,
        all_day,
        description: present(description),
        location: present(location),
        url: present(url),
        status,
        transparency,
        visibility,
        priority: number_value(vevent, "priority"),
        sequence: number_value(vevent, "sequence"),
        categories: vevent
            .first("categories")
            .map_or_else(Vec::new, |property| {
                property
                    .values
                    .iter()
                    .map(|value| value_text(value).unwrap_or_default())
                    .collect()
            }),
        geo: coordinates(vevent),
        organizer,
        attendees,
        alarms,
        exceptions,
        added_dates,
        recurrence,
        extended_properties,
        guests,
        overrides: Vec::new(),
    };
    Ok(Some((event, recurrence_id)))
}

/// The last day of an all-day event. `DTEND` is exclusive, and the stored end is inclusive.
fn all_day_end(vevent: &Component, start: NaiveDate) -> Result<NaiveDate, String> {
    let before = |date: NaiveDate| date.checked_sub_days(Days::new(1));
    if let Some(property) = vevent.first("dtend") {
        return Ok(match first_time(property)? {
            Some(end) if end.is_date => before(end.date()?).map_or(start, |end| end.max(start)),
            Some(end) => end.date()?,
            None => start,
        });
    }
    let Some(duration) = duration_value(vevent)? else {
        return Ok(start);
    };
    let seconds = duration.total_seconds();
    if seconds <= 0 {
        return Ok(start);
    }
    let extra_days = (seconds - 1) / 86_400;
    u64::try_from(extra_days)
        .ok()
        .and_then(|days| start.checked_add_days(Days::new(days)))
        .ok_or_else(|| format!("iCalendar duration {duration} is too long"))
}

fn timed_end(
    vevent: &Component,
    start: i64,
    start_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<i64, String> {
    if let Some(property) = vevent.first("dtend") {
        let Some(end) = first_time(property)? else {
            return Ok(start);
        };
        let zone = parameter_zone(property, warnings);
        if end.is_date {
            return Ok(end
                .date()?
                .and_time(NaiveTime::MIN)
                .and_utc()
                .timestamp_millis());
        }
        return to_instant(&end, &zone.as_ref().unwrap_or(start_zone).zone);
    }
    let Some(duration) = duration_value(vevent)? else {
        return Ok(start);
    };
    duration
        .total_seconds()
        .checked_mul(1000)
        .and_then(|length| start.checked_add(length))
        .ok_or_else(|| format!("iCalendar duration {duration} is too long"))
}

fn duration_value(vevent: &Component) -> Result<Option<IcsDuration>, String> {
    let Some(property) = vevent.first("duration") else {
        return Ok(None);
    };
    Ok(match first_value(property)? {
        Some(TypedValue::Duration(duration)) => Some(duration),
        _ => None,
    })
}

/// The first value of a property as text, after its type is checked.
fn text_value(component: &Component, name: &str) -> Result<Option<String>, String> {
    let Some(property) = component.first(name) else {
        return Ok(None);
    };
    Ok(first_value(property)?.map(TypedValue::into_text))
}

fn keyword(component: &Component, name: &str) -> Result<Option<String>, String> {
    Ok(text_value(component, name)?.map(|value| value.to_uppercase()))
}

fn status(component: &Component) -> Result<Option<&'static str>, String> {
    Ok(
        keyword(component, "status")?.and_then(|value| match value.as_str() {
            "CONFIRMED" => Some("confirmed"),
            "TENTATIVE" => Some("tentative"),
            "CANCELLED" => Some("cancelled"),
            _ => None,
        }),
    )
}

fn number_value(component: &Component, name: &str) -> Option<f64> {
    component.first(name)?.values.first()?.as_f64()
}

fn coordinates(vevent: &Component) -> Option<(Value, Value)> {
    let Value::Array(values) = vevent.first("geo")?.values.first()? else {
        return None;
    };
    let number = |value: &Value| {
        value
            .as_f64()
            .or_else(|| value.as_str().and_then(whole_number))
            .map_or(Value::Null, json_number)
    };
    match values.as_slice() {
        [latitude, longitude, ..] => Some((number(latitude), number(longitude))),
        _ => None,
    }
}

fn parameter_zone(property: &Property, warnings: &mut WarningLog) -> Option<NamedZone> {
    let tzid = property.param("tzid").filter(|tzid| !tzid.is_empty())?;
    Some(resolve_zone(tzid, warnings))
}

fn property_name(property: &Property) -> Option<String> {
    property
        .param("cn")
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// The address of a calendar user without its `mailto:` scheme.
fn address(property: &Property) -> String {
    const SCHEME: &str = "mailto:";
    let Some(value) = property.values.first().and_then(Value::as_str) else {
        return String::new();
    };
    match value.split_at_checked(SCHEME.len()) {
        Some((scheme, email)) if scheme.eq_ignore_ascii_case(SCHEME) => email.to_string(),
        _ => value.to_string(),
    }
}

fn attendee(property_index: usize, property: &Property) -> Attendee {
    let keyword = |name: &str| property.param(name).map(str::to_uppercase);
    Attendee {
        property_index,
        name: property_name(property),
        email: address(property),
        role: match keyword("role").as_deref() {
            Some("CHAIR") => "chair",
            Some("OPT-PARTICIPANT") => "opt-participant",
            Some("NON-PARTICIPANT") => "non-participant",
            _ => "req-participant",
        },
        status: match keyword("partstat").as_deref() {
            Some("ACCEPTED") => "accepted",
            Some("DECLINED") => "declined",
            Some("TENTATIVE") => "tentative",
            Some("DELEGATED") => "delegated",
            _ => "needs-action",
        },
        rsvp: keyword("rsvp").as_deref() == Some("TRUE"),
    }
}

/// Reads an alarm. One without an action or a usable trigger is only preserved.
fn alarm(
    valarm: &Component,
    component_index: usize,
    device_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<Option<Alarm>, String> {
    let action = keyword(valarm, "action")?.filter(|action| !action.is_empty());
    let (Some(action), Some(trigger)) = (action, valarm.first("trigger")) else {
        return Ok(None);
    };
    let (trigger_type, trigger_value) = match first_value(trigger)? {
        Some(TypedValue::Duration(duration)) => ("relative", duration.to_string()),
        Some(TypedValue::Time(time)) => {
            let zone = parameter_zone(trigger, warnings);
            let zone = zone.as_ref().unwrap_or(device_zone);
            let instant = to_exact_instant(&time, &zone.zone)?;
            ("absolute", utc_text_with_millis(instant)?)
        }
        Some(TypedValue::Json(Value::String(text))) => {
            let is_relative = text.starts_with('P') || text.starts_with("-P");
            (if is_relative { "relative" } else { "absolute" }, text)
        }
        _ => return Ok(None),
    };
    let description = text_value(valarm, "description")?;
    if valarm.first("repeat").is_some() || valarm.first("duration").is_some() {
        warnings.push_once(IcsWarning::AlarmRepeatDropped);
    }
    Ok(Some(Alarm {
        component_index,
        action: match action.as_str() {
            "AUDIO" => "audio",
            "EMAIL" => "email",
            _ => "display",
        },
        trigger_type,
        trigger_value,
        description,
    }))
}

/// Excluded dates as local dates. A UTC value is projected into the zone of the event.
fn excluded_dates(
    vevent: &Component,
    home_zone: &TimeZone,
    warnings: &mut WarningLog,
) -> Result<Vec<String>, String> {
    let mut dates = Vec::new();
    for property in vevent.all("exdate") {
        let zone = parameter_zone(property, warnings);
        for time in time_values(property)? {
            let date = if time.is_date || zone.is_some() || time.base == TimeBase::Wall {
                time.date()?
            } else {
                to_wall(to_instant(&time, home_zone)?, home_zone)?.date()
            };
            dates.push(date_text(date));
        }
    }
    Ok(dates)
}

fn added_dates(
    vevent: &Component,
    device_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<Vec<String>, String> {
    let mut dates = Vec::new();
    for property in vevent.all("rdate") {
        let zone = parameter_zone(property, warnings);
        let zone = zone.as_ref().unwrap_or(device_zone);
        for time in time_values(property)? {
            dates.push(stored_instant(&time, &zone.zone)?);
        }
    }
    Ok(dates)
}

/// Writes a time the way recurrence rows store it: a date at UTC midnight, or the instant.
fn stored_instant(time: &IcsTime, wall_zone: &TimeZone) -> Result<String, String> {
    if time.is_date {
        return Ok(format!("{}T00:00:00Z", date_text(time.date()?)));
    }
    utc_text(to_instant(time, wall_zone)?)
}

fn read_recurrence_id(
    vevent: &Component,
    start_zone: Option<&NamedZone>,
    warnings: &mut WarningLog,
) -> Result<Option<RawRecurrenceId>, String> {
    let Some(property) = vevent.first("recurrence-id") else {
        return Ok(None);
    };
    let Some(value) = first_time(property)? else {
        return Ok(None);
    };
    Ok(Some(RawRecurrenceId {
        value,
        zone: parameter_zone(property, warnings).or_else(|| start_zone.cloned()),
        this_and_future: property
            .param("range")
            .is_some_and(|range| range.eq_ignore_ascii_case("THISANDFUTURE")),
    }))
}

/// Text that orders revisions of one event: its last change, stamp, or creation in UTC.
fn revision_key(
    vevent: &Component,
    device_zone: &NamedZone,
    warnings: &mut WarningLog,
) -> Result<String, String> {
    for name in ["last-modified", "dtstamp", "created"] {
        let Some(property) = vevent.first(name) else {
            continue;
        };
        let key = match first_value(property)? {
            Some(TypedValue::Time(time)) => {
                let zone = parameter_zone(property, warnings);
                let zone = zone.as_ref().unwrap_or(device_zone);
                utc_text_with_millis(to_exact_instant(&time, &zone.zone)?)?
            }
            Some(TypedValue::Json(Value::String(text))) => text,
            _ => String::new(),
        };
        if !key.is_empty() {
            return Ok(key);
        }
    }
    Ok(String::new())
}

type ExtendedProperties = Vec<(String, String)>;

/// Collects `X-` properties, and reads Google's guest permissions out of them.
fn extended_properties(
    vevent: &Component,
) -> Result<(ExtendedProperties, GuestPermissions), String> {
    let mut extended = ExtendedProperties::new();
    let mut index_by_name: HashMap<String, usize> = HashMap::new();
    let mut guests = GuestPermissions::default();
    for property in &vevent.properties {
        if STANDARD_PROPERTIES.contains(&property.name.as_str()) {
            continue;
        }
        let value = first_value(property)?.map_or_else(String::new, TypedValue::into_text);
        let is_true = || value.eq_ignore_ascii_case("TRUE");
        match property.name.as_str() {
            "x-google-guest-can-modify" => guests.can_modify = is_true(),
            "x-google-guest-can-invite-others" => guests.can_invite_others = is_true(),
            "x-google-guest-can-see-other-guests" => guests.can_see_other_guests = is_true(),
            name if name.starts_with("x-") => {
                let name = name.to_uppercase();
                if let Some(&index) = index_by_name.get(&name) {
                    extended[index].1 = value;
                } else {
                    index_by_name.insert(name.clone(), extended.len());
                    extended.push((name, value));
                }
            }
            _ => {}
        }
    }
    Ok((extended, guests))
}

fn is_google_meet_url(url: &str) -> bool {
    const PREFIX: &str = "https://meet.google.com/";
    url.split_at_checked(PREFIX.len())
        .is_some_and(|(prefix, room)| {
            prefix.eq_ignore_ascii_case(PREFIX)
                && !room.is_empty()
                && room
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

const MEET_MARKER: &str = "Join with Google Meet:";

/// Removes the text block that Google adds for a meeting, because the event keeps its link.
fn without_meet_block(description: Option<String>, conference_url: Option<&str>) -> Option<String> {
    let description = description?;
    let Some(conference_url) = conference_url.filter(|_| description.contains(MEET_MARKER)) else {
        return Some(description);
    };
    let is_boundary = |line: &str| {
        let line = line.trim();
        line.starts_with("-::~") && line.ends_with(":-")
    };
    let text = description.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let close = is_boundary(lines[index])
            .then(|| lines[index + 1..].iter().position(|line| is_boundary(line)))
            .flatten()
            .map(|offset| index + 1 + offset);
        let end = close.unwrap_or(index);
        let block = &lines[index..=end];
        let holds = |needle: &str| block.iter().any(|line| line.contains(needle));
        if close.is_none() || !holds(MEET_MARKER) || !holds(conference_url) {
            kept.extend(block);
        }
        // Without a closing boundary, no later line is one either, so the scan stays linear.
        if close.is_none() && is_boundary(lines[index]) {
            kept.extend(&lines[index + 1..]);
            break;
        }
        index = end + 1;
    }
    let mut cleaned = kept.join("\n");
    while cleaned.contains("\n\n\n") {
        cleaned = cleaned.replace("\n\n\n", "\n\n");
    }
    Some(cleaned.trim().to_string())
}

/// The end of a changed instance. A timed instance without a positive range uses the series duration.
fn instance_end(
    series: &ParsedEvent,
    instance: &ParsedEvent,
    device_zone: &TimeZone,
    warnings: &mut WarningLog,
) -> Result<NaiveDateTime, String> {
    if instance.all_day {
        return Ok(instance.end.max(instance.start));
    }
    let instant = |wall| ganbaru_civil_time::explicit_instant(wall, device_zone);
    let start = instant(instance.start)?;
    if instant(instance.end)? > start {
        return Ok(instance.end);
    }
    let duration = instant(series.end)? - instant(series.start)?;
    if duration <= 0 {
        return Ok(instance.end);
    }
    warnings.push_once(IcsWarning::InstanceWithoutDuration(series.title.clone()));
    to_wall(start + duration, device_zone)
}

fn changed_instance(
    series: &ParsedEvent,
    instance: ParsedEvent,
    recurrence_id: RecurrenceId,
    device_zone: &TimeZone,
    warnings: &mut WarningLog,
) -> Result<ParsedOverride, String> {
    fn changed<T: PartialEq>(value: Option<T>, series: &Option<T>) -> Option<T> {
        value.filter(|value| series.as_ref() != Some(value))
    }
    let end = instance_end(series, &instance, device_zone, warnings)?;
    Ok(ParsedOverride {
        source: instance.source,
        recurrence_id: recurrence_id.instant,
        this_and_future: recurrence_id.this_and_future,
        title: Some(instance.title).filter(|title| *title != series.title),
        start: Some(instance.start).filter(|start| *start != series.start),
        end: Some(end).filter(|end| *end != series.end),
        description: changed(instance.description, &series.description),
        location: changed(instance.location, &series.location),
        url: changed(instance.url, &series.url),
        status: changed(instance.status, &series.status),
        transparency: changed(instance.transparency, &series.transparency),
        visibility: changed(instance.visibility, &series.visibility),
        extended_properties: instance.extended_properties,
    })
}

fn cancelled_instance(source: SourcePosition, recurrence_id: RecurrenceId) -> ParsedOverride {
    ParsedOverride {
        source,
        recurrence_id: recurrence_id.instant,
        this_and_future: recurrence_id.this_and_future,
        title: None,
        start: None,
        end: None,
        description: None,
        location: None,
        url: None,
        status: Some("cancelled"),
        transparency: None,
        visibility: None,
        extended_properties: Vec::new(),
    }
}
