# Data architecture

Ganbaru uses three storage classes with deliberately different authority: user documents, structured application data, and device-local runtime state. Treating one class as another causes ambiguous recovery, unsafe sync, and data that cannot be inspected outside the app.

## Sources of truth

### User documents

Project working documents and managed attachments are the only files Ganbaru keeps inside the active Ganbaru folder besides its marker and database: working documents under `projects/`, and attachment, icon, cover, and artwork bytes under `assets/`. When a document format is canonical, the file is the source of truth. SQLite may index its path, metadata, extracted text, tags, or links, but that index must be rebuildable. Everything else Ganbaru produces lives in SQLite, and exports go wherever the user picks in a file dialog rather than into the vault.

Project working-folder Markdown remains ordinary user-owned Markdown. Managed project folders live below the vault. External working folders stay at user-selected paths and are represented in the vault by durable logical identities, never by portable absolute paths.

Keeping canonical documents as files means the user can inspect, edit, back up, and version them with ordinary tools, the folder stays useful without Ganbaru, and import or sync conflicts can be resolved at a visible document boundary.

### Structured data and document graphs

Calendar events, Pomodoro state, projects and tasks, Notes pages and blocks, Quick notes, planned diary entries and project reports, themes, playlist definitions, and organizational Chat state are structured data. SQLite is authoritative because these domains require transactions, foreign keys, stable identities, ordering, and relational queries. Every authoritative connection, including recycled pool connections, uses WAL, `synchronous=FULL`, foreign keys, and a bounded busy timeout.

Notes is intentionally included here. A Notes page is a graph of blocks, properties, links, comments, history, collaboration operations, database rows, and assets. Markdown cannot preserve that graph without lossy conventions, so Notes Markdown is import, export, or bridge output, never the canonical page.

Organizational Chat is also structured data. A project channel can outlive any provider session. Replacing or deleting a provider continuation cannot replace, merge, or delete the surrounding channel, membership, approval, decision, checkpoint, or execution history.

### Device-local state

The platform application config directory stores state that is meaningful only on one installation: the active-vault pointer, device identity, external folder bindings, executable paths, provider homes, process state, probe caches, benchmark state, and transient runtime snapshots. Settings scoped to vault IDs that no reachable recent folder holds are forgotten, so deleted vaults leave no device-local residue. Nothing is forgotten while any recent folder is unreachable, such as a vault on a disconnected drive.

Portable rows may refer to a logical working-folder ID. Resolving it to an external absolute path requires a current device-local binding and filesystem identity check. A portable database never acquires authority merely because it contains a path copied from another device.

## The active Ganbaru folder

The active folder contains the vault marker, portable configuration, SQLite database, managed project folders, and managed assets. The canonical tree is maintained in [AGENTS.md](../../AGENTS.md).

Production and development builds use separate default folders and separate platform config directories. Folder validation rejects an unrelated non-empty folder, a symlinked fixed entry, an invalid marker, and an unsupported schema version before writing into the folder. A permission failure is reported when the missing skeleton is created, and a database that cannot be opened is reported after selection, when it first opens. The application never deletes or silently recreates a configured vault to recover from one of these errors. The marker records once the vault first opened a database (`hasData`), and an open refuses a vault that records data while its database is missing or empty instead of starting it over; only Reset local data clears that record. Desktop then offers another folder, and Android, whose one vault lives in private storage, lists that vault's rollback copies to restore in place, offers a backup file, and offers to start a new vault. A backup restored over such a vault is always an independent copy, since nothing left in the vault can vouch for it, and the lost folder is kept: on desktop it stays where it is, and on Android it is kept whole beside the vault in use. Starting a new vault prepares it beside the lost folder and swaps it in through the crash-safe replacement journal, so a crash leaves either vault in place and never an empty location; the lost folder is kept whole the same way, nothing is deleted, and the start is refused while the phone is linked or a restore is unfinished. Android lists these kept folders in Settings > Data & sync and in the lost-database view so they are never orphaned in private storage, and puts one back through the same journaled swap, keeping the vault in use whole as another kept folder; a linked phone is refused.

