//! One consistent native Calendar read and home-zone recurrence projection.

use ganbaru_db::impl_sqlite_from_row;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::ser::{Error as _, SerializeStruct};
use serde::{Deserialize, Serialize, Serializer};
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, FromRow, SqliteConnection, SqlitePool};

use super::event_music::{EVENT_MUSIC_SQL, EventMusicAssignment, event_music_flags};
use super::export::MAX_EXPORT_BYTES;
use super::{DbCalendarEventRow, DbOverrideRow, DbWindowAttendeeRow};
use crate::recurrence::canonical::{
    Occurrence, StoredOverride, StoredTemplate, Template, Window, expand_each_template,
};
use crate::recurrence::rule::MAX_RULE_BYTES;
use crate::work_gate::WorkGate;
use ganbaru_civil_time as civil_time;

const MAX_TEMPLATES: usize = 10_000;
/// The frontend window parser rejects a payload above this many occurrences.
const MAX_WINDOW_OCCURRENCES: usize = 10_000;
const MAX_ID_BYTES: usize = 1_024;
/// Code points of title and location a window carries; the full text loads with the event.
const WINDOW_TEXT_CHARS: usize = 1_024;
/// Longest timestamp, zone, or repeat-until value a window admits.
const WINDOW_STRUCTURAL_CHARS: usize = 128;
/// Largest integer the frontend window parser accepts.
const WINDOW_MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const WINDOW_TEXT_BUDGET_BYTES: usize = 16 * 1024 * 1024;
const WINDOW_RECORD_BUDGET: usize = 100_000;
/// A template above this share of a budget is admitted only after every lighter template.
const HEAVY_TEMPLATE_DIVISOR: usize = 16;
const ROW_OVERHEAD_BYTES: usize = 64;
const SEQUENCE_STEP_BYTES: usize = 128;
const NOTIFICATION_ROW_BYTES: usize = 24;
const LIST_VALUE_OVERHEAD_BYTES: usize = 3;
/// The frontend window parser charges three bytes for each UTF-16 unit of text.
const FRONTEND_BYTES_PER_TEXT_UNIT: usize = 3;
const SECONDS_PER_DAY: f64 = 86_400.0;
static WINDOW_GATE: WorkGate = WorkGate::new();

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeWindowRequest {
    pub window_start_date: String,
    pub window_end_date: String,
    pub render_zone: String,
    #[serde(default)]
    pub include_total_event_count: bool,
}

/// One expanded occurrence for native readers. The window sends it as an [`OccurrenceRow`].
pub struct NativeOccurrence {
    pub template_id: String,
    pub id: String,
    pub recurring_parent_id: Option<String>,
    pub recurrence_date: String,
    pub start_time: String,
    pub end_time: String,
    pub override_id: Option<String>,
}

/// One occurrence as the window sends it: its template's index in `events`, 1 when it keeps the
/// template's own identity, its recurrence date, start, end, and its override's index in
/// `overrides`.
///
/// A recurring template repeats in every occurrence of a window, so the row names it by position
/// and the frontend derives the occurrence and parent ids from the template and recurrence date.
type OccurrenceRow<'a> = (usize, u8, &'a str, &'a str, &'a str, Option<usize>);

#[derive(Serialize)]
pub struct ExpansionDiagnostic {
    pub event_id: String,
    pub message: String,
}

pub struct NativeCalendarWindow {
    pub events: Vec<DbCalendarEventRow>,
    pub overrides: Vec<DbOverrideRow>,
    pub attendees: Vec<DbWindowAttendeeRow>,
    pub total_event_count: Option<i64>,
    pub occurrences: Vec<NativeOccurrence>,
    pub diagnostics: Vec<ExpansionDiagnostic>,
    /// Selected templates left out to keep the window inside its bounds.
    pub omitted_template_count: usize,
    /// Templates whose title or location the window carries shortened.
    pub shortened_text: Vec<ShortenedWindowText>,
}

/// Which window text of one template is shortened, so its full value loads with the event.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ShortenedWindowText {
    pub event_id: String,
    pub title: bool,
    pub location: bool,
}
impl_sqlite_from_row!(ShortenedWindowText {
    event_id,
    title,
    location
});

impl Serialize for NativeCalendarWindow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut window = serializer.serialize_struct("NativeCalendarWindow", 8)?;
        window.serialize_field("events", &self.events)?;
        window.serialize_field("overrides", &self.overrides)?;
        window.serialize_field("attendees", &self.attendees)?;
        window.serialize_field("total_event_count", &self.total_event_count)?;
        let occurrences = self.occurrence_rows().map_err(S::Error::custom)?;
        window.serialize_field("occurrences", &occurrences)?;
        window.serialize_field("diagnostics", &self.diagnostics)?;
        window.serialize_field("omitted_template_count", &self.omitted_template_count)?;
        window.serialize_field("shortened_text", &self.shortened_text)?;
        window.end()
    }
}

