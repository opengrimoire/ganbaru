//! Starts, ends, and time zones.

use super::*;

#[test]
fn a_date_start_is_an_all_day_event_with_an_inclusive_end() {
    let read = read_event(&[
        "UID:allday@example.com",
        "DTSTART;VALUE=DATE:20260601",
        "DTEND;VALUE=DATE:20260602",
    ]);
    let event = read.event();
    assert!(event.all_day);
    assert_eq!(event.start_time, "2026-06-01T00:00:00Z");
    assert_eq!(event.end_time, "2026-06-01T00:00:00Z");
}

#[test]
fn an_all_day_event_keeps_its_date_in_every_device_zone() {
    let text = calendar(&[&vevent(&[
        "UID:yearly-allday@example.com",
        "DTSTART;VALUE=DATE:20260513",
        "DTEND;VALUE=DATE:20260514",
        "RRULE:FREQ=YEARLY",
    ])]);
    for zone in ["Asia/Tokyo", "UTC", "America/Los_Angeles"] {
        let read = read_in(zone, &text);
        let event = read.event();
        assert!(event.all_day);
        assert_eq!(event.start_time, "2026-05-13T00:00:00Z");
        assert_eq!(event.end_time, "2026-05-13T00:00:00Z");
        assert_eq!(event.timezone, zone);
        assert_eq!(event.rrule.as_deref(), Some("FREQ=YEARLY"));
    }
}

#[test]
fn an_all_day_duration_becomes_an_inclusive_end() {
    let read = read_event(&[
        "UID:allday-duration@example.com",
        "DTSTART;VALUE=DATE:20260601",
        "DURATION:P2D",
    ]);
    let event = read.event();
    assert!(event.all_day);
    assert_eq!(event.end_time, "2026-06-02T00:00:00Z");
}

#[test]
fn a_duration_gives_the_end_when_there_is_none() {
    let read = read_event(&[
        "UID:duration@example.com",
        "DTSTART:20260602T140000Z",
        "DURATION:PT2H30M",
    ]);
    assert_eq!(read.event().start_time, "2026-06-02T14:00:00Z");
    assert_eq!(read.event().end_time, "2026-06-02T16:30:00Z");
}

#[test]
fn a_timed_event_without_an_end_has_no_length() {
    let read = read_event(&["UID:no-end@example.com", "DTSTART:20260601T140000Z"]);
    assert!(read.warnings.is_empty());
    assert_eq!(read.event().start_time, "2026-06-01T14:00:00Z");
    assert_eq!(read.event().end_time, "2026-06-01T14:00:00Z");
}

#[test]
fn an_overlong_duration_is_refused_without_a_panic() {
    for start in ["DTSTART:20260601T140000Z", "DTSTART;VALUE=DATE:20260601"] {
        let text = calendar(&[&vevent(&[
            "UID:long@example.com",
            start,
            "DURATION:P99999999999999999999W",
        ])]);
        let file = IcsFileImport {
            file_name: "test.ics".to_string(),
            contents: text,
            source_kind: IcsSourceKind::File,
            device_zone: "UTC".to_string(),
        };
        assert!(read_file(&file, &mut ImportIds::new("seed".to_string())).is_err());
    }
}

#[test]
fn a_utc_event_is_stored_as_its_instant_on_any_device() {
    let text = calendar(&[&vevent(&[
        "UID:utc@example.com",
        "DTSTART:20260515T204500Z",
        "DTEND:20260516T021500Z",
    ])]);
    let read = read_in("America/Mexico_City", &text);
    assert_eq!(read.event().start_time, "2026-05-15T20:45:00Z");
    assert_eq!(read.event().end_time, "2026-05-16T02:15:00Z");
    assert_eq!(read.event().timezone, "UTC");
}

#[test]
fn a_floating_time_is_in_the_device_zone() {
    let text = calendar(&[&vevent(&[
        "UID:floating@example.com",
        "DTSTART:20260601T090000",
        "DTEND:20260601T100000",
    ])]);
    let read = read_in("Asia/Tokyo", &text);
    assert_eq!(read.event().start_time, "2026-06-01T00:00:00Z");
    assert_eq!(read.event().timezone, "Asia/Tokyo");
}

#[test]
fn a_zone_name_becomes_the_event_zone() {
    let read = read(&calendar(&[
        "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE",
        &vevent(&[
            "UID:zoned@example.com",
            "DTSTART;TZID=America/New_York:20260415T090000",
            "DTEND;TZID=America/New_York:20260415T100000",
        ]),
    ]));
    assert_eq!(read.event().timezone, "America/New_York");
    assert_eq!(read.event().start_time, "2026-04-15T13:00:00Z");
}

#[test]
fn a_time_in_a_gap_or_fold_uses_the_offset_before_the_change() {
    for (local, instant) in [
        ("20260308T023000", "2026-03-08T07:30:00Z"),
        ("20261101T013000", "2026-11-01T05:30:00Z"),
    ] {
        let start = format!("DTSTART;TZID=America/New_York:{local}");
        let read = read_event(&["UID:change@example.com", &start]);
        assert_eq!(read.event().start_time, instant, "{local}");
    }
}

#[test]
fn a_windows_zone_name_is_mapped() {
    let read = read_event(&[
        "UID:outlook@example.com",
        "DTSTART;TZID=Pacific Standard Time:20260501T090000",
        "DTEND;TZID=Pacific Standard Time:20260501T100000",
    ]);
    assert_eq!(read.event().timezone, "America/Los_Angeles");
    assert!(read.warnings.is_empty());
}

#[test]
fn an_unknown_zone_is_read_as_utc_with_one_warning() {
    let read = read_event(&[
        "UID:bogus@example.com",
        "DTSTART;TZID=Bogus/Made-Up:20260801T100000",
        "DTEND;TZID=Bogus/Made-Up:20260801T110000",
    ]);
    assert_eq!(read.event().timezone, "UTC");
    assert_eq!(read.event().start_time, "2026-08-01T10:00:00Z");
    assert_eq!(
        read.warnings,
        ["Unknown timezone \"Bogus/Made-Up\", falling back to UTC."]
    );
}

#[test]
fn a_date_as_the_end_of_a_timed_event_is_utc_midnight() {
    let text = calendar(&[&vevent(&[
        "UID:mixed@example.com",
        "DTSTART;TZID=America/New_York:20260601T090000",
        "DTEND;VALUE=DATE:20260605",
    ])]);
    assert_eq!(
        read_in("America/New_York", &text).event().end_time,
        "2026-06-05T00:00:00Z"
    );
}

#[test]
fn former_zone_names_are_known() {
    let text = calendar(&[&vevent(&[
        "UID:former@example.com",
        "DTSTART;TZID=US/Eastern:20260601T090000",
        "DTEND;TZID=Asia/Calcutta:20260602T000000",
    ])]);
    let read = read_in("Asia/Calcutta", &text);
    assert_eq!(read.event().start_time, "2026-06-01T13:00:00Z");
    assert_eq!(read.event().end_time, "2026-06-01T18:30:00Z");
    assert_eq!(read.event().timezone, "US/Eastern");
}
