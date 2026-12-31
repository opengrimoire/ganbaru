# Pomodoro schema

Pomodoro persistence separates the planned rhythm, one run's configuration snapshot, actual phases, pauses, lifecycle events, native execution state, and adaptive evidence. Later Calendar or preference edits thus never rewrite history. [Plan and history](../../algorithms/pomodoro/plan-and-history.md) owns the derivation rules.

## Tables

| Group | Tables |
| --- | --- |
| Configuration | `calendar_event_pomodoro_configs`, `calendar_event_pomodoro_config_count_rhythms`, `calendar_event_pomodoro_config_sequence_steps` |
| Run history | `pomodoro_runs`, `pomodoro_run_count_rhythms`, `pomodoro_run_sequence_steps`, `pomodoro_segments`, `pomodoro_pauses`, `pomodoro_run_events`, `pomodoro_run_adaptive_snapshots` |
| Native execution | `pomodoro_execution_state` (one revisioned accepted state), `pomodoro_execution_receipts` (command ID, request, and result) |
| Device activity | `pomodoro_device_activity` (what each device is focusing on, one row per stable device id) |
| Control requests | `pomodoro_control_requests` (what each device asks another device to do with its open run, one row per requesting device) |
| Adaptive | `pomodoro_adaptive_*` policies, bounds, experiments, variants, assignments, outcomes, decisions with values, reasons, and state scores, context snapshots and states, data quality flags, and planned blocks |
| Calendar archive | `calendar_event_archive_pomodoro_*` copies of Pomodoro configuration kept with archived Calendar events |

## Event configuration

An eligible Calendar event has one Pomodoro configuration. Count rhythms define focus, short break, long break, and long-break cadence. Sequence rhythms define a bounded repeating sequence. A rhythm replacement validates the complete new shape, then replaces its child rows in one transaction. The optional idle timeout is positive when present; null disables idle detection and zero is invalid.

Configuration is future intent, never the source of truth for a phase that already started.

## Runs

A run is the durable session header. It records the concrete event, original recurring-series identity, event date, and planned window. It also records the actual start and end, end reason, and start trigger. Snapshots of the title, rhythm, and idle setting, the heartbeat, and inherited focus and phase progress complete it. Inherited state is copied onto the new run, not recomputed through older runs. A run thus stays self-contained after earlier Calendar rows are archived.

Calendar edits may retarget a run through separate current-reference columns (`current_occurrence_id`, `current_event_date`, `current_event_title`); the original provenance is never rewritten. History reads resolve the current reference, or else the original occurrence identity, in the same snapshot as segments and pauses. Oversized identity, segment, or pause sets fail explicitly instead of producing a truncated rail.

Recurrence protection uses original home-zone occurrence identities, not the run's device-local planning date. The two can differ around midnight and are never interchangeable.

Triggers that skip sync apply enforce these rules on a device, because partial unique indexes cannot replicate:

- At most one run is open.
- At most one segment is active across open runs.
- A segment has at most one open pause.
- A segment has an actual end and an end reason exactly when it is completed or interrupted.
- A pause reason is manual, idle, or suspend.

Multiple runs may refer to the same event and are never merged by title, time range, or event identity. A cross-block transition or reconfiguration closes the current run and starts a new one.

## Segments and pauses

Segments represent phases that actually started; the future plan is never pre-created. A segment records run, phase, rhythm position, planned and actual boundaries, status, and chosen duration. Completed and interrupted rows are immutable. Planned UI bands are projections.

A pause belongs to one segment, with a reason, a start, and an end that is null only while open. It cannot start before its segment, extend past a closed segment, or overlap another pause. Paused time is not progress.

## Run events

Run events are append-only explanations for lifecycle decisions that segment rows do not fully express, such as skip, extension, reconfiguration, transition, stop, completion, and recovery. They are audit evidence, not canonical state. Command receipts and state preconditions prevent duplicate semantic events on retry.

## Native execution

`pomodoro_execution_state` holds the accepted execution snapshot with a revision. Every command validates the expected revision. It stores its receipt in the same transaction as the canonical rows it changes, so a retry returns the original result. [Focus authority](../../algorithms/pomodoro/focus-authority.md#recovery) owns the recovery rules. The heartbeat bounds desktop recovery and is not an activity log. Recovery is idempotent.

The stored state nests the execution mode as a tagged object. It carries only that mode's facts (idle, suspend, return, and paused prompt evidence), so evidence cannot outlive its mode. An empty object is the stopped state. The command snapshot flattens the same mode, so `mode` stays a string beside its facts. Segment status is typed as active, completed, or interrupted, the same as the segment CHECK.

## Adaptive data

Adaptive Pomodoro is local and explicit opt-in. Storage separates context and policy snapshots, boundary decisions, experiments with bounded variants, deterministic assignments, outcomes and aggregate evidence, and terminal experiment state with cooldown.

A decision records the previous and selected value, reason codes, state scores, policy version, and target phase or run. It commits in the transaction that starts the affected segment or run. Outcomes are appended later and never rewrite the decision. See [Adaptive policy](../../algorithms/pomodoro/adaptive-policy.md) and [Adaptive experiments](../../algorithms/pomodoro/adaptive-experiments.md).

## Replication

Run history, device activity, and control requests replicate as the Focus sync domain. Execution, receipts, and adaptive tables stay local.

- A run publishes when `ended_at` is set, together with its rhythm, segments, pauses, and run events. The rows of open runs and heartbeats never leave their device.
- Pauses are keyed by their position in start order within the run.
- `inherited_from_run_id` is plain text, because the run it names may be absent on some devices.
- The activity row carries state, occurrence, event title, phase bounds, and an expiry. It also carries the phases of the open run with their pauses in `segments_json`, up to the newest 64, so the Calendar of other devices can draw the run before its history replicates. It is rewritten only when these values change on a lifecycle transition, never on heartbeat.
- `companion_json` on the activity row holds one versioned document with the facts that another device needs to follow and control the open run. Sync checks only that it is JSON of at most 16,384 characters. The executing device writes it with the row and clears it when the run ends. A reader ignores a document with an unknown version or a wrong shape. Version 1 holds:
  - `mode`: the exact mode, such as `running`, `manual_pause`, `idle_pause`, `suspended`, or `return_wait`.
  - `remainingMs`, `totalMs`, and `eventEndsAtMs`: the time left in the phase when the row was written, the length of the phase, and the end of the event.
  - `stateChangedAtMs`: the last mode or phase change, on the clock of the executing device.
  - `next`: the phase and duration that the executing device enters by itself. It is absent when the next step needs the user.
  - `released`: true when the application of the device quit with the run open. It is absent otherwise. See [Application exit](../../algorithms/pomodoro/focus-authority.md#application-exit).
  - `handledRequests`: the last handled control request of each requesting device, for at most 16 devices, with its outcome (`applied` or `rejected`), a rejection code (`wrong_run`, `state_changed`, or `not_allowed`), and the time. An answer changes only this document, not `updated_at_ms`.
- A control request names its target device, its run, an intent, and the `updated_at_ms` of the activity row that the requester saw. Only the requesting device can write its row. The request merges as one value, and null request columns mean that no request is pending. No code writes or executes requests yet.

The Focus domain manifest in `crates/ganbaru-sync/` owns the exact merge kinds.

## Time and deletion

Timestamps in this domain use normalized text. Durations derive from instants and closed pauses, not local clock labels.

Calendar deletion and recurrence edits keep referenced history, and a run stores enough event context to stay readable after archive. Cleanup may rebuild derived adaptive aggregates but never silently deletes canonical segments, pauses, decisions, or outcomes in retention scope.
