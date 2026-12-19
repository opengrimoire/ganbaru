# Data architecture

Ganbaru uses three storage classes with different authority: user documents, structured application data, and device-local runtime state. Treating one class as another causes ambiguous recovery, unsafe sync, and data that the user cannot inspect outside the app.

## Sources of truth

### User documents

The active Ganbaru folder holds only its marker, its database, and two kinds of files:

- Project working documents under `projects/`.
- Managed attachment, icon, cover, and artwork bytes under `assets/`.

When a document format is canonical, the file is the source of truth. SQLite may index its path, metadata, extracted text, tags, or links, but that index must be rebuildable. Everything else that Ganbaru produces lives in SQLite. Exports go where the user picks in a file dialog, never into the vault.

Project working-folder Markdown stays ordinary user-owned Markdown. Managed project folders live below the vault. External working folders stay at user-selected paths. The vault refers to them by durable logical identities, never by portable absolute paths.

Reason: the user can inspect, edit, back up, and version canonical files with ordinary tools. The folder stays useful without Ganbaru, and import or sync conflicts stay at a visible document boundary.

### Structured data and document graphs

Calendar events, Pomodoro state, projects and tasks, Notes pages and blocks, Quick notes, planned diary entries and project reports, themes, playlist definitions, and organizational Chat state are structured data. SQLite is authoritative because these domains need transactions, foreign keys, stable identities, ordering, and relational queries. Every authoritative connection, including recycled pool connections, uses WAL, `synchronous=FULL`, foreign keys, and a bounded busy timeout.

Notes belongs here. A Notes page is a graph of blocks, properties, links, comments, history, collaboration operations, database rows, and assets. Markdown cannot keep that graph without lossy conventions. Notes Markdown is therefore import, export, or bridge output, never the canonical page.

Organizational Chat is also structured data. A project channel can outlive any provider session. Replacing or deleting a provider continuation cannot replace, merge, or delete the channel, membership, approval, decision, checkpoint, or execution history around it.

### Device-local state

The platform application config directory stores state that has meaning on one installation only: the active-vault pointer, device identity, external folder bindings, executable paths, provider homes, process state, probe caches, benchmark state, and transient runtime snapshots. The app forgets settings scoped to vault IDs that no reachable recent folder holds, so deleted vaults leave no device-local residue. It forgets nothing while any recent folder is unreachable, such as a vault on a disconnected drive.

Portable rows may refer to a logical working-folder ID. Resolving it to an external absolute path requires a current device-local binding and a filesystem identity check. A portable database never gets authority from a path copied from another device.

## The active Ganbaru folder

The active folder contains the vault marker, portable configuration, SQLite database, managed project folders, and managed assets. The canonical tree is maintained in [AGENTS.md](../../AGENTS.md).

Production and development builds use separate default folders and separate platform config directories.

### Validation and open errors

- Before it writes into a folder, folder validation rejects an unrelated non-empty folder, a symlinked fixed entry, an invalid marker, and an unsupported schema version.
- The app reports a permission failure when it creates the missing skeleton.
- The app reports a database that cannot open after selection, when the database first opens.
- The app never deletes or silently recreates a configured vault to recover from one of these errors.
- A database whose migration history continues past every migration this build knows comes from a newer build. The app refuses it with the same "needs a newer version" guidance as a newer vault marker.
- Opening a vault never creates a database beside a leftover WAL or rollback journal.

### Lost database

The marker records when the vault first opened a database (`hasData`). An open refuses a vault that records data while its database is missing or empty, instead of starting it over. Only Reset local data clears that record.

After such a refusal, desktop offers another folder. Android keeps its one vault in private storage, so it offers three choices:

- Restore one of that vault's rollback copies in place.
- Restore a backup file.
- Start a new vault.

Rules for these choices:

- A backup restored over such a vault is always an independent copy, because nothing left in the vault can vouch for it.
- The app keeps the lost folder. On desktop it stays where it is. On Android the app keeps it whole beside the vault in use.
- Starting a new vault prepares it beside the lost folder and swaps it in through the crash-safe replacement journal. A crash leaves either vault in place, never an empty location.
- Starting a new vault also keeps the lost folder whole and deletes nothing. The app refuses the start while the phone is enrolled with other devices or a restore is unfinished.
- Android lists these kept folders in Settings > Sync and in the lost-database view, so they never become orphans in private storage.
- Android puts a kept folder back through the same journaled swap and keeps the vault in use whole as another kept folder. The app refuses this on an enrolled phone.

