# Focus authority and evidence

**Status: Partial.** This document defines what may start or advance Focus execution, and what counts as evidence. A native owner on desktop and Android drives admission, transactional execution, adaptive decisions, recovery, and accepted-phase publication. One device at a time executes the run of an occurrence, and every other device shows and controls it. Closed runs and device activity replicate. The [Pomodoro feature](../../features/pomodoro/README.md) tracks physical platform acceptance.

## Independent facts

These facts are independent, and none implies another:

- A commitment is a Calendar plan.
- An executing run is an accepted interval with persisted state.
- Activity is an observation from an authorized local source or an explicit user confirmation.
- Freshness describes when a remote response arrived.

A timer measures an accepted interval. It does not prove productive work. Calendar projections, phone backgrounding, screen-off time, and silence from another device are not activity evidence.

## Admission

- **Desktop:** an automatic start requires an eligible Calendar event and a new native activity observation. The observation must show input at or after the event boundary, no older than 15 seconds. Missing, malformed, future, or stale observations cannot authorize execution. While a due commitment waits for activity, the owner checks again every 15 seconds. Manual start stays available when the source is unavailable.
- **Android:** the app starts an eligible Calendar event automatically while it is in the foreground, which is its presence evidence. A due event starts when the app opens if the app was in the background. Calendar alarms carry reminder data only, never a run ID, phase plan, or running flag. Permission denial never starts a session.
- A run publishes running state only after its initial write commits. A failed write leaves no executing timer. A late start uses its actual acceptance time.
- When another device runs the occurrence, automatic admission follows the rules of [one run per occurrence](#one-run-per-occurrence). Replicated history and activity are never activity evidence for this device.
- A finished break that waits for return is not an accepted phase. No wait time can start focus. The user must accept the return ("Ready to return") on any device that shows the session.
- On Android, a focus phase that ends without the user starts its break at the planned end. A break is not focus time, so it needs no evidence. With the next break skipped, the finished focus phase waits for the user instead.

Reason: without these rules, a phone alarm or a desktop that was off at event start could fabricate focus history. That history would then drive the distraction blocker or Music as if the user were working.

## Native owner

`ganbaru-pomodoro` owns admission, transitions, pauses, recovery, history, and adaptive boundary decisions. The Tauri app runs one serialized native owner per active vault. Svelte never runs execution timers or writes runs, segments, pauses, or adaptive rows. It sends semantic commands and paints accepted snapshots. On Android, Kotlin delivers lifecycle observations without a WebView.

- Every command carries an ID. An accepted command stores an immutable receipt in the same transaction as its effects, so a retry returns the committed result and does not execute again. An earlier receipt cannot replace a later stopped run.
- User actions are bound to the revision shown when the user clicked. The owner rejects stale revisions. They never postpone execution deadlines.
- The outgoing and incoming phases, the adaptive decision, and the receipt commit in one transaction. A failed timezone resolution or persistence write rejects the operation without publishing execution. Oversized or malformed evidence instead degrades the decision, as [the adaptive policy](adaptive-policy.md) describes.
- The Calendar configuration and the adaptively selected rhythm stay separate, so a policy change cannot pose as a Calendar reconfiguration. Accepted phase durations are fixed. Only a later boundary can select another rhythm.
- Presentation subscriptions carry compact revision and availability notices. They are bound to the calling window, limited to eight, and expire after 30 seconds without renewal. Reading presentation never admits a run.

## Recovery

Recovery reads canonical SQLite state only, never a notification projection. Repeated recovery creates no new history.

- **Desktop:** an open run found at startup closes as interrupted at its last heartbeat, bounded by the event end. An open run writes a heartbeat every 15 seconds. A [released run](#application-exit) stays open instead, and its user continues it.
- **Android:** a committed phase and its pauses resume when still valid. A focus phase whose deadline passed completes at that deadline, and its break starts at that deadline. A break whose deadline passed completes at that deadline and enters return wait. An elapsed event expires the run. Recorded time never exceeds the accepted phase deadline.

Reason: a desktop crash leaves no trustworthy evidence after the last heartbeat. Android often suspends JavaScript while the committed native phase stays valid.

## Cross-feature effects

Notifications, overlays, tray, sounds, Music, the distraction blocker, and Android Guardian are effects of committed state, never inputs to it.

- Effects carry the Focus publication generation and the active vault generation. Just before delivery, the owner checks them again against current native authority and drops superseded, stopped, or different-run effects.
- Effect validity is a monotonic lease of 15 seconds, clipped to the accepted phase and event deadlines. Return wait, failed, stopped, and expired phases cannot authorize phase-dependent rules.
- A separate worker delivers effects and coalesces to the latest request. A slow or failing platform operation never delays execution. It retries with its own backoff and reports a pending-delivery diagnostic.
- Android notifications describe the current accepted phase. During running focus they also describe the break that follows it, which the native service shows while the Rust process is absent. They never show a later focus phase.
- The alert at a break end offers the return to focus. The Focus owner executes that action as a command, so a notification never advances a run by itself. Alarm delivery and committed-completion delivery share one receipt, so a boundary alert fires once.
- On Android, the Guardian service accepts a phase only after it checks current native authority. It uses an app-private, read-only provider bound to the Rust process identity, so an old process cannot overwrite newer state.

## Vault lifecycle

Vault selection, replacement, and snapshot bootstrap freeze the native owner before they close pools, through the shared [vault operation boundary](../../data/architecture.md).

- Freeze revokes effect admission at once.
- Freeze waits up to ten seconds for the owner and five seconds for the delivery worker. On timeout it fails quiescence instead of abandoning work.
- Lifecycle revisions prevent an earlier freeze or resume from overriding a later one.
- After resume, the app must show idle warnings again and get a new acknowledgement.

## Idle grace

Idle failure counts from the first committed visibility acknowledgement of the current warning, so missing visibility cannot consume the grace period. [Idle detection](idle-detection.md#focus-failure) owns the grace rules.

## Multiple devices

Each device runs its own native owner and writes only its own runs, so Focus works the same on every device.

- A run replicates once it closes.
- The device activity row is rewritten in the same transaction as each start, phase change, pause, resume, and stop, never on heartbeat. The answer to a control request updates only its companion document.
- A running row expires 10 minutes after its planned phase end. A paused row expires 30 minutes after the pause began. A row of a [released run](#application-exit) expires at the event end. A device that goes silent thus stops blocking admission elsewhere.
- The reading device compares expiry with its own clock, so clock skew between devices shortens or lengthens that window.
- Activity is advisory. It never counts as activity evidence for this device.
- The activity row carries the phases of the open run. The Calendar of other devices draws the run from them and counts its remaining time itself. It stops counting when the row expires.
- A device never writes the run of another device. It can only send a [control request](#control-between-devices), which the executing device accepts or rejects.

### Application exit

A desktop application that quits in order releases its open run. No device continues a released run by itself.

- Focus time stops at the exit, as with a manual pause. A break goes on, and then waits for the return.
- The application publishes the release and gives sync a few seconds to deliver it before it exits.
- Every other device shows the released run and offers to continue or stop it. It sends no control request, because the application that has the run is closed.
- A device that continues the run starts its own run, in the same phase and with the time already spent.
- Android repeats a reminder while the released run is paused, with Resume and Stop asking. The device schedules it natively and binds it to the run.
- The application that released the run shows it again after a restart. It closes that run when another device continued or stopped it.
- A released activity row stays fresh until the event ends, because its device writes no newer one.

Reason: nobody is known to work after the exit, so the time must not count. An unreachable device is not evidence of an exit, because a phone away from home cannot reach a desktop that still runs the session. Only the published release starts the reminder.

Implementation gap: a computer that sleeps, crashes, or loses power publishes no release. Other devices then show its last state until the activity row expires.

### One run per occurrence

Each device reads the open runs of the other devices from their activity rows. All devices apply the same rules, so they agree without a coordinator.

- A device starts no second run of an occurrence that another device runs.
- A device with a present user takes a run over when the other device saw no input for too long.
- A desktop with a present user also takes over the run of a phone that runs or waits for return.
- The new run starts in the same phase and keeps the time already spent in it.
- When the break of the other device is over, the new run waits for the user before the next focus phase.
- When the focus phase of the other device is over, the new run enters the phase that the device announced.
- A device checks for a takeover at once when the runs of other devices change.
- When two devices run one occurrence, one of them closes its run. A run whose user left yields first. Otherwise the desktop keeps its run, and the smaller device ID does between equal platforms.
- The device that closed its run follows the run of the other device.
- A stop by the user ends the session of that occurrence on every device. No device starts it again by itself.

Reason: a desktop can enforce a break and detect idle time, and a phone cannot. The user sees one session, whichever device runs it.

## Control between devices

A device can ask another device to change the run that the other device executes. Only the device that executes a run changes it. Requests and answers travel through vault sync, so they need no other connection.

### Requests

- Each device has one request row and writes only its own row. A device has one pending request at a time.
- A request names the target device, the run, the intent, and the time of the activity row that the user saw.
- The intents are pause, resume, stop, advance, skip break, extend break, and extend focus. A request never starts a run and never changes configuration.
- The app refuses a request when the target has no fresh open run with that identity, or publishes no companion document.
- The app starts a sync pass immediately after it writes the request.

### Execution

The Focus owner of the target reads the requests after sync applies rows. It applies a request only when all these conditions are true:

- The named run is the open run of this device.
- The device did not handle this request before.
- The requester saw the current state. The activity row it saw is not older than the last mode or phase change of the run. Both times come from the clock of the executing device, so clock skew has no effect.

The owner executes the intent as a local command, with the request ID as the command ID. Admission rules, history, effects, notifications, and Music thus follow as for a local action. A repeated request has no second effect. Any other request that does not meet the conditions is rejected, never guessed. A device without an open run records no answer, because the end of the run already settles the request. The executing device publishes the outcome in its companion document. Temporary failures, such as a busy database, repeat after 5 seconds with a new evaluation.

### Settling

The requesting device clears its request in one of these cases:

- The companion document reports the request as applied or rejected.
- The run of the target is gone.
- 60 seconds pass without an answer.

The Focus menu shows a pending request on its control. A rejected or expired request shows an error until the run changes or the user makes a new request.

### Companion document

The executing device writes the companion document with its activity row, in the same transaction, and clears it when the run ends. [The Pomodoro schema](../../data/schema/pomodoro.md) owns its content. There is no heartbeat. A document with an unknown version or a wrong shape counts as absent, and that run then has no remote controls.

A companion document is a cached projection. A device must not create running state or focus history from it. Phase enforcement from it needs the limits of the next section. Silence from a device means unavailable, never focus or idle.

### Following

A device without an open run follows the newest run of another device. It stores nothing about it.

- While a phase runs, Music follows it, and Android shows its notification and applies its app rules.
- Every followed phase has an end. A running phase ends at its planned end, and a pause ends when the activity row expires. After that end, the device enforces nothing until new facts arrive.
- After the planned end, the device can continue with the one next phase that the document announces, and no later one.
- A stop request from the device ends the following at once, also without an answer. A rejected request starts it again.
- A local run always has priority over a followed run.
- The [break screen](../../features/pomodoro/break-screen.md#android) covers only a confirmed break, never an announced one.
- While a followed run waits for return, the Android alert that offers the return stays. Its action sends a control request.
- The process must be alive to follow. A phone in the background learns about a change at its next sync.

### Limits

- A device executes requests only while its app process runs. A phone in the background syncs about every 15 minutes, so a request to it usually expires after 60 seconds.
- If the requesting device stops before it can withdraw a request, the request can arrive late. The target still applies it when the state did not change since then.
