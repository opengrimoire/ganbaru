# Calendar algorithms

Calendar algorithms turn recurrence rules into concrete events and pick one Pomodoro owner among overlapping events. Both work on normalized domain values. Calendar services own persistence.

- [Recurrence expansion](recurrence-expansion.md): bounded generation of occurrences, exceptions, overrides, identities, windows, timezones, and scoped edit partitions.
- [Time conflict detection](time-conflict-detection.md): which overlapping event owns Focus at a given instant.

[iCalendar interoperability](../../interop/icalendar/README.md) owns interop scope and fixtures. The [Calendar feature docs](../../features/calendar/README.md) own feature behavior. The [Calendar schema](../../data/schema/calendar.md) owns durable event identity and archive rules.

## Shared requirements

- Use explicit inclusive or exclusive boundary semantics.
- Preserve stable event and recurrence identity.
- Resolve equal candidates deterministically.
- Bound expansion and scanning before processing untrusted imports.
- Keep local civil recurrence intent separate from elapsed instant arithmetic.
- Apply the same ownership policy to automation and visual projections.
