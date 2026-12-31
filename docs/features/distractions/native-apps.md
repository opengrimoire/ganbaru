# Anti-distraction native application enforcement

Desktop and Android enforce selected applications through different operating-system boundaries. They share user intent and explanations, but their permissions and observations are not equivalent. Linux is the only desktop that can close applications today.

## Shared safety rules

- Only applications that the user selected, or that belong to a category the user left on, can be targets.
- Selection records a platform identity plus a user-facing label. On Android the identity is the package name. On desktop it is the application name, and the process names come from the installed application catalog at enforcement time, not from the vault.
- Protected applications are rejected at selection and enforcement time.
- Stale, disabled, removed, mismatched, or unauthorized rules perform no destructive action.
- Enforcement is rate-limited and explains how to change the responsible setting.
- Permission denial disables the affected adapter without disabling unrelated Ganbaru features.

## Desktop selection and matching

Application discovery is on demand. The picker excludes system and basic utility targets that are unsafe or unrelated to procrastination. Adding or removing an enforced app requires confirmation.

A desktop rule stores its identity, application name, and normalized match names.

- A local add derives the identity from the name, but a synced row may carry another one. Settings actions and close authorization use the stored identity and never recompute it.
- A blocked [app category](rules-and-activation.md#app-categories) adds the installed applications that it matches. The same protected-app policy applies to them.
- Such a rule stays removable, and any rule can always be disabled. A rule that names a protected app cannot be enabled.
- The vault configuration never chooses process names. Enforcement uses only the rule's own name and the process names that the installed application catalog lists for it, including entries the picker hides in the current session. A typed rule therefore matches its own name, and a picked app also matches its desktop entry's executable.
- Generic runtimes, shell hosts, session services (systemd, PipeWire, agents), multiplexers, terminal emulators, and compositors are protected and never sufficient targets, because closing them could affect unrelated work.

### Store games

The blocker recognizes an installed game by the folder that its program runs from, because process names of games vary and Proton games share the Wine loader. The app picker also lists these games.

- **Steam** games are read from the install records of every Steam library, on Linux and Windows. The type that Steam itself caches for each app leaves out tools, software, videos, and soundtracks. A short shipped list also leaves out programs that Steam types as games.
- **Epic Games and GOG** games are read from Heroic Games Launcher on Linux and Windows, and from the Epic Games Launcher on Windows.
- Only the program of a process decides. A shell or file manager that works inside a game folder is not the game, and neither are crash reporters and anti-cheat services.
- An unreadable or unknown store file leaves its games out and changes nothing else. The blocker reads these files only on the computer and never asks a store.
- A process with the name of an app exception stays out of every category, also when it is a store game.

Current limits: games that Lutris or the Linux version of the Epic Games Launcher installed are known only when the catalog or a desktop entry lists them. On a Wayland compositor that reports only the application ID of the active window, a native Linux game counts only when the catalog lists it. macOS does not recognize store games.

### Linux session guard

On Linux, a session guard adds a positive check that does not depend on names. It protects these processes:

- Same-user processes that listen on the session's Wayland, X11, and D-Bus sockets, and their ancestors.
- The X11 window manager named by the `_NET_SUPPORTING_WM_CHECK` window's `_NET_WM_PID`, and its ancestors, because an X11 window manager is a client, not a socket listener.
- The ancestors of Ganbaru, so a launching window manager or terminal stays open.
- Same-user services in the systemd `session.slice`, except a process that shares its parent's cgroup. A session bus or compositor unit that keeps children in its own unit starts ordinary applications that way.

Session leaders are not protected, because launchers start ordinary applications that way. Minimal sessions or hardened kernels may expose neither a listening session socket nor an X11 window manager. The guard then steps aside and the name list applies alone, so blocking never stops. Foreground window closes use the guard when the session reports the window's process, which X11 does and Wayland does not. The guard identifies each protected process by its ID and start time, so an application that reuses the ID of an exited protected process stays blockable.

Residual risk: an edited or synced vault configuration can still add a visible rule whose own name is an unprotected user application, such as a password manager. The rule list in Settings is the place to review what the blocker can close.

## Desktop phase enforcement

Process or foreground checks run only while a relevant phase rule is active. Process observation, open-app counting, and close revalidation consider only processes whose real user ID is the signed-in user's. The blocker never counts or closes other accounts' processes on a shared machine. Ending the phase stops checks at once, and the blocker ignores late observations.

Linux is the only desktop with a close adapter today, and other desktops refuse close requests. On Linux, enforcement binds the exact observation (process ID, start time, executable, and names) to the exact persisted rule in the active vault. Immediately before a graceful close, and before any stronger fallback, the backend revalidates these:

- Process identity and start identity.
- Active vault.
- Fresh phase or limit state.
- Target rule and protected-app policy.
- Session guard.

A PID alone never authorizes termination, because PIDs are reused, and a process-name match alone is also insufficient. On Linux, the protected check covers every observed name, the kernel-reported executable basename (which a process cannot rename), and 15-byte truncated `comm` names that prefix a protected name. The backend opens a pidfd for the PID before the first identity check and sends every signal through it. A new process that reuses the PID after the check therefore never receives the signal. Kernels without `pidfd_open` signal the PID directly right after the same check.

## Desktop usage limits

Limits count focused app time where foreground identity is available, and labeled open-app time on limited Wayland sessions. An unavailable adapter never fabricates usage or closes a target on an unproven observation. See [Usage limits](usage-limits.md#desktop-counting).

## Android observation and blocking

Android uses Usage Access to count explicitly selected packages. An opt-in Accessibility Service observes package transitions for selected-app enforcement. The service does not inspect view content, text, gestures, notifications, or arbitrary package history.

When a selected package matches a fresh phase rule or an exhausted limit, the service performs the standard Home action. It does not draw overlays, inject input, capture the screen, or act as device owner.

Mobile app rules and limits are editable on every device. The phone picks from its own apps. Other devices pick from the apps that the phones in sync share, merged by package. Until a phone shares its apps, those devices show the add action as unavailable, with the reason. A rule for an app that a phone does not have has no effect there.

The service rejects Ganbaru, Home, Settings, dialer, system UIDs, unknown packages, and stale projections.

## Android lifecycle

The lightweight Guardian process receives validated rule and phase projections through a private, signature-protected boundary. It keeps a bounded journal while the main Activity is absent. Journal import accepts only the current vault identity. The projection is rebuildable device state, not canonical user configuration.

Usage Access and Accessibility each need their own localized disclosure immediately before the app opens system settings. Returning from settings refreshes the actual status. The phone lists a permission only while it is missing. Desktop cannot read or change phone permissions, so it does not show them; the shared mobile rules stay editable there. Revocation or denial leaves a useful read-only configuration surface and a direct recovery action.

See [Android native services and data](../../platforms/android/native-services-and-data.md) and [Android permissions and security](../../platforms/android/permissions-and-security.md).