impl NativeCalendarWindow {
    /// Refers each occurrence to its template and override by position.
    ///
    /// Fails when an occurrence names a row the window does not hold or carries an identity other
    /// than the one its template and recurrence date give, since the frontend would then edit
    /// another occurrence.
    fn occurrence_rows(&self) -> Result<Vec<OccurrenceRow<'_>>, String> {
        let events: HashMap<&str, usize> = self
            .events
            .iter()
            .enumerate()
            .map(|(index, row)| (row.id.as_str(), index))
            .collect();
        let overrides: HashMap<&str, usize> = self
            .overrides
            .iter()
            .enumerate()
            .map(|(index, row)| (row.id.as_str(), index))
            .collect();
        self.occurrences
            .iter()
            .map(|row| {
                let template = row.template_id.as_str();
                let event = *events
                    .get(template)
                    .ok_or("Calendar occurrence has no template in its window")?;
                let original = row.recurring_parent_id.is_none();
                let canonical = if original {
                    row.id == template
                } else {
                    row.recurring_parent_id.as_deref() == Some(template)
                        && row.id == format!("{template}::{}", row.recurrence_date)
                };
                if !canonical {
                    return Err("Calendar occurrence identity is not canonical".to_owned());
                }
                let override_index = row
                    .override_id
                    .as_deref()
                    .map(|id| {
                        overrides
                            .get(id)
                            .copied()
                            .ok_or("Calendar occurrence has no override in its window")
                    })
                    .transpose()?;
                Ok((
                    event,
                    u8::from(original),
                    row.recurrence_date.as_str(),
                    row.start_time.as_str(),
                    row.end_time.as_str(),
                    override_index,
                ))
            })
            .collect()
    }

    /// Removes templates with their children, occurrences, and diagnostics, so that every
    /// remaining row keeps a selected owner.
    fn remove_templates(&mut self, removed: &BTreeSet<String>) {
        self.events.retain(|row| !removed.contains(&row.id));
        self.overrides
            .retain(|row| !removed.contains(&row.parent_event_id));
        self.attendees
            .retain(|row| !removed.contains(&row.event_id));
        self.occurrences
            .retain(|row| !removed.contains(&row.template_id));
        self.diagnostics
            .retain(|row| !removed.contains(&row.event_id));
        self.shortened_text
            .retain(|row| !removed.contains(&row.event_id));
        self.omitted_template_count += removed.len();
    }

    /// Keeps the first occurrence of each identity, since the frontend rejects a repeated one, and
    /// reports the template that lost its occurrence.
    fn remove_repeated_occurrences(&mut self) {
        let mut seen = HashSet::new();
        let mut repeated = Vec::new();
        self.occurrences.retain(|row| {
            let unique = seen.insert(row.id.clone());
            if !unique {
                repeated.push(ExpansionDiagnostic {
                    event_id: row.template_id.clone(),
                    message: format!("Occurrence identity {} is already in use", row.id),
                });
            }
            unique
        });
        self.diagnostics.append(&mut repeated);
    }

    /// Whether both the serialized payload and the frontend text charge fit their limit.
    fn fits_limits(&self) -> bool {
        let Ok(bytes) = super::export::bound_snapshot_output(self) else {
            return false;
        };
        // Serialized text is never shorter than its UTF-16 form, so most windows stop here.
        if bytes.saturating_mul(FRONTEND_BYTES_PER_TEXT_UNIT) <= MAX_EXPORT_BYTES {
            return true;
        }
        serde_json::to_value(self).is_ok_and(|value| {
            text_units(&value).saturating_mul(FRONTEND_BYTES_PER_TEXT_UNIT) <= MAX_EXPORT_BYTES
        })
    }

    /// Keeps only the occurrences that can hold one of the earliest
    /// [`NOTIFICATION_DELIVERY_CAP`] reminder deliveries after `now_ms`, with the templates and
    /// children they use.
    ///
    /// The Android scheduler keeps the earliest deliveries by fire time, so a delivery can be
    /// among them only when it fires no later than the cap-th delivery that certainly fires. The
    /// bounds are conservative: an all-day start is known only to within
    /// [`ALL_DAY_START_SLACK_MS`], and the scheduler reads its clock up to
    /// [`NOTIFICATION_READ_LAG_MS`] later. Whatever this keeps is a superset of what the scheduler
    /// keeps, so its scheduled set is the one the whole window gives.
    pub fn keep_earliest_deliveries(&mut self, now_ms: i64) {
        let events: HashMap<&str, &DbCalendarEventRow> = self
            .events
            .iter()
            .map(|row| (row.id.as_str(), row))
            .collect();
        let overrides: HashMap<&str, &DbOverrideRow> = self
            .overrides
            .iter()
            .map(|row| (row.id.as_str(), row))
            .collect();
        let bounds: Vec<DeliveryBounds> = self
            .occurrences
            .iter()
            .map(|occurrence| delivery_bounds(occurrence, &events, &overrides))
            .collect();
        let earliest_certain = now_ms.saturating_add(NOTIFICATION_READ_LAG_MS);
        let mut certain: Vec<i64> = bounds
            .iter()
            .filter_map(|bounds| match bounds {
                DeliveryBounds::Known(deadlines) => Some(deadlines),
                DeliveryBounds::Unknown => None,
            })
            .flatten()
            .filter(|(earliest, _)| *earliest >= earliest_certain)
            .map(|(_, latest)| *latest)
            .collect();
        if certain.len() < NOTIFICATION_DELIVERY_CAP {
            return;
        }
        let (_, cap_latest, _) = certain.select_nth_unstable(NOTIFICATION_DELIVERY_CAP - 1);
        let cutoff = (*cap_latest).max(earliest_certain.saturating_add(NOTIFICATION_MIN_FUTURE_MS));
        let oldest_kept = now_ms.saturating_sub(NOTIFICATION_CATCH_UP_MS);
        let mut keep = bounds.iter().map(|bounds| match bounds {
            DeliveryBounds::Unknown => true,
            DeliveryBounds::Known(deadlines) => deadlines
                .iter()
                .any(|(earliest, latest)| *earliest <= cutoff && *latest >= oldest_kept),
        });
        self.occurrences.retain(|_| keep.next().unwrap_or(true));
        let used: HashSet<String> = self
            .occurrences
            .iter()
            .map(|row| row.template_id.clone())
            .collect();
        self.events.retain(|row| used.contains(&row.id));
        self.overrides
            .retain(|row| used.contains(&row.parent_event_id));
        self.attendees.retain(|row| used.contains(&row.event_id));
        self.shortened_text
            .retain(|row| used.contains(&row.event_id));
    }
}

