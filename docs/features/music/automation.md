# Music automation

Music automation selects playlist and soundscape behavior for Pomodoro phases and Calendar occurrences. Per-track configuration stays in playlist memberships, not in Calendar events. The native Music session makes every automatic selection (see [Playback](playback.md)), and the frontend only renders provenance and accepted output.

## Phase assignments

Focus, short break, long break, and the no-Pomodoro context of a timed event each have their own assignment. Each phase can:

- Inherit from a lower-precedence source.
- Play a selected playlist automatically.
- Prepare a selected playlist without starting it.
- Pause music.
- Keep the current music.
- Select one soundscape, pause, keep, or inherit the soundscape independently where supported.

Assignments store playlist and soundscape intent only. Start, end, skip, rate, volume, weighting, and enabled state remain playlist-membership behavior.

The event defaults of a project show a playlist and, where soundscapes are supported, a soundscape for Focus, Short break, and Long break. A chosen playlist plays automatically, and an empty choice means silence. Each phase boundary starts a fresh track and avoids the previous one when alternatives exist. The soundscape choice is None (the default) or a soundscape, so a phase can play music or a soundscape alone.

The Calendar event panel uses the same choices for event overrides: one Playlist and one Soundscape row without Pomodoro, or a pair per phase with Pomodoro.

- Each choice shows the effective value and resolves separately. Choosing the project's value again clears that part of the override.
- None over a project soundscape is stored as keeping the current soundscape.
- When the event plays something, the section toggle silences it. Each phase that plays a playlist or soundscape gets an override that pauses it.
- A silenced soundscape is stored as an explicit pause. That pause stops any soundscape, also one started by hand.
- When the event plays nothing, the toggle clears the overrides, so the project choices apply again.

The full assignment record supports every behavior in the first list. Soundscape configuration inside playlists is planned.

## Ownership and precedence

Assignment sources:

- **Project default:** the reusable project setting.
- **Event snapshot:** project intent copied when an event is created or explicitly refreshed. Later project edits do not rewrite existing snapshots.
- **Event override:** an explicit event-specific choice, always distinguishable from inherited intent.
- **Work environment:** planned.

Precedence is event override, then a future work-environment assignment, then the event's project snapshot, also for assignments that only select a soundscape. A missing or deleted playlist or soundscape produces an explicit unavailable result, never a silent substitute.

Deleting a playlist with a replacement rewrites Music phase assignments only. Project and event playlist settings that named it fall back to no playlist, and the delete dialog counts them before the user confirms. The replacement applies on every device. A phase assignment that another device later sets to the deleted playlist reports it as unavailable.

## Output device

Each event names the kind of device that plays its music: desktop or phone. The rule stops two devices from starting music by themselves at the same time. It covers both the Calendar and the Focus activation.

- An event created in the app names the kind of the device that creates it. An event without a choice plays on a desktop.
- On a device of the other kind, the activation only selects the playlist, and only while Music plays nothing there. No playlist and no soundscape starts.
- The activation never replaces, pauses, or stops music that plays on a device of the other kind.
- A manual play always works on every device.
- A playlist is selected even when none of its tracks can play on the device. Those tracks stay visible as unavailable.
- Calendar activation runs only on desktop, so an event without Pomodoro that names the phone does not start by itself.
- A device follows a Focus run that another device executes and applies the same rule. Its music starts, pauses, and resumes with that run, as [Following](../../algorithms/pomodoro/focus-authority.md#following) defines.

## Calendar activation (desktop)

While a timed event without Pomodoro is active, the native owner reads canonical Calendar occurrences and resolves the event's assignment.

- When events overlap, the event that ends earliest wins, then creation order, then stable identity.
- The owner schedules the next known boundary and refreshes on edits.
- All-day, cancelled, and Focus-configured events cannot create a Focus phase.
- A failed Calendar read leaves unrelated playback running.

## Focus activation

An open committed Focus run takes priority over Calendar automation. Committed Focus transitions apply their assignment through the native owner with a bounded validity lease tied to the run, segment, and vault generation.

- Duplicate delivery cannot restart a track or extend its lease.
- An expired or revoked lease pauses playback that the effect still owns. Delayed older effects cannot revive it.
- Scheduled Calendar projections alone never authorize Focus playback.
- A soundscape-only assignment leaves main music ownership unchanged.
- The accepted state commits before decoder delivery.
- On desktop, an automatic start whose delivery is interrupted runs again a few times with growing waits, because nobody is there to press play. An unavailable audio device and a changed Focus revision are examples. A manual action, a new phase, or a Focus pause of Music cancels it. A start by the listener is never retried. This rule also applies to Calendar activation.

## Manual control and ownership

A manual action always wins until the next accepted activation. Music keeps a separate manual-intent revision, so a manual action supersedes any pending automation pause or resume.

- The preference `Pause if the focus session is paused` pauses Music only when it was playing, and records that Focus caused the pause. Resume restarts Music only if that ownership still applies.
- Desktop Focus completion audio attenuates and pauses playing Music, and keeps its position and persisted volume. Music resumes after the completion sound only if the same session, track, manual revision, and Focus context still own the pause. A manual control, a new track, or a changed assignment supersedes it.
- Review playback in the playlist builder defers automatic takeover. Leaving Review lets the owner reconcile eligible automation. The deferred activation does not count as consumed.

## Soundscapes

Each phase resolves soundscapes apart from playlist media. Music can continue while the soundscape changes, and the reverse.

- Automation replaces what is playing with the available layers of one specified soundscape. It never mixes them into the listener's current soundscape.
- A phase or event that chooses no soundscape stops a soundscape that an earlier phase or event started. A soundscape never carries over.
- An automatic soundscape also stops when its Focus run ends, or when its Calendar event ends with no run open. This applies even where Music stays with the listener after a Calendar-only event.
- A soundscape started by hand keeps playing until a phase picks one or a stored pause stops it.
- Keep-current rows behave as choosing nothing.
- Manual changes during a phase are temporary. They never rewrite project or event assignments.
- Platforms without the soundscape engine omit these actions.

See [Soundscapes](soundscapes.md).

## Planned integrations

- Work environments can provide context-specific phase overrides once their model exists.
- A sleep alarm can request a wake-up playlist after dismissal.
- An edge panel can show transport state without owning automation.

See [Projects settings and scheduling](../projects/settings-and-scheduling.md), [Pomodoro](../pomodoro/README.md), and [Work environments](../work-environments.md).
