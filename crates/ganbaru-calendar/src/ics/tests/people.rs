//! Attendees, organizers, guest permissions, and alarms.

use super::*;

#[test]
fn attendees_have_their_role_answer_and_property_index() {
    let read = read(&calendar(&[&meeting(
        "att@example.com",
        &[
            "ATTENDEE;CN=Bob;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=TRUE:mailto:bob@example.com",
            "ATTENDEE;CN=Carol;ROLE=OPT-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=FALSE:mailto:carol@example.com",
        ],
    )]));
    let event = read.event();
    let [bob, carol] = event.attendees.as_slice() else {
        panic!("expected two attendees");
    };
    assert_eq!(bob.name.as_deref(), Some("Bob"));
    assert_eq!(bob.email, "bob@example.com");
    assert_eq!(
        (&*bob.role, &*bob.status, bob.rsvp),
        ("req-participant", "accepted", true)
    );
    assert_eq!(bob.icalendar_component_id, event.icalendar_component_id);
    assert_eq!(bob.icalendar_property_index, Some(4));
    assert_eq!(carol.email, "carol@example.com");
    assert_eq!(
        (&*carol.role, &*carol.status, carol.rsvp),
        ("opt-participant", "needs-action", false)
    );
    assert_eq!(carol.icalendar_property_index, Some(5));
    assert!(event.meeting_enabled);
}

#[test]
fn the_organizer_has_a_name_and_an_address() {
    let read = read(&calendar(&[&meeting(
        "org@example.com",
        &["ORGANIZER;CN=Alice:mailto:alice@example.com"],
    )]));
    assert_eq!(
        read.event().organizer.as_deref(),
        Some(r#"{"name":"Alice","email":"alice@example.com"}"#)
    );
}

#[test]
fn quoted_and_caret_escaped_names_are_decoded() {
    let read = read(&calendar(&[&meeting(
        "param@example.com",
        &[
            "ORGANIZER;CN=\"Doe, Jane ^'JJ^'\":mailto:jane@example.com",
            "ATTENDEE;CN=\"Team; lead^nremote\":mailto:lead@example.com",
        ],
    )]));
    let organizer = json(read.event().organizer.as_ref());
    assert_eq!(organizer["name"], "Doe, Jane \"JJ\"");
    assert_eq!(organizer["email"], "jane@example.com");
    assert_eq!(
        read.event().attendees[0].name.as_deref(),
        Some("Team; lead\nremote")
    );
}

#[test]
fn guest_permissions_come_from_google_properties() {
    let read = read(&calendar(&[&meeting(
        "guests@example.com",
        &[
            "X-GOOGLE-GUEST-CAN-MODIFY:FALSE",
            "X-GOOGLE-GUEST-CAN-INVITE-OTHERS:FALSE",
            "X-GOOGLE-GUEST-CAN-SEE-OTHER-GUESTS:TRUE",
        ],
    )]));
    let event = read.event();
    assert!(!event.guest_can_modify);
    assert!(!event.guest_can_invite_others);
    assert!(event.guest_can_see_other_guests);
    assert_eq!(event.extended_properties, None);
}

#[test]
fn an_alarm_keeps_its_trigger_and_component() {
    let read = read(&calendar(&[&meeting(
        "alarm@example.com",
        &[
            "BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM",
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT15M\r\nEND:VALARM",
        ],
    )]));
    let [alarm] = read.event().alarms.as_slice() else {
        panic!("expected one alarm, because the first has no action");
    };
    assert_eq!(alarm.action, "display");
    assert_eq!(alarm.trigger_type, "relative");
    assert_eq!(alarm.trigger_value, "-PT15M");
    assert_eq!(alarm.description.as_deref(), Some("Reminder"));
    let component = &read.rows.as_ref().unwrap().preservation.objects[0].components[0];
    assert_eq!(
        alarm.icalendar_component_id.as_ref(),
        Some(&component.components[1].id)
    );
}

#[test]
fn a_repeating_alarm_keeps_one_trigger_and_warns() {
    let read = read(&calendar(&[&meeting(
        "repeat@example.com",
        &[
            "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nREPEAT:3\r\nDURATION:PT5M\r\nEND:VALARM",
        ],
    )]));
    assert_eq!(read.event().alarms.len(), 1);
    assert!(read.has_warning("REPEAT and DURATION"));
}
