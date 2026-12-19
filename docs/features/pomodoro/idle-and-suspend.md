# Pomodoro idle and suspend behavior

Idle detection keeps away time out of focus history. Suspend detection handles a sleeping operating system separately, because it has different evidence and recovery.

**Status: Partial.** Desktop idle detection, the idle overlay, focus failure, and suspend recovery run through the native owner. Real window visibility and platform acceptance remain pending. Android has no input-idle source and does not run idle detection.

## Idle threshold

Idle detection applies only to focus phases. An event can disable it or store its own threshold, which starts from the global or project default. Settings offer 1, 2, 3, 4, 5, 10, or 15 minutes, with 3 as the default.

A change to the global threshold during an active run can update an enabled detector. It never enables detection for an event that disabled it. Breaks do not pause for idle, because time away is their purpose.

Platform sources, sampling, and timing rules are specified in [Idle detection](../../algorithms/pomodoro/idle-detection.md).

## Idle versus suspend

**Idle** means the system stayed awake but reported no user input through the threshold. The pause is backdated to the detected idle start and uses reason `idle`.

**Suspend** means the native owner's clock jumped, because the system slept or the process was stalled. The pause covers the gap and uses reason `suspend`.

History keeps the two reasons apart. Idle can show an interruption pattern. Suspend usually comes from an external lifecycle event, so the app does not present it as failed attention.

## Idle pause

When the app declares idle:

- The same focus segment stays active.
- A pause begins at the detected idle start, so the threshold time never counts as focus.
- The countdown freezes, and the Calendar rail stops focus fill at the pause start.
- A full-screen idle overlay appears on the primary display, with blockers on secondary displays.

## Return before focus failure

Space closes the idle pause and resumes with the same remaining focus time. The segment continues, and the rail shows separate focus bands before and after the pause.

## Long idle and focus failure

The overlay gives the user 60 seconds to return. The time counts from when the overlay is visible, not from detection, so slow loading never uses up the grace period. When the time passes, the app interrupts the focus segment with a focus-failed reason. Focus credit ends at the detected idle start.

Space after failure starts a new full focus opportunity in the same run and cycle, clipped by the event end. One failed opportunity does not advance the cycle count or the long-break cadence.

The idle overlay has no stop action. The user stops a run from the active event or the main Pomodoro surface.

## Suspend recovery

On wake, a compact dialog shows the detected suspend duration and offers resume or stop. It is less forceful than the idle overlay, because sleep is a known system event, not inferred user behavior. Resume keeps the remaining time from before suspend. Stop records an interruption and does not count suspended time as focus.

## Overlay enforcement

The idle overlay reuses the [break screen](break-screen.md) enforcement boundary and the same limits: it does not prevent process termination or operating-system security actions.

## Suppression

Idle detection does not fire in these cases:

- The event disables it.
- No focus segment is running.
- Another pause already owns the segment.
- The webcam appears to be in use.
- The platform cannot give trustworthy activity evidence.

The app reports an unavailable source explicitly and never invents activity or idle time.

## Accessibility

The overlay explains why the timer paused, how long the user seems to have been away, and what Space does. Idle and failed-focus states use text and sound as well as color. The repeating idle alert stops at the failure boundary, so cues do not overlap.
