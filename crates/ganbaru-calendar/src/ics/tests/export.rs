//! Files written from calendar rows.

use serde_json::{Value, json};

use crate::ics::export::calendar_text;
use crate::reads::export::{CalendarExportHeader, CalendarExportSnapshot};
use crate::reads::{
    CalendarFullEventRows, CalendarIcalendarExportMetadata, DbAlarmRow, DbAttendeeRow,
    DbFullEventRow, DbFullOverrideRow,
};

/// 2026-01-02T03:04:05Z
const NOW: i64 = 1_767_323_045_000;

fn event_row() -> DbFullEventRow {
    DbFullEventRow {
        id: "ev-1".to_string(),
        title: "Sample".to_string(),
        start_time: "2026-06-01T14:00:00Z".to_string(),
        end_time: "2026-06-01T15:00:00Z".to_string(),
        timezone: "UTC".to_string(),
        calendar_id: "cal-1".to_string(),
        project_id: None,
        project_group_id: None,
        environment_id: None,
        playlist_id: None,
        music_output_device: None,
        color: None,
        description: String::new(),
        rrule: None,
        notifications: None,
        exceptions: None,
        repeat_until: None,
        all_day: 0,
        location: String::new(),
        url: String::new(),
        transparency: "opaque".to_string(),
        status: "confirmed".to_string(),
        source_uid: Some("sample-uid@ganbaru".to_string()),
        visibility: "public".to_string(),
        priority: None,
        categories: None,
        geo: None,
        sequence: 0,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        rdate: None,
        extended_properties: None,
        organizer: None,
        meeting_enabled: 0,
        guest_can_modify: 0,
        guest_can_invite_others: 1,
        guest_can_see_other_guests: 1,
        local_rsvp_status: None,
        icalendar_component_id: None,
        icalendar_preservation_status: None,
        icalendar_projection_warnings: None,
        icalendar_raw_jcal: None,
        rhythm_kind: None,
        rhythm_source: None,
        preset_key: None,
        count_focus_duration_minutes: None,
        count_short_break_minutes: None,
        count_long_break_minutes: None,
        count_long_break_after_focus_count: None,
        sequence_steps: None,
        idle_timeout_minutes: None,
    }
}

fn event(change: impl FnOnce(&mut DbFullEventRow)) -> CalendarFullEventRows {
    let mut event = event_row();
    change(&mut event);
    CalendarFullEventRows {
        event: Some(event),
        attendees: Vec::new(),
        alarms: Vec::new(),
        overrides: Vec::new(),
    }
}

/// A daily event in New York from 09:00 to 10:00 on 2026-04-15.
fn new_york(change: impl FnOnce(&mut DbFullEventRow)) -> CalendarFullEventRows {
    event(|event| {
        event.timezone = "America/New_York".to_string();
        event.start_time = "2026-04-15T13:00:00Z".to_string();
        event.end_time = "2026-04-15T14:00:00Z".to_string();
        event.rrule = Some("FREQ=DAILY".to_string());
        change(event);
    })
}

fn all_day(start: &str, end: &str, rule: Option<&str>) -> CalendarFullEventRows {
    event(|event| {
        event.all_day = 1;
        event.start_time = format!("{start}T00:00:00Z");
        event.end_time = format!("{end}T00:00:00Z");
        event.rrule = rule.map(str::to_string);
    })
}

fn override_row(recurrence_id: &str) -> DbFullOverrideRow {
    DbFullOverrideRow {
        id: "ov-1".to_string(),
        parent_event_id: "ev-1".to_string(),
        recurrence_id: recurrence_id.to_string(),
        recurrence_range: None,
        title: Some("Adjusted".to_string()),
        start_time: None,
        end_time: None,
        description: None,
        location: None,
        url: None,
        color: None,
        status: None,
        transparency: None,
        visibility: None,
        extended_properties: None,
        icalendar_component_id: None,
        icalendar_raw_jcal: None,
    }
}

fn attendee(name: &str, email: &str, role: &str, status: &str, rsvp: i64) -> DbAttendeeRow {
    DbAttendeeRow {
        id: "a1".to_string(),
        event_id: "ev-1".to_string(),
        icalendar_component_id: None,
        icalendar_property_index: None,
        name: Some(name.to_string()),
        email: email.to_string(),
        role: role.to_string(),
        status: status.to_string(),
        rsvp,
        sort_order: 0,
    }
}

