//! Focus history and activity adapter: enumerated values and identifiers the column types cannot
//! express, and the hook that reports Focus changes so the app refreshes its native projections.

use std::collections::BTreeSet;

use ganbaru_sync_contracts::bounds::MAX_TEXT_FIELD_BYTES;
use ganbaru_sync_contracts::{Field, GroupId, TableId, Value};
use serde::Deserialize;
use sqlx::SqliteConnection;

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::codec;
use crate::hooks::{ChangeSink, HookFuture, Hooks, MaterializeHook};
use crate::manifest::TableSpec;
use crate::manifest::vault::focus::{
    ADAPTER, CONTROL_REQUESTS_TABLE, DEVICE_ACTIVITY_TABLE, DOMAIN, PAUSES, RUN_EVENTS_TABLE,
    RUNS_TABLE, SEGMENTS_TABLE, SEQUENCE_STEPS, activity_group, control_request_group,
    run_event_group, run_group, segment_group,
};

/// Most characters of a free text column: a title, date, occurrence id, or reason.
pub const MAX_TEXT_CHARS: usize = MAX_TEXT_FIELD_BYTES;

/// Most characters of an enumerated value.
pub const MAX_ENUM_CHARS: usize = 32;

/// Most steps of a sequence rhythm.
pub const MAX_RHYTHM_STEPS: usize = 12;

/// Most pauses Focus keeps on one segment.
pub const MAX_SEGMENT_PAUSES: usize = 1024;

/// Most phases of its open run a device publishes with its activity.
pub const MAX_ACTIVITY_SEGMENTS: usize = 64;

/// Most characters of the published phases of an open run.
pub const MAX_ACTIVITY_SEGMENTS_CHARS: usize = 64 * 1024;

/// Most characters of the document that lets another device follow an open run.
pub const MAX_ACTIVITY_COMPANION_CHARS: usize = 16 * 1024;

/// Change topic of every Focus table, so the app refreshes Focus once per apply.
pub const TOPIC: &str = "focus";

/// Values the Focus schema allows for each enumerated column.
pub mod allowed {
    /// `pomodoro_runs.end_reason`.
    pub const RUN_END_REASONS: &[&str] = &[
        "completed",
        "stopped",
        "interrupted",
        "reconfigured",
        "block_transition",
    ];
    /// `pomodoro_runs.rhythm_kind`.
    pub const RHYTHM_KINDS: &[&str] = &["count", "sequence"];
    /// `pomodoro_runs.rhythm_source`.
    pub const RHYTHM_SOURCES: &[&str] = &["preset", "custom"];
    /// `pomodoro_runs.preset_key`.
    pub const PRESET_KEYS: &[&str] = &["adaptive", "creative", "balanced", "deep", "extended"];
    /// `pomodoro_runs.start_trigger`.
    pub const START_TRIGGERS: &[&str] = &[
        "manual",
        "block_auto",
        "block_transition",
        "reconfigure",
        "crash_recovery",
    ];
    /// `pomodoro_segments.phase` and `pomodoro_run_events.phase`.
    pub const PHASES: &[&str] = &["focus", "short_break", "long_break"];
    /// `pomodoro_run_sequence_steps.break_phase`.
    pub const BREAK_PHASES: &[&str] = &["short_break", "long_break"];
    /// `pomodoro_segments.status` of a published segment. A segment replicates only with its
    /// closed run, and closing a run ends its active segment in the same transaction.
    pub const PUBLISHED_SEGMENT_STATUSES: &[&str] = &["completed", "interrupted"];
    /// Status of a phase of an open run, as `pomodoro_device_activity.segments_json` holds it.
    pub const ACTIVITY_SEGMENT_STATUSES: &[&str] = &["active", "completed", "interrupted"];
    /// `pomodoro_segments.end_reason`.
    pub const SEGMENT_END_REASONS: &[&str] = &[
        "completed",
        "stopped",
        "skipped_by_user",
        "event_expired",
        "focus_failed",
        "reconfigured",
        "block_transition",
        "crash_recovery",
    ];
    /// `pomodoro_pauses.reason`.
    pub const PAUSE_REASONS: &[&str] = &["idle", "manual", "suspend"];
    /// `pomodoro_run_events.event_type`.
    pub const RUN_EVENT_TYPES: &[&str] = &[
        "start",
        "phase_start",
        "phase_complete",
        "pause_start",
        "pause_end",
        "idle_detected",
        "focus_failed",
        "suspend_detected",
        "skip_break",
        "extend_focus",
        "go_to_break_now",
        "start_focus_now",
        "reconfigure",
        "block_transition",
        "stop",
        "complete",
        "crash_recovery",
    ];
    /// `pomodoro_device_activity.state`.
    pub const ACTIVITY_STATES: &[&str] = &["idle", "focus", "short_break", "long_break", "paused"];
    /// Activity states of a device with an open run.
    pub const RUNNING_ACTIVITY_STATES: &[&str] = &["focus", "short_break", "long_break", "paused"];
    /// `pomodoro_control_requests.intent`, the kinds of Focus command that act on an open run.
    pub const CONTROL_INTENTS: &[&str] = &[
        "pause",
        "resume",
        "stop",
        "advance",
        "skip_break",
        "extend_break",
        "extend_focus",
    ];
}

