# Pomodoro

Pomodoro turns a Calendar commitment into an adaptive sequence of focus and recovery phases. It protects attention without rewarding exhaustion or treating one fixed interval as correct for everyone.

**Status: Partial.** The native owner in `ganbaru-pomodoro` handles admission, execution, recovery, and adaptive decisions on desktop and Android. Svelte only displays accepted state and sends commands. Closed runs and per-device activity replicate between devices. Physical platform acceptance remains open. Each device runs its own sessions; another device can ask to pause, resume, or stop the open one.

## Current scope

| Capability | Status |
| --- | --- |
| Manual and Calendar-linked runs | Implemented |
| Focus, short-break, long-break, pause, resume, stop, and recovery | Implemented |
| Presets and custom count or sequence rhythms | Implemented |
| Adaptive focus rhythm | Implemented, experimental |
| Idle and suspend detection | Implemented on desktop |
| Break screen, title-bar ring, tray ring, and Calendar rail | Implemented; desktop acceptance pending |
| Android accepted-phase notification and Guardian publication | Implemented; device acceptance pending |
| Native notifications and deadline reminders | Implemented; delivery acceptance pending |
| Multi-device history and activity | Implemented; physical acceptance pending |
| Control of a run on another device | Implemented; physical acceptance pending |

## Philosophy

- A focus interval is a commitment opportunity, not a test of willpower.
- Breaks are required recovery, not a failure to continue working.
- The current calendar event is the hard scheduling boundary.
- Pauses, idle time, suspend, and interruption remain visible in history.
- Defaults adapt to observed local behavior without hiding the current plan.
- Metrics help the user tune work and recovery; they do not measure personal worth.

## Rhythm model

A count rhythm defines the focus, short-break, and long-break durations, and which focus position gets the long break. A sequence rhythm defines a bounded repeating list of focus and break steps. The presets `creative`, `balanced`, `deep`, `extended`, and `adaptive` use the same explicit fields as custom rhythms. The app validates a configuration in full before it accepts it, and a malformed configuration leaves the active one unchanged.

New events and projects start with `balanced`. Adaptive is experimental while its tuning continues:

- Event and project preset pickers offer it only when Settings > Focus > Experimental enables it.
- That setting is off by default, and turning it on asks for confirmation.
- An event or project that already uses adaptive keeps it listed.

Adaptive mode proposes the next rhythm from local completed history and current context. It stays within a fixed safe range and the active event deadline. The visible plan always states the current opportunity and the next transition.

Detailed logic lives in [Pomodoro algorithms](../../algorithms/pomodoro/README.md).

## Run lifecycle

A run starts automatically when a Pomodoro-enabled Calendar event is due. On desktop, it starts once the app sees fresh local input. On Android, it starts while the app is in the foreground. Android never starts a run from a Calendar alarm while the app is in the background. The Focus menu offers no explicit start, only pause and resume. Each run records one configuration snapshot, so later preference edits do not rewrite active or past runs.

One device at a time runs the session of an event, and every device shows that one session with one set of controls. The Focus menu pauses, resumes, or stops the session and ends its break, whichever device runs it. Another device applies the request while its app runs, and a request without an answer ends after 60 seconds. Closed runs replicate, so Calendar history shows sessions from every device.

- A desktop with a present user takes the session over from a phone, because it can enforce breaks and detect idle time.
- A desktop that takes over a finished break shows its finished break screen and waits for the user.
- A phone with the app open takes over a session whose desktop saw no input for too long.
- A stopped session stays stopped on every device.

[Focus authority](../../algorithms/pomodoro/focus-authority.md#one-run-per-occurrence) owns the rules.

A phone without a run of its own follows the run of another device. It shows the same notification, blocks the same apps, and covers the app during a break. It follows only while its app process runs.

A phone that runs the session alone asks for the user at each return to focus. The session starts only while the app is open. A finished focus phase starts its break by itself, also while the app is closed. A finished break waits until the user returns, in the app or from the notification. At most one focus phase thus passes without a confirmation.

UI countdowns render the accepted phase. A missed event or an unanswered break return never creates a later focus interval. See [Focus authority and evidence](../../algorithms/pomodoro/focus-authority.md).

Only one run is active at a time. Starting another requires an explicit stop or an adjacent-event handoff.

## Calendar boundary

An event-linked run cannot plan work beyond the event end. When less time remains than a normal phase, the opportunity clips to the deadline. Event deletion, archive, recurrence edits, and time changes follow Calendar active-session protection. Historical runs keep their original occurrence identity even after the live event is archived or materialized.

## Pause, interruption, and extension

Manual pause freezes the active phase and records why. Idle and suspend pauses remain distinct because they represent different evidence. Stopping records an interrupted or completed terminal state. Undoing a Calendar deletion never restarts a stopped run or removes history.

Each focus phase can be extended once, from the ending warning shown one minute before its deadline. Breaks can be extended from the break screen. Extensions never cross the event end.

## Breaks

Break transitions open a full break screen on desktop. On Android they post a notification and cover the app with a break screen. When a break ends, the app waits for the user to return; overtime is explicit and never silently converts into focus. The user can return from any device that shows the session. See [Break screen](break-screen.md) and [Idle and suspend](idle-and-suspend.md).

## Progress surfaces

The title-bar ring, tray icon, Android ongoing notification, and Calendar rail share one semantic plan but present different detail. They never use contradictory progress definitions. See [Progress displays](progress-displays.md).

## Notifications

Native notifications name the current transition and offer only actions that the platform and state can really perform. Rust owns scheduling, and Svelte supplies bounded localized text.

- Desktop focus ending warnings fire once per accepted deadline. Linux and Windows notification actions carry the displayed run, phase, and vault identity, and offer extension only while it is still available.
- Manual-pause reminders repeat at the configured interval until the user dismisses them, resumes, or stops, or the event ends. The interval is 3, 5, 10, or 15 minutes, or off. They offer Resume and Stop asking, bound to the paused run and phase. Implementation gap: the native owner currently repeats them every minute and does not read this setting.
- When the desktop application quits during a session, the session pauses. The phone then gives the same reminder every minute, and Resume continues the session there. The session menu of the phone offers the same. [Application exit](../../algorithms/pomodoro/focus-authority.md#application-exit) owns the rules.
- After a delayed wake, a repeating reminder fires once, and its next repeat counts a full interval from that moment. The app never replays missed alerts, and a warning whose deadline has passed does not fire.
- Android schedules commitment and accepted-phase deadline reminders natively while the Activity is absent. A reminder never creates execution. The ongoing notification offers Resume during a manual pause, and the alert of a finished break offers the return to focus; see [Progress displays](progress-displays.md#android-ongoing-notification).
- Delivery failures and permission denial never change execution history or block timer use. When Android denies exact alarms, the app uses a less precise fallback and explains the effect.

## Cross-feature behavior

- Calendar owns event timing and active-event identity.
- Music can apply phase soundtrack assignments and optional manual-pause ownership.
- The distraction blocker can apply phase rule snapshots.
- Projects provide event and rhythm defaults.
- Work environments may later add context defaults without replacing run state (planned).
