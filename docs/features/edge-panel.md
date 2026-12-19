# Edge panel

**Planned.** The Edge panel is a desktop surface for quick glances and quick actions in the current focus context. It reduces window switching without copying Calendar, Projects, Notes, Chat, or Music.

## Product goal

With one deliberate action, a user can check time remaining, control Music, capture a task, or open the current work context. The panel stays quiet and peripheral when unused.

## Reveal and placement

The final reveal mechanism must work across supported desktops, Wayland and X11, multiple monitors, touch, keyboard-only use, and accessibility tools. Possible adapters:

- A configured screen edge.
- A tray or title-bar action.
- A global shortcut where the platform supports it.
- An optional pinned window.

The spec does not require a universal right-edge mouse hook or a particular low-level input dependency. Users choose placement and reveal behavior where the platform permits it.

## Contents

| Section | Purpose |
| --- | --- |
| Focus | Remaining opportunity and applicable pause, resume, or transition action |
| Current context | Active Calendar occurrence and linked project, task, Note, or Chat conversation |
| Quick task capture | Create a bounded task draft in the selected project |
| Attention | Urgent approval, blocker, or review for the current context only |
| Music | Play, pause, previous, next, and volume through the canonical player |
| Navigation | Open the relevant full feature surface |

The panel does not show a general unread feed, productivity score, complete task list, or provider event stream.

## Safety and state

Opening context never discards a draft, retargets a running provider continuation, changes Chat authority, or silently selects a working folder. Quick actions use the same typed feature commands and confirmation rules as their owning surfaces.

## Platform boundary

The always-available panel is desktop-only. Mobile equivalents use the app top bar, notifications, and future operating-system widgets. Portable current-context data can be shared even though the window and input adapter are desktop-only.

See [Pomodoro progress](pomodoro/progress-displays.md), [Music](music/README.md), [Projects](projects/README.md), and [Work environments](work-environments.md).
