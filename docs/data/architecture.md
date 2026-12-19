# Data architecture

Ganbaru uses three storage classes with different authority: user documents, structured application data, and device-local runtime state. Treating one class as another causes ambiguous recovery, unsafe sync, and data that the user cannot inspect outside the app.

## Sources of truth

### User documents

The active Ganbaru folder holds only its marker, its database, and two kinds of files:

- Project working documents under `projects/`.
- Managed attachment, icon, cover, and artwork bytes under `assets/`.

When a document format is canonical, the file is the source of truth. SQLite may index it, but that index must be rebuildable. Everything else that Ganbaru produces lives in SQLite. Exports go where the user picks, never into the vault.

Project working-folder Markdown stays ordinary user-owned Markdown. Managed project folders live below the vault, and external working folders stay at user-selected paths. The vault refers to them by logical identities, never by portable absolute paths.

Reason: the user can inspect, edit, back up, and version canonical files with ordinary tools, and the folder stays useful without Ganbaru.

### Structured data and document graphs

Calendar events, Pomodoro state, projects and tasks, Notes pages and blocks, Quick notes, planned diary entries and project reports, themes, playlist definitions, and organizational Chat state are structured data. SQLite is authoritative because these domains need transactions, foreign keys, stable identities, ordering, and relational queries. Every authoritative connection uses WAL, `synchronous=FULL`, and foreign keys.

A Notes page is a graph of blocks, properties, links, comments, history, database rows, and assets. Markdown cannot keep that graph without loss, so Notes Markdown is import, export, or bridge output, never the canonical page.

A Chat channel can outlive any provider session. Replacing or deleting a provider continuation never replaces, merges, or deletes the channel, memberships, approvals, checkpoints, or execution history around it.

### Device-local state

The platform application config directory stores state that has meaning on one installation only: the active-vault pointer, device identity, external folder bindings, executable paths, provider homes, process state, probe caches, benchmark state, and runtime snapshots. The app forgets settings of vaults that no reachable recent folder holds. It forgets nothing while any recent folder is unreachable, such as a vault on a disconnected drive.

Portable rows may refer to a logical working-folder ID. Only a current device-local binding with a filesystem identity check resolves it to an external path. A path copied from another device never gives authority.

## The active Ganbaru folder

The active folder contains the vault marker, portable configuration, SQLite database, managed project folders, and managed assets. [AGENTS.md](../../AGENTS.md) holds the canonical tree. Production and development builds use separate default folders and separate platform config directories.

### Validation and open errors

- Before it writes into a folder, the app rejects an unrelated non-empty folder, a symlinked fixed entry, an invalid marker, and an unsupported schema version.
- The app reports permission failures and a database that cannot open.
- The app never deletes or silently recreates a configured vault to recover from an error.
- The app refuses a database or marker from a newer build with "needs a newer version" guidance.
- Opening a vault never creates a database beside a leftover WAL or rollback journal.

### Lost database

The marker records when the vault first held data (`hasData`). The app refuses to open a vault that records data while its database is missing or empty, instead of starting it over. Only Reset local data clears that record.

After such a refusal, desktop offers another folder and keeps the lost folder where it is. Android keeps its one vault in private storage, so it offers three choices:

- Restore one of that vault's rollback copies in place.
- Restore a backup file. The restored vault is always an independent copy, because nothing left in the vault can vouch for it.
- Start a new vault.

