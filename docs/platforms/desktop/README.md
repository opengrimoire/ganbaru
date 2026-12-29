# Desktop platforms

Linux and Windows run the complete local application. This includes native coding-agent execution, authorized working folders, terminals, Git, desktop media, browser native messaging, and the desktop distraction adapters. This document covers first use, adding devices, and file drops; [Tray](tray.md) covers the tray. [Features](../../features/README.md) own shared behavior, and [architecture](../../architecture/README.md) owns frontend and native composition.

Process rules:

- The browser native messaging host never opens the vault. It writes block events and usage to a spool in the app config directory, and the app moves them into the vault.
- On Linux, coding-agent providers run in a user systemd resource scope when one is available. Otherwise they start directly ([execution and workspace](../../features/chat/execution-and-workspace.md#runs-and-provider-threads)).

## First use and adding devices

[Sync](../../data/sync.md) owns the pairing protocol, snapshot copies, firewall authorization, and data protections. Desktop adds the interaction rules below.

### Setup screens

- With no active vault, setup starts with a localized language screen, then the vault choice.
- The vault choice shows a still illustration of the default folder and what it holds. The primary action continues with the default folder.
- Choosing another folder and importing an existing one are text actions under the default path and any folder error.
- A missing or invalid configured vault also leads to vault selection, with neutral inline recovery guidance.
- Once the setup screens open a vault, the add-device screen follows. A device that joins an existing vault therefore joins before anything else in onboarding writes to the vault.
- The welcome tour follows the add-device screen.
- Every screen keeps the navigation fixed at the bottom, with the same progress dots. Every screen except the language screen shows Back.
- On the add-device screen and the first tour screen, Back shows disabled. The vault is already open, so the earlier screens cannot be chosen again.

### Welcome tour

The tour has one screen per feature, each with a short looping scene of the real UI. The screens come in this order:

1. Calendar and Focus.
2. Blocking distractions during Focus.
3. Daily limits across devices.
4. Music playlists that projects play for work and breaks.
5. The event defaults that a project gives a new Calendar event.
6. Project tasks in the Tasks view.
7. A Notes database as a table and as a board.
8. Quick notes sorted by tags, with pinned notes, sketches, and voice recordings.
9. A Chat question that mentions an agent, which answers in a thread.
10. A card for each coding agent this computer can run, checked when the screen opens. Cards show the same state, CLI version, account, and plan limits as Settings, with a refresh action. A setup dialog shows the install and sign-in steps or the full setup form.
11. The person's display name, full name, and picture. The display name is required to continue.
12. The projects they work on, optionally in groups, each with its own color or picture.
13. The websites to block: the categories, their own websites, and the exceptions, with the same controls as Settings.
14. The phone apps to block, by category, with single apps and exceptions. It shows only when a phone in sync has shared its apps.
15. The daily time for each category, and new limits that group any categories, apps, and websites.
16. Installing the browser extension: whether it is connected, and while it is not, the steps and a way to check again, with a scene that plays them.
17. Turning on YouTube and Spotify music in the extension, with a scene that plays the steps. The user can turn on only one of them. While no extension has ever connected, it reminds the user to do this after the installation.
18. An about screen with the public source repository, the full AGPL 3.0 text, acknowledgments, and the source link.

Tour rules:

- The coding agents, blocked websites, browser extension, and browser music screens are desktop-only. They need a device that runs coding agents and takes the extension.
- Quitting during the tour starts it again from its first screen at the next launch.
- A vault that the setup screens create always gets the tour.
- An existing vault picked to recover from a startup error, such as a moved vault, skips the tour. A vault opened any other way also skips it.
- A snapshot copy that replaces the vault keeps the pending tour.

### Adding devices

- The first desktop is the administration device and runs the embedded private-LAN coordinator.
- Its add-device screen shows a short-lived phone pairing QR invitation. The primary action moves on without adding a device, and becomes **Continue** once a device enrolls. The screen reports a device as added only after that device opens its copy of the vault, because enrollment alone does not prove that the copy arrived. When the wait is long, the user can continue without waiting or show a new code. Closing the screen without a choice leaves onboarding unfinished.
- Settings > Sync lists every device, including this one and the servers. Its one **Add device** button opens the connect dialog, with tabs for a phone, another computer, and a server while the vault has none.
- Phones scan the QR code in Ganbaru.
- Another desktop enters the pairing code from the computer tab in its own Settings. It then becomes a client and stops its own coordinator.
- While a device enrolls, the coordinator shows the device name and confirmation code in place of the pairing code. Settings opens that approval on its own.
- A desktop that syncs with nothing yet can instead join another computer's vault from the same dialog. It can also join the vault an anchor server runs, with a setup code the server printed ([Server](../server/README.md#adding-a-device-through-the-server)).
- A devices control after Pomodoro lists devices and opens the add and remove actions. It adds no permanent warning row.
- Queued work uses a stable status indicator. Only an explicitly running foreground action animates.

### Linux firewall

- The add-device screen detects active UFW and firewalld configurations. It explains why access is needed, then offers one scoped permission action for the coordinator and LAN discovery on IPv4 and IPv6.
- The packaged app applies every rule through its root-owned helper in one authorization. A development build uses the helper that Cargo builds next to it in the same way.
- The app neither reports to other devices nor opens addresses on bridges without a default route, such as Docker and libvirt bridges.
- Unsupported firewall managers show a truthful manual-action state.
- An enrolled member desktop gets the same scoped action for its member listener, offered as the Local network access switch. It uses the same TCP and UDP scopes on the same port.
- Until the person confirms a rule saved for another network, the member listener refuses LAN peers that reach it there. The coordinator does the same.

### Windows firewall

- The app adds no firewall rule.
- The first time the coordinator listens on the local network, Windows Defender Firewall asks whether to allow the app. Allowing it creates the usual rule for the whole program on the chosen network types. This rule is not scoped to the coordinator port or subnet.
- The coordinator listens on the IPv4 and IPv6 wildcard addresses. It starts only when sync or adding a device needs it.
- Every connection still passes the listener's address policy, budgets, and mutual TLS.
- The program rule is expected to cover both listener sockets and the DNS-SD responder on UDP 5353. Physical acceptance confirms this.
- Without discovery, enrolled devices still follow address changes through the endpoints that the coordinator reports.
- Users who want a narrower rule can edit it in Windows Defender Firewall.

## Close and quit

The close button of the app and its close shortcuts ask for confirmation before the last window on screen closes, because that quits the app.

A close request from the desktop shell, such as Quit in a dock or Alt+F4, needs no confirmation. The page saves its pending edits first. The app then quits when the shell asked every window on screen. Otherwise only that window closes.

A page that does not answer a shell request within five seconds loses its window without a save. This lets a person quit the app when a window is blank or stuck.

A window stays open when its edits cannot be saved, when a reset waits for its confirmation, or while a Focus overlay is open.

## Web process recovery

WebKitGTK renders each window in a separate web process. A crash there, for example in the system media stack, leaves the window blank while native services continue.

On Linux, the app reloads a window whose web process ended, and the page reads the native state again. A window gets at most three reloads a minute, so a page that crashes on every load stays blank. Windows and macOS do not have this recovery yet.

## File drops

Desktop windows keep Tauri's native drag-and-drop handler, which takes file drops before the webview sees them. WebKitGTK reports a dropped file only as its address, so an HTML5 drop would insert that address as text or navigate the page to it.

Drops arrive as webview events, and native code records the paths of the latest drop on each webview. While its target is open, a feature that accepts drops asks a native command to import that drop. The command reads only paths that the operating system delivered, claims a drop once, and refuses drops older than a minute. The webview therefore never names files to read. Quick note images accept drops this way. Other HTML5 file drop targets, such as the Chat composer, do not receive desktop drops yet.
