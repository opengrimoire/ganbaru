# Time conflict detection

**Status: Implemented.** Time conflict detection picks which overlapping Calendar event owns Focus at a given instant. The native Focus scheduler and the Calendar timeline rail apply the same owner selection. Selecting a scheduled commitment does not authorize execution. While a replicated event's timing has an open sync conflict, automatic admission skips its occurrences.

## Interval model

An eligible event is timed, has a Pomodoro configuration and a finite valid range, and is neither all-day nor cancelled. The interval includes its start and excludes its end. At exactly 10:00, an event that ends at 10:00 is no longer eligible, and an event that starts at 10:00 becomes eligible.

## Owner selection

At the current instant:

1. Keep the current executing owner if it is still eligible.
2. Otherwise choose the eligible event with the earliest end.
3. Break equal-end ties by creation identity, then occurrence ID, with locale-independent string ordering.

A missing creation identity sorts as the empty string. Rhythm settings, containing another event, and a recent interruption give no priority. Candidate input order does not change the result.

The scheduler wakes at event boundaries and on Calendar or lifecycle changes. Automatic admission also requires presence: fresh local input on desktop, and the app in the foreground on Android, where alarms are only reminders. See [Focus authority and evidence](../pomodoro/focus-authority.md).

## Timeline projection

The rail keeps recorded history for every event, including interrupted or older overlapping runs. It never hides historical evidence because another event now owns that window.

For the future proposal, the rail uses the same selector:

- It keeps the selected owner until that owner ends, then selects another eligible event.
- At most one proposed rhythm exists for a given instant.
- A gap clears the inherited rhythm.
- A containing event can take over the remaining window after a nested owner ends.
- Planned bands are proposals. They never create recorded focus or breaks.

An active phase projects from its recorded start, remaining duration, pauses, and current configuration. An untracked commitment whose start has passed begins its proposed rhythm at the current instant. It does not fill the missed interval as completed work.

## Examples

Event A spans 09:00 to 12:00. Event B spans 10:00 to 11:00.

- At 10:15 with no active run, the scheduler and the rail both select B, because it ends first.
- If A already owns an accepted run when B begins, both keep A while A is eligible.
- If B owns the run, its recorded evidence stays visible even though A contains it.
- At B's end, the remaining A window becomes eligible. A new executing interval still requires admission.
- In a proposal made before 09:00, A is selected first and keeps its proposed window when B begins. This is a forecast, not evidence that A executed.

For equal windows, creation identity and occurrence ID decide. A shorter focus duration does not affect ownership.

## Event changes and limits

Moving, resizing, archiving, deleting, or changing eligibility invalidates the selection. The native Focus runtime reconciles or closes the affected run in the same transaction as the Calendar change. A real gap starts a fresh run. Inheritance across a small configurable gap is not implemented. An open sync conflict on an event's timing suspends automatic admission for that event until the user resolves the conflict, because the resolution can change its timing.
