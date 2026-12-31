# Supporting schema domains

This document covers persisted domains that do not need their own schema page. Migrations and schema tests are authoritative for exact columns, constraints, and indexes. [Sync merge rules](../../algorithms/sync/README.md) owns merge kinds, and [Sync](../sync.md) owns which tables replicate.

## Quick notes

Quick notes are structured SQLite data, not Markdown files. A note has a stable identity, rich text as normalized text runs, appearance, lifecycle state, an optional tag, and an order key. Rendered HTML is never canonical. [Quick notes](../../features/quick-notes.md) owns user behavior.

- **Order.** Notes and tags sort by order key, then id. Placing a note writes only its own key.
- **Tags.** A tag's identity is independent of its name. Names are 1 to 40 characters and unique without regard to case. The 100-tag cap is a local create rule only, so merges can leave more tags, and they all stay visible. Deleting a tag clears it from its notes in the same transaction.
- **Trash.** Notes trashed more than seven days ago are hidden and then purged. The purge is an ordinary deletion, so an edit made elsewhere to a purged note becomes a recovery entry.
- **Images and recordings.** A note holds up to 24 image and 10 recording references. Bytes are content-addressed files under `assets/quick-notes/`, shared by every note that names them. Each list syncs as one register, so concurrent edits conflict instead of mixing.
- **Recording transcripts.** `quick_note_recording_transcripts` holds the recognized words of an audio file with their times, keyed by its digest. It is device-local and derived from the audio. The trash purge deletes a transcript that no recording references, one day after it was made.
- **Checklists.** Each item is one replicated row, so items merge field by field. A save applies only the editor's own changes and keeps other writers' changes.
- **Reminders.** A note holds up to 32 reminder times, one immutable row each. Rows of one note at one time count as one reminder, because two devices can add the same time. Reminders of trashed notes do not fire until a restore, and archived notes keep firing. Copies and recovered notes start without reminders.
- **Revision.** The optimistic revision is local to each replica and changes only with content and lifecycle.

A window is never the only copy of a note. Windows, and changes from other devices, update through canonical writes and invalidation.

## Themes

Themes and token values live in SQLite as structured data. Built-in themes have stable identities, and a custom theme never changes a built-in row. Import validates format, token keys, value types, size, and identity before it writes. [Themes](../../features/themes/README.md) owns token rules and theme selection.

- **Selection.** The active theme ID is a device preference, and the quick-toggle light and dark pair is a portable preference. A device without a saved active theme uses the quick-toggle theme that matches the system color scheme. A missing selected theme falls back to the quick-toggle theme without a write, so the selection returns when the theme does.
- **Invalid rows.** Load skips a stored theme whose rows fail validation but keeps it in the database until a valid version replaces it.
- **Load failure.** When stored themes fail to load at startup, the app opens on the built-in themes and restores the saved selection on a later success.

Themes replicate with their token and palette rows. Seed rows are immutable after insert. A theme ID is a slug of at most 64 bytes that names no built-in theme, and sync refuses any other key.

## Music

