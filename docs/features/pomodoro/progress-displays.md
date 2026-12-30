# Pomodoro progress displays

Pomodoro progress appears in the app chrome, the desktop tray, an Android ongoing notification, and the Calendar timeline rail. All of them read the same run and segment state, but each answers a different question.

## Shared principle

Glance surfaces show the time until the next meaningful transition. They do not show total productivity, cycle statistics, or a reward score. A glance tells the user whether to finish the current thought or prepare for a break.

## App chrome ring

The title-bar or mobile top-bar ring appears during active focus, including manual pause. Its arc is the remaining focus opportunity, clipped by the Calendar event end: full at focus start, then shrinking toward empty. Manual pause shows a quiet pulse. When the event end approaches during a pause, the arc follows that hard boundary.

The ring is hidden during breaks and when no focus is active. It does not show cycle number, total focus, future breaks, or daily statistics. Its menu exposes applicable Pomodoro actions and compact Music controls.

## Desktop tray ring

The tray mirrors the app chrome ring's focus-only metric and pause state, and stays visible when the main window is hidden. It adds no other progress definition. Rendering and menu behavior are in [Desktop tray](../../platforms/desktop/tray.md).

## Android ongoing notification

Android shows an ongoing notification during active focus, break, and manual pause. It has a system countdown to the deadline and a progress indicator. It names the event when available, otherwise the phase. It shows the paused state explicitly. During a manual pause, it offers a Resume action bound to the paused run and phase. When Ganbaru is running, Resume works without opening the app; otherwise it opens the app to resume. A paused session that the desktop left when it quit also gets a repeating [reminder](README.md#notifications).

After a focus phase, the notification continues with the break, also while the app is closed. At the end of that break, an alert offers Return to focus. That action works like Resume. The alert stays until the user returns, the session stops, or the event ends.

A foreground service and the native accepted phase keep the run going in the background. The notification is not the correctness boundary, because newer Android versions let the user dismiss it. Phase-completion alerts use a separate channel. See [Android native services](../../platforms/android/native-services-and-data.md).

## Calendar rail

Day, work-cycle, and week views show a narrow time-aligned rail beside Pomodoro-enabled events. Month view omits it, because its cells cannot show this detail legibly and month view is for planning. Days without a Pomodoro-enabled event have no rail.

| State | Meaning |
| --- | --- |
| Focus fill | Persisted completed, interrupted, or active focus time, excluding pauses and never extending beyond now |
| Break marker | Planned future breaks and official active or completed break time, including extensions and ten seconds of end grace |
| Empty | Future focus, absence, pause, suspend, stopped gaps, unstarted breaks, and overtime beyond grace |

Theme tokens own the colors, with no extra shade for active, projected, or historical variants. Event and session details explain the rail's meaning without relying on color.

## Rail rules

- Focus fill runs from a segment's actual start to its end (or now while active), minus every pause. One segment with several pauses shows several bands. Future focus is never painted as done.
- Persisted breaks show only the interval that actually ran, capped at planned end plus ten seconds. Extensions move the planned end and therefore count.
- Projected breaks come from the current run plan. When an event still has time but no active run, projections restart from now to show that recovery remains reachable. Projections are never persisted, and a break that never starts leaves no historical marker.
- When a change to the event, its length, its Focus settings, or an adjacent or overlapping event moves a planned break, its marker moves smoothly to the new place. Markers stay clipped to their event and follow a dragged event at once. Recorded and active breaks never animate, and reduced motion removes the transition.
- Historical fill renders from the original occurrence identity, so recurrence edits never move past focus onto a newly edited schedule.

## Visibility matrix

| Surface | Shown | Hidden |
| --- | --- | --- |
| App chrome ring | Active focus, including manual pause while opportunity remains | Break, no run, or expired event |
| Desktop tray ring | Same as app chrome ring, regardless of main-window visibility | Break, no run, or expired event |
| Android ongoing notification | Active focus, break, or manual pause | No active run or completed deadline |
| Calendar rail | Day, work-cycle, or week with a Pomodoro-enabled event | Month or a day without such events |

## Accessibility and motion

Progress surfaces expose text equivalents for remaining time, phase, and pause state. Pulse is never the sole paused indicator and respects reduced motion where the platform permits.
