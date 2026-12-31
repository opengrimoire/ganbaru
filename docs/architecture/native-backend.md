# Native backend architecture

Rust owns every operation that needs durable storage, native authority, bounded filesystem access, provider processes, media playback, or operating-system integration. This document owns the split between the Tauri application crate and the Tauri-free crates, the path of a command through them, and the rules for SQLite, filesystem authority, blocking work, and native runtime owners. The [workspace map in `AGENTS.md`](../../AGENTS.md#workspace-structure) owns the full crate and directory list.

## Tauri composition

`apps/client/src-tauri/` is the Tauri package. Its desktop `main.rs` and mobile `lib.rs` delegate to the library in `apps/client/src-tauri/app/` (`ganbaru-tauri-app`).

The library has separate desktop and mobile roots. They create windows, the tray, and plugins, and they hand the platform abilities of the app to `ganbaru-host`. Target-scoped dependencies keep desktop-only services out of mobile builds.

Code stays in the application crate only for one of these reasons:

- It is a command adapter.
- It needs a window, webview, tray, monitor, or overlay.
- It opens a dialog or a file with the system, or it updates the app.
- It is the bridge to an Android plugin or to JNI.
- It connects the platform to the services.
- It is benchmark or guard code.

Everything else belongs in a Tauri-free crate. Its tests stay independent there, the application crate compiles with a lower peak, and another interface can use it.

## Application services

### Layers

Dependencies point down only:

1. The application crate: commands, windows, and platform calls.
2. `ganbaru-host`: the shared composition. Only this crate knows all services.
3. Service crates, such as `ganbaru-chat-services` and `ganbaru-focus-services`: one native owner or one feature, with the contexts that it needs.
4. `ganbaru-people` and `ganbaru-vault`: the local person and the active vault.
5. Domain crates, such as `ganbaru-notes` and `ganbaru-calendar`: rules and persistence over a SQLite pool. A domain crate never depends on `ganbaru-vault`.

### Shared composition

`Host` in `ganbaru-host` builds every service from one `HostPlatform`, owns the order of startup, vault transitions, and exit, and gives access to each service. The desktop app, the Android app, and the integration tests use the same composition.

- `HostPlatform` holds the platform abilities: the config directory, the Tokio handle, key stores, event sinks, prompts, the playback backend, and overlay surfaces.
- Focus surfaces, the player, the blocker, and the sync port are optional. Without one, the service is absent, and the other services treat its events as nothing to do.
- `Host::new` starts nothing. `recover` finishes an interrupted vault replacement before any service opens the vault, then `start` runs the services.
- The timers start later, after the first content is visible.
- A vault transition pauses the services in one fixed order and resumes them in another. All of them resume, also after a failure.
- An exit waits at most 4 seconds for running agents. The process lock of the vault is released last.

A process has one host, because sync and vault transitions are registered for the whole process.

### Path of a command

A command has four parts: it maps its arguments, calls one service function, maps the error, and returns. Dialogs, clipboard access, and platform calls stay in the command.

A service receives a narrow context, never the app handle. The context holds only what the service uses, such as `VaultAccess` or `AgentRuns`. The app manages these contexts as command state, and the host creates them.

A service reports changes through the typed event sink of its domain, such as `ChatEvents` or `PeersEvents`. The app implements the sink and maps each event to its Tauri event name and payload. A sink never decides behavior.

A trait exists only where two implementations are real: a platform and a test, or two platforms.

## Crate responsibilities

A core crate never depends on Tauri, a Tauri plugin, or a window library, directly or through another package. `pnpm -w run check:tauri-boundary` fails when one does and names the dependency path.

Each crate owns its logic and persistence. The app keeps the device, platform, and Tauri parts. These splits are boundary rules:

| Crate | The crate owns | The app keeps |
| --- | --- | --- |
| `ganbaru-db` | The SQLite pool registry, connection configuration, embedded migrations, and schema tests | Nothing. `ganbaru-vault` authorizes the active folder. |
| `ganbaru-vault` | Active-folder authorization, pool access, vault transitions, the timer that deadline-driven jobs share, the process lock and write fence, database rollbacks, preferences, and device keys | Vault commands, folder pickers, document transfer, the system document answers that a backup needs, and the Android key wrapping call |
| `ganbaru-host` | The composition of all services, startup, vault transition, and exit order, the reactions between domains, the timed jobs, and the table of synced domains | The platform abilities, windows, the tray, and the Android foreground events |
| `ganbaru-people` | The local person, the device-local copy of its signing key, the profile it shares, profile images, the people index of Notes views, and stored contacts and requests | Nothing. `ganbaru-peers` signs cards and delivers requests. |
| `ganbaru-focus-services` | The single Focus owner: vault pause and resume, committed effect delivery, close attention, phase notices, blocker proof, the Android delivery path, overlay timing decisions, idle and camera probes, the screensaver inhibition, and the GNOME shortcut record | Focus commands, overlay windows, monitors, input enforcement, the shortcut watcher process, sounds, and native notifications. The app supplies them through the Focus surroundings. |
| `ganbaru-chat-services` | Provider settings and secrets, workspaces, terminals, agent runs, internal MCP tools, channels, organization, and their background work | Chat commands, browser preview tabs, native prompts, and the events that views receive |
| `ganbaru-peers` | The sync service and its hosts, LAN pairing, enrollment, and snapshot copy, contact cards and request delivery, and the collaboration mailbox, spaces, and shared items | Commands, the events that views receive, and the Android background worker entry |
| `ganbaru-vault-backup` | Encrypted and automatic backups, restore, the swap journal and its recovery, kept folders, replaced vaults, database rollback commands, and the staging and activation of received vault copies | Backup commands and the pickers and shared folders that receive a backup |
| `ganbaru-music-library` | Music library persistence, the reading of typed and imported links, desktop local media refresh and artwork, and the deterministic Music session policy | Nothing. `ganbaru-music-services` runs the session. |
| `ganbaru-music-services` | The native Music session runtime, playback on desktop, the soundscape engine, device-local file grants and root bindings, the loopback media host, the endpoint of the browser tabs, picked folder scans, and playlist file reads and writes | Music commands, file pickers, media controls, the Android playback and soundscape services, Android storage refresh, and YouTube and Spotify metadata |
| `ganbaru-notifications` | Notification text bounds, markup escaping, click targets, replacement of an older notification, and the selection of message notices on a phone | Native notification calls, windows, sounds, and the Android channel code |
| `ganbaru-projects` | Projects persistence, including managed working folders and the task rows that Calendar scheduling uses, icon files and their guarded download, and the agent roster | The agent channels that leave with a removed agent |
| `ganbaru-calendar` | Calendar persistence, iCalendar import and export, native window reads, scoped edits, deletion and Undo, and recurrence expansion | The injected device date, vault identity, and Focus owner clock. The Focus owner serializes Calendar Save with Focus publication. |
| `ganbaru-distractions` | Wire contracts, host and application name rules, usage limit budgets, usage and block event normalization, and elapsed accounting | Nothing. `ganbaru-distractions-services` runs on these rules. |
| `ganbaru-distractions-services` | The distraction owner: vault pause and resume, foreground observation, process control, close authorization, state files, the device-local event spool, usage totals, and the Android rule projection and event journal | Rule and settings commands, installation of the bundled browser extension, block notifications, and the calls into the Android Guardian plugin |
| `ganbaru-contacts` | The person key pair, the signed contact card format, request signatures, and trust kinds | Nothing. `ganbaru-peers` delivers requests, and `ganbaru-people` stores the private key, contacts, and requests. |
| `ganbaru-sync-network` | The LAN wire protocol, the TLS pin verifiers, the device-private pairing state, and the Linux firewall authorization logic that `ganbaru-sync-firewall` runs as root | Nothing. `ganbaru-peers` owns the pinned TLS client transport, pairing and enrollment, the coordinator routes, and snapshot serving and activation. |

Other boundary rules for crates:

- `ganbaru-civil-time` converts between instants and zoned wall times. Zones are always explicit. An explicit time takes the earlier fold and the pre-transition offset in a gap. Generated recurrence times skip nonexistent wall times.
- `ganbaru-music-player` is a desktop-only dependency for media inspection and decoding. It executes committed Music session effects under the delivery authority that the app supplies.
- `ganbaru-youtube-tab` is the shared contract between the app and the messaging host for the browser tabs that play YouTube and Spotify. It holds the closed message types, the private endpoint file, and the pure player state machine of each tab. `ganbaru-music-services` owns the listener.
- `ganbaru-themes` owns user theme persistence and validates rows on write and read. The frontend pins built-in themes in code.
- The integration tests of `ganbaru-host` open a vault, write and read Notes, run agent turns, sync, run a Focus phase, change the vault, and stop. They prove that the services run without the app.
- `ganbaru-atomic-files` replaces vault and export files atomically and creates managed folders without traversing symlinks. It also reads bounded regular files and checks picked text files.
- `ganbaru-distractions-authority` owns the device-local phase snapshot and the single rule that decides whether it enforces phase blocking. Desktop close authorization and the native messaging host share this rule. It depends only on serde, so the host binary stays free of sync and crypto dependencies.
- `ganbaru-sync-contracts` has no database or Tauri dependency, and `ganbaru-sync-replica`, which composes the engine with one vault replica, has no Tauri dependency.
- `ganbaru-native-messaging` is the independent Chromium native messaging host. It never opens the vault and writes only to the device-local spool.
- `ganbaru-sync-firewall` and `ganbaru-package-update` are root-run Linux helpers that a PolicyKit action names. The firewall helper depends only on `ganbaru-sync-network`, and the update helper only on the standard library, so no GUI library runs as root.
- `ganbaru-sandbox` confines Chat agent processes on Linux with Landlock and seccomp. Its helper binary confines itself before it executes the program, so no restriction applies to the app process.
- `ganbaru-dictation` turns speech into text with the bundled models. On desktop its helper binary runs one dictation and confines itself on Linux. On Android the app runs the recognizer on a thread. It knows nothing about microphones, vaults, or features.
- `ganbaru-system-typing` writes text at the caret of any app: on Linux as a temporary IBus input method, on Windows through UI Automation and typed characters. It knows nothing about speech or shortcuts.
- `ganbaru-web-client` starts every HTTP client that contacts a public website from code that Android also runs. The default client of `reqwest` panics on Android at its first secure connection. Desktop-only code can use `reqwest` directly.
- `ganbaru-mobile-*` crates expose narrow Android plugins.

### Sync composition

The sync engine (`ganbaru-sync`) never touches Tauri state, key stores, or the network, so its merge behavior is testable with in-memory databases.

A sync pass reaches device state, pools, key stores, and views only through a host abstraction. The app composition is one host, and the background pass of Android, which starts from the app config directory without a Tauri runtime, is the other. Both run the same code. Both hosts share the pool registry and one pass gate. The hub stays desktop-only.

Sync, contacts, and collaboration share the contexts of `ganbaru-peers`. `ganbaru-host` composes them once at startup, and the app supplies the views and platform calls.

Domain modules keep their own sync-facing commands, such as Quick notes conflict resolution. See the [sync engine decision](decisions/sync-engine.md) and [Sync](../data/sync.md).

## SQLite

The active vault SQLite database is the source of truth for structured data. SQLx embeds the timestamped migrations from `crates/ganbaru-db/migrations/`.

The pool registry serializes opening, migration, and closing, so concurrent startup commands share one initialized pool. Each pool keeps one SQLite connection with WAL and full synchronization.

There is no generic query bridge to the frontend. Domain services own statements, transactions, validation, and result shapes. Cross-table changes for one user action commit atomically where partial success would break the product contract. The [schema guide](../data/schema/README.md) documents domain ownership and relationships.

## Vault access

Services reach the active vault through one handle, `VaultAccess` from `ganbaru-vault`. It holds the app config directory, the shared pool registry, the managed write fence, and a Tokio runtime handle. Clones are cheap and share the same state.

- Open a pool for each operation and never store one. A stored pool outlives a vault change and blocks a replacement.
- A command turns the `db_url` it receives into an authorized database before anything opens. The URL is an assertion: the handle refuses a database that this process did not select.
- Take the writable vault path for managed files. It carries a permit, and the handle refuses it while the vault is being replaced.
- Start background and blocking work on the runtime of the handle, because a service can run on a thread outside a runtime.

A command that needs only one pool may open it with `connect_sqlite`, which goes through the same handle.

## Filesystem authority

The active vault and explicitly authorized working folders are separate roots. Every command follows these rules:

- Resolve identifiers through the owning service.
- Canonicalize paths where needed.
- Reject traversal and unsafe symbolic-link escapes.
- Bound bytes, depth, count, or time for user-controlled input.

Managed assets use validated relative paths beneath the vault. External working files stay externally owned. Device-local absolute paths and provider configuration stay outside synchronized vault records.

Vault selection, snapshots, backup, restore, and snapshot bootstrap are serialized. Native owners drain, and the app takes the managed-write and SQLite gates, before the active vault changes. LAN enrollment keeps one pairing state owner with one persisted schema.

The write fence and the backup pipeline each stay in a single module next to their tests, because their correctness depends on reading the coupled rules together. [Sync](../data/sync.md) and [Data architecture](../data/architecture.md) own behavior and acceptance.

## Asynchronous and blocking work

Tauri asynchronous command executors must not do unbounded synchronous work. SQLx operations stay on their asynchronous path. Work whose cost depends on user input or external state runs on blocking workers, such as folder scans, process observation, media probing, archives, and Notes import and export.

Notes file work shares one bounded process-wide worker pool. Each permit covers a single file operation, not a whole import, so one long import cannot starve other Notes commands.

Native file dialogs follow two rules, and a source scan test enforces both:

- Every native file dialog waits on its own blocking thread, so an open dialog never stalls other commands.
- At most one native file dialog is open at a time. A request made while one is open returns a canceled result.

Worker code must not hold a SQLite transaction or a shared mutex while it awaits a blocking task. Cancellation returns no partial authoritative result. Atomic writers publish only complete output. A replaced request cannot publish results after a newer generation has become authoritative.

## Native runtime owners

Several runtime domains have exactly one native owner per vault. The WebView presents state and sends semantic commands, but it never holds execution authority. Behavior therefore stays correct when a window closes, reloads, or is throttled.

- **Calendar:** Rust expands recurrence in the home zone of each event and serves bounded windows to the UI, the Pomodoro scheduler, and Android reminders. Edits, creation, Project scheduling, deletion, and Undo go through a semantic native boundary. Preview prepares the same rows as Save. Save commits Calendar writes with Focus reconciliation and a retry receipt in one transaction. See [recurrence editing](../features/calendar/recurrence-editing.md) and [deletion and Undo](../features/calendar/deletion-and-undo.md).
- **Focus:** the `ganbaru-pomodoro` native owner accepts semantic commands, commits transitions, and publishes snapshots. Recovery uses only committed execution state. Overlays, warnings, sounds, notifications, and blocking phases follow accepted state, never a frontend timer. See [Pomodoro](../features/pomodoro/README.md).
- **Music:** one native owner serializes queue intent and playback effects. After a restart, automatic background intent cannot authorize playback without fresh admission. See [Music playback](../features/music/playback.md).
- **Distraction blocker (desktop):** one native owner observes usage and persists interval evidence to a device-local spool before it derives budgets. It decides blocks and closes only from a fresh snapshot of persisted configuration for the current local date. The UI cannot submit usage or request closes. See [Distraction blocker](../features/distractions/README.md).
- **Distraction blocker (Android):** the Guardian service keeps its own observation and enforcement. A serialized Rust publisher synchronizes its usage journal, derives budgets, and publishes rules. Presentation can supply only localized copy. Guardian keeps the last accepted rules when the application process is absent.
- **Timed jobs:** one native timer per job sends due Chat messages (desktop), deletes expired Quick notes trash, and records Notes project history (desktop). A timer sleeps until the next due time, wakes after a change that can move it, and never polls. It holds no connection while it sleeps, retries a failed pass after a minute, and pauses during vault transitions. The timers start after the first content is visible. On Android, the timer stops while the app is in the background.

Configuration changes, vault selection, snapshot bootstrap, and shutdown revoke obsolete ownership generations, so stale work cannot publish effects.

## Other native services

Desktop composition also includes the tray, updater, detached windows, native notifications, audio and media controls, provider processes, terminals, Git workspaces, and browser previews. Android composition uses plugin adapters and system-owned surfaces, which stay subordinate to canonical vault data.

The browser native messaging host evaluates rules into typed decisions. Extension labels and stored event classifications derive from the same decision, never from parsing display text.

## Error and security boundary

Native commands return bounded, user-meaningful errors. Errors never carry secrets, full remote bodies, unnecessary home paths, or unchecked provider data. Secrets are stored only through operating-system credential references.

Provider output, external files, archives, browser messages, and mobile plugin responses are untrusted input. The backend validates them before persistence or frontend projection. See [Security](../data/security/README.md).