fn alarm(trigger_type: &str, trigger_value: &str) -> DbAlarmRow {
    DbAlarmRow {
        id: "al-1".to_string(),
        event_id: "ev-1".to_string(),
        icalendar_component_id: None,
        action: "display".to_string(),
        trigger_type: trigger_type.to_string(),
        trigger_value: trigger_value.to_string(),
        description: Some("Reminder".to_string()),
        sort_order: 0,
    }
}

/// The preserved component of the sample event, with more properties and child components.
fn preserved(properties: Value, components: Value) -> Option<String> {
    let mut all = vec![
        json!(["uid", {}, "text", "sample-uid@ganbaru"]),
        json!(["dtstamp", {}, "date-time", "20260101T000000Z"]),
    ];
    all.extend(properties.as_array().unwrap().iter().cloned());
    Some(json!(["vevent", all, components]).to_string())
}

fn snapshot(events: Vec<CalendarFullEventRows>) -> CalendarExportSnapshot {
    CalendarExportSnapshot {
        calendar: CalendarExportHeader {
            id: "cal-1".to_string(),
            name: "Test Calendar".to_string(),
            color: String::new(),
            source: "ics".to_string(),
            source_url: None,
        },
        events,
        timezones: Vec::new(),
        passthrough_components: Vec::new(),
        metadata: CalendarIcalendarExportMetadata {
            method: None,
            mixed_methods: false,
        },
    }
}

fn write_in(device_zone: &str, snapshot: &CalendarExportSnapshot) -> Result<String, String> {
    let zone = ganbaru_civil_time::zone(device_zone).unwrap();
    calendar_text(snapshot, &zone, NOW)
}

/// The unfolded file of one event.
fn write(event: CalendarFullEventRows) -> String {
    unfold(&write_in("UTC", &snapshot(vec![event])).expect("export"))
}

fn unfold(text: &str) -> String {
    text.replace("\r\n ", "")
}

#[track_caller]
fn assert_lines(text: &str, lines: &[&str]) {
    for line in lines {
        assert!(
            text.split("\r\n").any(|written| written == *line),
            "missing {line} in\n{text}"
        );
    }
}

fn property_names(text: &str) -> Vec<&str> {
    text.split_terminator("\r\n")
        .filter_map(|line| line.split([';', ':']).next())
        .collect()
}

#[test]
fn a_plain_event_has_the_whole_envelope() {
    let mut calendar = snapshot(vec![event(|_| {})]);
    calendar.calendar.name = "Test, Calendar".to_string();
    let lines = [
        "BEGIN:VCALENDAR",
        "PRODID:-//Ganbaru//Calendar//EN",
        "VERSION:2.0",
        "CALSCALE:GREGORIAN",
        "METHOD:PUBLISH",
        "X-WR-CALNAME:Test\\, Calendar",
        "BEGIN:VEVENT",
        "UID:sample-uid@ganbaru",
        "DTSTAMP:20260102T030405Z",
        "DTSTART:20260601T140000Z",
        "DTEND:20260601T150000Z",
        "SUMMARY:Sample",
        "END:VEVENT",
        "END:VCALENDAR",
        "",
    ];
    for device_zone in ["UTC", "Asia/Kolkata"] {
        assert_eq!(
            write_in(device_zone, &calendar).unwrap(),
            lines.join("\r\n")
        );
    }
}

#[test]
fn a_preserved_method_must_be_a_token() {
    for (method, written) in [
        ("request", "METHOD:REQUEST"),
        ("REQUEST\r\nX-BAD:1", "METHOD:PUBLISH"),
        ("", "METHOD:PUBLISH"),
    ] {
        let mut calendar = snapshot(vec![event(|_| {})]);
        calendar.metadata.method = Some(method.to_string());
        let text = write_in("UTC", &calendar).unwrap();
        assert_lines(&text, &[written]);
        assert!(!text.contains("X-BAD"));
    }
}

