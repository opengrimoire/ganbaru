# Google Calendar

Google Calendar is a practical compatibility target, not the source of truth for iCalendar behavior. The [client index](./README.md) has the shared procedure, import expectations, and questions.

## Source notes

- Google Calendar Help documents `.ics` import on desktop. It notes that imported events do not stay synced between accounts.
- Google Calendar Help states that event file import does not import guests and conference data.
- Google Calendar export Help lists the iCalendar fields in downloads: event start and end time, recurrence frequency data, invitees and response statuses, title, description, location, creation time, and last modification time. It does not promise event colors, Google Meet state, or every Google Calendar API field.
- The Google Calendar API event resource documents event `end` as exclusive. This matches RFC 5545 all-day behavior.
- Google exports can arrive as a zip with one `.ics` file per calendar.

Sources:

- <https://support.google.com/calendar/answer/37118?hl=EN>
- <https://support.google.com/calendar/answer/10041132?hl=en>
- <https://developers.google.com/workspace/calendar/api/v3/reference/events>

## Known Google file quirks

These are client notes, not standards rules. Ganbaru stays standards-first and uses them to decide warnings, repair prompts, and fixture priorities.

- **Stale unbounded recurrences can appear in exports.** A Google export can contain old recurring master `VEVENT`s that the Google Calendar UI no longer shows. The problem shape is a confirmed master with `RRULE:FREQ=DAILY` or similar and none of these: `UNTIL`, `COUNT`, an `EXDATE` that covers the future, `STATUS:CANCELLED`, or a `RECURRENCE-ID;RANGE=THISANDFUTURE` cancellation. By iCalendar semantics, that event repeats forever. Ganbaru must not silently invent an end date. A future import review will warn about old unbounded recurring events and let the user exclude them.
- **Google can mix UTC and `TZID` event times in one export.** For example, one event uses `DTSTART;TZID=America/Mexico_City:20210510T080000` and another uses `DTSTART:20260515T204500Z`. Both are legal. Import must treat `Z` values as UTC and `TZID` values as local to the given zone. It must store the projected wall clock without applying the timezone offset twice.
- **Google does not always export "this and following" deletion as a future cancellation.** Ganbaru respects a capped `RRULE` with `UNTIL`. For `RECURRENCE-ID;RANGE=THISANDFUTURE` with `STATUS:CANCELLED`, Ganbaru suppresses that occurrence and later ones. When Google exports neither shape and leaves an unbounded confirmed master, the file is incomplete compared with the Google UI state.
- **Duplicate master revisions can appear.** When two master `VEVENT`s share a `UID`, Ganbaru projects the newest revision by `SEQUENCE`, then `LAST-MODIFIED`, `DTSTAMP`, or `CREATED`. This handles files where a newer capped recurrence sits next to an older uncapped revision.
- **Colors are not reliable through `.ics`.** Google Calendar API resources expose color IDs, but Google `.ics` exports do not reliably carry the original calendar or event colors. File import reads no `COLOR` or `X-` color property, so imported events have no event color of their own. Preservation keeps those properties. Planned: map a color property that is actually present to the Ganbaru palette.
- **Guests and conference data are not symmetric through file import.** Google exports can include attendees, organizer data, `X-GOOGLE-CONFERENCE`, and generated Google Meet text inside `DESCRIPTION`. Google Help states that event file import into Google drops guests and conference data. Ganbaru preserves these fields when present and promotes a Google Meet URL from `X-GOOGLE-CONFERENCE` into the call-link field when the event has no `URL`. When Ganbaru can identify the generated Meet block, it does not show that block as a user-authored description. File round trips through Google can still drop or rewrite those fields.

## Ganbaru policy for Google quirks

- Treat the `.ics` file as the immediate source of truth for import.
- Do not auto-repair stale Google recurrence data without user consent.
- Show suspicious old unbounded recurrences as import warnings once the import review UI exists.
- Keep exporting "following" deletes as capped recurrence rules, so other clients receive a bounded series.
- Preserve raw Google fields where possible. Do not promise behavior that only the Google API gives from file import or export.

## Client-specific priorities

- Yearly all-day birthday or anniversary
- Mixed UTC and `TZID` values in one export
- Events with guests, guest permissions, and Google Meet or conference data
- Free (`TRANSP:TRANSPARENT`) and private (`CLASS:PRIVATE`) events; `TRANSP` stays scheduling metadata, not a color modifier
- An exported calendar zip with multiple `.ics` files

## Behavior to verify

- Whether Google rewrites organizer and attendee fields on import.
- Whether Google drops conference data from imported files.
- Whether Google exports stale unbounded recurring masters that the UI hides.
- Whether Google represents "this and following" edits as a capped `RRULE`, split master events, `RANGE=THISANDFUTURE`, or no visible marker.
- Whether Google accepts binary attachments or only URI attachments.

## Observed behavior log

Partial manual compatibility run recorded in May 2026:

- Ganbaru export imported into Google preserved ordinary timed events and a recurring series capped by the app's "following" delete behavior.
- Google export back to Ganbaru included expected May 2026 events as UTC `Z` values, while older recurring routine events used `TZID=America/Mexico_City`.
- The same Google export contained old unbounded daily recurrences that were not visible in the Google Calendar UI. The file represented them as confirmed infinite recurrences, so a standards-based importer expands them.
- A Google invitation with an empty title was exported with organizer, attendees, and conference properties. Ganbaru should import it as an event with an empty stored title unless the UI adds a display-only "Untitled" fallback.

Future runs must record the date and account context that the shared result record asks for. This separates behavior changes from the May 2026 observations.
