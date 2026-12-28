//! Export of one calendar as the text of an iCalendar file.

use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, Timelike};
use ganbaru_civil_time::explicit_instant;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::reads::export::CalendarExportSnapshot;
use crate::reads::{
    CalendarFullEventRows, DbAlarmRow, DbAttendeeRow, DbFullEventRow, DbFullOverrideRow,
};

use super::component::{Component, Property};
use super::jcal::read_component;
use super::merge::{is_floating, merge_event};
use super::stored_rule::exported_rule;
use super::time::date_text;
use super::write::{component_lines, escape_text, file_text, is_token};
use super::zones::{to_wall, utc_text};

const PRODID: &str = "-//Ganbaru//Calendar//EN";
const DEFAULT_METHOD: &str = "PUBLISH";

/// A calendar as iCalendar text.
#[derive(Debug)]
pub struct IcsExport {
    pub text: String,
    /// The calendar holds imports with different `METHOD` values, so the file says `PUBLISH`.
    pub mixed_methods: bool,
}

/// Writes a calendar with its events, overrides, and preserved source data as iCalendar text.
pub async fn export_ics(
    pool: &SqlitePool,
    calendar_id: String,
    device_zone: &str,
) -> Result<IcsExport, String> {
    let device_zone = ganbaru_civil_time::zone(device_zone)?;
    let snapshot = crate::reads::load_export_snapshot(pool, calendar_id).await?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock: {error}"))?;
    let now = i64::try_from(now.as_millis()).map_err(|error| format!("system clock: {error}"))?;
    tokio::task::spawn_blocking(move || {
        Ok(IcsExport {
            text: calendar_text(&snapshot, &device_zone, now)?,
            mixed_methods: snapshot.metadata.mixed_methods,
        })
    })
    .await
    .map_err(|error| format!("write Calendar export worker: {error}"))?
}

/// The file text of a snapshot. `now` is the `DTSTAMP` in epoch milliseconds.
pub(super) fn calendar_text(
    snapshot: &CalendarExportSnapshot,
    device_zone: &TimeZone,
    now: i64,
) -> Result<String, String> {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        format!("PRODID:{PRODID}"),
        "VERSION:2.0".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        format!("METHOD:{}", method(snapshot.metadata.method.as_deref())),
        format!("X-WR-CALNAME:{}", escape_text(calendar_name(snapshot))),
    ];
    let mut defined_zones: HashSet<String> = HashSet::new();
    for timezone in snapshot.timezones.iter().filter_map(read_component) {
        if timezone.name == "vtimezone" {
            component_lines(&timezone, &mut lines);
            defined_zones.extend(timezone.text("tzid"));
        }
    }
    for component in snapshot
        .passthrough_components
        .iter()
        .filter_map(read_component)
    {
        if !matches!(
            component.name.as_str(),
            "vcalendar" | "vevent" | "vtimezone"
        ) {
            component_lines(&component, &mut lines);
        }
    }
    let events = || {
        snapshot
            .events
            .iter()
            .filter_map(|rows| Some((rows.event.as_ref()?, rows)))
    };
    for (event, _) in events() {
        if zone_reference(event).is_some() && defined_zones.insert(event.timezone.clone()) {
            component_lines(&zone_definition(&event.timezone)?, &mut lines);
        }
    }
    let stamp = utc_text(now)?;
    for (event, rows) in events() {
        let writer = EventWriter {
            rows,
            event,
            times: EventTimes::new(event)?,
            device_zone,
            stamp: &stamp,
        };
        component_lines(
            &writer.component(&EventFields::of_event(event))?,
            &mut lines,
        );
        for over in &rows.overrides {
            let fields = EventFields::of_override(event, over);
            component_lines(&writer.component(&fields)?, &mut lines);
        }
    }
    lines.push("END:VCALENDAR".to_string());
    Ok(file_text(&lines))
}

fn method(preserved: Option<&str>) -> String {
    preserved
        .map(|method| method.trim().to_uppercase())
        .filter(|method| is_token(method))
        .unwrap_or_else(|| DEFAULT_METHOD.to_string())
}

