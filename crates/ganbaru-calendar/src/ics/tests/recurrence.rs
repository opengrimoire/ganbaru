//! Rules, dates, changed instances, and duplicate masters.

use super::*;

const MASTER: &str = "UID:series@example.com\r\nDTSTART:20260601T140000Z\r\nDTEND:20260601T150000Z\r\nRRULE:FREQ=DAILY;COUNT=5\r\nSUMMARY:Master";

/// Reads the series with one instance component.
fn read_instance(lines: &[&str]) -> Read {
    let mut instance = vec!["UID:series@example.com"];
    instance.extend(lines);
    read(&calendar(&[&vevent(&[MASTER]), &vevent(&instance)]))
}

#[test]
fn a_rule_keeps_its_utc_end() {
    let read = read(&calendar(&[
        &vevent(&[
            "UID:daily@example.com",
            "DTSTART;TZID=America/Mexico_City:20210208T060000",
            "DTEND;TZID=America/Mexico_City:20210208T063000",
            "RRULE:FREQ=DAILY;UNTIL=20210322T055959Z",
        ]),
        &vevent(&[
            "UID:weekly@example.com",
            "DTSTART;TZID=America/Mexico_City:20210511T090000",
            "DTEND;TZID=America/Mexico_City:20210511T130000",
            "RRULE:FREQ=WEEKLY;WKST=MO;UNTIL=20210612T045959Z;BYDAY=FR,TU,WE",
        ]),
    ]));
    let [daily, weekly] = read.events() else {
        panic!("expected two events");
    };
    assert_eq!(daily.repeat_until.as_deref(), Some("2021-03-22T05:59:59Z"));
    assert_eq!(weekly.repeat_until.as_deref(), Some("2021-06-12T04:59:59Z"));
}

#[test]
fn a_counted_rule_has_no_end_date() {
    let read = read(&calendar(&[&meeting(
        "daily@example.com",
        &["RRULE:FREQ=DAILY;COUNT=10"],
    )]));
    assert_eq!(read.event().rrule.as_deref(), Some("FREQ=DAILY;COUNT=10"));
    assert_eq!(read.event().repeat_until, None);
}

#[test]
fn the_newest_revision_of_a_duplicate_master_is_used() {
    let revision = |lines: &[&str]| {
        let mut all = vec![
            "UID:duplicate@example.com",
            "DTSTART:20210208T060000Z",
            "DTEND:20210208T063000Z",
        ];
        all.extend(lines);
        vevent(&all)
    };
    let old = revision(&[
        "SEQUENCE:0",
        "SUMMARY:Old",
        "LAST-MODIFIED:20270101T000000Z",
    ]);
    let new = revision(&[
        "SEQUENCE:1",
        "SUMMARY:New",
        "LAST-MODIFIED:20260101T000000Z",
    ]);
    for parts in [[old.as_str(), new.as_str()], [new.as_str(), old.as_str()]] {
        let read = read(&calendar(&parts));
        assert_eq!(read.event().title, "New");
        assert!(read.has_warning("Duplicate UID duplicate@example.com"));
    }

    let first = revision(&["SUMMARY:First", "LAST-MODIFIED:20260101T000000Z"]);
    let later = revision(&["SUMMARY:Later", "LAST-MODIFIED:20260201T000000Z"]);
    assert_eq!(read(&calendar(&[&first, &later])).event().title, "Later");
}

#[test]
fn the_first_of_two_equal_masters_is_kept_with_its_own_component() {
    let read = read(&calendar(&[
        &meeting("dup@example.com", &["SUMMARY:First"]),
        &meeting("dup@example.com", &["SUMMARY:Second"]),
    ]));
    assert_eq!(read.event().title, "First");
    assert!(read.has_warning("Duplicate UID"));
    let components = &read.rows.as_ref().unwrap().preservation.objects[0].components;
    assert_eq!(
        read.event().icalendar_component_id.as_ref(),
        Some(&components[0].id)
    );
}

#[test]
fn the_kept_revision_is_linked_to_its_own_component() {
    let read = read(&calendar(&[
        &meeting("dup@example.com", &["SEQUENCE:0"]),
        &meeting("dup@example.com", &["SEQUENCE:1"]),
    ]));
    let components = &read.rows.as_ref().unwrap().preservation.objects[0].components;
    assert_eq!(
        read.event().icalendar_component_id.as_ref(),
        Some(&components[1].id)
    );
}

