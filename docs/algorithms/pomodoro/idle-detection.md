# Idle detection

Idle detection pauses a running desktop focus phase when operating-system input inactivity reaches the event's threshold. It never captures keystrokes, pointer content, camera frames, or application text. This document defines activity sources, sampling, pause timing, focus failure, and the interaction with suspend. [Idle and suspend](../../features/pomodoro/idle-and-suspend.md) defines the overlay, the user choices, and the threshold options in Settings.

## Platform sources

The native adapter returns one of these: the elapsed idle milliseconds when the platform source succeeds, or an explicit unavailable value when it fails. It also returns a best-effort webcam-in-use signal.

| Platform | Idle source | Webcam signal |
| --- | --- | --- |
| Linux | GNOME Mutter `IdleMonitor.GetIdletime` through `gdbus`, then `xprintidle` | Any other process holding an open `/dev/video*` file descriptor |
| Windows | `GetLastInputInfo` against the system tick count, handling one 32-bit wrap | Current user's camera capability-use registry state |
| macOS | `ioreg` `HIDIdleTime` for `IOHIDSystem` | Known camera helper processes running |
| Android and others | Unavailable | None |

- A platform without a source reports unavailable.
- Mobile lifecycle recovery is separate. It never infers idle from missing foreground activity.
- Command-backed sources read bounded output, and the adapter kills them at a fixed deadline. A stalled session bus or probe thus reports unavailable and does not hold the Focus runtime.

## Webcam suppression

When the webcam appears to be in use, idle pausing is suppressed. A meeting or recording is thus not marked as failed focus only because keyboard and pointer input stopped. The signal is best effort: a false negative may still produce an idle pause, and a false positive may delay one.

The app never collects or persists a camera stream, frame, microphone data, window title, or meeting identity. It does not keep the signal as adaptive history.

## Threshold contract

The run's configuration, or an explicit runtime override, supplies `idle_timeout_minutes`. Null disables detection. A configured value must be an integer from 1 to 120. Zero is rejected, not treated as disabled.

Idle triggers when the reported idle duration is greater than or equal to the threshold, and only when all of these hold:

- The platform is desktop and the sample is fresh and valid.
- A run is open and in running mode, not paused, suspended, or waiting.
- The active segment is focus.
- The threshold is enabled.
- The webcam is not in use.

## Sampling

While a run is open, the native owner samples activity every 15 seconds. The pause is backdated to the inferred idle start, so sampling delay never counts as focus. It only delays when the overlay appears. The interval is implementation policy, not stored meaning, and may change after measurement.

## Creating an idle pause

At threshold crossing, the idle start is the sample time minus the reported idle duration. It is clamped to the active segment and prior pause evidence. The owner then:

1. Persists an idle pause from that start.
2. Appends an `idle_detected` run event.
3. Enters idle pause mode.

The focus segment stays active while the pause is recoverable.

## Focus failure

The 60-second grace starts only when the idle overlay reports that it was painted and visible. The overlay acknowledges one specific run, segment, and detection time within the current vault generation. Rust records the first accepted acknowledgement with its own clock.

- Duplicate or stale acknowledgements cannot extend the grace or acknowledge a newer warning.
- A failed acknowledgement write is rejected and may be retried. Slow or failed presentation leaves the pause recoverable, and the event end still applies.
- Grace uses a monotonic clock, so civil clock corrections cannot shorten or extend it.
- Recovery and vault resume discard visibility markers. A restarted owner must show its own warning and get its own acknowledgement.

When the grace elapses, the focus segment is interrupted at the idle start with reason `focus_failed`. A later return starts a new focus segment with the configured duration, capped by the event end. The failed segment never reopens. The 60-second value is user-visible policy, so a change to it requires updates to feature copy and tests.

Reason: if the grace counted from detection, a slow or hidden overlay could fail the user's focus before they saw a warning.

## Return before failure

Resume closes the idle pause at the return time and shifts the phase deadline by the pause duration. Stop closes the segment and run, and the idle interval does not count as focus. Repeated resume or stop commands are idempotent.

## Interaction with suspend

A clock discontinuity means the system slept or the owner stalled, not that the user stopped typing. Suspend handling runs first, and idle detection is skipped while suspended, so one away interval never produces two pauses. Startup recovery never queries current idle time to reclassify an offline interval as idle.

## Unavailable sources

A failed platform query produces an explicit unavailable sample. The owner does not treat it as activity and does not create or backdate an idle pause. It exposes the unavailable state in the accepted snapshot. A user-visible degraded-state indicator is planned.