#[test]
fn an_imported_calendar_has_the_name_of_its_file() {
    for (source, url, name) in [
        ("ics", Some("/imports/Current source.ics"), "Current source"),
        ("ics", Some("C:\\files\\Work.ICS"), "Work"),
        ("ics", Some("año"), "año"),
        ("ics", Some(".ics"), "Test Calendar"),
        ("ics", None, "Test Calendar"),
        ("local", Some("other.ics"), "Test Calendar"),
    ] {
        let mut calendar = snapshot(Vec::new());
        calendar.calendar.source = source.to_string();
        calendar.calendar.source_url = url.map(str::to_string);
        let text = write_in("UTC", &calendar).unwrap();
        assert_lines(&text, &[&format!("X-WR-CALNAME:{name}")]);
    }
}

#[test]
fn all_day_events_end_on_the_next_date() {
    for (start, end, lines) in [
        (
            "2026-06-01",
            "2026-06-05",
            ["DTSTART;VALUE=DATE:20260601", "DTEND;VALUE=DATE:20260606"],
        ),
        (
            "2026-05-13",
            "2026-05-13",
            ["DTSTART;VALUE=DATE:20260513", "DTEND;VALUE=DATE:20260514"],
        ),
    ] {
        assert_lines(&write(all_day(start, end, None)), &lines);
    }
}

#[test]
fn a_recurring_event_keeps_the_wall_clock_of_its_zone() {
    for device_zone in ["America/New_York", "Asia/Tokyo"] {
        let text = write_in(device_zone, &snapshot(vec![new_york(|_| {})])).unwrap();
        assert_lines(
            &text,
            &[
                "DTSTART;TZID=America/New_York:20260415T090000",
                "DTEND;TZID=America/New_York:20260415T100000",
                "RRULE:FREQ=DAILY",
            ],
        );
    }
}

#[test]
fn the_end_of_a_rule_has_the_type_of_the_start() {
    let text = write(event(|event| {
        event.timezone = "America/Mexico_City".to_string();
        event.start_time = "2021-05-10T03:00:00Z".to_string();
        event.end_time = "2021-05-10T12:00:00Z".to_string();
        event.rrule = Some("FREQ=DAILY".to_string());
        event.repeat_until = Some("2021-05-09".to_string());
    }));
    assert_lines(
        &text,
        &[
            "DTSTART;TZID=America/Mexico_City:20210509T220000",
            "RRULE:FREQ=DAILY;UNTIL=20210510T045959Z",
        ],
    );
    let rule = Some("FREQ=YEARLY;UNTIL=20280513");
    assert_lines(
        &write(all_day("2026-05-13", "2026-05-13", rule)),
        &[
            "DTSTART;VALUE=DATE:20260513",
            "RRULE:FREQ=YEARLY;UNTIL=20280513",
        ],
    );
}

#[test]
fn only_zones_of_recurring_events_are_defined() {
    let utc = write(event(|event| event.rrule = Some("FREQ=DAILY".to_string())));
    assert_lines(&utc, &["DTSTART:20260601T140000Z"]);
    let single = write(new_york(|event| event.rrule = None));
    assert_lines(&single, &["DTSTART:20260415T130000Z"]);
    for text in [utc, single] {
        assert!(!text.contains("BEGIN:VTIMEZONE"));
    }

    let tokyo = || new_york(|event| event.timezone = "Asia/Tokyo".to_string());
    let calendar = snapshot(vec![new_york(|_| {}), tokyo(), tokyo()]);
    let text = write_in("UTC", &calendar).unwrap();
    assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 2);
    assert!(
        text.contains(
            &[
                "BEGIN:VTIMEZONE",
                "TZID:Asia/Tokyo",
                "BEGIN:STANDARD",
                "DTSTART:19700101T000000",
                "TZOFFSETFROM:+0900",
                "TZOFFSETTO:+0900",
                "END:STANDARD",
                "END:VTIMEZONE",
                "BEGIN:VEVENT",
            ]
            .join("\r\n")
        )
    );
    assert_lines(&text, &["TZID:America/New_York", "TZOFFSETTO:-0500"]);
}

