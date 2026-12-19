# Native backend architecture

Rust owns every operation that needs durable storage, native authority, bounded filesystem access, provider processes, media playback, or operating-system integration. This document owns the split between the Tauri application crate and the Tauri-free domain crates, and the rules for SQLite, filesystem authority, blocking work, and native runtime owners. The [workspace map in `AGENTS.md`](../../AGENTS.md#workspace-structure) owns the full crate and directory list.

## Tauri composition

`apps/client/src-tauri/` is the Tauri package. Its desktop `main.rs` and mobile `lib.rs` delegate to the ordinary Rust library in `apps/client/src-tauri/app/` (`ganbaru-tauri-app`).

The application library has separate desktop and mobile composition roots (`runtime/desktop.rs` and `runtime/mobile.rs`). Target-scoped dependencies keep desktop-only services out of mobile builds. Tauri commands are adapters. They validate transport values, resolve managed state, enforce vault or platform authority, and call focused services.

## Domain crates

Code stays in the application crate when it is composition, Tauri adaptation, or bound to Tauri-managed platform services. Tauri-free domain logic belongs in a core crate. This keeps its tests independent and bounds the compiler peak of the application crate.

Each core crate owns its domain logic and persistence. The app keeps the device, platform, and Tauri parts. These splits are boundary rules:

| Crate | The crate owns | The app keeps |
| --- | --- | --- |
| `ganbaru-db` | The SQLite pool registry, connection configuration, embedded migrations, and schema tests | Active-folder path authorization |
| `ganbaru-music-library` | Music library persistence, desktop local media refresh and artwork, and the deterministic Music session policy with queue loading and checkpoints | Device-local root bindings, Android storage refresh, Android and browser playback backends, and the native Music session runtime |
| `ganbaru-projects` | Projects persistence, including managed working folders and the task rows that Calendar scheduling reads and writes | Project icon asset files |
| `ganbaru-calendar` | Calendar persistence, iCalendar import and export, native window reads, scoped edit preview and Save preparation, deletion and Undo, and recurrence expansion | The platform device date, vault identity, and Focus owner clock, which it injects. The Focus owner serializes Calendar Save with Focus publication. |
| `ganbaru-distractions` | Wire contracts, desktop application name rules and protected applications, usage limit budgets and bounded usage reads, usage and block event normalization, and evidence-bounded elapsed accounting | Observation, foreground and process control, close authorization, state files, the device-local spool of usage and browser block events, and the Android Guardian runtime |
| `ganbaru-contacts` | The person key pair, the signed contact card format, contact request signatures, and trust kinds | Private key storage, contact and request persistence, and request delivery over the LAN sync transport |
| `ganbaru-sync-network` | The LAN wire protocol between enrolled devices and the desktop coordinator, the TLS pin verifiers for both ends, the device-private pairing state, and on Linux the explicit firewall authorization for the coordinator port and LAN discovery, with the privileged helper logic that `ganbaru-sync-firewall` runs as root | The pinned TLS client transport, pairing and enrollment, the coordinator routes, and snapshot serving and activation |

Other boundary rules for crates:

- `ganbaru-civil-time` converts between instants and zoned wall times for Calendar, Focus, Music, and the distraction blocker. Zones are always explicit. An explicit time takes the earlier fold, and takes the pre-transition offset in a gap. Generated recurrence times skip nonexistent wall times.
- `ganbaru-music-player` owns desktop local playback: media file inspection and the decoding worker. The worker executes committed Music session effects under the delivery authority that the app supplies. It is a desktop-only dependency. Android inspects media through the platform plugin.
- `ganbaru-themes` owns user theme persistence and validates rows on write and read. The frontend pins built-in themes in code.
- `ganbaru-atomic-files` replaces vault and export files through exclusive random temporary files. It creates managed vault folders without traversing symlinks, and reads bounded regular files through one handle.
- `ganbaru-distractions-authority` owns the device-local phase snapshot (`distractions-state.json`) as one explicit state. It also owns the single rule that decides whether the snapshot enforces phase blocking. Desktop close authorization and the browser native messaging host share this rule. It depends only on serde and serde_json, so the host binary stays free of sync and crypto dependencies. `ganbaru-distractions` re-exports it.
- `ganbaru-sync-contracts` has no database or Tauri dependency.
- `ganbaru-sync-replica` composes the engine with one vault replica. It provides an operating-system keyring store for desktop and a private file store. It has no Tauri dependency. Whole-vault backup and snapshot archive creation share one archive mutex with the daily sweep of unreferenced asset files.
- `ganbaru-native-messaging` is the independent Chromium native messaging host. It never opens the vault and writes block events and usage only to the device-local spool.
- `ganbaru-sync-firewall` is the root-run Linux helper binary that the PolicyKit policy names. It depends only on `ganbaru-sync-network`, so no GUI library runs as root.
- `ganbaru-package-update` is the root-run Linux helper binary that upgrades the installed `ganbaru` package with apt, dnf, or zypper. Its own PolicyKit action names it. It uses only the standard library. Its library half gives the app the helper path, argument, and manager names.
- `ganbaru-sandbox` confines Chat agent processes on Linux with Landlock and seccomp. Its helper binary confines itself and then executes the program, so no restriction ever applies to the app process.
- `ganbaru-mobile-*` crates expose narrow Android notification, document, media, and anti-distraction plugins.

### Sync composition

The sync engine (`ganbaru-sync`) never touches Tauri state, key stores, or the network. Its merge behavior is therefore testable with in-memory databases.

A sync pass reaches device state, pools, key stores, and views only through a host abstraction. The Tauri app is one host. A headless host built from the app config directory is the other. A background pass without a Tauri runtime therefore runs the same seal, exchange, apply, and materialize hook code. Both hosts share the process pool registry, its commit signal, and one pass gate. The hub stays desktop-only on the Tauri app.

The sync module of the app implements the service host on the Tauri app, the listener routes for contacts and enrollment, and the writer key store choice per platform. It also owns the status, pause, sync now, and recovery commands. Domain modules keep their own sync-facing commands, such as Quick notes conflict resolution. See the [sync engine decision](decisions/sync-engine.md) and [Sync](../data/sync.md).

## SQLite

The active vault SQLite database is the source of truth for structured data. SQLx embeds the timestamped migrations from `crates/ganbaru-db/migrations/`.

The pool registry serializes opening, migration, and closing. Concurrent startup commands therefore share one initialized pool and never race to open competing pools. Each pool keeps one SQLite connection with WAL and full synchronization.

There is no generic query bridge to the frontend. Domain services own statements, transactions, validation, and result shapes. Cross-table changes for one user action commit atomically where partial success would break the product contract. Migrations own exact columns and indexes. The [schema guide](../data/schema/README.md) documents domain ownership and relationships.

## Filesystem authority

The active vault and explicitly authorized working folders are separate roots. Every command follows these rules:

- Resolve identifiers through the owning service.
- Canonicalize paths where needed.
- Reject traversal and unsafe symbolic-link escapes.
- Bound bytes, depth, count, or time for user-controlled input.

Managed assets use validated relative paths beneath the vault. External working files stay externally owned. Device-local absolute paths and provider configuration stay outside synchronized vault records.

Vault selection, snapshots, backup, restore, and snapshot bootstrap are serialized. Native owners drain, and the app takes the managed-write and SQLite gates, before the active vault changes. LAN enrollment keeps one pairing state owner with one persisted schema. Its submodules are implementation boundaries, not independent stores.

The write fence and the backup pipeline from archive to activation each stay in a single module next to their tests. Their correctness depends on reading the coupled rules together. [Sync](../data/sync.md) and [Data architecture](../data/architecture.md) own behavior and acceptance.

## Asynchronous and blocking work

Tauri asynchronous command executors must not do unbounded synchronous work. SQLx operations stay on their asynchronous path. Run work on blocking workers when its cost depends on user input or external state:

- Filesystem traversal, such as Music folder scans.
- Process observation and blocking platform APIs, such as anti-distraction application discovery.
- Image and media probing, such as project icon fetching.
- Archive generation and Notes import and export.

Notes file work shares one process-wide pool of four workers. This covers asset reads and writes, export scans and writes, and working Markdown. Each permit covers a single file operation, not a whole import, so one long import cannot starve other Notes commands.

Native file dialogs follow two rules, and a source scan test enforces both:

- Every native file dialog waits on its own blocking thread, outside the Notes pool and off the asynchronous workers. An open dialog therefore never stalls other commands. The scan rejects a blocking dialog call inside an asynchronous command.
- At most one native file dialog is open at a time across the app. A request made while one is open returns the canceled result of that command and opens nothing. The scan rejects a file dialog that skips this gate.

Worker code must not hold a SQLite transaction or a shared mutex while it awaits a blocking task. Cancellation returns no partial authoritative result. Atomic writers publish only complete output. A replaced request cannot publish results after a newer generation has become authoritative.

## Native runtime owners

Several runtime domains have exactly one native owner per vault. The WebView presents state and sends semantic commands, but it never holds execution authority. Behavior therefore stays correct when a window closes, reloads, or is throttled. Vault changes revoke stale work through one ownership generation.

- **Calendar:** Rust expands recurrence in the home zone of each event, using Jiff for timezone facts. It serves bounded windows to the UI, the Pomodoro scheduler, and Android reminders. Edits, creation, Project scheduling, deletion, and Undo go through a semantic native boundary. Preview prepares the same rows as Save. Save commits Calendar writes with Focus reconciliation and a retry receipt in one transaction. See [recurrence editing](../features/calendar/recurrence-editing.md) and [deletion and Undo](../features/calendar/deletion-and-undo.md).
- **Focus:** the `ganbaru-pomodoro` native owner accepts semantic commands, commits transitions, and publishes snapshots. Recovery uses only committed canonical execution state. Overlays, warnings, sounds, Android notifications, and blocking phases follow accepted state, never a frontend timer. See [Pomodoro](../features/pomodoro/README.md).
- **Music:** one native owner serializes queue intent and playback effects. After a restart, automatic background intent cannot authorize playback without fresh admission. Native audio does not depend on the WebView presentation stream. See [Music playback](../features/music/playback.md).
- **Distraction blocker (desktop):** one native owner observes usage. It persists interval evidence to a device-local spool before it derives budgets. It makes block and close decisions only from a fresh snapshot of persisted configuration for the current local date. The UI reads a projection and cannot submit usage or request closes. See [Distraction blocker](../features/distractions/README.md).
- **Distraction blocker (Android):** the Guardian service keeps its own operating-system observation and enforcement. A serialized Rust publisher synchronizes its usage journal, derives budgets, and publishes rules. Presentation can only supply localized copy. Guardian keeps the last accepted rules when the application process is absent.

Configuration changes, vault selection, snapshot bootstrap, and shutdown revoke obsolete generations, so stale work cannot publish effects.

## Other native services

Desktop composition includes the tray, updater, detached windows, native notifications, process control, browser native messaging, Rodio and Symphonia audio, and MPRIS or Windows media controls. It also includes provider processes, terminals, Git workspaces, and browser previews. Platform media-control protocol state stays inside its target-gated adapter.

Android composition uses plugin adapters and system-owned surfaces instead of desktop implementations. Notification schedules, selected document grants, Media3 playback, and anti-distraction access stay subordinate to canonical vault data.

The browser native messaging host evaluates rules into typed decisions. Extension labels and stored event classifications derive from the same decision, never from parsing display text.

## Error and security boundary

Native commands return bounded, user-meaningful errors. Errors never carry secrets, full remote bodies, unnecessary home paths, or unchecked provider data. Secrets are stored only through operating-system credential references.

Provider output, external files, archives, browser messages, and mobile plugin responses are untrusted input. The backend validates them before persistence or frontend projection. See [Security](../data/security/README.md).
