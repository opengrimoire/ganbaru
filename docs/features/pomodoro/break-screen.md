# Pomodoro break screen

The break screen makes recovery harder to ignore than a normal notification. It does not take control of the operating system from its owner.

## Purpose

When a short or long break begins on desktop, the app shows a full-screen transition away from work. The screen shows the remaining break and only the controls to extend, end early on purpose, or return to focus.

Where the platform supports it, the screen blocks ordinary window switching and accidental dismissal. The user can still end the process, power off, use operating-system security surfaces, or bypass the app in other ways. Ganbaru is not hostile lock-in or device-management software.

## Surfaces and enforcement

The primary display shows the full overlay with countdown and controls. Secondary displays show quiet blocker surfaces, and a click on one returns attention to the primary overlay.

A native Rust guard keeps the overlay on top, follows display changes, holds power assertions, suppresses supported system shortcuts, and cleans up. These rules apply:

- Display changes update coverage without duplicate controls.
- Cleanup is safe to repeat after partial setup, display changes, or exit.
- Overlays open and close only from committed native state. Hiding a window never advances the timer.
- Settings > Focus can turn off system shortcut suppression on desktop. The setting is on by default, is portable, and applies to the break, idle, and completion screens. A change applies from the next screen. The other guards stay active.
- On GNOME, the app records suppressed shortcuts in a device-local restore file before it disables them. It restores them at cleanup.
- On GNOME, a watcher process runs while shortcuts are suppressed. It restores them if the app ends first, for example after a crash or a forced kill. If the watcher cannot restore them, the next launch does.
- The app removes the restore file only after the live shortcuts match it. The app reuses a pending record instead of recapturing it, and keeps an unreadable record aside for manual recovery, so a crash never loses the original shortcuts.

## Android

On Android, the break screen is a layer inside the app that covers every other surface. It uses the same visibility rules, settings, and committed native state as the desktop screen. It uses the colors of the desktop screen in each state, and it shows no time after the break ends. Its touch buttons extend the break, end it early after the configured number of taps, or return to focus. The Back gesture does nothing while the layer shows. The layer does not block anything outside the app, so the user can still go to the home screen or to other apps. The layer plays no sound, because the Focus notification alerts the user at each phase end.

The layer also shows a break that another device runs, while this phone has no run of its own. The user can end that break early or return to focus from the phone, and the layer closes at once when the user does so. An extension of that break stays on the device that runs it.

## Deadline

The countdown uses the persisted absolute phase deadline, so a slow WebView does not restart it. The break-start sound plays when the screen is visible.

## Controls

- `Mod + Shift + Space` extends the break by one minute while the extension allowance remains. Settings allow 1, 3 (default), 5, 10, or 15 extensions, or none. Implementation gap: the native service currently caps total break extension at three minutes regardless of this setting.
- Repeated `Escape` presses end the break early. Settings require 1, 3, 10 (default), 20, or 50 presses, or disable early ending. The awkward default prevents reflexive dismissal but keeps a deliberate escape.
- `Space` pauses or resumes the music, and `Up` and `Down` change its volume. The screen does not show these keys yet.
- The screen has no stop action. The user stops a run from the active event or the main Pomodoro surface.
- A terminal completion screen accepts one key or click to acknowledge and offers nothing else, because the run has already ended.

## Sounds

Settings control an optional warning before the break ends and the repeat cadence after it. A repeat setting of none still plays the immediate break-finished cue. A warning whose time has already passed does not fire late. Packaged sounds follow [audio asset rules](../../development/audio-assets.md).

## Overtime and return

When the countdown reaches zero, the screen shows "Ready to return," counts overtime, and repeats the completion sound at the configured cadence. Waiting never starts another focus interval. The user must accept the return, or the event end closes the session.

The persisted break segment ends at its planned end, and the Calendar rail shows at most ten seconds of grace beyond it. Later waiting is empty time, like pause and away time, so break history stays honest.

## Suspend and wake

System suspend during a break creates a suspend pause. On wake, the break resumes with its remaining duration, so sleep does not count as break time. The guard then updates display coverage.

## Visibility

The break screen appears only for active short and long breaks and their return wait. It does not appear for idle pauses, suspend, manual focus pause, or a reconfiguration that does not start a new break. Idle pauses use the [idle overlay](idle-and-suspend.md).

## Accessibility

The countdown and controls are readable at a distance, localized, keyboard operable, and announced by state. Required actions do not depend on color or animation. Reduced-motion preferences apply to nonessential transitions. Secondary displays contain no unreachable duplicate controls.