fn one_of(field: &Field, allowed: &[&str], what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Text(text) if allowed.contains(&text.as_str()) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

fn optional_one_of(
    field: &Field,
    allowed: &[&str],
    what: &'static str,
) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        field => one_of(field, allowed, what),
    }
}

/// A null or non-blank text, as the schema requires of optional identifiers.
fn optional_non_blank(field: &Field, what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        Field::Text(text) if !text.trim().is_empty() => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

fn fields<'a, const N: usize>(
    value: &'a Value,
    what: &'static str,
) -> Result<&'a [Field; N], AdapterError> {
    value.fields().try_into().map_err(|_| AdapterError(what))
}

fn validate_run(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == run_group::PLAN {
        let [_, _, _, _, kind, source, preset, _, _, trigger, _] = fields(value, "focus run plan")?;
        one_of(kind, allowed::RHYTHM_KINDS, "focus rhythm kind")?;
        one_of(source, allowed::RHYTHM_SOURCES, "focus rhythm source")?;
        optional_one_of(preset, allowed::PRESET_KEYS, "focus preset")?;
        one_of(trigger, allowed::START_TRIGGERS, "focus start trigger")
    } else if group == run_group::OUTCOME {
        let [_, _, reason, _] = fields(value, "focus run outcome")?;
        optional_one_of(reason, allowed::RUN_END_REASONS, "focus run end reason")
    } else if group == run_group::RHYTHM {
        let [_, Field::Blob(steps)] = fields(value, "focus run rhythm")? else {
            return Err(AdapterError("focus run rhythm"));
        };
        let rows = codec::decode(&SEQUENCE_STEPS, steps)
            .map_err(|_| AdapterError("focus sequence steps"))?;
        rows.iter().try_for_each(|row| match row.fields.as_slice() {
            [_, phase, _] => one_of(phase, allowed::BREAK_PHASES, "focus break phase"),
            _ => Err(AdapterError("focus sequence steps")),
        })
    } else if group == run_group::CALENDAR_LINK {
        let [_, occurrence, date, _, _] = fields(value, "focus calendar link")?;
        optional_non_blank(occurrence, "focus occurrence")?;
        optional_non_blank(date, "focus occurrence date")
    } else {
        Ok(())
    }
}

fn validate_segment(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == segment_group::PHASE {
        let [_, phase, _, _, _, _, status, reason, _, _, _] = fields(value, "focus segment")?;
        one_of(phase, allowed::PHASES, "focus segment phase")?;
        one_of(
            status,
            allowed::PUBLISHED_SEGMENT_STATUSES,
            "focus segment status",
        )?;
        optional_one_of(
            reason,
            allowed::SEGMENT_END_REASONS,
            "focus segment end reason",
        )
    } else if group == segment_group::PAUSES {
        let [Field::Blob(bytes)] = fields(value, "focus pauses")? else {
            return Err(AdapterError("focus pauses"));
        };
        let rows = codec::decode(&PAUSES, bytes).map_err(|_| AdapterError("focus pauses"))?;
        rows.iter().try_for_each(|row| match row.fields.as_slice() {
            [_, _, reason, _, _] => one_of(reason, allowed::PAUSE_REASONS, "focus pause reason"),
            _ => Err(AdapterError("focus pauses")),
        })
    } else {
        Ok(())
    }
}