#[test]
fn a_preserved_zone_definition_replaces_the_generated_one() {
    let mut calendar = snapshot(vec![new_york(|_| {})]);
    calendar.timezones = vec![json!([
        "vtimezone",
        [
            ["tzid", {}, "text", "America/New_York"],
            ["last-modified", {}, "date-time", "2026-01-01T00:00:00Z"],
        ],
        [[
            "standard",
            [
                ["dtstart", {}, "date-time", "1970-01-01T00:00:00"],
                ["tzoffsetfrom", {}, "utc-offset", "-05:00"],
                ["tzoffsetto", {}, "utc-offset", "-05:00"],
                ["tzname", {}, "text", "Custom standard"],
            ],
            []
        ]],
    ])];
    let text = write_in("UTC", &calendar).unwrap();
    assert_lines(
        &text,
        &[
            "LAST-MODIFIED:20260101T000000Z",
            "TZNAME:Custom standard",
            "TZOFFSETTO:-0500",
        ],
    );
    assert_eq!(text.matches("TZID:America/New_York").count(), 1);
}

#[test]
fn text_is_escaped_and_a_link_is_not() {
    let text = write(event(|event| {
        event.title = "Title; with, special\\chars\nand newline".to_string();
        event.url = "https://meet.example.com/xyz?id=1&t=2;a,b".to_string();
    }));
    assert_lines(
        &text,
        &[
            "SUMMARY:Title\\; with\\, special\\\\chars\\nand newline",
            "URL:https://meet.example.com/xyz?id=1&t=2;a,b",
        ],
    );
}

