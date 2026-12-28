//! Files that are refused, and components that are skipped.

use super::*;

#[test]
fn a_minimal_event_has_no_warnings() {
    let read = read(&calendar(&[&meeting(
        "simple@example.com",
        &["SUMMARY:Simple Event"],
    )]));
    let event = read.event();
    assert_eq!(event.title, "Simple Event");
    assert_eq!(event.source_uid.as_deref(), Some("simple@example.com"));
    assert_eq!(event.timezone, "UTC");
    assert!(read.warnings.is_empty());
}

#[test]
fn text_that_is_not_icalendar_gives_one_warning_and_no_rows() {
    for text in ["not an ics file", "", "BEGIN:VEVENT\r\nEND:VEVENT"] {
        let read = read(text);
        assert!(read.rows.is_none(), "{text}");
        assert_eq!(read.warnings.len(), 1, "{text}");
    }
}

#[test]
fn an_event_without_a_uid_is_skipped() {
    let read = read_event(&[
        "DTSTAMP:20260101T000000Z",
        "DTSTART:20260601T140000Z",
        "DTEND:20260601T150000Z",
        "SUMMARY:No UID",
    ]);
    assert!(read.events().is_empty());
    assert!(read.has_warning("missing UID"));
}

#[test]
fn several_events_keep_their_order() {
    let read = read(&calendar(&[
        &meeting("one@example.com", &["SUMMARY:One"]),
        &meeting("two@example.com", &["SUMMARY:Two"]),
    ]));
    let titles: Vec<&str> = read.events().iter().map(|event| &*event.title).collect();
    assert_eq!(titles, ["One", "Two"]);
}

#[test]
fn an_overlong_unfolded_line_is_refused() {
    let description = format!("DESCRIPTION:{}", "A".repeat(2 * 1024 * 1024 + 1));
    let read = read(&calendar(&[&meeting("line@example.com", &[&description])]));
    assert!(read.rows.is_none());
    assert!(read.warnings[0].contains("unfolded line limit"));
}

#[test]
fn a_line_that_is_only_overlong_after_unfolding_is_refused() {
    let chunk = format!("\r\n {}", "A".repeat(1023));
    let description = format!("DESCRIPTION:{}", chunk.repeat(2 * 1024 + 2));
    let read = read(&calendar(&[&meeting("line@example.com", &[&description])]));
    assert!(read.rows.is_none());
    assert!(read.warnings[0].contains("unfolded line limit"));
}

#[test]
fn a_line_folded_a_million_times_is_limited_by_its_characters() {
    // Two bytes each, so the line is over the limit in bytes and under it in UTF-16 units.
    let folds = 1_100_000;
    let folded = format!("DESCRIPTION:{}", "\r\n é".repeat(folds));
    let kept = read(&calendar(&[&meeting("line@example.com", &[&folded])]));
    let source = &kept.rows.as_ref().expect("rows").preservation.objects[0].components[0];
    assert_eq!(source.raw_jcal.matches('é').count(), folds);

    let folded = format!("DESCRIPTION:{}", "\r\n é".repeat(2 * 1024 * 1024));
    let refused = read(&calendar(&[&meeting("line@example.com", &[&folded])]));
    assert!(refused.rows.is_none());
    assert!(refused.has_warning("unfolded line limit"));
}

#[test]
fn a_line_with_too_many_parameters_is_refused() {
    let summary = |count: usize| {
        let params: String = (0..count).map(|index| format!(";X-{index}=a")).collect();
        read(&calendar(&[&meeting(
            "params@example.com",
            &[&format!("SUMMARY{params}:Kept")],
        )]))
    };
    assert_eq!(summary(1_000).event().title, "Kept");
    for count in [1_001, 150_000] {
        let refused = summary(count);
        assert!(refused.rows.is_none());
        assert_eq!(refused.warnings.len(), 1);
        assert!(refused.has_warning("more than 1000 parameters"));
    }
}

#[test]
fn excessive_nesting_is_refused() {
    let open: Vec<String> = (0..33)
        .map(|index| format!("BEGIN:X-NEST-{index}"))
        .collect();
    let close: Vec<String> = (0..33)
        .rev()
        .map(|index| format!("END:X-NEST-{index}"))
        .collect();
    let lines: Vec<&str> = open.iter().chain(&close).map(String::as_str).collect();
    let read = read(&calendar(&lines));
    assert!(read.rows.is_none());
    assert!(read.warnings[0].contains("component nesting limit"));
}

#[test]
fn nesting_behind_lone_carriage_returns_is_refused() {
    let open: Vec<String> = (0..40)
        .map(|index| format!("BEGIN:X-NEST-{index}\nX-PAD:a\rEND:X-NEST-{index}"))
        .collect();
    let close: Vec<String> = (0..40)
        .rev()
        .map(|index| format!("END:X-NEST-{index}"))
        .collect();
    let lines: Vec<&str> = open.iter().chain(&close).map(String::as_str).collect();
    let read = read(&calendar(&lines).replace("\r\n", "\n"));
    assert!(read.rows.is_none());
    assert!(read.warnings[0].contains("component nesting limit"));
}

#[test]
fn an_oversized_inline_attachment_is_refused() {
    let attachment = format!(
        "ATTACH;ENCODING=BASE64;VALUE=BINARY:{}",
        "A".repeat(1024 * 1024 + 1)
    );
    let read = read(&calendar(&[&meeting("attach@example.com", &[&attachment])]));
    assert!(read.rows.is_none());
    assert!(read.warnings[0].contains("inline binary attachment limit"));
}

#[test]
fn too_many_components_or_properties_are_refused() {
    let components = "BEGIN:VTODO\r\nEND:VTODO\r\n".repeat(50_000);
    let read = read(&calendar(&[&components]));
    assert!(read.warnings[0].contains("component limit"));

    let properties = "X-A:1\r\n".repeat(500_001);
    let read = super::read(&calendar(&[&meeting("many@example.com", &[&properties])]));
    assert!(read.warnings[0].contains("property limit"));
}
