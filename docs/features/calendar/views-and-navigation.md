# Calendar views and navigation

Calendar has day, work-cycle, week, and month views. This document covers how the user moves between dates, how events render, and the accessibility contract of every view.

## View modes

**Day view** shows one day with timed and all-day regions. It is the default mobile view and the most detailed planning and focus surface.

**Work-cycle view** shows a configurable compact span for the user's working rhythm without assuming a Monday-to-Friday culture.

**Week view** shows seven days and supports cross-day planning.

**Month view** summarizes each day with compact event chips and opens a full-day list when events do not fit legibly. It is a planning surface and does not render the Pomodoro timeline rail.

Changing views never stops an active session. Detailed views rebuild the Calendar occurrence and its progress rail from recorded timer history. If that history cannot load, for example because it exceeds its size limit, navigation continues. A localized notice then offers retry or a shorter range. A failed read never shows as empty history.

## Navigation

Users can move by the view's natural interval, jump to today, select a date, and use keyboard shortcuts when focus is not inside an editor, picker, or dialog. Held-key navigation is paced and cancellable.

In rapid navigation the latest request wins: older data never replaces a newer window. Prefetch may speed up adjacent navigation, but never blocks foreground movement or becomes the source of truth.

Each window shows native occurrences from one consistent read, and the frontend never generates recurrence. Committed edits invalidate older cached and in-flight reads. Window membership compares exact instants, so an occurrence whose home-zone date differs from the displayed date still appears with its identity unchanged. Rendering, Focus, and notifications share this rule.

## Scrolling and zoom

Day and week timelines keep a stable relationship between scroll position, wall-clock time, and event geometry. Zoom changes time density without changing event instants, and keeps the user's place in time when practical. On touch layouts, a vertical two-finger pinch zooms continuously and keeps the time between the fingers in place. On release, the zoom settles on the nearest zoom level.

Automatic scrolling to the active event or current time must not fight recent manual scrolling.

## Timed events

Timed events occupy their interval and share horizontal space when they overlap. Dragging an empty interval creates a draft, dragging an event moves it, and resizing changes the matching boundary.

Active events protect their recorded start. Direct manipulation may change the end within valid limits, but cannot move the event or its start.

## All-day events

All-day events use inclusive dates; a one-day event has equal start and end dates. The iCalendar codec converts to and from the exclusive `DTEND`. All-day events render in the all-day band and month cells, and multi-day events keep one identity across their span.

Turning a timed event into all-day must not shift its intended dates through the device zone. Turning an all-day event into timed requires an explicit time and duration.

## Month overflow

Month cells keep labels legible before maximizing count. When events do not fit, a localized `+N more` control opens a scrollable day list whose rows open the normal event panel. Closing the list also closes any nested panel through the normal unsaved-change flow.

## Calendar options

The gear in the Calendar header opens the Calendar options. They list every calendar, then every group with its projects, and then events without a project. On phones they open in a centered dialog that leaves the Calendar in view around it, and long lists scroll inside it.

- Each project, group, and calendar has a checkbox that shows or hides its events. The checkbox of a group covers its projects and the events assigned to the group itself. Events without a project have their own checkbox.
- The settings button of a project, a group, or the events without a project opens their [event defaults](../projects/settings-and-scheduling.md#event-defaults) over the options, which stay open.
- The row after the last calendar imports a calendar from a file. Settings holds the export and deletion of calendars, and also imports them.

Hiding a project changes only what the Calendar draws. Reminders, Focus, and scheduling still use its events. New projects always start visible, and the choice follows the user to every device. An event stays in view while its panel is open. The Calendar of one project always shows its events, so its options hold only that project's event defaults and the calendars.

Calendar visibility affects presentation and scheduling queries without deleting events. The built-in local calendar cannot be deleted. Deleting another calendar follows event protection rules: future untracked events are removed, while protected history is archived with its source identity.

## Accessibility

Every view provides a non-pointer route for navigation, event opening, creation, and overflow access. Color is never the only status signal; patterns, labels, and accessible names communicate cancellation, response state, active focus, and controls.

Timed events and all-day chips are focusable with accessible names, and keyboard activation opens the same panel as a click without starting a drag. Touch layouts keep adequately sized controls and native panning; hover affordances also appear on focus.
