# Calendar event editing

This document covers what an event holds, how the user creates and edits it, and how edits interact with projects, meetings, notifications, and active Focus runs. Recurring events add the scoped rules in [Recurrence editing](recurrence-editing.md).

## Event fields

A local event can contain:

- An optional plain-text title.
- Timed start and end instants with a home zone, or an all-day date range.
- One of 32 stable event-color slots.
- Sanitized rich description content.
- Zero or more notification offsets.
- Calendar identity, visibility, free/busy state, status, and imported metadata.
- Optional meeting location, call link, organizer, and attendee metadata.
- Optional project, task links, Pomodoro configuration, idle behavior, and music assignments.
- An optional recurrence rule and preserved interoperability data.

The [Calendar schema](../../data/schema/calendar.md) owns storage and limits. The editor shows user-visible limits before save. It keeps unsupported imported material through the [interoperability preservation boundary](../../interop/icalendar/README.md).

## Create and edit flow

A click on an empty time slot creates a one-hour draft, however long the press lasts. A drag across slots creates a draft that covers the pressed slot through the slot under the pointer. Either opens the event panel. A new all-day event starts from a date selection. The draft may stay untitled.

The panel groups time, calendar, project, focus, music, meeting, description, recurrence, and notification controls. A simple event does not need every group. These rules apply:

- Save validates one coherent draft.
- A save that gives an event both a meeting and automatic music or soundscape asks for confirmation, because others may hear the playback during the call. It asks only when the event did not already have both.
- The music group of a timed event shows desktop and phone as two choices for the device that plays automatically. [Music automation](../music/automation.md#output-device) owns what the choice does.
- Closing a panel with unsaved changes asks for discard confirmation.
- A read-only event, such as a past one, keeps its tooltips and sections open for viewing, but nothing in them changes. A hover on its project, or a tap on phones, shows the project name instead of opening the picker.

Save, drag saves, `End now`, and `Enable Focus` are native semantic commands: Rust commits the Calendar change and its Focus consequences together. If a reply is lost, the panel shows an unresolved Save notice with Retry. Retry sends the exact original request again, and a newer draft cannot take its place. Pending saves disable mutation controls. A delayed confirmation never saves a different event that the user has since selected.

## Project and task linkage

The project selector shows active groups and projects, not the task tree. An event can belong to a project or to a group itself.

- On desktop, a click on a group selects it, and hovering it opens its projects beside it.
- On phones, one list shows every group with its projects indented under it, because there is no hover.

Selecting a project or group fills an empty title from its default event name and applies compatible defaults to a non-active draft. The default event name is the name of the project or group unless another is set. It never replaces a typed title. In a new event, a name that the previous place filled in leaves with that place.

The defaults can include color, duration, Pomodoro mode, idle behavior, and phase soundtrack assignments. Active events do not take a duration default, because changing projects must not resize work already in progress.

Tasks link through explicit task-event link records. Links require the task and event to belong to the same project. Unlinking does not delete either record. An event of a group has no task links.

## Meeting metadata

Locally authored events can edit location, call link, organizer, and attendees. The user adds attendees by email. Imported organizer and attendee identities stay read-only until Ganbaru can prove the current user's identity and write permission.

Planned: the user picks attendees who use Ganbaru from contacts with the shared participant picker. Each shows a response chip: accepted, tentative, pending, or declined. See [Contacts and invitations](../collaboration/README.md).

The app never changes another attendee's response based only on a displayed email or label. Local response metadata may drive local rendering without becoming external attendee data.

## Notifications

Notifications use native platform delivery. Each reminder shows the event title, then the time the way Calendar shows it:

- The time range for an event today.
- The date and time range for an event on another day.
- Both dates and times for an event that spans days.
- The all-day state or date range for an all-day event.

Years appear only when a date falls outside the current year or the event crosses years. The location follows when available. A tap on a notification opens the matching Calendar context.

Desktop schedules reminders while the app runtime runs and catches up within a bounded interval after resume. Android keeps a bounded native schedule, so reminders fire while the WebView and Rust runtime are absent. See [Android permissions and security](../../platforms/android/permissions-and-security.md).

## Status and visual meaning

Event color is the selected palette slot. Dimming past events is an optional presentation preference. Free/busy is scheduling metadata, not decoration.

Cancelled or declined events use a pattern and text treatment in addition to color. Response rendering (accepted, tentative, pending, declined) appears only when a matching local identity or explicit local response exists.

## Active-session protection

An event with an active Pomodoro run cannot be deleted, archived, moved, retimed from the start, or structurally changed in a way that detaches the active run. The primary action is to end the event or stop the run first. `End now` completes the run at the native acceptance time.

Edits that materialize a recurring active occurrence transfer run references atomically. Historical timer records are never restarted or rewritten to imitate an undo.

## Coordination and capacity

Calendar conflict detection is advisory. Overlap is permitted because meetings, travel, parallel reminders, and all-day context can legitimately coexist. Capacity views explain conflicts and insufficient time without silently moving commitments.

Any future automatic scheduling presents a proposal before mutation and preserves explicit user locks, dependencies, protected history, and working-hour preferences.

## Import and export

iCalendar behavior, loss boundaries, recurrence, timezone handling, merge policy, and conformance fixtures are owned by [iCalendar interoperability](../../interop/icalendar/README.md).