### Rollback copies

Rollback copies live in `.database-rollbacks/` inside the vault. They are device-local recovery state, and backups and snapshot bundles never include them.

- Reset local data on desktop moves the database and its sidecar files into `.database-rollbacks/` instead of deleting them. It keeps a bounded number of the newest copies.
- Snapshot bootstrap activations on every platform keep the replaced database there too, as described in [sync](sync.md#replacing-and-recovering-vaults).
- Before an update applies pending migrations to an existing database, the open keeps a consistent copy there under its own small retention bound. The open refuses to migrate when it cannot keep the copy, so data from before the update stays restorable.
- When a backup restore replaces an Android vault with an independent copy, the new vault's `.database-rollbacks/` keeps the replaced database under its own small retention bound. Restoring it brings back that vault and its id.

Settings > Sync lists the copies. It shows a copy whose retention record cannot be read as unreadable, and never restores, dismisses, or prunes it. Restoring a copy first validates its schema catalog and integrity. The restore keeps the replaced database as another copy and runs under the same vault operation guard as other replacements.

Journals make reset and restore crash-safe:

- `.database-rollbacks/reset.json` journals a reset. An interruption before every database file durably reached the copy moves the files back. A reset that reached the copy clears the data record before the journal closes.
- `.database-rollbacks/restore.json` journals a restore, which moves the database with its WAL and shared-memory files. The next start or vault open undoes an interruption before the chosen copy is wholly in place, so the vault keeps its previous data.
- While a reset or restore stays unsettled, the vault does not open, and the app creates or prunes no copy.

### Music and backups

Music bytes stay wherever the user stores them. The vault owns playlist definitions, library metadata, source identities, and playback state, not the music library itself. Backups are encrypted `GBBK` files (see [backups](sync.md#bootstrap-assets-backup-and-compaction)). Desktop writes them to a user-selected location outside the active folder, and Android writes them to Downloads.

### Vault operations

Vault selection, whole-vault snapshots, snapshot bootstrap, backup restore, and replacement share one native operation guard. A concurrent request receives a retry error instead of a place in a queue.

- Before the active pointer changes, pools close, or files are replaced, the operation drains the Focus, Music, and anti-distraction native owners. It also fences managed file writes and excludes new SQLite connections.
- A managed writer that does not drain within a bounded budget cancels the operation. The active pointer stays unchanged.
- Android restore rechecks the active path and vault identity after quiescence. It validates the archive before it touches the vault.
- The app reports reactivation failures explicitly. A successful file replacement does not mean that native runtimes resumed.

A replacement uses a swap journal:

1. Write a swap journal beside the vault. It records its phase and the decision about the replaced folder: kept as a rollback copy, flagged, kept whole, or discarded after a backup.
2. Rename the vault to the folder that the journal names.
3. Move the new folder into place.

Startup on every platform, and every later swap of that vault, resumes an interrupted swap from its journal:

- A missing vault gets the replaced folder back.
- An activated swap carries out the recorded decision.
- The app leaves a folder untouched when the journal cannot explain its state. That folder refuses the next swap until someone resolves it.
- The app never touches folders that no journal names, such as the vault of another build that shares the parent.

After that recovery, and before the sync service starts, startup on every platform removes the plaintext staging that an interrupted backup or restore left.

## Portable configuration

A Rust preference registry gives every preference key a scope.

| Scope | Store |
| --- | --- |
| Portable preferences that follow the person | Vault table `vault_preferences`, one canonical JSON value per key or per child of a keyed map |
| Device preferences, such as font scale and the active theme | A per-vault file in the app config directory |
| Device-local Chat state: provider instances, remembered composer selections, working folder provider preferences, and panel sizes | A `chat` entry of the device file that generic patches never reach |
| Distraction rules | SQLite rows |

Chat behavior is portable (`chat.behavior.*`), apart from the device-scoped multiline terminal paste confirmation. The vault has no configuration file.

Read and write rules:

- The frontend reads one composed view. It writes key-level patches, and Rust routes each patch to the owning store.
- Rust refuses a key outside the registry or a value that fails its rule. A stored value that fails its rule reads as the default.
- Writes never replace a whole store from a stale frontend copy, so independent windows do not overwrite unrelated settings.
- A batch that spans the portable table and the device file is not atomic across them. After a write, including a failed one, the window tells the other windows of the vault which keys changed.
- The other windows reread those keys from disk and keep any local edit still being saved. They refresh the affected views without writing back, so windows do not echo each other.
- Per-window navigation, such as the selected Notes page and collapsed folders, is not shared.

Device-only values never belong in portable preferences: external absolute paths, credential material, executable discovery, provider process state, and the active-folder pointer.

## Notes import and export

An exported Notes Markdown file is a derivative view. Editing it does not change the canonical page until the user runs an explicit import or transfer operation. That operation validates external content and converts it into canonical rows. The app may regenerate exports at any time.

Project working-folder Markdown is different. It is already file-authoritative, and it appears beside linked Notes content without a copy into the Notes graph.

Assets use managed relative identities. Import copies validated bytes into a feature-owned asset directory and records the relationship in a transaction. An export may copy or rewrite asset references, but it never becomes a second canonical asset store.

## Chat separation

The durable organization layer owns projects, channels, memberships, messages, ordered provider-session links, canonical events, projections, drafts, attachments, checkpoints, agent access settings, authorization revisions, and cleanup records. Provider-native thread IDs are continuation handles within that layer.

A run may be targetless while it plans or discusses. Before native filesystem, terminal, Git, preview, or process work starts, it resolves exactly one authorized execution target: a project working folder or a private scratch generation. Provider-native trust does not widen that target. See [Chat access control](access-control.md).

Native Chat sessions use Rust application services and an ephemeral, assignment-scoped internal MCP endpoint for host tools. A separately authorized external MCP service and a `ganbaru` CLI are planned. They must reuse service-layer validation, and they are not current authorization paths.

## Transactions and filesystem work

Filesystem operations cannot participate in a SQLite transaction, so commands that affect both layers use an explicit staged workflow:

1. Validate authority and all input before mutation.
2. Prepare filesystem work using bounded paths and sibling temporary files where appropriate.
3. Commit the canonical database relationship at a defined point.
4. Finalize or compensate the filesystem step.
5. Persist retryable cleanup when immediate compensation is unsafe or incomplete.

Blocking filesystem, process, and operating-system work must not hold a database transaction or shared async lock. See [Native backend](../architecture/native-backend.md#asynchronous-and-blocking-work).

## Derived data and caches

Search indexes, projections, thumbnails, diagnostic summaries, and exported Markdown are derived. Every derived store needs a declared canonical input, invalidation rule, rebuild path, and size bound. A cache must never become the only copy of user-authored information. Rebuilding a Chat projection or Notes index must keep authorization and audience filtering.

## Storage decision checklist

Before adding persisted data, answer:

1. Is this user-authored content with a useful canonical external format? Prefer a file.
2. Does it require relational integrity, transactional multi-row updates, or graph identity? Prefer SQLite.
3. Is it meaningful only on one device or tied to a native path or process? Keep it device-local.
4. Is it derivable? Define the canonical input and rebuild path instead of granting the derivative equal authority.
5. Does it contain a secret? Store only an opaque credential reference and keep secret material in the native credential store.
6. Will it synchronize? Give it stable identity, deterministic merge semantics, and explicit authorization first.

Domain records stay normalized. JSON columns are a narrow, named exception:

- Command receipts, which are typed retry results bound to the complete request.
- Bounded runtime checkpoints, such as accepted Focus control state and device-keyed Music queue state.

The owning service validates their encoding on every read and write. A schema invariant test rejects JSON storage anywhere else.

## Snapshot bootstrap and replication

A newly enrolled device, or one that needs a fresh copy, receives one consistent snapshot of the complete portable vault with its operation log. After that, every device writes and merges changes through concurrent replication. A snapshot replaces the local copy and never merges independently edited vaults. [Sync](sync.md) specifies both.
