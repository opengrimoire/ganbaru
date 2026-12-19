# Recurrence expansion

**Status: Implemented.** Recurrence expansion turns one normalized template into bounded concrete occurrences for a requested window. One native Rust engine is the only expansion authority for every caller. The frontend caches and filters native occurrences but never generates them.

## Inputs and output

Inputs are a template event (stable identity, start, end, and home zone, or floating dates), an optional normalized rule, exception dates, additional dates, overrides, and a requested window.

The output holds the concrete events that overlap the window, including an event that begins before the window and ends after the window start. A non-recurring event passes through when it overlaps. A template with additional dates but no rule produces its original occurrence plus the eligible additional occurrences.

## Supported rules

The engine applies daily, weekly, monthly, and yearly frequency with a positive interval; BYDAY (including ordinal weekdays), BYMONTHDAY, BYMONTH, BYYEARDAY, BYWEEKNO, BYSETPOS, and WKST, and their intersections; and COUNT or UNTIL termination.

The engine rejects other rule parts and contradictory combinations with a diagnostic, and never approximates them. Import may preserve more iCalendar data than the engine applies; preservation is not support. See [iCalendar interoperability](../../interop/icalendar/README.md).

## Civil dates and instants

Recurrence walks civil dates in the event's home zone, not fixed UTC durations, so a weekly 09:00 event stays at 09:00 across offset changes. The engine combines each civil date with the local time and home zone to get instants.

- Duration across a DST transition follows those instants, and UTC UNTIL compares against them. The recurrence date stays the identity.
- A generated wall time that does not exist (DST gap) is skipped. A repeated wall time uses its first occurrence.
- All-day occurrences use date spans. Timed multi-day occurrences keep the template's civil day span and local times.
- An interval whose end wall clock is earlier than its start because of a repeated hour keeps its positive elapsed duration on later occurrences.

## Window semantics

An occurrence is returned when its interval overlaps the window, compared by exact instants. Generation may fast-forward to the first candidate that could overlap. Fast-forward must yield the same logical occurrence count as a walk from the template.

## Expansion order

For one template:

1. Validate the date range, rule shape, positive interval, and bounds.
2. Keep the template ID for the first occurrence. Emit it when it overlaps and is not excluded or cancelled.
3. Walk or fast-forward the recurrence period by period.
4. Stop at COUNT, UNTIL, a cancellation-from boundary, the window end, or the work budget.
5. For each eligible date, apply exclusion and cancellation, keep the day span, then apply an exact-date override.
6. Add distinct additional dates that are not already generated, excluded, or cancelled.
7. Return deterministic concrete events. Callers apply display ordering.

An override keeps its series and recurrence-date provenance, also when it moves. The engine filters it against the window after it applies the override.

## Concrete identity

The first occurrence keeps the template ID. A generated occurrence uses `<template-id>::YYYY-MM-DD`, from the original home-zone recurrence date, and records the template as its parent. Identity never depends on title, display time, device zone, or the expansion window. Persisted override rows have their own storage identity, but projections keep the occurrence and series relationships that edits, project links, and Pomodoro history need.

## Invalid dates

A rule such as day 31 does not clamp to day 30 in a shorter month. That period gives no occurrence, and the anchor does not drift. Leap days and nonexistent ordinal weekdays follow the same rule. Parsing never turns an unsupported form into a similar rule with a different meaning.

## Exceptions, additional dates, and overrides

An exception date removes an occurrence by recurrence date. An additional date adds an occurrence with the template's time and span, unless an override replaces it. The same date appears at most once, and exclusion and cancellation win over emission.

- COUNT limits the rule set before exceptions are subtracted, also when the original occurrence is excluded.
- Nonexistent wall times are omitted before COUNT.
- Additional dates are independent of COUNT or UNTIL. They can extend past termination, deduplicate against generated dates, and be excluded themselves.

## Bounds and failure behavior

