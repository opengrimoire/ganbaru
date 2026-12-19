# Pomodoro plan and history

A Pomodoro run stores facts about what happened. It does not create future focus and break phases in advance. The owner writes a segment only when a phase starts. Projection derives the future plan from the run snapshot, inherited state, the current event boundary, and recorded adaptive decisions. Stop, reconfiguration, Calendar edits, and recovery thus never delete speculative rows or rewrite history.

## Durable roles

**Run.** The session header. It snapshots event and recurrence identity, planned event window, actual boundaries, rhythm, idle setting, title, start and end reason, heartbeat, and inherited state. One event may have several runs. A cross-block transition or a reconfiguration creates a new run and does not move older segments.

**Segment.** A focus, short break, or long break that actually started. It records phase, rhythm position, planned and actual boundaries, chosen duration, and status.

- An active segment is the canonical current phase.
- A completed segment reached its accepted boundary.
- An interrupted segment ended for stop, event expiry, focus failure, reconfiguration, crash recovery, or another recorded reason.
- Planned and skipped bands in the UI are projections, never rows.

**Pause.** An interval inside one segment, with a reason, a start, and an end that is null only while open. A segment may contain several non-overlapping pauses. Pause time is excluded from progress. Resume closes the pause and moves the phase deadline. A pause never closes the segment by itself.

**Run event.** Append-only audit evidence for lifecycle decisions: skipped break, extension, reconfiguration, transition, stop, completion, idle detection, focus failure, and recovery. It is not a second state machine. Adaptive choices use dedicated decision and outcome records.

## Future plan derivation

Projection starts from the run start, the rhythm snapshot, the normalized inherited position, inherited focus, the event end, and persisted segments and pauses.

- Count rhythms alternate focus and break. They choose a long break after the configured focus cadence.
- Sequence rhythms follow their bounded repeating steps.
- Projection uses persisted history first and never draws a second band over an existing segment.
- It then derives only the unpersisted future, clipped at the event end and the display window.

When an adaptive boundary decision selects a value, the decision and the new segment's planned timestamps persist together. Later projection uses the recorded value and does not compute the policy again, which could give a different result.

## Inherited progress

Adjacent or overlapping eligible Calendar blocks may continue one work rhythm, while each block gets its own run. The outgoing run supplies accumulated non-paused focus, normalized rhythm position, any compatible active break, and its own identity for audit. The new run stores these values directly and never derives them later from older runs.

The [state machine](state-machine.md#cross-block-transition) decides whether the incoming run starts with a break or continues focus. A real gap resets inheritance.

## Phase start transaction

Starting a phase commits these together:

1. Closure of the outgoing active segment, with its terminal reason and actual boundary.
2. Any run event that explains the transition.
3. Any adaptive boundary decision.
4. The new active segment and its planned deadline.
5. Execution state and the command receipt.

No reader can see two active segments, or an adaptive decision without the phase it selected.

## Paused time

Progress is elapsed instant time inside the segment minus pauses. Duration arithmetic never uses wall-clock labels.

An idle pause may be backdated to the inferred start of input inactivity, clamped to the segment start and prior pause evidence. Suspend is handled before idle, so one away interval is not subtracted twice. Stopping while paused closes the pause and the segment at the selected boundary, and paused time does not become focus.

## Reconfiguration

A configuration change during a phase keeps elapsed non-paused progress:

new remaining = max(0, new phase duration minus elapsed progress)

- A longer duration extends only the amount still required under the new duration.
- A shorter duration shortens the remaining time.
- A duration below elapsed progress makes the boundary due at once.

The [state machine](state-machine.md#reconfiguration) owns the run transition. Completed and interrupted segments do not change.

## Event boundary

The Calendar block end is a hard cap, and projection clips at it. At expiry, the active segment closes as interrupted, unless it completed at the same instant. The owner writes no break segment for a focus that was planned to finish after the event end. An adjacent eligible block may inherit that focus in its own run.

## Plan versus actual

Analytics compares the plan with what happened. The plan comes from the run snapshot and recorded decisions. The actual side is the segments that started, their pause-adjusted durations, skips, extensions, focus failures, stops, block expiry, and later adaptive outcomes. Never rebuild an old plan from the event's current configuration.

## Worked examples

### Ordinary count rhythm

The configuration is 25 minute focus, 5 minute short break, and 15 minute long break every four focuses. A fresh run starts at 09:00.

| Time | Durable result |
| --- | --- |
| 09:00 | Run and active focus segment at position 1 are created. |
| 09:25 | Focus segment completes. Short-break segment at position 1 starts. |
| 09:30 | Short break completes. The run waits for return and creates no focus interval. |
| 09:32 | User accepts the return. Focus at position 2 starts at the actual acceptance time. |

Positions 3 and 4 stay derived until those phases start.

### Idle pause and resume

A 25 minute focus starts at 10:00 with a five minute idle threshold.

| Time | Durable result |
| --- | --- |
| 10:15 | User input stops. Nothing is written yet. |
| 10:20 | A sample reaches the threshold. An idle pause is created, backdated to 10:15. Fifteen focus minutes have elapsed and ten remain. |
| 10:30 | User resumes. The pause closes after 15 minutes and the deadline moves to 10:40. |
| 10:40 | Focus completes with 25 active minutes and 15 paused minutes. |

The segment spans 40 wall-clock minutes but records 25 minutes of focus.

### Shorter reconfiguration

A 40 minute focus starts at 09:00. At 09:28 the user changes the rhythm to 25 minute focus. Elapsed progress already exceeds the new duration, so the focus boundary is due at once. The run closes as reconfigured, and a new run starts with the break that the new rhythm selects. It does not continue for the old 12 remaining minutes.

### Longer reconfiguration

A 25 minute focus starts at 11:00. At 11:10 it changes to 40 minutes. Ten active minutes carry over, so 30 remain and the new deadline is 11:40, subject to the event end.

### Event truncation

An event ends at 15:00. A 40 minute focus starts at 14:30. At 15:00 the event boundary interrupts the segment after 30 active minutes. No break segment is created. An adjacent eligible event may inherit those 30 minutes in its own run.

### Focus failure

Idle is detected and backdated to 13:15. The visible overlay stays unanswered for 60 seconds. The focus segment is interrupted at 13:15 with a focus-failed reason. If the user returns while the event is still active, a fresh focus segment starts with the full configured duration. The failed segment does not reopen.

## Recovery

Recovery never creates rows for a missed future plan. It closes or resumes the one active phase, and projection then derives what remains. See [Focus authority](focus-authority.md#recovery).