/// The shown name: an imported calendar has the name of its file without the extension.
fn calendar_name(snapshot: &CalendarExportSnapshot) -> &str {
    let calendar = &snapshot.calendar;
    let file = calendar
        .source_url
        .as_deref()
        .filter(|_| calendar.source == "ics")
        .and_then(|url| url.rsplit(['/', '\\']).next())
        .unwrap_or_default();
    let stem = file
        .len()
        .checked_sub(4)
        .and_then(|at| file.split_at_checked(at))
        .filter(|(_, extension)| extension.eq_ignore_ascii_case(".ics"))
        .map_or(file, |(stem, _)| stem);
    if stem.is_empty() {
        &calendar.name
    } else {
        stem
    }
}

/// The TZID of an event whose times are written as wall time: a timed, recurring one outside UTC.
fn zone_reference(event: &DbFullEventRow) -> Option<&str> {
    let recurs = event.rrule.as_deref().is_some_and(|rule| !rule.is_empty());
    let is_named = !matches!(event.timezone.as_str(), "" | "UTC");
    (recurs && event.all_day != 1 && is_named).then_some(event.timezone.as_str())
}

/// A definition with the offset at the epoch only. Readers resolve the TZID as an IANA name.
fn zone_definition(name: &str) -> Result<Component, String> {
    let zone = ganbaru_civil_time::zone(name)?;
    let epoch = to_wall(0, &zone)?.and_utc().timestamp();
    let minutes = epoch.div_euclid(60);
    let offset = format!(
        "{}{:02}:{:02}",
        if minutes < 0 { '-' } else { '+' },
        minutes.abs() / 60,
        minutes.abs() % 60
    );
    let mut standard = Component::new("standard".to_string());
    standard.properties = vec![
        Property::of("dtstart", "1970-01-01T00:00:00"),
        Property::of("tzoffsetfrom", offset.clone()),
        Property::of("tzoffsetto", offset),
    ];
    let mut definition = Component::new("vtimezone".to_string());
    definition.properties = vec![Property::of("tzid", name)];
    definition.components = vec![standard];
    Ok(definition)
}

/// How the times of an event and its overrides are written.
struct EventTimes<'a> {
    all_day: bool,
    home_zone: TimeZone,
    /// The TZID of times that are written as wall time in the home zone.
    tzid: Option<&'a str>,
}

impl<'a> EventTimes<'a> {
    fn new(event: &'a DbFullEventRow) -> Result<Self, String> {
        let tzid = zone_reference(event);
        Ok(Self {
            all_day: event.all_day == 1,
            home_zone: tzid.map_or(Ok(TimeZone::UTC), ganbaru_civil_time::zone)?,
            tzid,
        })
    }

    /// A time property from the jCal text of its values.
    fn property(&self, name: &str, values: Vec<String>) -> Property {
        let kind = if self.all_day { "date" } else { "date-time" };
        let mut property = Property::new(name, kind, values.into_iter().map(Value::from).collect());
        if let Some(tzid) = self.tzid {
            property.params.push(("tzid".to_string(), json!(tzid)));
        }
        property
    }

    /// The jCal text of an instant.
    fn instant(&self, epoch_ms: i64) -> Result<String, String> {
        if self.tzid.is_some() {
            Ok(wall_text(to_wall(epoch_ms, &self.home_zone)?))
        } else {
            utc_text(epoch_ms)
        }
    }

    /// The jCal text of the occurrence on `date`, at the time of day of an event that starts at the
    /// jCal text `start`.
    fn occurrence(&self, text: &str, start: &str) -> Result<String, String> {
        let date = text
            .get(..10)
            .and_then(|date| date.parse::<NaiveDate>().ok())
            .map(date_text)
            .ok_or_else(|| format!("invalid occurrence date: {text}"))?;
        Ok(if self.all_day {
            date
        } else {
            format!("{date}{}", start.get(10..).unwrap_or_default())
        })
    }