One request shares one work budget across every template and override lookup: at most 10,000 emitted occurrences and a fixed candidate-date allowance. Invalid data returns a controlled error. It must not hang, allocate without bound, or generate occurrences outside the window.

Single-series lookups and scoped edit plans fail with an explicit error that asks for a narrower window when they exhaust the budget. They never return a silently truncated result.

Calendar window reads isolate each event, and they never fail because of how much a range holds. One device can replicate an unbounded number of events to every other device.

- A template that cannot be decoded or expanded is left out with a per-event diagnostic, and the other events still render.
- Each template has its own candidate allowance, so one costly rule cannot use the whole shared budget.
- Admission prices each template in SQL before it reads it, and admits templates in start order within budgets on templates, records, and bytes. Templates with heavy recurrence or child data come only after every lighter template, so a flood of heavy rows cannot crowd out ordinary events.
- Omitted or failed templates appear in a Calendar notice with their count. The result is never silently truncated.
- Windows carry a shortened title and location. The event panel loads the full event before it allows an edit.
- A scoped edit review refuses any window that omits a template.

Imports reject an override that canonical expansion cannot decode or whose range ends before its start, or at its start for a timed instance. The parser gives a timed instance without a positive range the series duration, with a warning. Decode does not reject stored overrides, so an event with bad override data stays editable and deletable.

## Scoped edit partitions

Scoped edits (`Following`, and `All` with protected history) split one series into a historical side and an edited side. Partition membership uses original recurrence dates, also when an override moves the displayed occurrence. Both sides must reload through canonical expansion and reproduce exactly the original occurrences, with no overlap.

- The historical side ends with a COUNT equal to the generated prefix, counted before exclusions. It does not use UNTIL, which could round wrongly for fractional timestamps.
- The edited side keeps the original termination. When the boundary occurrence can be the new anchor without a change in period selection or duration, its COUNT subtracts the consumed prefix. Future exceptions and additional dates move to the edited side.
- When the boundary cannot be a clean anchor (an off-pattern additional date, a week-number rule near a year boundary, or a DST-sensitive interval), the edited side keeps the earlier anchor and uses prefix exceptions. Nothing from the prefix reappears.
- Prefix enumeration shares the request's work budget and fails explicitly when it exceeds it.

## Draft geometry on scoped edits

These rules apply a draft to the edited side:

- A metadata-only draft keeps the source geometry.
- A time edit applies the selected occurrence's interval at the edited anchor, shifted by the civil-date difference of the selected start. Selectors such as BYDAY are never silently rewritten to match a new start.
- An unchanged rule keeps the partition's cadence and finite termination when possible. A date, zone, or rule change can require a new anchor, which consumes the original prefix exactly once.
- Promoting an off-pattern additional date to the anchor removes its additional-date entry.
- Prefix exclusions that only kept the old cadence are dropped. User-authored exclusions stay.
- Exception and override identities stay civil-date identities. Additional dates keep their dates and adopt a changed shared time.
- Date-kind and zone conversions keep the authored meaning of other override endpoints. Converting a timed rule to all-day turns a timed UNTIL into the last admitted home date.
- The canonical engine decodes the resulting series again, so a changed rule cannot activate malformed override geometry.

## Examples

### Daily count

A template starts June 1, daily, COUNT 3. Its dates are June 1, 2, and 3. A June 2 exception leaves June 1 and June 3. It does not create a June 4 replacement.

### Multi-day overlap

An occurrence from June 1 through June 3 overlaps a window from June 3 through June 7, so it is returned.

### Weekly DST change

A 09:00 event in America/New_York stays at 09:00 on each selected weekday. Its UTC instant changes with the offset.

### Generated identity

Template `event-1` produces `event-1::2026-06-08` for June 8, whether the caller expands June alone or the whole quarter.

## Conformance

Native tests cover the rules above and use the shared recurrence-set fixture (`apps/client/src/lib/calendar/recurrence-set-fixtures.json`). Frontend tests cover only native identity, projection contracts, and import parsing.
