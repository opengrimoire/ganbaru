# Desktop tray

The tray is Ganbaru's operating-system glance and control surface when the main window is hidden, minimized, or behind other windows. It shows whether a focus phase is active or paused, how much focus opportunity remains before the next transition, and what media is active. It is not a statistics, cycle-history, or productivity-score surface.

## Pomodoro ring

The tray ring uses the same remaining-focus metric as the ring in the app chrome. When the event deadline comes before the configured focus duration ends, the deadline clips the opportunity.

| State | Presentation |
| --- | --- |
| No focus session | Subdued empty ring |
| Focus start | Full remaining-time ring |
| Focus running | Remaining arc shrinks toward empty |
| Manual focus pause | Remaining arc uses a restrained slow pulse |
| Focus complete or stopped | Subdued empty ring |

- The pause pulse stops immediately when the pause ends for any reason.
- Icon updates stay bounded. The tray never becomes a high-frame-rate animation surface.

## Menu

- The Pomodoro section shows status and the applicable actions: pause or resume, extend focus once when the event has room, move to break during focus, and start focus during a break.
- The Music section shows the active title or an unloaded state. It offers play or pause, previous, next, open Music, and inspecting the current Calendar or project soundtrack assignment when one applies.
- Unavailable controls stay visible but disabled, so menu positions stay predictable.
- The tray bounds the length of titles and assignment labels from the webview before it keeps them.
- A failed tray update never disables later updates.
- Clicking the tray icon opens or focuses the main window, within platform focus-stealing rules.

## Platform notes

- **Linux:** Tooltips are unreliable, so the menu is the accessible status surface. Dynamic icons go through Tauri's safe tray API, which owns the AppIndicator and its generated image files. These files are platform cache, not vault data. Upstream deletes the previous image before it publishes the next, so some desktops can briefly show a placeholder. Ganbaru must not work around this by casting AppIndicator's shared reference to a mutable one. A prewritten-image optimization can return only when upstream exposes a sound update operation. Tauri upgrades require explicit Linux tray verification.
- **Windows:** The standard Tauri tray icon and tooltip apply.
- **macOS (planned):** The menu-bar presentation and standard icon path apply, unless platform validation requires a specialized adapter.

## Accessibility

- Menu text describes ring and media state without relying on icon color.
- Actions keep stable labels and enabled state.
- No critical operation requires interpreting the pause animation.

See [Pomodoro progress displays](../../features/pomodoro/progress-displays.md), [Music](../../features/music/README.md), and [native backend architecture](../../architecture/native-backend.md).