    /// The jCal text of a stored event time. `end` moves an all-day date to the exclusive end.
    fn stored(&self, text: &str, device_zone: &TimeZone, end: bool) -> Result<String, String> {
        if !self.all_day {
            let wall = stored_wall(text, device_zone)?;
            return self.instant(explicit_instant(wall, device_zone)?);
        }
        let date = text
            .get(..10)
            .and_then(|date| date.parse::<NaiveDate>().ok())
            .and_then(|date| date.checked_add_days(Days::new(u64::from(end))))
            .ok_or_else(|| format!("invalid event date: {text}"))?;
        Ok(date_text(date))
    }
}

/// The fields that an override can change.
struct EventFields<'a> {
    title: &'a str,
    start: &'a str,
    end: &'a str,
    description: Option<&'a str>,
    location: Option<&'a str>,
    url: Option<&'a str>,
    status: Option<&'a str>,
    transparency: Option<&'a str>,
    visibility: Option<&'a str>,
    extended_properties: Option<&'a str>,
    raw_jcal: Option<&'a str>,
    /// The override that has these fields, or none for the event itself.
    over: Option<&'a DbFullOverrideRow>,
}

impl<'a> EventFields<'a> {
    /// The fields of an event, without the values that every event has by default.
    fn of_event(event: &'a DbFullEventRow) -> Self {
        Self {
            title: &event.title,
            start: &event.start_time,
            end: &event.end_time,
            description: filled(Some(&event.description)),
            location: filled(Some(&event.location)),
            url: filled(Some(&event.url)),
            status: filled(Some(&event.status)).filter(|status| *status != "confirmed"),
            transparency: Some(event.transparency.as_str()).filter(|value| *value == "transparent"),
            visibility: filled(Some(&event.visibility)).filter(|value| *value != "public"),
            extended_properties: event.extended_properties.as_deref(),
            raw_jcal: event.icalendar_raw_jcal.as_deref(),
            over: None,
        }
    }

    /// The fields of an override. Only the title and the times fall back to the event: an override
    /// that clears another field must not inherit it again on import.
    fn of_override(event: &'a DbFullEventRow, over: &'a DbFullOverrideRow) -> Self {
        Self {
            title: filled(over.title.as_deref()).unwrap_or(&event.title),
            start: filled(over.start_time.as_deref()).unwrap_or(&event.start_time),
            end: filled(over.end_time.as_deref()).unwrap_or(&event.end_time),
            description: filled(over.description.as_deref()),
            location: filled(over.location.as_deref()),
            url: filled(over.url.as_deref()),
            status: filled(over.status.as_deref()),
            transparency: filled(over.transparency.as_deref()),
            visibility: filled(over.visibility.as_deref()),
            extended_properties: over.extended_properties.as_deref(),
            raw_jcal: over.icalendar_raw_jcal.as_deref(),
            over: Some(over),
        }
    }
}

struct EventWriter<'a> {
    rows: &'a CalendarFullEventRows,
    event: &'a DbFullEventRow,
    times: EventTimes<'a>,
    device_zone: &'a TimeZone,
    /// The jCal text of `DTSTAMP`.
    stamp: &'a str,
}