/// Most reminder deliveries the Android scheduler keeps: `MAX_NATIVE_DELIVERIES` in
/// `mobile-calendar-notifications.ts`.
pub const NOTIFICATION_DELIVERY_CAP: usize = 256;
/// How long past its time the scheduler still delivers a reminder: `STARTUP_CATCH_UP_MS`.
const NOTIFICATION_CATCH_UP_MS: i64 = 2_500;
/// The earliest the scheduler sets a delivery after its clock: `MIN_FUTURE_SCHEDULE_MS`.
const NOTIFICATION_MIN_FUTURE_MS: i64 = 750;
/// How much later than this read the scheduler may read its own clock.
const NOTIFICATION_READ_LAG_MS: i64 = 5 * 60_000;
/// How far an all-day start the scheduler reads as local midnight can be from the window's UTC
/// start of that day.
const ALL_DAY_START_SLACK_MS: i64 = 2 * 86_400_000;
/// Largest reminder offset the scheduler accepts: `Number.MAX_SAFE_INTEGER` minutes.
const MAX_NOTIFICATION_OFFSET_MINUTES: i64 = WINDOW_MAX_SAFE_INTEGER;

/// The earliest and latest time each reminder of an occurrence can fire.
enum DeliveryBounds {
    /// One pair per distinct reminder offset; empty when the scheduler delivers nothing.
    Known(Vec<(i64, i64)>),
    /// The occurrence cannot be bounded, so it is always kept.
    Unknown,
}

/// The reminder bounds of one occurrence as the scheduler reads it: nothing for a cancelled
/// occurrence, and one delivery per distinct offset that is a whole number of minutes at or
/// after zero.
fn delivery_bounds(
    occurrence: &NativeOccurrence,
    events: &HashMap<&str, &DbCalendarEventRow>,
    overrides: &HashMap<&str, &DbOverrideRow>,
) -> DeliveryBounds {
    let Some(event) = events.get(occurrence.template_id.as_str()) else {
        return DeliveryBounds::Unknown;
    };
    let override_status = occurrence
        .override_id
        .as_deref()
        .and_then(|id| overrides.get(id))
        .and_then(|row| row.status.as_deref())
        .filter(|status| matches!(*status, "confirmed" | "tentative" | "cancelled"));
    if override_status.unwrap_or(&event.status) == "cancelled" {
        return DeliveryBounds::Known(Vec::new());
    }
    let Some(text) = event.notifications.as_deref() else {
        return DeliveryBounds::Known(Vec::new());
    };
    let Ok(offsets) = serde_json::from_str::<Vec<i64>>(text) else {
        return DeliveryBounds::Unknown;
    };
    // The scheduler drops the whole list when one value is not a safe integer.
    if offsets
        .iter()
        .any(|minutes| minutes.unsigned_abs() > MAX_NOTIFICATION_OFFSET_MINUTES.unsigned_abs())
    {
        return DeliveryBounds::Known(Vec::new());
    }
    let Ok(start) = DateTime::parse_from_rfc3339(&occurrence.start_time) else {
        return DeliveryBounds::Unknown;
    };
    let start_ms = start.timestamp_millis();
    let slack = if event.all_day == 1 {
        ALL_DAY_START_SLACK_MS
    } else {
        0
    };
    let offsets: BTreeSet<i64> = offsets
        .into_iter()
        .filter(|minutes| (0..=MAX_NOTIFICATION_OFFSET_MINUTES).contains(minutes))
        .collect();
    DeliveryBounds::Known(
        offsets
            .into_iter()
            .map(|minutes| {
                let deadline = start_ms.saturating_sub(minutes.saturating_mul(60_000));
                (
                    deadline.saturating_sub(slack),
                    deadline.saturating_add(slack),
                )
            })
            .collect(),
    )
}