Android never deletes the lost folder. It keeps it whole beside the vault in use and lists it in Settings > Sync and in the lost-database view, so it never becomes an orphan in private storage. Starting a new vault and putting a kept folder back both use the journaled swap in [Vault operations](#vault-operations). Both are refused while the phone is enrolled with other devices.

### Rollback copies

Rollback copies live in `.database-rollbacks/` inside the vault. They are device-local recovery state, and backups and snapshot bundles never include them. Each source keeps a bounded number of the newest copies.

- Reset local data on desktop moves the database there instead of deleting it.
- A snapshot activation keeps the replaced database there ([sync](sync/enrollment.md#replacing-and-recovering-vaults)).
- Before an update applies pending migrations, the open keeps a copy there. It refuses to migrate when it cannot keep the copy.
- A backup restore that replaces an Android vault keeps the replaced database there. Restoring it brings back that vault and its id.

Settings > Sync lists the copies. A copy whose record cannot be read shows as unreadable, and the app never restores, dismisses, or prunes it. A restore first validates the copy's schema and integrity, and keeps the replaced database as another copy.

Journals in `.database-rollbacks/` make reset and restore crash-safe. An interrupted reset or restore is undone at the next start, so the vault keeps its previous data. While one stays unsettled, the vault does not open.

### Music and backups

Music bytes stay wherever the user stores them. The vault owns playlist definitions, library metadata, source identities, and playback state. Backups are encrypted files ([backups](sync/replication.md#bootstrap-assets-backup-and-compaction)). Desktop writes them to a user-selected location outside the active folder, and Android writes them to Downloads.

### Vault operations

Vault selection, whole-vault snapshots, snapshot bootstrap, backup restore, and replacement share one native operation guard. A concurrent request receives a retry error.

- Before the vault changes, the operation stops the Focus, Music, and anti-distraction native owners, managed file writes, and new SQLite connections. When a writer does not stop in time, the operation cancels and the active vault stays unchanged.
- Android restore validates the archive before it touches the vault.
- The app reports reactivation failures explicitly. A successful file replacement does not mean that native runtimes resumed.

A replacement swaps folders through a journal beside the vault. The journal records the decision about the replaced folder: kept as a rollback copy, flagged, kept whole, or discarded after a backup. Startup resumes an interrupted swap, so a crash leaves either vault in place, never an empty location. Rules for that recovery:

- A missing vault gets the replaced folder back.
- The app leaves a folder untouched when the journal cannot explain its state, and refuses the next swap until someone resolves it.
- The app never touches folders that no journal names, such as the vault of another build that shares the parent.
- Startup removes plaintext staging that an interrupted backup or restore left, before the sync service starts.

## Portable configuration

A Rust preference registry gives every preference key a scope.

| Scope | Store |
| --- | --- |
| Portable preferences that follow the person | Vault table `vault_preferences` |
| Device preferences, such as font scale and the active theme | A per-vault file in the app config directory |
| Device-local Chat state, such as provider instances and panel sizes | A protected `chat` entry of the device file |
| Distraction rules | SQLite rows |

Chat behavior is portable (`chat.behavior.*`), apart from the device-scoped multiline terminal paste confirmation. The vault has no configuration file.

Read and write rules:

- The frontend reads one composed view and writes key-level patches. Rust routes each patch to the owning store.
- Rust refuses an unknown key or an invalid value. A stored invalid value reads as the default.
- Writes never replace a whole store from a stale frontend copy, so windows do not overwrite unrelated settings.
- After a write, other windows of the vault reread the changed keys without writing back.
- Per-window navigation, such as the selected Notes page, is not shared.

Device-only values never belong in portable preferences: external absolute paths, credential material, executable discovery, provider process state, and the active-folder pointer.

## Notes import and export

An exported Notes Markdown file is a derivative view. Editing it changes nothing until the user runs an explicit import, which validates the content and converts it into canonical rows. The app may regenerate exports at any time.

Project working-folder Markdown is already file-authoritative. It appears beside linked Notes content without a copy into the Notes graph.

Import copies validated asset bytes into a feature-owned asset directory and records the relationship in a transaction. An export never becomes a second canonical asset store.

## Chat separation

The organization layer in SQLite owns projects, channels, memberships, messages, provider-session links, events, drafts, attachments, checkpoints, agent access settings, authorization revisions, and cleanup records. Provider-native thread IDs are only continuation handles.

Native work runs against exactly one authorized execution target, and provider-native trust never widens it. Host tools use an ephemeral, assignment-scoped internal MCP endpoint. A planned external MCP service and `ganbaru` CLI must reuse service-layer validation. [Access control](access-control.md) owns these rules.

## Transactions and filesystem work

Filesystem operations cannot take part in a SQLite transaction. Commands that affect both layers use a staged workflow:

1. Validate authority and all input before any change.
2. Prepare filesystem work with bounded paths and sibling temporary files.
3. Commit the canonical database relationship at a defined point.
4. Finalize or compensate the filesystem step.
5. Persist retryable cleanup when immediate compensation is unsafe or incomplete.

Blocking filesystem, process, and operating-system work must not hold a database transaction or shared async lock. See [Native backend](../architecture/native-backend.md#asynchronous-and-blocking-work).

## Derived data and caches

Search indexes, projections, thumbnails, diagnostic summaries, and exported Markdown are derived. Every derived store needs a declared canonical input, invalidation rule, rebuild path, and size bound. A cache must never become the only copy of user-authored information. A rebuild keeps authorization and audience filtering.

## Storage decision checklist

Before adding persisted data, answer:

1. Is this user-authored content with a useful canonical external format? Prefer a file.
2. Does it require relational integrity, transactional multi-row updates, or graph identity? Prefer SQLite.
3. Is it meaningful only on one device or tied to a native path or process? Keep it device-local.
4. Is it derivable? Define the canonical input and rebuild path instead of granting the derivative equal authority.
5. Does it contain a secret? Store only an opaque credential reference and keep the secret in the native credential store.
6. Will it synchronize? Give it stable identity, deterministic merge semantics, and explicit authorization first.

Domain records stay normalized. JSON columns are a narrow exception, for command receipts and bounded runtime checkpoints such as Focus control state and Music queue state. The owning service validates them on every read and write, and a schema test rejects JSON storage anywhere else.

## Snapshot bootstrap and replication

A newly enrolled device, or one that needs a fresh copy, receives one consistent snapshot of the complete portable vault with its operation log. After that, every device writes and merges changes through concurrent replication. A snapshot replaces the local copy and never merges independently edited vaults. [Sync](sync.md) specifies both.