impl EventWriter<'_> {
    /// The event or one of its overrides, merged into its preserved source component.
    fn component(&self, fields: &EventFields<'_>) -> Result<Component, String> {
        let source = fields
            .raw_jcal
            .and_then(|text| serde_json::from_str(text).ok())
            .as_ref()
            .and_then(read_component)
            .filter(|component| component.name == "vevent");
        let mut vevent = Component::new("vevent".to_string());
        self.add_times(&mut vevent, fields, source.as_ref())?;
        vevent.add("summary", fields.title);
        vevent.add_some("description", fields.description);
        vevent.add_some("location", fields.location);
        vevent.add_some("url", fields.url);
        if fields.over.is_none() {
            self.add_recurrence(&mut vevent)?;
        }
        vevent.add_some("status", fields.status.map(str::to_uppercase));
        vevent.add_some("transp", fields.transparency.map(str::to_uppercase));
        vevent.add_some("class", fields.visibility.map(str::to_uppercase));
        self.add_shared(&mut vevent);
        add_extended(&mut vevent, fields.extended_properties);
        vevent.components = self.rows.alarms.iter().map(alarm).collect();
        Ok(match source {
            Some(source) => merge_event(source, vevent),
            None => vevent,
        })
    }

    fn add_times(
        &self,
        vevent: &mut Component,
        fields: &EventFields<'_>,
        source: Option<&Component>,
    ) -> Result<(), String> {
        let event = self.event;
        let times = &self.times;
        vevent.add(
            "uid",
            filled(event.source_uid.as_deref()).unwrap_or(&event.id),
        );
        vevent.add("dtstamp", self.stamp);
        for (name, text) in [("dtstart", fields.start), ("dtend", fields.end)] {
            let time = if !times.all_day && source.is_some_and(is_floating) {
                let wall = stored_wall(text, self.device_zone)?;
                let minute = wall.with_second(0).unwrap_or(wall);
                Property::new(name, "date-time", vec![wall_text(minute).into()])
            } else {
                let text = times.stored(text, self.device_zone, name == "dtend")?;
                times.property(name, vec![text])
            };
            vevent.properties.push(time);
        }
        let Some(over) = fields.over else {
            return Ok(());
        };
        let id = if times.all_day || over.recurrence_id.len() == 10 {
            let start = times.stored(&event.start_time, self.device_zone, false)?;
            times.occurrence(&over.recurrence_id, &start)?
        } else {
            times.instant(stored_instant(&over.recurrence_id)?)?
        };
        let mut recurrence_id = times.property("recurrence-id", vec![id]);
        if over.recurrence_range.as_deref() == Some("this-and-future") {
            let range = ("range".to_string(), json!("THISANDFUTURE"));
            recurrence_id.params.insert(0, range);
        }
        vevent.properties.push(recurrence_id);
        Ok(())
    }

    fn add_recurrence(&self, vevent: &mut Component) -> Result<(), String> {
        let event = self.event;
        let times = &self.times;
        if let Some(rule) = filled(event.rrule.as_deref()) {
            let timed_zone = (!times.all_day).then_some(&times.home_zone);
            let rule = exported_rule(rule, event.repeat_until.as_deref(), timed_zone)?;
            vevent.add("rrule", rule);
        }
        let excluded = string_list(event.exceptions.as_deref());
        if !excluded.is_empty() {
            let start = times.stored(&event.start_time, self.device_zone, false)?;
            let dates = excluded.iter().map(|date| times.occurrence(date, &start));
            vevent
                .properties
                .push(times.property("exdate", dates.collect::<Result<_, _>>()?));
        }
        let added = string_list(event.rdate.as_deref());
        if !added.is_empty() {
            let kind = if times.all_day { "date" } else { "date-time" };
            let dates = added
                .iter()
                .map(|date| {
                    if times.all_day {
                        Ok(Value::from(date.get(..10).unwrap_or(date)))
                    } else {
                        stored_instant(date).and_then(utc_text).map(Value::from)
                    }
                })
                .collect::<Result<_, _>>()?;
            vevent.properties.push(Property::new("rdate", kind, dates));
        }
        Ok(())
    }

    /// The fields that an override always takes from its event.
    fn add_shared(&self, vevent: &mut Component) {
        let event = self.event;
        vevent.add_some("priority", event.priority);
        vevent.add_some(
            "sequence",
            Some(event.sequence).filter(|sequence| *sequence != 0),
        );
        let categories = string_list(event.categories.as_deref());
        if !categories.is_empty() {
            let values = categories.into_iter().map(Value::from).collect();
            vevent
                .properties
                .push(Property::new("categories", "text", values));
        }
        vevent.add_some("geo", event.geo.as_deref().and_then(geo));
        vevent
            .properties
            .extend(event.organizer.as_deref().and_then(organizer));
        vevent
            .properties
            .extend(self.rows.attendees.iter().map(attendee));
        let permissions = [
            (
                "x-google-guest-can-modify",
                event.guest_can_modify == 1,
                false,
            ),
            (
                "x-google-guest-can-invite-others",
                event.guest_can_invite_others != 0,
                true,
            ),
            (
                "x-google-guest-can-see-other-guests",
                event.guest_can_see_other_guests != 0,
                true,
            ),
        ];
        if permissions
            .iter()
            .any(|(_, allowed, default)| allowed != default)
        {
            for (name, allowed, _) in permissions {
                vevent.add(name, flag(allowed));
            }
        }
    }
}

