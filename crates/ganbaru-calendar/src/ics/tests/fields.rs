//! Text, keyword, and number fields.

use super::*;

/// The largest whole number every reader holds exactly.
const LARGEST_SEQUENCE: i64 = 9_007_199_254_740_991;

fn read_meeting(lines: &[&str]) -> Read {
    read(&calendar(&[&meeting("fields@example.com", lines)]))
}

#[test]
fn keywords_and_numbers_are_read() {
    let read = read_meeting(&[
        "STATUS:TENTATIVE",
        "TRANSP:TRANSPARENT",
        "CLASS:PRIVATE",
        "PRIORITY:3",
        "SEQUENCE:7",
    ]);
    let event = read.event();
    assert_eq!(event.status, "tentative");
    assert_eq!(event.transparency, "transparent");
    assert_eq!(event.visibility, "private");
    assert_eq!(event.priority, Some(3));
    assert_eq!(event.sequence, 7);
}

#[test]
fn a_confidential_event_is_private() {
    assert_eq!(
        read_meeting(&["CLASS:CONFIDENTIAL"]).event().visibility,
        "private"
    );
}

#[test]
fn absent_fields_have_no_rows() {
    let read = read_meeting(&[]);
    let event = read.event();
    assert_eq!(event.categories, None);
    assert_eq!(event.geo, None);
    assert_eq!(event.extended_properties, None);
    assert_eq!(event.organizer, None);
    assert_eq!(event.exceptions, None);
    assert_eq!(event.rdate, None);
    assert!(!event.meeting_enabled);
}

#[test]
fn a_sequence_out_of_range_is_bounded_in_the_event_and_its_component() {
    let too_long = "9".repeat(400);
    for (text, expected) in [
        ("9223372036854776000", LARGEST_SEQUENCE),
        ("99999999999999999999999", LARGEST_SEQUENCE),
        (too_long.as_str(), LARGEST_SEQUENCE),
        ("-99999999999999999999999", 0),
        ("7", 7),
    ] {
        let read = read_meeting(&[&format!("SEQUENCE:{text}")]);
        assert_eq!(read.event().sequence, expected, "{text}");
        let component = &read.rows.as_ref().unwrap().preservation.objects[0].components[0];
        assert_eq!(component.sequence, Some(expected), "{text}");
    }
}

#[test]
fn categories_and_coordinates_are_lists() {
    let read = read_meeting(&["CATEGORIES:Work,Team,Important", "GEO:40.7128;-74.0060"]);
    assert_eq!(
        read.event().categories.as_deref(),
        Some(r#"["Work","Team","Important"]"#)
    );
    assert_eq!(
        read.event().geo.as_deref(),
        Some(r#"{"lat":40.7128,"lng":-74.006}"#)
    );
}

#[test]
fn unknown_extension_properties_are_kept() {
    let read = read_meeting(&["X-CUSTOM-FIELD:custom-value", "X-ANOTHER:another-value"]);
    assert_eq!(
        read.event().extended_properties.as_deref(),
        Some(r#"{"X-CUSTOM-FIELD":"custom-value","X-ANOTHER":"another-value"}"#)
    );
}

#[test]
fn escaped_text_is_decoded() {
    let read = read_meeting(&[r"SUMMARY:One\, two\; three\nfour \\ five"]);
    assert_eq!(read.event().title, "One, two; three\nfour \\ five");
}

#[test]
fn descriptions_of_events_and_instances_are_sanitized() {
    let read = read(&calendar(&[
        &meeting(
            "html@example.com",
            &[
                "RRULE:FREQ=DAILY",
                "DESCRIPTION:<p onclick=\"alert(1)\">Safe <strong>text</strong><script>alert(1)</script></p>",
            ],
        ),
        &meeting(
            "html@example.com",
            &[
                "RECURRENCE-ID:20260602T140000Z",
                "DESCRIPTION:<img src=x onerror=\"alert(1)\"><u>Override</u>",
            ],
        ),
    ]));
    let event = read.event();
    assert_eq!(event.description, "<p>Safe <strong>text</strong></p>");
    assert_eq!(
        event.overrides[0].description.as_deref(),
        Some("<u>Override</u>")
    );
}

const MEET_URL: &str = "https://meet.google.com/abc-defg-hij";
const MEET_BLOCK: &str = r"-::~:~::~:~:~:~::~:-\nJoin with Google Meet: https://meet.google.com/abc-defg-hij\nOr dial: (US) +1 555-0100 PIN: 123 456 789#\n-::~:~::~:~:~:~::~:-";

#[test]
fn a_google_meet_block_moves_from_the_description_to_the_url() {
    let conference = format!("X-GOOGLE-CONFERENCE:{MEET_URL}");
    for (description, expected) in [
        (format!(r"DESCRIPTION:Agenda\n{MEET_BLOCK}"), "Agenda"),
        (format!("DESCRIPTION:{MEET_BLOCK}"), ""),
    ] {
        let read = read_meeting(&[&description, &conference]);
        let event = read.event();
        assert_eq!(event.url, MEET_URL);
        assert_eq!(event.description, expected);
        assert_eq!(
            json(event.extended_properties.as_ref())["X-GOOGLE-CONFERENCE"],
            MEET_URL
        );
    }
}