/// UTF-16 units across every string value of a serialized window.
fn text_units(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => text.encode_utf16().count(),
        serde_json::Value::Array(values) => values.iter().map(text_units).sum(),
        serde_json::Value::Object(fields) => fields.values().map(text_units).sum(),
        _ => 0,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowPurpose {
    Render,
    Focus,
    Notifications,
    Music,
}

#[derive(Serialize)]
struct Selection {
    start_date: String,
    end_date: String,
    start_utc: String,
    end_exclusive_utc: String,
    minimum_home_offset_days: f64,
    maximum_home_offset_days: f64,
    purpose: WindowPurpose,
}

/// The window columns of a template, except its shortened title and location.
const EVENT_COLUMNS_SQL: &str = r#"
           ce.id, ce.start_time, ce.end_time, ce.timezone,
           ce.calendar_id, ce.project_id,
           CASE WHEN ce.project_id IS NULL THEN ce.project_group_id END AS project_group_id,
           ce.environment_id, ce.playlist_id, ce.music_output_device, ce.color, ce.rrule,
           NULL AS notifications, NULL AS exceptions, ce.repeat_until,
           ce.all_day, ce.transparency, ce.status,
           CASE WHEN ce.url <> '' THEN 1 ELSE 0 END AS has_call_link,
           ce.meeting_enabled, 0 AS has_music_playlist, 0 AS has_soundscape,
           ce.local_rsvp_status, ce.created_at,
           NULL AS rdate,
           pc.rhythm_kind, pc.rhythm_source, pc.preset_key,
           pcc.focus_duration_minutes AS count_focus_duration_minutes,
           pcc.short_break_minutes AS count_short_break_minutes,
           pcc.long_break_minutes AS count_long_break_minutes,
           pcc.long_break_after_focus_count AS count_long_break_after_focus_count,
           (SELECT '[' || group_concat(step_json) || ']' FROM (
             SELECT json_object('focusDurationMinutes', pcss.focus_duration_minutes,
               'breakPhase', pcss.break_phase, 'breakDurationMinutes', pcss.break_duration_minutes) AS step_json
             FROM calendar_event_pomodoro_config_sequence_steps pcss WHERE pcss.event_id = ce.id ORDER BY pcss.step_index
           )) AS sequence_steps,
           pc.idle_timeout_minutes
"#;

/// Every template a window selects. `?1` is the serialized selection.
///
/// Each branch of the candidate union reads through an index: recurring templates through the
/// partial index of templates with a rule, templates with recurrence dates or overrides through
/// the keys of those tables, single all-day events by the date of their end, and single timed
/// events by the julian day of their end. `all_day` only holds 0 or 1.
const SELECTED_SOURCE_SQL: &str = r#"
    FROM calendar_events ce
    LEFT JOIN calendar_event_pomodoro_configs pc ON pc.event_id = ce.id
    LEFT JOIN calendar_event_pomodoro_config_count_rhythms pcc ON pcc.event_id = ce.id
    WHERE ce.id IN (
      SELECT id FROM calendar_events WHERE rrule IS NOT NULL AND rrule <> ''
      UNION SELECT event_id FROM calendar_event_rdates
      UNION SELECT parent_event_id FROM calendar_event_overrides
      UNION SELECT id FROM calendar_events WHERE all_day = 1
        AND substr(end_time, 1, 10) >= json_extract(?1, '$.start_date')
        AND substr(start_time, 1, 10) <= json_extract(?1, '$.end_date')
      UNION SELECT id FROM calendar_events WHERE all_day = 0
        AND julianday(end_time) >= julianday(json_extract(?1, '$.start_utc'))
            + json_extract(?1, '$.minimum_home_offset_days')
        AND julianday(start_time) < julianday(json_extract(?1, '$.end_exclusive_utc'))
            + json_extract(?1, '$.maximum_home_offset_days')
    )
    AND (json_extract(?1, '$.purpose') <> 'focus' OR pc.event_id IS NOT NULL)
    AND (json_extract(?1, '$.purpose') <> 'music' OR
         (pc.event_id IS NULL AND ce.all_day = 0 AND ce.status <> 'cancelled'))
    AND (json_extract(?1, '$.purpose') <> 'notifications' OR EXISTS (
      SELECT 1 FROM calendar_event_notifications n WHERE n.event_id = ce.id
    ))
"#;

/// The SQL sum of the stored bytes of each column.
fn stored_bytes_sql(columns: &[&str]) -> String {
    columns
        .iter()
        .map(|column| format!("COALESCE(length(CAST({column} AS BLOB)), 0)"))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// A window column truncated to the text a window carries.
fn window_text_sql(column: &str) -> String {
    format!("substr({column}, 1, {WINDOW_TEXT_CHARS})")
}

/// Price every selected template with what it owns, then admit a prefix of them, lightest tier
/// first, so that a flood of templates cannot displace honest ones or fail the read. A template
/// the frontend cannot represent is never admitted, and neither are the ones past a budget.
/// Children are priced with the selection as the outer loop (`CROSS JOIN` fixes the order), so
/// each child table is searched by its key per selected template rather than walked whole.
fn admission_sql() -> String {
    let id_bytes = stored_bytes_sql(&["ce.id"]);
    let rule_bytes = stored_bytes_sql(&["ce.rrule"]);
    let override_id_bytes = stored_bytes_sql(&["o.id"]);
    let event_bytes = stored_bytes_sql(&[
        "ce.id",
        &window_text_sql("ce.title"),
        &window_text_sql("ce.location"),
        "ce.start_time",
        "ce.end_time",
        "ce.timezone",
        "ce.calendar_id",
        "ce.project_id",
        "ce.project_group_id",
        "ce.environment_id",
        "ce.playlist_id",
        "ce.music_output_device",
        "ce.rrule",
        "ce.repeat_until",
        "ce.transparency",
        "ce.status",
        "ce.local_rsvp_status",
        "ce.created_at",
        "pc.rhythm_kind",
        "pc.rhythm_source",
        "pc.preset_key",
    ]);
    let override_bytes = stored_bytes_sql(&[
        "o.id",
        "o.parent_event_id",
        "o.recurrence_id",
        "o.recurrence_range",
        "o.title",
        "o.start_time",
        "o.end_time",
        "o.status",
        "o.transparency",
    ]);
    let sequence_steps = "(SELECT COUNT(*) FROM calendar_event_pomodoro_config_sequence_steps pcss
                           WHERE pcss.event_id = ce.id)";
    let attendee_bytes = stored_bytes_sql(&["a.event_id", "a.email", "a.status"]);
    let exdate_bytes = stored_bytes_sql(&["x.occurrence_date"]);
    let rdate_bytes = stored_bytes_sql(&["r.occurrence_start"]);
    let heavy_bytes = WINDOW_TEXT_BUDGET_BYTES / HEAVY_TEMPLATE_DIVISOR;
    let heavy_records = WINDOW_RECORD_BUDGET / HEAVY_TEMPLATE_DIVISOR;
    format!(
        r#"
    WITH selected AS MATERIALIZED (
      SELECT ce.id, ce.start_time,
        (COALESCE(ce.rrule, '') = ''
          AND NOT EXISTS (SELECT 1 FROM calendar_event_rdates r WHERE r.event_id = ce.id)
          AND NOT EXISTS (SELECT 1 FROM calendar_event_overrides o WHERE o.parent_event_id = ce.id)
        ) AS simple,
        ({id_bytes} > {MAX_ID_BYTES}
          OR {rule_bytes} > {MAX_RULE_BYTES}
          OR length(ce.timezone) > {WINDOW_STRUCTURAL_CHARS}
          OR length(ce.start_time) > {WINDOW_STRUCTURAL_CHARS}
          OR length(ce.end_time) > {WINDOW_STRUCTURAL_CHARS}
          OR COALESCE(length(ce.repeat_until), 0) > {WINDOW_STRUCTURAL_CHARS}
          OR COALESCE(pc.idle_timeout_minutes, 0) > {WINDOW_MAX_SAFE_INTEGER}
          OR COALESCE(pcc.focus_duration_minutes, 0) > {WINDOW_MAX_SAFE_INTEGER}
          OR COALESCE(pcc.short_break_minutes, 0) > {WINDOW_MAX_SAFE_INTEGER}
          OR COALESCE(pcc.long_break_minutes, 0) > {WINDOW_MAX_SAFE_INTEGER}
          OR COALESCE(pcc.long_break_after_focus_count, 0) > {WINDOW_MAX_SAFE_INTEGER}
          OR EXISTS (SELECT 1 FROM calendar_event_overrides o
                     WHERE o.parent_event_id = ce.id AND {override_id_bytes} > {MAX_ID_BYTES})
        ) AS rejected,
        1 + {sequence_steps} AS records,
        {ROW_OVERHEAD_BYTES} + {event_bytes} + {sequence_steps} * {SEQUENCE_STEP_BYTES} AS bytes
      {SELECTED_SOURCE_SQL}
    ),
    owned(event_id, records, bytes) AS (
      SELECT o.parent_event_id, 1, {ROW_OVERHEAD_BYTES} + {override_bytes}
        FROM selected s CROSS JOIN calendar_event_overrides o ON o.parent_event_id = s.id
      UNION ALL
      SELECT a.event_id, 1, {ROW_OVERHEAD_BYTES} + {attendee_bytes}
        FROM selected s CROSS JOIN calendar_event_attendees a ON a.event_id = s.id
        WHERE json_extract(?1, '$.purpose') = 'render'
      UNION ALL
      SELECT n.event_id, 1, {NOTIFICATION_ROW_BYTES}
        FROM selected s CROSS JOIN calendar_event_notifications n ON n.event_id = s.id
      UNION ALL
      SELECT x.event_id, 1, {LIST_VALUE_OVERHEAD_BYTES} + {exdate_bytes}
        FROM selected s CROSS JOIN calendar_event_exdates x ON x.event_id = s.id
      UNION ALL
      SELECT r.event_id, 1, {LIST_VALUE_OVERHEAD_BYTES} + {rdate_bytes}
        FROM selected s CROSS JOIN calendar_event_rdates r ON r.event_id = s.id
    ),
    totals AS (
      SELECT event_id, SUM(records) AS records, SUM(bytes) AS bytes FROM owned GROUP BY event_id
    ),
    priced AS (
      SELECT s.id, s.start_time, s.simple,
             s.records + COALESCE(t.records, 0) AS records,
             s.bytes + COALESCE(t.bytes, 0) AS bytes
      FROM selected s LEFT JOIN totals t ON t.event_id = s.id
      WHERE NOT s.rejected
    ),
    tiered AS (
      SELECT id, start_time, records, bytes,
             CASE WHEN bytes > {heavy_bytes} OR records > {heavy_records} THEN 2
                  WHEN simple THEN 0 ELSE 1 END AS tier
      FROM priced
    ),
    running AS (
      SELECT id, ROW_NUMBER() OVER prefix AS position,
             SUM(bytes) OVER prefix AS total_bytes,
             SUM(records) OVER prefix AS total_records
      FROM tiered
      WINDOW prefix AS (ORDER BY tier, start_time, id)
    ),
    admitted AS (
      SELECT id, position FROM running
      WHERE position <= {MAX_TEMPLATES}
        AND total_bytes <= {WINDOW_TEXT_BUDGET_BYTES}
        AND total_records <= {WINDOW_RECORD_BUDGET}
    )
    SELECT (SELECT json_group_array(id ORDER BY position) FROM admitted) AS ids,
           (SELECT COUNT(*) FROM selected) - (SELECT COUNT(*) FROM admitted) AS omitted
    "#
    )
}

fn admitted_events_sql() -> String {
    format!(
        "SELECT {title} AS title, {location} AS location, {EVENT_COLUMNS_SQL}
         FROM json_each(?1) admitted
         JOIN calendar_events ce ON ce.id = admitted.value
         LEFT JOIN calendar_event_pomodoro_configs pc ON pc.event_id = ce.id
         LEFT JOIN calendar_event_pomodoro_config_count_rhythms pcc ON pcc.event_id = ce.id
         ORDER BY admitted.key",
        title = window_text_sql("ce.title"),
        location = window_text_sql("ce.location"),
    )
}

/// Flags each admitted template whose title or location is longer than the window carries.
/// SQLite `length` counts characters of text as `substr` does.
fn shortened_text_sql() -> String {
    format!(
        "SELECT ce.id AS event_id,
                length(ce.title) > {WINDOW_TEXT_CHARS} AS title,
                COALESCE(length(ce.location), 0) > {WINDOW_TEXT_CHARS} AS location
         FROM json_each(?1) admitted
         JOIN calendar_events ce ON ce.id = admitted.value
         WHERE length(ce.title) > {WINDOW_TEXT_CHARS}
            OR COALESCE(length(ce.location), 0) > {WINDOW_TEXT_CHARS}
         ORDER BY admitted.key"
    )
}

/// Reads the rows of the admitted templates. Admission has already priced them.
async fn read_rows<T>(
    connection: &mut SqliteConnection,
    ids: &str,
    sql: &str,
) -> Result<Vec<T>, String>
where
    for<'row> T: FromRow<'row, SqliteRow> + Send + Unpin,
{
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(&mut *connection)
        .await
        .map_err(|error| format!("read native Calendar window rows: {error}"))
}

struct WindowAdmission {
    ids: String,
    omitted: i64,
}
impl_sqlite_from_row!(WindowAdmission { ids, omitted });

struct ProjectionField {
    event_id: String,
    field: String,
    value: String,
}
impl_sqlite_from_row!(ProjectionField {
    event_id,
    field,
    value
});

pub struct WindowSource {
    events: Vec<DbCalendarEventRow>,
    overrides: Vec<DbOverrideRow>,
    attendees: Vec<DbWindowAttendeeRow>,
    total_event_count: Option<i64>,
    omitted_template_count: usize,
    shortened_text: Vec<ShortenedWindowText>,
}

pub(crate) fn utc(epoch_ms: i64) -> Result<String, String> {
    DateTime::<Utc>::from_timestamp_millis(epoch_ms)
        .map(|value| value.to_rfc3339_opts(SecondsFormat::Millis, true))
        .ok_or_else(|| "Calendar instant is outside its UTC range".into())
}

/// Authorize first, capture a read snapshot, and release SQLite before CPU expansion.
///
/// A notification window keeps the occurrences of the earliest reminder deliveries after
/// `notifications_now_ms`, or after the wall clock at expansion when it is `None`.
pub(super) async fn load(
    pool: &SqlitePool,
    request: NativeWindowRequest,
    purpose: WindowPurpose,
    notifications_now_ms: Option<i64>,
) -> Result<NativeCalendarWindow, String> {
    let permit = WINDOW_GATE
        .acquire()
        .await
        .map_err(|_| "The Calendar window gate is closed")?;
    let notifications = matches!(purpose, WindowPurpose::Notifications);
    let window = Window::new(
        &request.window_start_date,
        &request.window_end_date,
        &civil_time::zone(&request.render_zone)?,
    )?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| format!("begin native Calendar window: {error}"))?;
    let source = read(&mut tx, &window, purpose, request.include_total_event_count).await?;
    tx.commit()
        .await
        .map_err(|error| format!("finish native Calendar window snapshot: {error}"))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut expanded = source.expand(&window)?;
        if notifications {
            expanded.keep_earliest_deliveries(notifications_now_ms.unwrap_or_else(epoch_now_ms));
        }
        Ok(expanded)
    })
    .await
    .map_err(|error| format!("native Calendar expansion worker: {error}"))?
}