fn flag(value: bool) -> &'static str {
    if value { "TRUE" } else { "FALSE" }
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// Reads a stored JSON list. A list that has another shape counts as empty.
fn string_list(json: Option<&str>) -> Vec<String> {
    json.and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default()
}

fn geo(json: &str) -> Option<Value> {
    #[derive(Deserialize)]
    struct Coordinates {
        lat: f64,
        lng: f64,
    }
    let Coordinates { lat, lng } = serde_json::from_str(json).ok()?;
    (lat.abs() <= 90.0 && lng.abs() <= 180.0).then(|| json!([lat, lng]))
}

fn organizer(json: &str) -> Option<Property> {
    #[derive(Deserialize)]
    struct Organizer {
        email: String,
        name: Option<String>,
    }
    let Organizer { email, name } = serde_json::from_str(json).ok()?;
    (!email.trim().is_empty()).then(|| person("organizer", &email, name.as_deref()))
}

fn attendee(row: &DbAttendeeRow) -> Property {
    let mut property = person("attendee", &row.email, row.name.as_deref());
    for (name, value) in [
        ("role", row.role.to_uppercase()),
        ("partstat", row.status.to_uppercase()),
        ("rsvp", flag(row.rsvp == 1).to_string()),
    ] {
        property.params.push((name.to_string(), json!(value)));
    }
    property
}

fn person(role: &str, email: &str, name: Option<&str>) -> Property {
    let mut property = Property::of(role, format!("mailto:{email}"));
    if let Some(name) = filled(name) {
        property.params.push(("cn".to_string(), json!(name)));
    }
    property
}

fn alarm(row: &DbAlarmRow) -> Component {
    let mut alarm = Component::new("valarm".to_string());
    alarm.add("action", row.action.to_uppercase());
    alarm.add_some("description", filled(row.description.as_deref()));
    let value = row.trigger_value.as_str();
    alarm.properties.push(if row.trigger_type == "absolute" {
        let instant = stored_instant(value).and_then(utc_text);
        let instant = instant.unwrap_or_else(|_| value.to_string());
        Property::new("trigger", "date-time", vec![instant.into()])
    } else {
        Property::of("trigger", value)
    });
    alarm
}

/// Adds the `X-` properties. The stored names come from imported files, so others are left out.
fn add_extended(vevent: &mut Component, json: Option<&str>) {
    let properties: BTreeMap<String, String> = json
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    for (name, value) in properties {
        let name = name.to_lowercase();
        if name.len() > 2 && name.starts_with("x-") && is_token(&name) {
            vevent.add(&name, escape_text(&value));
        }
    }
}

/// Epoch milliseconds of a stored instant.
fn stored_instant(text: &str) -> Result<i64, String> {
    DateTime::parse_from_rfc3339(text)
        .map(|time| time.timestamp_millis())
        .map_err(|_| format!("invalid event time: {text}"))
}

/// A stored event time on the clock of the device.
fn stored_wall(text: &str, device_zone: &TimeZone) -> Result<NaiveDateTime, String> {
    if text.contains('T') && text.ends_with('Z') {
        return to_wall(stored_instant(text)?, device_zone);
    }
    text.get(..16)
        .and_then(|text| {
            NaiveDateTime::parse_from_str(&text.replace(' ', "T"), "%Y-%m-%dT%H:%M").ok()
        })
        .ok_or_else(|| format!("invalid event time: {text}"))
}

/// The jCal text of a wall time.
fn wall_text(wall: NaiveDateTime) -> String {
    wall.format("%Y-%m-%dT%H:%M:%S").to_string()
}
