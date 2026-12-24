# Recurrence and timezones

Status: Partial. Common value types, all-day dates, zoned and UTC recurrence identities, and the supported `RRULE` subset are implemented. Custom `VTIMEZONE` evaluation, first-class floating events, and sub-daily or time-of-day rule parts are not.

Recurrence and timezones are the highest-risk part of iCalendar compatibility. The rule: preserve accepted source semantics, and project only what the app can expand correctly. [Recurrence expansion](../../algorithms/calendar/recurrence-expansion.md) specifies occurrence expansion. [Calendar recurrence](../../features/calendar/recurrence.md) owns user-facing recurrence behavior.

## Time value categories

The app must distinguish these forms. Projection can convert them to row fields, but preservation keeps the value type and parameters.

- Date-only: `DTSTART;VALUE=DATE:20260513`
- UTC date-time: `DTSTART:20260513T150000Z`
- Zoned date-time: `DTSTART;TZID=America/New_York:20260513T090000`
- Floating date-time: `DTSTART:20260513T090000`
- Duration: `DURATION:PT1H`
- Period: `FREEBUSY:20260513T090000Z/20260513T100000Z`

## All-day events

iCalendar `DTEND;VALUE=DATE` is exclusive. The visible all-day end in the app is inclusive.

- Import `DTSTART:20260513`, `DTEND:20260514` as May 13 only, and export it back the same way.
- A missing `DTEND` means one day, unless `DURATION` says otherwise.
- `RECURRENCE-ID`, `EXDATE`, and `RDATE` stay date-only for all-day series.

## Floating timed events

Floating date-times have no `Z` and no `TZID`. They are not device-zone events.

- Implemented: the app preserves the floating shape, projects the event in the current render zone, and keeps it floating in linked export.
- Planned: a first-class floating projection, if fixtures show that floating events are common. Until then, an edit that pins a floating event to a zone narrows its meaning.

## Timezones

- The app uses an IANA `TZID` directly for projection and recurrence.
- The app maps a known Windows `TZID` (common in Outlook) to IANA for projection. Preservation keeps the original.
- The app preserves a custom `VTIMEZONE` in full and exports it before generated stubs. The app does not evaluate its transition rules; projection uses the mapped IANA zone.
- Planned: a warning before projection or export when a custom definition does not match an IANA zone.

The app must never discard a foreign `VTIMEZONE` definition only because projection uses IANA zones.

## Recurrence properties

Structured preservation keeps all `RRULE` parts that RFC 5545 defines: `FREQ`, `UNTIL`, `COUNT`, `INTERVAL`, `BYSECOND`, `BYMINUTE`, `BYHOUR`, `BYDAY`, `BYMONTHDAY`, `BYYEARDAY`, `BYWEEKNO`, `BYMONTH`, `BYSETPOS`, and `WKST`. It also keeps `RDATE`, `EXDATE`, `RECURRENCE-ID`, and `RANGE=THISANDFUTURE`.

Projection represents `FREQ` (`DAILY`, `WEEKLY`, `MONTHLY`, `YEARLY`), `INTERVAL`, `COUNT`, `UNTIL`, `BYDAY` (including ordinals), `BYMONTHDAY`, `BYMONTH`, `BYSETPOS`, `BYYEARDAY`, `BYWEEKNO`, and `WKST`. The native engine validates rule combinations and rejects anything else instead of guessing.

Known narrowing: import canonicalizes `RRULE` into the projected subset without a warning. The projection drops `BYSECOND`, `BYMINUTE`, and `BYHOUR`, and `SECONDLY`, `MINUTELY`, and `HOURLY` project as `DAILY`. Export regenerates `RRULE` from the projection, so it does not restore these parts. This conflicts with the preservation rule and is a [conformance gap](./conformance/README.md#critical-compatibility-gaps).

### RDATE and EXDATE

- Preserve the value type and timezone parameters of each property.
- The app stores projected exclusions as local date keys. Export writes them at the original start time of the master, never at midnight unless the master starts at midnight.
- An `RDATE` whose local time differs from the series time is preservation-only until date-time recurrence identities are supported.

### RECURRENCE-ID

- Its value type matches the master `DTSTART`: zoned for zoned masters, UTC for UTC masters, and date-only for all-day masters.
- Preservation always keeps `RANGE=THISANDFUTURE`. A cancelled override with that range suppresses its occurrence and all later ones during expansion.
- A non-cancelled override with that range is preservation-only. The app cannot create the range itself; it exports "this and following" edits as capped series.

## Expansion

Expansion is bounded by a window and never runs over preserved-only data at startup. The native engine rejects requests whose windows or generated occurrence counts exceed fixed caps; it does not truncate silently. For user-facing recurrence, wall-clock intent wins: a 9 AM daily zoned event stays at 9 AM local time across DST.

## Test expectations

DST coverage must include:

- Daily recurrence through spring-forward gaps and fall-back repeated hours
- Weekly and all-day recurrence across transitions
- Custom `VTIMEZONE` transitions
- Local times that exist in one zone but not in another

Recurrence fixtures compare occurrence sets in bounded windows, not serialized strings. Each fixture parses, preserves, and projects the input, expands a window, exports, reparses, expands the same window again, and compares start and end pairs and value types. Unsupported recurrence data can pass preservation tests before it passes projection tests.