Resetting local data on desktop moves the database and its sidecar files into `.database-rollbacks/` inside the vault instead of deleting them, keeping a bounded number of the newest copies. Snapshot bootstrap activations on every platform keep the replaced database there too, as described in [device linking and synchronization](sync.md#replacing-and-recovering-vaults). Settings > Data & sync lists them, showing a copy whose retention record cannot be read as unreadable and never restoring, dismissing, or pruning it, and restoring one validates its schema catalog and integrity first, keeps the replaced database as another copy, and runs under the same vault operation guard as other replacements. A reset is journaled in `.database-rollbacks/reset.json`: an interruption before every database file durably reached the copy moves them back, and a reset that reached it clears the data record before the journal closes. A restore is journaled in `.database-rollbacks/restore.json` and moves the database with its WAL and shared-memory files: an interruption before the chosen copy is wholly in place is undone on the next start or vault open, so the vault keeps its previous data, and while a reset or restore stays unsettled the vault does not open and no copy is created or pruned. Before an update applies pending migrations to an existing database, the open keeps a consistent copy of it there under its own small retention bound, and refuses to migrate when the copy cannot be kept, so data from before the update stays restorable. A database whose migration history continues past every migration this build knows was written by a newer build and is refused with the same "needs a newer version" guidance as a newer vault marker. Opening a vault never creates a database beside a leftover WAL or rollback journal. Rollback copies are device-local recovery state and are not included in backups or snapshot bundles. When a backup restore replaces an Android vault with an independent copy, the replaced vault's database is kept in the new vault's `.database-rollbacks/` under its own small retention bound, and restoring it brings back that vault and its id.

Music bytes remain wherever the user stores them. The vault owns playlist definitions, library metadata, source identities, and playback state, not the music library itself. Backups are encrypted `GBBK` files (see [backups](sync.md#bootstrap-assets-backup-and-compaction)); desktop writes them to a user-selected location outside the active folder and Android to Downloads.

Vault selection, whole-vault snapshots, snapshot bootstrap, backup restore, and replacement share one native operation guard. A concurrent request receives a retry error instead of queuing. Before the active pointer changes, pools close, or files are replaced, the operation drains the Focus, Music, and anti-distraction native owners, fences managed file writes, and excludes new SQLite connections. A managed writer that does not drain within a bounded budget cancels the operation and leaves the active pointer unchanged. Android restore rechecks the active path and vault identity after quiescence, and validates the archive before touching the vault. Reactivation failures are reported explicitly; a successful file replacement does not imply that native runtimes resumed.

A replacement first writes a swap journal beside the vault that records its phase and what it decided about the replaced folder (kept as a rollback copy, flagged, kept whole, or discarded after a backup), then renames the vault to the folder the journal names before the new folder takes its place. Startup on every platform, and every later swap of that vault, resumes an interrupted swap from its journal: a missing vault gets the replaced folder back, an activated swap carries out the recorded decision, and a folder whose state the journal cannot explain is left untouched and refuses the next swap until it is resolved. Folders no journal names, such as the vault of another build that shares the parent, are never touched. After that recovery, and before the sync service starts, startup on every platform also removes the plaintext staging an interrupted backup or restore left.

## Portable configuration

A Rust preference registry gives every preference key a scope. Portable preferences that follow the person live in the vault table `vault_preferences`, one canonical JSON value per key or per child of a keyed map. Device preferences, such as font scale and the active theme, live in a per-vault file in the app config directory. Chat behavior is portable (`chat.behavior.*`) apart from the device-scoped multiline terminal paste confirmation; Chat provider instances, remembered composer selections, working folder provider preferences, and panel sizes are device-local and live under a `chat` entry of the device file that generic patches never reach. Distraction rules are SQLite rows, and the vault has no configuration file. The frontend reads one composed view and writes key-level patches that Rust routes to the owning store; a key outside the registry or a value that fails its rule is refused, and a stored value that fails its rule reads as the default. Writes never replace a whole store from a stale frontend copy, so independent windows do not overwrite unrelated settings. A batch that spans the portable table and the device file is not atomic across them, so after a write, including a failed one, the window tells the other windows of the vault which keys changed; they reread those keys from disk, keep any local edit still being saved, and refresh the affected views without writing back, so windows do not echo each other. Per-window navigation, such as the selected Notes page and collapsed folders, is not shared.

Device-only values never belong in portable preferences: external absolute paths, credential material, executable discovery, provider process state, and the active-folder pointer.

## Notes import and export

An exported Notes Markdown file is a derivative view. Editing it does not mutate the canonical page until the user performs an explicit import or transfer operation, which validates and converts external content into canonical rows. Exports may be regenerated at any time.

Project working-folder Markdown is different: it is already file-authoritative and appears beside linked Notes content without being copied into the Notes graph.

Assets use managed relative identities. Import copies validated bytes into a feature-owned asset directory and records the relationship transactionally. An export may copy or rewrite asset references but never becomes a second canonical asset store.

## Chat separation

The durable organization layer owns projects, channels, memberships, messages, ordered provider-session links, canonical events, projections, drafts, attachments, checkpoints, agent access settings, authorization revisions, and cleanup records. Provider-native thread IDs are continuation handles within that layer.

A run may be targetless while it plans or discusses. Before native filesystem, terminal, Git, preview, or process work begins, it resolves exactly one authorized execution target: a project working folder or a private scratch generation. Provider-native trust does not widen that target. See [Chat access control](access-control.md).

Native Chat sessions use Rust application services and an ephemeral, assignment-scoped internal MCP endpoint for host tools. A separately authorized external MCP service and a `ganbaru` CLI are planned. They must reuse service-layer validation and are not current authorization paths.

## Transactions and filesystem work

Filesystem operations cannot participate in a SQLite transaction, so commands that affect both layers use an explicit staged workflow:

1. Validate authority and all input before mutation.
2. Prepare filesystem work using bounded paths and sibling temporary files where appropriate.
3. Commit the canonical database relationship at a defined point.
4. Finalize or compensate the filesystem step.
5. Persist retryable cleanup when immediate compensation is unsafe or incomplete.

Blocking filesystem, process, and operating-system work must not hold a database transaction or shared async lock. See [Native backend](../architecture/native-backend.md#asynchronous-and-blocking-work).

## Derived data and caches

Search indexes, projections, thumbnails, diagnostic summaries, and exported Markdown are derived. Every derived store needs a declared canonical input, invalidation rule, rebuild path, and size bound. A cache must never become the only copy of user-authored information. Rebuilding a Chat projection or Notes index must preserve authorization and audience filtering.

## Storage decision checklist

Before adding persisted data, answer:

1. Is this user-authored content with a useful canonical external format? Prefer a file.
2. Does it require relational integrity, transactional multi-row updates, or graph identity? Prefer SQLite.
3. Is it meaningful only on one device or tied to a native path or process? Keep it device-local.
4. Is it derivable? Define the canonical input and rebuild path instead of granting the derivative equal authority.
5. Does it contain a secret? Store only an opaque credential reference and keep secret material in the native credential store.
6. Will it synchronize? Give it stable identity, deterministic merge semantics, and explicit authorization first.

Domain records stay normalized. JSON columns are a narrow, named exception: command receipts (typed retry results bound to the complete request) and bounded runtime checkpoints such as accepted Focus control state and device-keyed Music queue state. The owning service validates their encoding on every read and write, and a schema invariant test rejects JSON storage anywhere else.

## Snapshot bootstrap and replication

A newly linked device, or one that needs a fresh copy, receives one consistent snapshot of the complete portable vault with its operation log, then every linked device writes and merges changes through concurrent replication. A snapshot replaces the local copy and never merges independently edited vaults. Both are specified in [Device linking and synchronization](sync.md).