fn validate_run_event(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != run_event_group::EVENT {
        return Ok(());
    }
    let [event_type, _, phase, _, _, _] = fields(value, "focus run event")?;
    one_of(event_type, allowed::RUN_EVENT_TYPES, "focus run event type")?;
    optional_one_of(phase, allowed::PHASES, "focus run event phase")
}

/// One phase of an open run, as `segments_json` publishes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivitySegment {
    id: String,
    event_date: String,
    rhythm_position: i64,
    phase: String,
    status: String,
    planned_start_ms: i64,
    planned_end_ms: i64,
    actual_start_ms: i64,
    actual_end_ms: Option<i64>,
    chosen_duration_ms: i64,
    pauses: Vec<ActivityPause>,
}

/// One pause of an [`ActivitySegment`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivityPause {
    started_at_ms: i64,
    ended_at_ms: Option<i64>,
    reason: String,
}

/// Whether an interval starts at or after the epoch and does not end before it starts.
fn ordered(start_ms: i64, end_ms: Option<i64>) -> bool {
    start_ms >= 0 && end_ms.is_none_or(|end_ms| end_ms >= start_ms)
}

impl ActivityPause {
    fn is_valid(&self) -> bool {
        ordered(self.started_at_ms, self.ended_at_ms)
            && allowed::PAUSE_REASONS.contains(&self.reason.as_str())
    }
}

impl ActivitySegment {
    /// An active phase has no end, and every other one has.
    fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.event_date.trim().is_empty()
            && self.rhythm_position > 0
            && self.chosen_duration_ms >= 0
            && allowed::PHASES.contains(&self.phase.as_str())
            && allowed::ACTIVITY_SEGMENT_STATUSES.contains(&self.status.as_str())
            && (self.status == "active") == self.actual_end_ms.is_none()
            && ordered(self.planned_start_ms, Some(self.planned_end_ms))
            && ordered(self.actual_start_ms, self.actual_end_ms)
            && self.pauses.len() <= MAX_SEGMENT_PAUSES
            && self.pauses.iter().all(ActivityPause::is_valid)
    }
}

/// The phases of an open run hold at least one phase, name each phase once, and end with the
/// only one that may be active.
fn validate_activity_segments(value: &Value) -> Result<(), AdapterError> {
    const INVALID: AdapterError = AdapterError("focus activity segments");
    let [segments] = fields(value, "focus activity segments")?;
    let json = match segments {
        Field::Null => return Ok(()),
        Field::Text(json) => json,
        _ => return Err(INVALID),
    };
    let segments: Vec<ActivitySegment> = serde_json::from_str(json).map_err(|_| INVALID)?;
    let ids: BTreeSet<&str> = segments.iter().map(|segment| segment.id.as_str()).collect();
    let Some((_, earlier)) = segments.split_last() else {
        return Err(INVALID);
    };
    if segments.len() > MAX_ACTIVITY_SEGMENTS
        || ids.len() != segments.len()
        || !segments.iter().all(ActivitySegment::is_valid)
        || earlier.iter().any(|segment| segment.status == "active")
    {
        return Err(INVALID);
    }
    Ok(())
}

/// The companion document is any well-formed JSON. The devices that read it interpret its version,
/// so a document of a later version stays valid here.
fn validate_activity_companion(value: &Value) -> Result<(), AdapterError> {
    const INVALID: AdapterError = AdapterError("focus activity companion");
    match fields(value, "focus activity companion")? {
        [Field::Null] => Ok(()),
        [Field::Text(json)] => serde_json::from_str::<serde::de::IgnoredAny>(json)
            .map(|_| ())
            .map_err(|_| INVALID),
        _ => Err(INVALID),
    }
}

/// A pending request names itself, its target device, run, and intent, and the activity it saw.
/// A row without one holds none of the request columns.
fn validate_control_request(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != control_request_group::REQUEST {
        return Ok(());
    }
    let [request, target, run, intent, seconds, seen, _] = fields(value, "focus control request")?;
    if matches!(request, Field::Null) {
        return match [target, run, intent, seconds, seen] {
            [
                Field::Null,
                Field::Null,
                Field::Null,
                Field::Null,
                Field::Null,
            ] => Ok(()),
            _ => Err(AdapterError("focus control request")),
        };
    }
    for id in [request, target, run] {
        match id {
            Field::Text(id) if !id.trim().is_empty() => {}
            _ => return Err(AdapterError("focus control request identity")),
        }
    }
    one_of(intent, allowed::CONTROL_INTENTS, "focus control intent")?;
    match seen {
        Field::Integer(_) => Ok(()),
        _ => Err(AdapterError("focus control request activity")),
    }
}