/// The wall clock in Unix milliseconds, or zero when it reads before the epoch.
fn epoch_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}
/// The serialized selection `SELECTED_SOURCE_SQL` reads as `?1`.
///
/// SQLite treats offset-free labels as UTC, whereas canonical expansion resolves them in their
/// home zone. This prefilter must admit every possible supported offset; native expansion then
/// applies the exact viewport.
fn selection(window: &Window, purpose: WindowPurpose) -> Result<String, String> {
    serde_json::to_string(&Selection {
        start_date: window.start_date.to_string(),
        end_date: window.end_date.to_string(),
        start_utc: utc(window.start_ms)?,
        end_exclusive_utc: utc(window.end_exclusive_ms)?,
        minimum_home_offset_days: f64::from(jiff::tz::Offset::MIN.seconds()) / SECONDS_PER_DAY,
        maximum_home_offset_days: f64::from(jiff::tz::Offset::MAX.seconds()) / SECONDS_PER_DAY,
        purpose,
    })
    .map_err(|error| error.to_string())
}

/// Reuse the accepted transaction for Focus admission, with no pool re-entry.
pub async fn read(
    connection: &mut SqliteConnection,
    window: &Window,
    purpose: WindowPurpose,
    include_total: bool,
) -> Result<WindowSource, String> {
    let render = matches!(purpose, WindowPurpose::Render);
    let selection = selection(window, purpose)?;
    let admission: WindowAdmission = sqlx::query_as(AssertSqlSafe(admission_sql()))
        .bind(&selection)
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| format!("admit native Calendar templates: {error}"))?;
    let omitted_template_count = usize::try_from(admission.omitted)
        .map_err(|_| "Invalid omitted Calendar template count")?;
    let ids = admission.ids;
    let total_event_count = if include_total {
        Some(
            sqlx::query_scalar("SELECT COUNT(*) FROM calendar_events")
                .fetch_one(&mut *connection)
                .await
                .map_err(|error| format!("count native Calendar events: {error}"))?,
        )
    } else {
        None
    };
    // Native Focus and Music poll empty windows too. No selected parent means
    // there are no children to read or statement plans to retain for this window.
    if ids == "[]" {
        return Ok(WindowSource {
            events: Vec::new(),
            overrides: Vec::new(),
            attendees: Vec::new(),
            total_event_count,
            omitted_template_count,
            shortened_text: Vec::new(),
        });
    }
    let mut events: Vec<DbCalendarEventRow> =
        read_rows(connection, &ids, &admitted_events_sql()).await?;
    let shortened_text: Vec<ShortenedWindowText> =
        read_rows(connection, &ids, &shortened_text_sql()).await?;
    let overrides: Vec<DbOverrideRow> = read_rows(connection, &ids,
        "SELECT id, parent_event_id, recurrence_id, recurrence_range, title, start_time, end_time, color, status, transparency
         FROM calendar_event_overrides WHERE parent_event_id IN (SELECT value FROM json_each(?1))
         ORDER BY parent_event_id, recurrence_id, id",
    ).await?;
    let attendees = if !render {
        Vec::new()
    } else {
        read_rows(
            connection,
            &ids,
            "SELECT event_id, email, status FROM calendar_event_attendees
             WHERE event_id IN (SELECT value FROM json_each(?1)) ORDER BY event_id, sort_order, id",
        )
        .await?
    };
    if render {
        let assignments: Vec<EventMusicAssignment> =
            read_rows(connection, &ids, EVENT_MUSIC_SQL).await?;
        let mut by_event: BTreeMap<&str, Vec<&EventMusicAssignment>> = BTreeMap::new();
        for row in &assignments {
            by_event.entry(&row.owner_id).or_default().push(row);
        }
        for event in &mut events {
            let Some(rows) = by_event.get(event.id.as_str()) else {
                continue;
            };
            let flags = event_music_flags(rows.iter().copied(), event.rhythm_kind.is_some());
            event.has_music_playlist = i64::from(flags.playlist);
            event.has_soundscape = i64::from(flags.soundscape);
        }
    }
    let mut fields: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (table, field, column, order) in [
        (
            "calendar_event_notifications",
            "notifications",
            "offset_minutes",
            "sort_order",
        ),
        (
            "calendar_event_exdates",
            "exceptions",
            "occurrence_date",
            "occurrence_date",
        ),
        (
            "calendar_event_rdates",
            "rdate",
            "occurrence_start",
            "occurrence_start",
        ),
    ] {
        let rows: Vec<ProjectionField> = read_rows(
            connection,
            &ids,
            &format!(
                "SELECT event_id, '{field}' AS field, CAST({column} AS TEXT) AS value FROM {table}
             WHERE event_id IN (SELECT value FROM json_each(?1)) ORDER BY event_id, {order}, id"
            ),
        )
        .await?;
        for row in rows {
            fields
                .entry((row.event_id, row.field))
                .or_default()
                .push(row.value);
        }
    }
    for event in &mut events {
        if let Some(values) = fields.remove(&(event.id.clone(), "notifications".into())) {
            let numbers = values
                .iter()
                .map(|value| value.parse::<i64>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("invalid Calendar notification offset: {error}"))?;
            event.notifications =
                Some(serde_json::to_string(&numbers).map_err(|error| error.to_string())?);
        }
        event.exceptions = fields
            .remove(&(event.id.clone(), "exceptions".into()))
            .map(|values| serde_json::to_string(&values))
            .transpose()
            .map_err(|error| error.to_string())?;
        event.rdate = fields
            .remove(&(event.id.clone(), "rdate".into()))
            .map(|values| serde_json::to_string(&values))
            .transpose()
            .map_err(|error| error.to_string())?;
    }
    Ok(WindowSource {
        events,
        overrides,
        attendees,
        total_event_count,
        omitted_template_count,
        shortened_text,
    })
}

