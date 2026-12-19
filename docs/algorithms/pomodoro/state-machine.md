# Pomodoro state machine

The native Focus owner applies one observation or command at a time to the accepted execution state. It does so inside one SQLite transaction, then publishes effects. Svelte sends intents and paints committed projections. [Focus authority](focus-authority.md) defines what may authorize execution.

## Why decisions are explicit

Time and lifecycle code breaks most easily at exact boundaries. Each decision takes a complete snapshot and the current time. Tests can thus build state directly and check event end, phase end, warnings, suspend return, reconfiguration, and overlapping Calendar transitions without a wall-clock wait.

The state machine does not choose which overlapping event owns a run. [Time conflict detection](../calendar/time-conflict-detection.md) makes that Calendar selection first.

## Modes

| Mode | Meaning |
| --- | --- |
| Running | A focus or break segment is active and counting down |
| Manual pause | The user paused the active segment |
| Idle pause | Desktop input inactivity reached the threshold during focus |
| Idle failed | The idle grace elapsed; the focus segment is interrupted |
| Suspended | A clock discontinuity paused the active segment |
| Return wait | A phase ended and the next focus needs user acceptance |
| Stopped or expired | The run ended by user action, recovery, or the event end |

## Observation priority

For each observation, the owner applies these steps in order:

1. Startup recovery, when requested, before anything else.
2. Suspend evidence, before expiry, so the away interval is excluded from any later closure.
3. Calendar block expiry at or after the event end.
4. Calendar reconciliation: an end change or reconfiguration of the same block.
5. The observation itself: automatic admission, activity, idle visibility or grace, deadline, foreground change, or heartbeat.

Block expiry comes before phase completion on the same observation. Work cannot continue outside the owning event only because a phase also reached zero.

## Suspend detection

The native owner compares wall-clock and monotonic time between its own wakes. No frontend timer takes part. Any of these counts as a discontinuity:

- A monotonic gap above 15 seconds.
- Any backward wall-clock step.
- A forward wall-clock step above 15 seconds.

A running segment then receives a closed `suspend` pause that covers the gap, clipped to the event end. It waits in suspended mode until the user resumes or stops. Idle detection is skipped while suspended, so one away interval never produces both pauses. The threshold is lifecycle policy, not database meaning.

## Phase advancement

When a focus phase reaches its deadline:

- If skip-next-break is set, the owner records a skipped break and starts the next focus position.
- Otherwise it starts the short or long break that the rhythm selects for that focus position.
- On Android while the app is in the background, focus completion enters return wait instead, because no surface can show the break.

When a break reaches its deadline, the segment completes and the run enters return wait. Another focus interval requires acceptance. Count rhythms use their long-break cadence. Sequence rhythms use their normalized bounded positions.

Explicit "go to break now" and "start focus now" close the active segment at the command time and record the reason.

The outgoing segment closes before the incoming one starts. Both commit in one transaction with any run event, adaptive decision, and receipt.

## Calendar block activation

When the Calendar reports an eligible block, the owner tells these cases apart:

- No change to the current block.
- The run's block is no longer current because it was deleted, archived, or moved away. The run stops as interrupted.
- Only the current block's end changes. This updates the hard deadline.
- Same-block reconfiguration.
- Transition from an adjacent or overlapping block.
- A fresh session.

Return wait and idle failure are protected from rhythm rebuilds. An end change still updates their deadline.

## Cross-block transition

When an expired run's focus continues into an adjacent eligible block, the owner compares accumulated non-paused focus with the incoming focus duration at the same position:

- If it meets or exceeds the new duration, the new run begins with the appropriate break.
- Otherwise focus continues with the new duration minus accumulated focus.

A real gap starts fresh. The new run stores inherited amounts, so later projection never walks a chain of older runs.

## Reconfiguration

Reconfiguration keeps elapsed active progress, not the old remaining time.

1. Derive elapsed non-paused progress in the current phase, including inherited progress.
2. Determine the new phase duration at the normalized position.
3. If elapsed progress already meets a new focus duration, the next break starts. If it meets a new break duration, the break completes and the run enters return wait.
4. Otherwise the current run closes with reason `reconfigured`. A new run starts with the new configuration and carries the elapsed progress as inherited state. A pause in progress carries over.

Reason: each run keeps one immutable rhythm snapshot, so a change creates a new run instead of changing the old one. Past segments never change.

## Pause and extension

Manual pause and resume work only in a compatible running state. Idle and suspend pauses own their resolution flow, and the generic pause command cannot bypass it. Resume closes the pause and shifts the phase deadline by the paused duration. A paused phase never finishes because its former deadline passed.

A focus phase accepts one extension of up to three minutes. Breaks accept extensions up to a total cap. Neither may cross the event end.

## Side-effect ordering

1. Revalidate the vault generation, command ID, and expected revision.
2. Compute the decision.
3. Persist all canonical rows and the receipt in one transaction.
4. Update in-memory state from the committed result.
5. Publish notifications, overlays, media, tray, anti-distraction, and window projections.

If an effect fails after commit, state stays canonical and delivery retries. User history is never rolled back because a tray or sound effect failed.

## Heartbeats and recovery

An open run writes a heartbeat every 15 seconds. The heartbeat is not a sample of focus activity. Desktop recovery closes an open run at its last heartbeat, because the planned phase end or the startup time can greatly overcount. Desktop and Android recovery must not merge into one formula. [Focus authority](focus-authority.md#recovery) owns the recovery rules.