/// An idle row names no run; a running row names its run and phase times.
fn validate_activity(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == activity_group::SEGMENTS {
        return validate_activity_segments(value);
    }
    if group == activity_group::COMPANION {
        return validate_activity_companion(value);
    }
    if group != activity_group::ACTIVITY {
        return Ok(());
    }
    let [state, run, occurrence, _, started, ends, _, _] = fields(value, "focus activity")?;
    one_of(state, allowed::ACTIVITY_STATES, "focus activity state")?;
    optional_non_blank(run, "focus activity run")?;
    optional_non_blank(occurrence, "focus activity occurrence")?;
    let running = matches!(
        state,
        Field::Text(state) if allowed::RUNNING_ACTIVITY_STATES.contains(&state.as_str())
    );
    let has_run = !matches!(run, Field::Null);
    if running != has_run {
        return Err(AdapterError("focus activity run"));
    }
    if let (Field::Integer(started), Field::Integer(ends)) = (started, ends)
        && ends < started
    {
        return Err(AdapterError("focus activity phase"));
    }
    Ok(())
}

/// Adapter of the Focus history and activity domain.
#[derive(Debug, Default, Clone, Copy)]
pub struct FocusAdapter;

impl DomainAdapter for FocusAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn derived(
        &self,
        _table: TableId,
        _group: GroupId,
        _value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        Ok(Vec::new())
    }

    /// A closed run's Calendar link, a device's activity, and its control request each have one
    /// writer at a time, so clocks decide.
    fn priority(&self, _table: TableId, _group: GroupId, _value: &Value) -> u8 {
        0
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        if table == RUNS_TABLE {
            validate_run(group, value)
        } else if table == SEGMENTS_TABLE {
            validate_segment(group, value)
        } else if table == RUN_EVENTS_TABLE {
            validate_run_event(group, value)
        } else if table == DEVICE_ACTIVITY_TABLE {
            validate_activity(group, value)
        } else if table == CONTROL_REQUESTS_TABLE {
            validate_control_request(group, value)
        } else {
            Ok(())
        }
    }

    /// Recovery titles of runs come from the event title they started with.
    fn presentation(&self, table: TableId, values: &[(GroupId, Value)]) -> Presentation {
        let mut presentation = Presentation::default();
        if table != RUNS_TABLE {
            return presentation;
        }
        for (group, value) in values {
            if *group == run_group::PLAN
                && let Some(Field::Text(title)) = value.fields().get(8)
            {
                presentation.title = title.trim().to_string();
            }
        }
        presentation
    }
}

/// Reports a Focus table a materialization changed under [`TOPIC`], so the app refreshes its
/// native Focus projections and the windows that render them.
#[derive(Debug, Default, Clone, Copy)]
pub struct FocusHook;

impl MaterializeHook for FocusHook {
    /// Focus derives nothing here: the hook only reports changes.
    fn rebuild_all<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        _changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn after_materialize<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        table: &'static TableSpec,
        changed_keys: &'a [String],
        changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(async move {
            if !changed_keys.is_empty() {
                changes.report(TOPIC, table.name.to_string());
            }
            Ok(())
        })
    }
}

