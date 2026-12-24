# Scheduling boundary

Status: Reference. Ganbaru preserves scheduling metadata offline. Scheduling through a transport is Planned.

iCalendar scheduling metadata is data. Sending scheduling messages is a separate capability that needs identity and a transport. See the [decision record](./decisions.md#2026-05-14-preserve-scheduling-metadata-but-do-not-act-without-transport).

## Offline compatibility

Without any account, Ganbaru parses, preserves, and exports these scheduling fields:

- `METHOD`
- `ORGANIZER`
- `ATTENDEE` with `PARTSTAT`, `RSVP`, `ROLE`, `CUTYPE`, `DELEGATED-FROM`, `DELEGATED-TO`, `SENT-BY`, and `MEMBER`
- `REQUEST-STATUS`
- `STATUS:CANCELLED`
- The recurrence overrides that updates and cancellations use

## Transport-backed actions (planned)

These actions need identity and a transport that the user configures (email, CalDAV, Google, Microsoft, or another provider):

- Sending invitations, cancellations, and RSVP replies
- Updating the calendar of another person
- Notifying attendees
- Sending email alarms
- Remote sync

Base import and export need no transport.

## UI policy

Ganbaru has no identity model yet. Therefore:

- Imported attendee response status is read-only metadata, not proof that a reply was sent.
- The user cannot accept, decline, or tentatively accept as another attendee.
- Organizer-side edits, such as marking a guest optional, are allowed only where editing the event is allowed.
- Offline edits never imply that attendees were notified.
- Local RSVP state is app-local metadata. The app never exports it as an `ATTENDEE`.

With future identity support, the app can match the attendee row of the current user and update it. Sending the reply still needs a transport.

## Import and export

- Import preserves `METHOD` and all organizer and attendee parameters, projects event data where possible, and treats the result as the local copy of the user.
- Export follows the `METHOD` rule in [preservation and export](./preservation-and-export.md#export-flow). Its `METHOD:PUBLISH` fallback loses the meaning of mixed methods. A future backup mode may omit `METHOD` instead.
- Ordinary export never generates `METHOD:REQUEST` and never fabricates attendee replies.
- Planned: user-visible diagnostics when the user exports an edited offline invitation, and an import note that the app does not act on invitation workflow semantics.

## Future export modes

Each mode must declare whether it preserves, strips, or generates scheduling metadata:

- **Calendar backup:** calendar data with no send semantics.
- **Invitation file:** one event as a scheduling object for manual sending.
- **Transport send:** delivery through a configured email, CalDAV, or provider API.
- **Subscription feed:** a read-only feed shape.