impl WindowSource {
    /// Reuse canonical expansion for bounded prepared rows without staging SQL writes.
    /// Prepared rows carry their full title and location, so nothing is shortened.
    pub(crate) fn from_prepared(
        events: Vec<DbCalendarEventRow>,
        overrides: Vec<DbOverrideRow>,
        attendees: Vec<DbWindowAttendeeRow>,
    ) -> Self {
        Self {
            events,
            overrides,
            attendees,
            total_event_count: None,
            omitted_template_count: 0,
            shortened_text: Vec::new(),
        }
    }

    /// Expands the admitted templates, omitting whichever ones would break a window bound.
    /// Templates go in admission order, so the last admitted are the first omitted.
    pub fn expand(self, window: &Window) -> Result<NativeCalendarWindow, String> {
        let mut templates = Vec::new();
        let mut indices = Vec::new();
        let mut diagnostics = Vec::new();
        let mut grouped_overrides: BTreeMap<&str, Vec<&DbOverrideRow>> = BTreeMap::new();
        for row in &self.overrides {
            grouped_overrides
                .entry(&row.parent_event_id)
                .or_default()
                .push(row);
        }
        for (index, event) in self.events.iter().enumerate() {
            match template_for(event, grouped_overrides.get(event.id.as_str())) {
                Ok(template) => {
                    templates.push(template);
                    indices.push(index);
                }
                Err(message) => diagnostics.push(ExpansionDiagnostic {
                    event_id: event.id.clone(),
                    message,
                }),
            }
        }
        let mut occurrences = Vec::new();
        let mut over_occurrence_limit = BTreeSet::new();
        for (index, expanded) in indices
            .into_iter()
            .zip(expand_each_template(&templates, window))
        {
            let event = &self.events[index];
            let overrides = grouped_overrides.get(event.id.as_str());
            match expanded.and_then(|expanded| native_occurrences(event, overrides, expanded)) {
                Ok(values) if occurrences.len() + values.len() > MAX_WINDOW_OCCURRENCES => {
                    over_occurrence_limit.insert(event.id.clone());
                }
                Ok(values) => occurrences.extend(values),
                Err(message) => diagnostics.push(ExpansionDiagnostic {
                    event_id: event.id.clone(),
                    message,
                }),
            }
        }
        occurrences.sort_by(|left, right| {
            left.start_time
                .cmp(&right.start_time)
                .then_with(|| left.id.cmp(&right.id))
        });
        let mut snapshot = NativeCalendarWindow {
            events: self.events,
            overrides: self.overrides,
            attendees: self.attendees,
            total_event_count: self.total_event_count,
            occurrences,
            diagnostics,
            omitted_template_count: self.omitted_template_count,
            shortened_text: self.shortened_text,
        };
        snapshot.remove_templates(&over_occurrence_limit);
        snapshot.remove_repeated_occurrences();
        // Escaped text can outgrow what admission charged for it. Each pass removes a quarter of
        // the templates, so the number of serializations stays logarithmic.
        while !snapshot.events.is_empty() && !snapshot.fits_limits() {
            let kept = snapshot.events.len() - snapshot.events.len().div_ceil(4);
            let removed = snapshot.events[kept..]
                .iter()
                .map(|event| event.id.clone())
                .collect();
            snapshot.remove_templates(&removed);
        }
        super::export::bound_snapshot_output(&snapshot)?;
        snapshot.events.sort_by(|left, right| {
            (&left.start_time, &left.id).cmp(&(&right.start_time, &right.id))
        });
        Ok(snapshot)
    }
}