/// `hooks` with the Focus hook on every table of the domain.
pub fn with_hooks(hooks: Hooks) -> Hooks {
    DOMAIN.tables.iter().fold(hooks, |hooks, table| {
        hooks.with(table.id, Box::new(FocusHook))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::codec::OwnedRow;
    use crate::manifest::vault::focus::COUNT_RHYTHMS;

    fn text(value: &str) -> Field {
        Field::Text(value.to_string())
    }

    fn value(fields: Vec<Field>) -> Value {
        Value::new(fields).unwrap()
    }

    fn activity(state: &str, run: Field, started: i64, ends: i64) -> Result<(), AdapterError> {
        FocusAdapter.validate(
            DEVICE_ACTIVITY_TABLE,
            activity_group::ACTIVITY,
            &value(vec![
                text(state),
                run,
                Field::Null,
                Field::Null,
                Field::Integer(started),
                Field::Integer(ends),
                Field::Integer(ends),
                Field::Integer(started),
            ]),
        )
    }

    #[test]
    fn focus_activity_validation_ties_the_run_to_the_state() {
        assert_eq!(activity("focus", text("run-1"), 10, 20), Ok(()));
        assert_eq!(activity("paused", text("run-1"), 10, 20), Ok(()));
        assert_eq!(activity("idle", Field::Null, 10, 10), Ok(()));
        assert!(activity("idle", text("run-1"), 10, 20).is_err());
        assert!(activity("focus", Field::Null, 10, 20).is_err());
        assert!(activity("focus", text(" "), 10, 20).is_err());
        assert!(activity("napping", Field::Null, 10, 20).is_err());
        assert!(activity("focus", text("run-1"), 20, 10).is_err());
    }

    fn activity_segments(segments: &serde_json::Value) -> Result<(), AdapterError> {
        FocusAdapter.validate(
            DEVICE_ACTIVITY_TABLE,
            activity_group::SEGMENTS,
            &value(vec![text(&segments.to_string())]),
        )
    }

    #[test]
    fn focus_activity_segments_describe_one_open_run() {
        let segment = |id: &str, status: &str, ended: Option<i64>| {
            json!({
                "id": id, "eventDate": "2027-01-05", "rhythmPosition": 1, "phase": "focus",
                "status": status, "plannedStartMs": 10, "plannedEndMs": 40, "actualStartMs": 10,
                "actualEndMs": ended, "chosenDurationMs": 30,
                "pauses": [{ "startedAtMs": 20, "endedAtMs": 25, "reason": "manual" }],
            })
        };
        let done = segment("a", "completed", Some(40));
        let active = segment("b", "active", None);
        assert_eq!(activity_segments(&json!([done, active])), Ok(()));
        assert_eq!(
            FocusAdapter.validate(
                DEVICE_ACTIVITY_TABLE,
                activity_group::SEGMENTS,
                &value(vec![Field::Null]),
            ),
            Ok(())
        );
        let changed = |key: &str, value: serde_json::Value| {
            let mut segment = active.clone();
            segment[key] = value;
            json!([segment])
        };
        for invalid in [
            json!([]),
            json!({}),
            json!([active, done]),
            json!([done, done]),
            changed("id", json!(" ")),
            changed("phase", json!("nap")),
            changed("status", json!("planned")),
            changed("status", json!("completed")),
            changed("actualEndMs", json!(40)),
            changed("plannedEndMs", json!(5)),
            changed("rhythmPosition", json!(0)),
            changed(
                "pauses",
                json!([{ "startedAtMs": 20, "endedAtMs": 5, "reason": "idle" }]),
            ),
            changed(
                "pauses",
                json!([{ "startedAtMs": 20, "endedAtMs": null, "reason": "nap" }]),
            ),
        ] {
            assert!(activity_segments(&invalid).is_err(), "{invalid}");
        }
        let many = |count: usize| {
            (0..count)
                .map(|index| segment(&format!("segment-{index}"), "completed", Some(40)))
                .collect::<serde_json::Value>()
        };
        assert_eq!(activity_segments(&many(MAX_ACTIVITY_SEGMENTS)), Ok(()));
        assert!(activity_segments(&many(MAX_ACTIVITY_SEGMENTS + 1)).is_err());
    }

    #[test]
    fn focus_activity_companion_is_any_well_formed_document() {
        let companion = |field: Field| {
            FocusAdapter.validate(
                DEVICE_ACTIVITY_TABLE,
                activity_group::COMPANION,
                &value(vec![field]),
            )
        };
        assert_eq!(companion(Field::Null), Ok(()));
        assert_eq!(companion(text(r#"{"version":9,"later":[1]}"#)), Ok(()));
        for invalid in ["", "{", r#"{"version":1} trailing"#] {
            assert!(companion(text(invalid)).is_err(), "{invalid}");
        }
    }

    #[test]
    fn focus_control_requests_are_whole_or_absent() {
        let check = |fields: Vec<Field>| {
            FocusAdapter.validate(
                CONTROL_REQUESTS_TABLE,
                control_request_group::REQUEST,
                &value(fields),
            )
        };
        let pending = vec![
            text("request-1"),
            text("device-b"),
            text("run-1"),
            text("extend_focus"),
            Field::Integer(300),
            Field::Integer(10),
            Field::Integer(20),
        ];
        let absent: Vec<Field> = (0..6)
            .map(|_| Field::Null)
            .chain([Field::Integer(20)])
            .collect();
        let with = |fields: &[Field], index: usize, field: Field| {
            let mut changed = fields.to_vec();
            changed[index] = field;
            changed
        };
        assert_eq!(check(pending.clone()), Ok(()));
        assert_eq!(check(absent.clone()), Ok(()));
        assert_eq!(check(with(&pending, 4, Field::Null)), Ok(()));
        for intent in allowed::CONTROL_INTENTS {
            assert_eq!(check(with(&pending, 3, text(intent))), Ok(()), "{intent}");
        }
        for intent in ["start_scheduled", "set_idle_timeout", "Pause"] {
            assert!(check(with(&pending, 3, text(intent))).is_err(), "{intent}");
        }
        for index in [0, 1, 2, 3, 5] {
            assert!(
                check(with(&pending, index, Field::Null)).is_err(),
                "{index}"
            );
        }
        for index in 0..6 {
            assert!(
                check(with(&absent, index, pending[index].clone())).is_err(),
                "{index}"
            );
        }
        for index in 0..3 {
            assert!(check(with(&pending, index, text(" "))).is_err(), "{index}");
        }
    }

    #[test]
    fn focus_validation_refuses_enumerated_values_the_schema_refuses() {
        let adapter = FocusAdapter;
        let outcome = |reason: Field| {
            adapter.validate(
                RUNS_TABLE,
                run_group::OUTCOME,
                &value(vec![text("t"), text("t"), reason, text("t")]),
            )
        };
        assert_eq!(outcome(Field::Null), Ok(()));
        assert_eq!(outcome(text("block_transition")), Ok(()));
        assert!(outcome(text("abandoned")).is_err());

        let event = |event_type: &str, phase: Field| {
            adapter.validate(
                RUN_EVENTS_TABLE,
                run_event_group::EVENT,
                &value(vec![
                    text(event_type),
                    text("t"),
                    phase,
                    Field::Null,
                    Field::Null,
                    text("t"),
                ]),
            )
        };
        assert_eq!(event("skip_break", text("short_break")), Ok(()));
        assert!(event("teleport", Field::Null).is_err());
        assert!(event("start", text("nap")).is_err());

        let link = |occurrence: Field| {
            adapter.validate(
                RUNS_TABLE,
                run_group::CALENDAR_LINK,
                &value(vec![
                    Field::Null,
                    occurrence,
                    Field::Null,
                    Field::Null,
                    Field::Null,
                ]),
            )
        };
        assert_eq!(link(text("occurrence-1")), Ok(()));
        assert!(link(text("  ")).is_err());
    }

    #[test]
    fn focus_validation_reads_owned_pauses_and_steps() {
        let adapter = FocusAdapter;
        let pause = |reason: &str| {
            let row = OwnedRow::flat(vec![
                text("t"),
                Field::Null,
                text(reason),
                Field::Null,
                text("t"),
            ]);
            let blob = codec::encode(&PAUSES, &[row]).unwrap();
            adapter.validate(
                SEGMENTS_TABLE,
                segment_group::PAUSES,
                &value(vec![Field::Blob(blob)]),
            )
        };
        assert_eq!(pause("suspend"), Ok(()));
        assert!(pause("coffee").is_err());

        let rhythm = |break_phase: &str| {
            let count = codec::encode(&COUNT_RHYTHMS, &[]).unwrap();
            let step = OwnedRow::flat(vec![
                Field::Integer(25),
                text(break_phase),
                Field::Integer(5),
            ]);
            let steps = codec::encode(&SEQUENCE_STEPS, &[step]).unwrap();
            adapter.validate(
                RUNS_TABLE,
                run_group::RHYTHM,
                &value(vec![Field::Blob(count), Field::Blob(steps)]),
            )
        };
        assert_eq!(rhythm("long_break"), Ok(()));
        assert!(rhythm("focus").is_err());
    }
}