#[test]
fn excluded_dates_are_local_dates_of_the_event() {
    for (start, excluded, expected) in [
        (
            "DTSTART:20260601T140000Z",
            "EXDATE:20260602T140000Z",
            "2026-06-02",
        ),
        (
            "DTSTART;TZID=Asia/Tokyo:20260601T003000",
            "EXDATE;TZID=Asia/Tokyo:20260602T003000",
            "2026-06-02",
        ),
        (
            "DTSTART;TZID=America/Los_Angeles:20260501T230000",
            "EXDATE:20260502T060000Z",
            "2026-05-01",
        ),
    ] {
        let read = read_event(&[
            "UID:exdate@example.com",
            start,
            "RRULE:FREQ=DAILY;COUNT=5",
            excluded,
        ]);
        assert_eq!(
            read.event().exceptions,
            Some(format!("[\"{expected}\"]")),
            "{excluded}"
        );
    }
}

#[test]
fn added_dates_are_utc_instants() {
    let read = read(&calendar(&[&meeting(
        "rdate@example.com",
        &["RDATE:20260705T100000Z,20260712T100000Z"],
    )]));
    assert_eq!(
        read.event().rdate.as_deref(),
        Some(r#"["2026-07-05T10:00:00Z","2026-07-12T10:00:00Z"]"#)
    );
}

#[test]
fn an_instance_is_attached_to_its_series() {
    let read = read_instance(&[
        "DTSTART:20260603T160000Z",
        "DTEND:20260603T170000Z",
        "RECURRENCE-ID:20260603T140000Z",
        "SUMMARY:Override",
    ]);
    let event = read.event();
    let [instance] = event.overrides.as_slice() else {
        panic!("expected one instance");
    };
    assert_eq!(instance.title.as_deref(), Some("Override"));
    assert_eq!(instance.recurrence_id, "2026-06-03T14:00:00Z");
    assert_eq!(instance.start_time.as_deref(), Some("2026-06-03T16:00:00Z"));
    assert_eq!(instance.end_time.as_deref(), Some("2026-06-03T17:00:00Z"));
    let components = &read.rows.as_ref().unwrap().preservation.objects[0].components;
    assert_eq!(
        instance.icalendar_component_id.as_ref(),
        Some(&components[1].id)
    );
}

#[test]
fn an_all_day_instance_keeps_its_dates() {
    let read = read_in(
        "Asia/Tokyo",
        &calendar(&[
            &vevent(&[
                "UID:days@example.com",
                "DTSTART;VALUE=DATE:20260501",
                "RRULE:FREQ=DAILY",
            ]),
            &vevent(&[
                "UID:days@example.com",
                "DTSTART;VALUE=DATE:20260502",
                "RECURRENCE-ID;VALUE=DATE:20260501",
            ]),
        ]),
    );
    let instance = &read.event().overrides[0];
    assert_eq!(instance.recurrence_id, "2026-05-01T00:00:00Z");
    assert_eq!(instance.start_time.as_deref(), Some("2026-05-02T00:00:00Z"));
    assert_eq!(instance.end_time.as_deref(), Some("2026-05-02T00:00:00Z"));
}

#[test]
fn an_instance_without_a_positive_range_gets_the_series_duration() {
    for end in [None, Some("DTEND:20260603T153000Z")] {
        let mut lines = vec![
            "DTSTART:20260603T160000Z",
            "RECURRENCE-ID:20260603T140000Z",
            "SUMMARY:Moved",
        ];
        lines.extend(end);
        let read = read_instance(&lines);
        let instance = &read.event().overrides[0];
        assert_eq!(instance.start_time.as_deref(), Some("2026-06-03T16:00:00Z"));
        assert_eq!(instance.end_time.as_deref(), Some("2026-06-03T17:00:00Z"));
        assert!(read.has_warning("series duration"));
    }
}

#[test]
fn a_cancelled_instance_is_a_cancelled_override() {
    let read = read_instance(&[
        "DTSTART:20260603T140000Z",
        "DTEND:20260603T150000Z",
        "RECURRENCE-ID:20260603T140000Z",
        "STATUS:CANCELLED",
    ]);
    let instance = &read.event().overrides[0];
    assert_eq!(instance.recurrence_id, "2026-06-03T14:00:00Z");
    assert_eq!(instance.status.as_deref(), Some("cancelled"));
}

#[test]
fn a_cancelled_range_without_a_start_is_kept() {
    let read = read_instance(&[
        "RECURRENCE-ID;RANGE=THISANDFUTURE:20260603T140000Z",
        "STATUS:CANCELLED",
    ]);
    let instance = &read.event().overrides[0];
    assert_eq!(instance.recurrence_id, "2026-06-03T14:00:00Z");
    assert_eq!(
        instance.recurrence_range.as_deref(),
        Some("this-and-future")
    );
    assert_eq!(instance.status.as_deref(), Some("cancelled"));
}

#[test]
fn an_instance_without_a_series_is_skipped() {
    let read = read(&calendar(&[&meeting(
        "orphan@example.com",
        &["RECURRENCE-ID:20260603T140000Z"],
    )]));
    assert!(read.events().is_empty());
    assert!(read.has_warning("orphan@example.com"));
}