/// Decodes one stored event and its overrides into a canonical template.
fn template_for(
    event: &DbCalendarEventRow,
    overrides: Option<&Vec<&DbOverrideRow>>,
) -> Result<Template, String> {
    let exclusions = parse_list(event.exceptions.as_deref())?;
    let additions = parse_list(event.rdate.as_deref())?;
    let overrides = overrides
        .into_iter()
        .flatten()
        .map(|row| StoredOverride {
            recurrence_id: row.recurrence_id.clone(),
            start: row.start_time.clone(),
            end: row.end_time.clone(),
            cancelled: row.status.as_deref() == Some("cancelled"),
            this_and_future: row.recurrence_range.as_deref() == Some("this-and-future"),
        })
        .collect();
    Template::from_stored(StoredTemplate {
        id: &event.id,
        start: &event.start_time,
        end: &event.end_time,
        home_zone: &event.timezone,
        all_day: event.all_day == 1,
        rrule: event.rrule.as_deref(),
        repeat_until: event.repeat_until.as_deref(),
        exceptions: &exclusions,
        rdates: &additions,
        overrides,
    })
}

/// Converts one template's expansion into window occurrences linked to their override rows.
fn native_occurrences(
    event: &DbCalendarEventRow,
    overrides: Option<&Vec<&DbOverrideRow>>,
    expanded: Vec<Occurrence>,
) -> Result<Vec<NativeOccurrence>, String> {
    expanded
        .into_iter()
        .map(|occurrence| {
            let override_id = occurrence
                .override_index
                .and_then(|index| overrides.and_then(|values| values.get(index)))
                .map(|row| row.id.clone());
            Ok(NativeOccurrence {
                template_id: event.id.clone(),
                id: occurrence.id,
                recurring_parent_id: occurrence.parent_id,
                recurrence_date: occurrence.recurrence_date.to_string(),
                start_time: utc(occurrence.start_ms)?,
                end_time: utc(occurrence.end_ms)?,
                override_id,
            })
        })
        .collect()
}

fn parse_list(value: Option<&str>) -> Result<Vec<String>, String> {
    value
        .map(|value| {
            serde_json::from_str(value)
                .map_err(|error| format!("invalid canonical Calendar list: {error}"))
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

#[cfg(test)]
mod tests;