Music separates canonical library identity from source location and playback state. Media files stay in the library of the user. The vault holds only the copies that a playlist [syncs between devices](../../features/music/library-and-sources.md#synced-files). Playback revalidates relative identities and platform document handles first.

### Identity and keys

- An absolute path is never canonical. Local roots and locations describe user-selected folders or document trees.
- Rust derives item, location, collection, and membership keys from their content, never from client ids.
- A location whose path changes is removed and added under its new key, not renamed.
- A published key is never created again. A row that returns after a deletion takes the first successor key that no published deletion retired, so devices that saw the same deletions agree on it.

### Rows and writes

- Device observations (file size, availability, refresh state) update without a content change and never replicate.
- The application creates the default playlists once in a new vault, as ordinary playlists without protection.
- Refresh and relink use staged generations, so a failed scan leaves the previous library usable.
- User playlists and memberships are independent of source collections, so removing or refreshing a source never destroys a playlist.
- Playlists, memberships, and preset sounds sort by order key, then id. A move rewrites only the moved rows.
- Volumes, rates, and soundscape levels and variations are integer thousandths, so equal values compare exactly. The pause of a soundscape layer is integer seconds.
- Skipped parts belong to the track, in `music_item_skip_ranges`. They apply in every playlist and queue. The native queue of Review leaves them out, because the interface applies them there while they change. An import sets them only when the track has none.
- Listening statistics are per device and item. Reads combine them across devices.

### Device links and soundscapes

- Local root and soundscape layer file paths are device-local app state, never vault rows.
- `music_root_device_links` records which devices link a folder to each root. Each device writes only its own rows. Unlinking keeps the row, because a deleted derived key cannot be written again.
- A context assignment that plays a soundscape names exactly one preset. Preset references are not foreign keys, so a removed preset stays an explicit unavailable reference.
- A restored automatic soundscape selection never starts output after a restart; that needs a fresh native Focus phase decision.

### Sync

Music tables replicate as listed in [Currently replicated](sync.md#currently-replicated). Rows keyed by a pair of ids use a key derived from that pair, so a removal and a concurrent add settle on one row. For a YouTube or Spotify item, resolved metadata beats a placeholder.

A playlist carries the choice to sync its files. Each item names the one copy of its file by digest, type, and size, so a track in several playlists has one copy. A pass on each device names the files that it holds, clears the names that no playlist asks for, and records which copies arrived. Only the last part is device-local. A desktop serves the file of the user in place through a list of originals in the app config directory, checked by size and modification time.

### Import, export, and sessions

Import receipts commit with the imported rows, so a lost response cannot duplicate a playlist. A reused identity with different input is rejected. Export reads all row families from one snapshot.

Native session checkpoints are keyed by device. They hold portable item and membership IDs and queue state, never resolved paths, content URIs, or decoder handles. A vault copy carries no permission to resume another device's playback. Recovery rebuilds the queue against current rows and starts paused.

## Distraction blocker

Portable rules are rows in replicated tables. Browser, desktop, and Android have separate settings and rules, because each surface can carry a different intent.

- **Settings.** One row per vault. Each switch merges on its own, so concurrent toggles of different switches all survive.
- **Category rules.** A built-in category has a row only when toggled away from its default. Custom categories are rows, and their hosts are host rules scoped to the category. The app toggle of a built-in category is a separate row, so it merges apart from the website toggle.
- **Host and app rules.** Rules are keyed by content, so a removed rule can be added again on another device.
- **App lists.** The apps of a custom category and the app exceptions are rows keyed by list, platform, and app identity.
- **Usage limits.** A limit and its entries merge as one value. Each category of a limit is its own row, so concurrent additions of different categories both survive.
- **Usage totals.** One row per device, source, and local date. Only its device writes it, seconds merge by maximum, and rows are never deleted. A later timezone change never reassigns past usage.
- **Usage samples.** A local table: each device's usage journal, from which it derives its totals.
- **Phone apps.** One row per phone with its selectable apps as one value, written only by that phone. Rules never depend on it: a rule keeps its own app name and package.
- **Block events.** Events replicate with their Focus run and go with it. Each event keeps an immutable rule snapshot.

Native commands make each edit in one transaction and return the assembled rules or a refusal reason. The desktop blocker, browser host, Android projection, and Settings all read that one assembled snapshot. Assembly skips unusable rows instead of failing.

### Device-local enforcement state

Device-local state supports enforcement but never replaces portable policy.

- **Snapshots.** Runtime and budget snapshots derive from the persisted rules and accepted usage. Their fingerprints are admission checks, not policy.
- **Spools.** The desktop app spools usage batches, and the browser host spools block events with the redacted host only. An item leaves its spool only after the vault commits it, and the vault records each item once. The vault drops an item that validation refuses, and keeps the batch on any other error.
- **Android Guardian journal.** It records usage and its observation checkpoint in one transaction. A full journal rejects new evidence without advancing the checkpoint. Rows from another vault stay pending until that vault is active again.

Limits add the totals of other devices to this device's journal and pending evidence, counting each once ([Distraction rules, usage, and block events](../sync/replication.md#distraction-rules-usage-and-block-events)). Inconsistent or oversized evidence fails explicitly instead of publishing a truncated total. A vault or configuration change revokes the old native publication before the new one becomes visible.

## Profile and managed icons

Profile metadata is a set of portable preferences in `vault_preferences`, one canonical JSON value per registered key, with bounded sizes. Profile and project images use bounded feature-owned asset paths. Rows store a managed relative identity, never an absolute vault path. The `profile.image` preference names the file and its size, so sync can fetch and verify it. Replacing an image stages validated bytes and swaps the reference atomically. The old asset is removed only after its references are checked again.

## Contacts

[Contacts and contact requests](../sync/people-and-spaces.md#contacts-and-contact-requests) owns key storage and delivery. The private key is never stored in the vault.

- **Local identity.** One row with the person public key, written once and never changed or deleted. It travels only with snapshots.
- **Card.** One row with the current card nonce and revision. Regenerating the card keeps existing contacts working, and earlier cards stop admitting requests.
- **Contacts.** Rows keyed by the contact's public key, with a state of active, removed, or blocked, and two trust scopes with optional expiry. The last verified card pins their encryption key and mailbox, and a newer card with another encryption key is refused. Removal keeps the row with no trust, so it merges with concurrent edits. Blocking drops later requests from that key silently.
- **Contact requests.** Rows in either direction with the peer's signed card and expiry. Two devices can each hold a pending request for one person, so readers take the newest.

Contacts and requests carry a revision, and every mutation names the revision it expects. Contacts, requests, and the card replicate between enrolled devices.

## Domain evolution

Split a domain into its own page when it gains a distinct set of identity, retention, recovery, or interoperability rules that maintainers need to understand together, not merely to list more columns.