#[test]
fn optional_fields_are_written() {
    let mut rows = event(|event| {
        event.description = "<p>Notes</p>".to_string();
        event.location = "Room 1".to_string();
        event.status = "tentative".to_string();
        event.transparency = "transparent".to_string();
        event.visibility = "private".to_string();
        event.priority = Some(5);
        event.sequence = 3;
        event.categories = Some(r#"["Work","Team"]"#.to_string());
        event.geo = Some(r#"{"lat":40.7128,"lng":-74.006}"#.to_string());
        event.organizer = Some(r#"{"email":"alice@example.com","name":"Alice"}"#.to_string());
        event.extended_properties = Some(r#"{"X-Custom":"custom-value"}"#.to_string());
        event.guest_can_invite_others = 0;
    });
    rows.attendees = vec![attendee(
        "Bob",
        "bob@example.com",
        "req-participant",
        "accepted",
        1,
    )];
    rows.alarms = vec![alarm("relative", "-PT15M")];
    let text = write(rows);
    let body = text.split_once("SUMMARY:Sample\r\n").unwrap().1;
    assert_eq!(
        body,
        [
            "DESCRIPTION:<p>Notes</p>",
            "LOCATION:Room 1",
            "STATUS:TENTATIVE",
            "TRANSP:TRANSPARENT",
            "CLASS:PRIVATE",
            "PRIORITY:5",
            "SEQUENCE:3",
            "CATEGORIES:Work,Team",
            "GEO:40.7128;-74.006",
            "ORGANIZER;CN=Alice:mailto:alice@example.com",
            "ATTENDEE;CN=Bob;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=TRUE:mailto:bob@example.com",
            "X-GOOGLE-GUEST-CAN-MODIFY:FALSE",
            "X-GOOGLE-GUEST-CAN-INVITE-OTHERS:FALSE",
            "X-GOOGLE-GUEST-CAN-SEE-OTHER-GUESTS:TRUE",
            "X-CUSTOM:custom-value",
            "BEGIN:VALARM",
            "ACTION:DISPLAY",
            "DESCRIPTION:Reminder",
            "TRIGGER:-PT15M",
            "END:VALARM",
            "END:VEVENT",
            "END:VCALENDAR",
            "",
        ]
        .join("\r\n")
    );
}

#[test]
fn unreadable_stored_json_is_left_out() {
    let text = write(event(|event| {
        event.categories = Some("[1]".to_string());
        event.geo = Some(r#"{"lat":91,"lng":0}"#.to_string());
        event.organizer = Some(r#"{"email":" ","name":null}"#.to_string());
        event.extended_properties = Some(r#"{"X-A":1}"#.to_string());
        event.icalendar_raw_jcal = Some("[".to_string());
    }));
    for name in ["CATEGORIES", "GEO", "ORGANIZER", "X-A"] {
        assert!(!property_names(&text).contains(&name));
    }
}

#[test]
fn names_of_people_are_quoted_and_caret_escaped() {
    let mut rows = event(|event| {
        let organizer = json!({"email": "jane@example.com", "name": "Doe, Jane \"JJ\""});
        event.organizer = Some(organizer.to_string());
    });
    rows.attendees = vec![attendee(
        "Team; lead\nremote",
        "lead@example.com",
        "req-participant",
        "needs-action",
        1,
    )];
    assert_lines(
        &write(rows),
        &[
            "ORGANIZER;CN=\"Doe, Jane ^'JJ^'\":mailto:jane@example.com",
            "ATTENDEE;CN=\"Team; lead^nremote\";ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:lead@example.com",
        ],
    );
}

#[test]
fn an_absolute_alarm_is_a_utc_date_time() {
    let mut rows = event(|_| {});
    rows.alarms = vec![alarm("absolute", "2026-01-01T10:00:00.000Z")];
    assert_lines(&write(rows), &["TRIGGER;VALUE=DATE-TIME:20260101T100000Z"]);
}

#[test]
fn edits_keep_the_unsupported_parts_of_the_source() {
    let mut rows = event(|event| {
        event.title = "Edited title".to_string();
        event.organizer = Some(r#"{"email":"alice-new@example.com","name":"Alice"}"#.to_string());
        event.icalendar_raw_jcal = preserved(
            json!([
                ["dtstart", {}, "date-time", "20260601T140000Z"],
                ["dtend", {}, "date-time", "20260601T150000Z"],
                ["summary", {"language": "en"}, "text", "Original title"],
                ["comment", {"language": "en"}, "text", "review note"],
                ["resources", {}, "text", "Room A"],
                ["related-to", {"reltype": "PARENT"}, "text", "parent-uid"],
                ["request-status", {}, "text", "2.0;Success"],
                ["attach", {"fmttype": "application/pdf"}, "uri", "https://example.com/a.pdf"],
                ["x-unsupported", {"x-param": "kept"}, "text", "value"],
                ["organizer", {
                    "cn": "Alice old",
                    "sent-by": "mailto:assistant@example.com",
                    "dir": "https://example.com/alice",
                }, "cal-address", "mailto:alice-old@example.com"],
                ["attendee", {
                    "cn": "Old",
                    "role": "REQ-PARTICIPANT",
                    "partstat": "NEEDS-ACTION",
                    "rsvp": "TRUE",
                    "cutype": "INDIVIDUAL",
                }, "cal-address", "mailto:old@example.com"],
            ]),
            json!([[
                "valarm",
                [
                    ["action", {}, "text", "DISPLAY"],
                    ["trigger", {}, "duration", "-PT10M"],
                    ["repeat", {}, "integer", 3],
                    ["duration", {}, "duration", "PT5M"],
                ],
                []
            ]]),
        );
    });
    rows.attendees = vec![attendee(
        "Bob",
        "bob@example.com",
        "opt-participant",
        "accepted",
        0,
    )];
    rows.alarms = vec![alarm("relative", "-PT15M")];
    let text = write(rows);
    assert_lines(
        &text,
        &[
            "SUMMARY;LANGUAGE=en:Edited title",
            "COMMENT;LANGUAGE=en:review note",
            "RESOURCES:Room A",
            "RELATED-TO;RELTYPE=PARENT:parent-uid",
            "REQUEST-STATUS:2.0\\;Success",
            "ATTACH;FMTTYPE=application/pdf:https://example.com/a.pdf",
            "X-UNSUPPORTED;X-PARAM=kept;VALUE=TEXT:value",
            "TRIGGER:-PT15M",
            "DESCRIPTION:Reminder",
            "REPEAT:3",
            "DURATION:PT5M",
        ],
    );
    let line = |name: &str| {
        text.split("\r\n")
            .find(|line| line.starts_with(name))
            .unwrap()
    };
    let organizer = line("ORGANIZER;");
    for part in [
        ";CN=Alice;",
        "SENT-BY=\"mailto:assistant@example.com\"",
        "DIR=\"https://example.com/alice\"",
        ":mailto:alice-new@example.com",
    ] {
        assert!(organizer.contains(part), "{organizer}");
    }
    let attendee = line("ATTENDEE;");
    for part in [
        ";CN=Bob;",
        "CUTYPE=INDIVIDUAL",
        "ROLE=OPT-PARTICIPANT",
        "PARTSTAT=ACCEPTED",
        "RSVP=FALSE",
        ":mailto:bob@example.com",
    ] {
        assert!(attendee.contains(part), "{attendee}");
    }
}

#[test]
fn a_deleted_alarm_does_not_come_back() {
    let text = write(event(|event| {
        event.icalendar_raw_jcal = preserved(
            json!([["summary", {}, "text", "Sample"]]),
            json!([[
                "valarm",
                [
                    ["action", {}, "text", "DISPLAY"],
                    ["repeat", {}, "integer", 3]
                ],
                []
            ]]),
        );
    }));
    assert!(!text.contains("VALARM") && !text.contains("REPEAT"));
}

#[test]
fn the_source_does_not_bring_back_an_old_zone() {
    let text = write(event(|event| {
        let zone = json!({"tzid": "America/New_York"});
        event.icalendar_raw_jcal = preserved(
            json!([
                ["dtstart", zone, "date-time", "20260601T100000"],
                ["dtend", zone, "date-time", "20260601T110000"],
            ]),
            json!([]),
        );
    }));
    assert_lines(
        &text,
        &["DTSTART:20260601T140000Z", "DTEND:20260601T150000Z"],
    );
}

#[test]
fn a_source_duration_stays_a_duration() {
    let text = write(event(|event| {
        event.end_time = "2026-06-01T16:30:00Z".to_string();
        event.icalendar_raw_jcal = preserved(
            json!([
                ["dtstart", {}, "date-time", "20260601T140000Z"],
                ["duration", {}, "duration", "PT1H"],
            ]),
            json!([]),
        );
    }));
    assert_lines(&text, &["DTSTART:20260601T140000Z", "DURATION:PT2H30M"]);
    assert!(!text.contains("DTEND"));
}

#[test]
fn floating_source_times_stay_on_the_clock_of_the_device() {
    let source = preserved(
        json!([
            ["dtstart", {}, "date-time", "2026-06-01T14:00:00"],
            ["dtend", {}, "date-time", "2026-06-01T15:00:00"],
        ]),
        json!([]),
    );
    let floating = |all_day| {
        event(|event| {
            event.all_day = all_day;
            event.icalendar_raw_jcal = source.clone();
        })
    };
    assert_lines(
        &write(floating(0)),
        &["DTSTART:20260601T140000", "DTEND:20260601T150000"],
    );
    let text = write_in("Asia/Tokyo", &snapshot(vec![floating(0)])).unwrap();
    assert_lines(&text, &["DTSTART:20260601T230000", "DTEND:20260602T000000"]);
    assert_lines(&write(floating(1)), &["DTSTART;VALUE=DATE:20260601"]);
}

#[test]
fn other_components_pass_through() {
    let mut calendar = snapshot(Vec::new());
    calendar.passthrough_components = vec![
        json!(["vtodo", [
            ["uid", {}, "text", "task@example.com"],
            ["dtstamp", {}, "date-time", "2026-01-01T00:00:00Z"],
            ["summary", {"language": "en"}, "text", "Task"],
            ["due", {}, "date", "2026-06-01"],
            ["x-task-field", {"x-param": "kept"}, "text", "custom"],
        ], []]),
        json!(["vfreebusy", [
            ["freebusy", {"fbtype": "BUSY"}, "period",
                ["2026-06-01T10:00:00Z", "2026-06-01T11:00:00Z"]],
        ], []]),
        json!(["vevent", [["uid", {}, "text", "orphan"]], []]),
        json!({"not": "jCal"}),
    ];
    let text = write_in("UTC", &calendar).unwrap();
    assert_lines(
        &text,
        &[
            "BEGIN:VTODO",
            "SUMMARY;LANGUAGE=en:Task",
            "DUE;VALUE=DATE:20260601",
            "X-TASK-FIELD;X-PARAM=kept;VALUE=TEXT:custom",
            "BEGIN:VFREEBUSY",
            "FREEBUSY;FBTYPE=BUSY:20260601T100000Z/20260601T110000Z",
        ],
    );
    assert!(!text.contains("orphan"));
}

#[test]
fn excluded_dates_have_the_time_of_the_start() {
    let excluded = |event: &mut DbFullEventRow, dates: Value| {
        event.rrule = Some("FREQ=DAILY;COUNT=5".to_string());
        event.exceptions = Some(dates.to_string());
    };
    let utc = event(|event| excluded(event, json!(["2026-06-02", "2026-06-04"])));
    assert_lines(&write(utc), &["EXDATE:20260602T140000Z,20260604T140000Z"]);
    let zoned = new_york(|event| excluded(event, json!(["2026-04-17"])));
    assert_lines(
        &write(zoned),
        &["EXDATE;TZID=America/New_York:20260417T090000"],
    );
    let mut dates = all_day("2026-06-01", "2026-06-01", None);
    excluded(dates.event.as_mut().unwrap(), json!(["2026-06-02"]));
    assert_lines(&write(dates), &["EXDATE;VALUE=DATE:20260602"]);
}

#[test]
fn added_dates_are_utc_or_dates() {
    let added = json!(["2026-07-05T10:00:00.000Z", "2026-07-12T10:00:00Z"]).to_string();
    let timed = event(|event| event.rdate = Some(added.clone()));
    assert_lines(&write(timed), &["RDATE:20260705T100000Z,20260712T100000Z"]);
    let mut dates = all_day("2026-06-01", "2026-06-01", None);
    dates.event.as_mut().unwrap().rdate = Some(added);
    assert_lines(&write(dates), &["RDATE;VALUE=DATE:20260705,20260712"]);
}

#[test]
fn an_override_is_an_event_with_the_same_uid() {
    let mut rows = event(|event| {
        event.rrule = Some("FREQ=DAILY;COUNT=5".to_string());
        event.location = "Room 1".to_string();
        event.priority = Some(2);
    });
    let mut over = override_row("2026-06-03T14:00:00.000Z");
    over.start_time = Some("2026-06-03T16:00:00Z".to_string());
    over.end_time = Some("2026-06-03T17:00:00Z".to_string());
    over.status = Some("confirmed".to_string());
    rows.overrides = vec![over];
    let text = write(rows);
    let changed = text.rsplit("BEGIN:VEVENT\r\n").next().unwrap();
    assert_eq!(
        changed,
        [
            "UID:sample-uid@ganbaru",
            "DTSTAMP:20260102T030405Z",
            "DTSTART:20260603T160000Z",
            "DTEND:20260603T170000Z",
            "RECURRENCE-ID:20260603T140000Z",
            "SUMMARY:Adjusted",
            "STATUS:CONFIRMED",
            "PRIORITY:2",
            "END:VEVENT",
            "END:VCALENDAR",
            "",
        ]
        .join("\r\n")
    );
}

#[test]
fn an_original_time_has_the_form_of_the_series() {
    for original in ["2026-04-17T13:00:00Z", "2026-04-17"] {
        let mut rows = new_york(|_| {});
        rows.overrides = vec![override_row(original)];
        assert_lines(
            &write(rows),
            &["RECURRENCE-ID;TZID=America/New_York:20260417T090000"],
        );
    }
    let mut rows = all_day("2026-06-01", "2026-06-01", Some("FREQ=DAILY"));
    rows.overrides = vec![override_row("2026-06-03T00:00:00Z")];
    assert_lines(&write(rows), &["RECURRENCE-ID;VALUE=DATE:20260603"]);
    let mut rows = new_york(|_| {});
    rows.overrides = vec![override_row("not a time")];
    assert!(write_in("UTC", &snapshot(vec![rows])).is_err());
}

#[test]
fn an_override_of_later_occurrences_keeps_its_range() {
    let mut projected = override_row("2026-06-03T14:00:00Z");
    projected.recurrence_range = Some("this-and-future".to_string());
    projected.status = Some("cancelled".to_string());
    let mut linked = override_row("2026-06-03T14:00:00Z");
    linked.icalendar_raw_jcal = preserved(
        json!([
            ["recurrence-id", {"range": "THISANDFUTURE"}, "date-time", "2026-06-03T14:00:00Z"],
            ["summary", {}, "text", "Original"],
        ]),
        json!([]),
    );
    for over in [projected, linked] {
        let mut rows = event(|event| event.rrule = Some("FREQ=DAILY".to_string()));
        rows.overrides = vec![over];
        assert_lines(
            &write(rows),
            &["RECURRENCE-ID;RANGE=THISANDFUTURE:20260603T140000Z"],
        );
    }
}

#[test]
fn an_event_without_a_source_uid_uses_its_id() {
    let mut rows = event(|event| {
        event.source_uid = None;
        event.rrule = Some("FREQ=DAILY".to_string());
    });
    rows.overrides = vec![override_row("2026-06-03T14:00:00Z")];
    assert_eq!(write(rows).matches("UID:ev-1\r\n").count(), 2);
}

#[test]
fn line_breaks_in_values_cannot_add_properties() {
    let mut rows = event(|event| {
        event.source_uid = Some("uid-1\r\nX-INJECTED-UID:1".to_string());
        event.url = "https://example.com/meet\nX-INJECTED-URL:1".to_string();
        let organizer = json!({"email": "alice@example.com\nX-INJECTED-ORGANIZER:1", "name": "A"});
        event.organizer = Some(organizer.to_string());
    });
    rows.attendees = vec![attendee(
        "Bob\nX-INJECTED-CN:1",
        "bob@example.com\r\nEND:VEVENT",
        "req-participant",
        "accepted",
        0,
    )];
    rows.alarms = vec![alarm("relative", "-PT15M\nX-INJECTED-TRIGGER:1")];
    let text = write(rows);
    let names = property_names(&text);
    assert!(!names.iter().any(|name| name.starts_with("X-INJECTED")));
    assert_eq!(names.iter().filter(|name| **name == "END").count(), 3);
    for part in [
        "UID:uid-1\\nX-INJECTED-UID:1",
        "URL:https://example.com/meetX-INJECTED-URL:1",
        ":mailto:bob@example.comEND:VEVENT",
    ] {
        assert!(text.contains(part), "missing {part}");
    }
}

#[test]
fn only_x_names_are_extended_properties() {
    let text = write(event(|event| {
        let properties = json!({
            "X-KEPT": "value\nwith a line",
            "END:VEVENT\r\nX-INJECTED": "1",
            "ATTACH": "https://example.com/a.pdf",
            "X-": "1",
        });
        event.extended_properties = Some(properties.to_string());
    }));
    assert_lines(&text, &["X-KEPT:value\\nwith a line"]);
    let names = property_names(&text);
    for name in ["X-INJECTED", "ATTACH", "X-"] {
        assert!(!names.contains(&name));
    }
    assert_eq!(names.iter().filter(|name| **name == "END").count(), 2);
}

#[test]
fn preserved_values_stay_on_one_line() {
    let text = write(event(|event| {
        event.description = "First line\nSecond line".to_string();
        event.icalendar_raw_jcal = preserved(
            json!([
                ["attach", {"fmttype": "application/pdf"}, "uri",
                    "https://example.com/a.pdf\nX-INJECTED-ATTACH:1"],
                ["x-note", {}, "unknown", "note\r\nX-INJECTED-NOTE:1"],
                ["bad name\nX-INJECTED-NAME", {}, "text", "1"],
            ]),
            json!([]),
        );
    }));
    let names = property_names(&text);
    assert!(!names.iter().any(|name| name.starts_with("X-INJECTED")));
    assert!(!names.contains(&"BAD NAME"));
    assert_lines(
        &text,
        &[
            "ATTACH;FMTTYPE=application/pdf:https://example.com/a.pdfX-INJECTED-ATTACH:1",
            "X-NOTE:noteX-INJECTED-NOTE:1",
            "DESCRIPTION:First line\\nSecond line",
        ],
    );
}

#[test]
fn long_lines_are_folded_between_characters() {
    for title in ["X".repeat(200), "Cumpleaños ".repeat(20)] {
        let calendar = snapshot(vec![event(|event| event.title = title.clone())]);
        let text = write_in("UTC", &calendar).unwrap();
        assert!(text.split("\r\n").all(|line| line.len() <= 75));
        assert_lines(&unfold(&text), &[&format!("SUMMARY:{title}")]);
    }
}

#[test]
fn seconds_of_an_exact_cut_are_written() {
    for device_zone in ["UTC", "Asia/Kolkata"] {
        let rows = new_york(|event| event.end_time = "2026-04-15T13:07:42Z".to_string());
        let text = write_in(device_zone, &snapshot(vec![rows])).expect("export");
        assert_lines(
            &unfold(&text),
            &["DTEND;TZID=America/New_York:20260415T090742"],
        );
    }
}
