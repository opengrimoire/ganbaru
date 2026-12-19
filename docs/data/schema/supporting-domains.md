# Supporting schema domains

This document covers persisted domains that do not need their own schema page. Migrations and schema tests are authoritative for exact columns, constraints, and indexes.

## Quick notes

Quick notes are structured SQLite data, not Markdown files. A note has a stable identity, rich text as normalized text runs, color, optional background design, pin, archive, and trash state, an optional tag, an order key, and timestamps. Rendered HTML is never canonical. [Quick notes](../../features/quick-notes.md) owns user behavior, [Sync merge rules](../../algorithms/sync/README.md) owns merge kinds, and [Sync engine schema](sync.md) owns the engine tables.

- **Order.** Notes and tags sort by `(order_key, id)`, with variable-length order keys compared by bytes. Placing a note writes only its own key and never rebalances its group.
- **Tags.** A tag's identity is independent of its name. Names are trimmed, 1 to 40 characters, and unique without regard to case. The nine-tag cap is a local create rule only, so merges can leave more tags, and they all stay visible. A tag's name, event-palette color, and optional background design edit independently. Deleting a tag clears it from its notes in the same transaction. Saving a note with a deleted tag leaves it untagged instead of failing.
- **Trash.** Reads hide notes trashed more than seven days ago and never write. A frontend lifecycle job runs `quick_notes_purge_expired_trash`, which deletes them and returns the next expiry. The purge is an ordinary deletion, so an edit made elsewhere to a purged note becomes a recovery entry.
- **Images.** `quick_note_images` holds up to 24 ordered references per note: digest, type, byte size, and pixel dimensions. Bytes are content-addressed files under `assets/quick-notes/images/`, shared by every note that names them. The list saves and syncs as one register, so concurrent edits to it conflict instead of mixing.
- **Recordings.** `quick_note_recordings` holds up to 10 ordered references per note: digest, type (`audio/webm`, `audio/ogg`, or `audio/mp4`), byte size, and the duration the recorder measured. Audio containers written during recording often carry no reliable length. Bytes are content-addressed files under `assets/quick-notes/recordings/`, and the list syncs as one register.
- **Checklists.** Each item is one replicated row in `quick_note_checklist_items` with text, a checked flag, and an order key, so items merge field by field. A save applies the difference between the items the editor last read and the items it shows, and keeps other writers' changes. Item saves touch `updated_at` but not the revision. The search row includes item text in list order. List reads carry a short preview of unchecked items, with counts of all and checked items.
- **Reminders.** `quick_note_reminders` holds up to 32 times per note, in Unix milliseconds, one replicated row each, written once and never edited. Reads and removals treat all rows of one note at one time as one reminder, because two devices can add the same time and the merge cannot honor a unique index. Past reminders stay until removed. Reminders of notes in Trash do not fire and return with a restore, and archived notes keep firing. Copies, conflict copies, and recovered notes start without reminders.
- **Revision.** The optimistic `revision` is local to each replica. Only content and lifecycle changes bump it, never reordering.

A window is never the only copy of a note. Windows, and changes from other devices, update through canonical writes and invalidation.

## Themes

Themes and token values live in SQLite as structured data. Built-in themes have stable identities, and a custom theme never changes a built-in row. Import validates format, token keys, value types, size, and identity before it writes. [Themes](../../features/themes/README.md) owns token rules and theme selection.

- **Selection.** The active theme ID is a device preference, and the quick-toggle light and dark pair is a portable preference. A device without a saved active theme uses the quick-toggle theme that matches the system color scheme. A missing selected theme falls back to the quick-toggle theme without a write, so the selection returns when the theme does.
- **Invalid rows.** Load skips a stored theme whose rows fail validation but keeps it in the database. It is not listed, selected, repaired, or exported until a valid version replaces it.
- **Load failure.** When stored themes fail to load at startup, the app opens on the built-in themes. It retries a bounded number of times and restores the saved selection on the first success.

The `themes` table replicates, and its live and seed token and palette tables travel with it as owned rows. Seed columns and seed rows are immutable after insert. `upgrade_dismissed_engine_version` on the theme row holds the highest dismissed engine upgrade, merges as a maximum, and is deleted with the theme. A save that changes nothing records no operation, because theme writes skip rows that already hold the requested values. A theme ID is a slug of at most 64 bytes that names no built-in theme. Sync holds any other key as invalid, and the insert value guard refuses it.

## Music

Music separates canonical library identity from source location and playback state. Media bytes stay in the user's library and never enter the vault. Playback revalidates relative identities and platform document handles first.

### Identity and keys

- Library items carry playable identity and metadata. Local roots and locations describe user-selected folders or document trees, and an absolute path is never canonical. The schema caps original title, artist, and album text at 500 characters, and writers truncate longer text.
- Rust derives the keys of local and imported items, locations, YouTube items, source collections, and memberships from their content, never from client ids. Writes return the keys in their receipts.
- A location whose path changes through normalization or relink is removed and added under its new key, not renamed.
- A published key is never created again. Memberships and pair-keyed rows return under their derived key through an existence register. Items, locations, and source collections take the first successor key (`{key}-2`, `{key}-3`, and so on) that no published deletion retired, so devices that saw the same deletions agree on it.

### Rows and writes

- Writers diff child rows and skip writes whose values are unchanged.
- Device observations update without a change to `updated_at_ms`: location size, modification time, availability, and seen generation, item availability, and collection refresh state.
- The baseline migration creates no playlists. The application creates the default playlists once in a new vault, as ordinary playlists without protection.
- Source collections keep refresh generation and failure state. Refresh and relink use staged generations, so a failed scan leaves the previous library usable.
- User playlists and memberships are independent of source collections, so removing or refreshing a source never destroys a playlist.
- Playlists, memberships, and preset sounds sort by fractional order keys and then id, compared by bytes. A move rewrites only the moved rows.
- A membership's break item and range are its own columns. Its skip ranges are owned rows keyed by membership and ordinal.
- Volumes, rates, and soundscape levels are integer thousandths, so equal values compare exactly. The frontend converts them to multipliers at the command boundary.
- Listening statistics are per device and item. Reads sum the counts and take the latest timestamps across devices.
- Related row families cover skip ranges, item signals, snoozes, statistics, recent selections, refresh issues, context assignments, soundscapes, and soundscape presets.

### Device links and soundscapes

- A local root's folder path is device-local app state keyed by vault and root, never a vault row.
- `music_root_device_links` records which devices link a folder to each root, so every device can tell whose folder a local source comes from. Each row is keyed by its device's owner tag and a digest of device and root, and only that device writes it. A device updates its rows when a binding changes and when Music opens the vault. Unlinking clears `linked` and keeps the row, because a deleted derived key cannot be written again. Removing a root removes its links.
- A context assignment that plays a soundscape names exactly one preset, and other soundscape behaviors name none. Preset references are not foreign keys, so a removed preset stays an explicit unavailable reference.
- Removing a layer cascades to its preset layer membership, and an emptied preset is kept. A local layer's file path is device-local app state keyed by vault and layer, never a vault row.
- Soundscape state records whether a selection was manual or automatic. A restored automatic selection never starts output after a restart; that needs a fresh native Focus phase decision.

### Sync

Music replicates as tables 48 to 63, with 56 unused. Tables keyed by a pair of ids carry a `sync_key` derived from that pair: signals, statistics, collection items, preset sounds, and context assignments. A membership uses the derived key of its playlist and item as its `id`, so a removal and a concurrent add settle on one row. Device observations are Local columns and never replicate. A YouTube item's metadata and resolution state merge as separate coupled groups. Metadata with the resolved flag beats a placeholder, and a resolved or terminal state beats `resolving`.

### Import, export, and sessions

Import receipts store the action identity, request hash, and result in the transaction of the imported rows. A lost response therefore cannot duplicate a playlist, and a reused identity with different input is rejected. Export reads all row families from one bounded snapshot.

Native session checkpoints are keyed by device ID. They hold portable item and membership IDs, playback settings, bounded navigation history, and queue state, never resolved paths, content URIs, or decoder handles. A vault copy carries no permission to resume another device's playback. Recovery rebuilds the local queue against current rows and bindings and starts paused. Listening counters, checkpoint changes, and action receipts share one transaction.

## Distraction blocker

Portable rules are rows in replicated tables. Browser, desktop, and Android have separate settings, because each surface can carry a different intent.

- `distractions_settings` is one row keyed `vault`, seeded by its migration on every replica. The mode and each switch have their own field group, so concurrent toggles of different switches all survive.
- `distractions_category_rules` holds a row only for a built-in category toggled away from its default. A missing row means the default from the shared category list.
- `distractions_custom_categories` holds named custom categories, whose hosts are `distractions_host_rules` rows scoped by the category id.
- `distractions_host_rules` (list, scope, and host) and `distractions_app_rules` (lowercase desktop app name or Android package) are keyed by content, so a removed rule can be added again on another device.
- `distractions_usage_limits` owns its entries in `distractions_usage_limit_entries`, ordered by ordinal, and they merge as one value.
- `distractions_usage_totals` holds one row per device, source, and local date, keyed by a hash of those four values. Only its device writes it, its seconds merge by maximum, and rows are never deleted. Reads apply the usage retention window.
- `distractions_usage_samples` is a local table: each device's usage journal, from which it derives its totals.
- `distractions_block_events` replicates with its Focus run. `run_id` cascades with the run, `segment_id` clears, and each event owns at most one immutable rule snapshot keyed by `(block_event_id, ordinal)`.

Native commands make each edit in one transaction and return the assembled rules or a refusal reason. The desktop blocker, browser host, Android projection, and Settings all read that one assembled snapshot. Assembly skips unusable rows instead of failing. Browser, desktop, and Android rules have separate source identities and validation. Local-date grouping keeps its date basis, so a later timezone change never reassigns past usage.

### Device-local enforcement state

Device-local state supports enforcement but never replaces portable policy.

- **Snapshots.** Runtime and budget snapshots derive from the persisted rules and accepted usage. Their configuration fingerprint, local day, week, and totals are admission checks, not policy.
- **Spools.** The desktop native owner spools usage batches with retry receipts, and the browser host spools block events with the redacted host only and no segment. An item leaves its spool only after the vault commits it, and the vault records each sample or event once. Each item stores in its own savepoint. The vault drops and logs an item that validation, constraints, or triggers refuse, and that item does not hold the claim. Any other vault error keeps the whole batch for a later attempt. A usage drain claims its batch first. Spool compaction, by the app or the browser host, merges only unclaimed samples, because a claimed sample can already be in the journal. A block event whose run is gone is recorded without its run.
- **Android Guardian journal.** It records usage, totals, and its observation checkpoint in one transaction. A full journal rejects new evidence without advancing the checkpoint. Rows from another vault stay pending until that vault is active again.

Combined accounting follows [Sync](../sync.md#table-classes-and-domains). Limits add the totals of other devices to this device's journal and its pending spool or Guardian events, counting each once. A capture with inconsistent identities, vault attribution, or dates, or oversized evidence, fails explicitly instead of publishing a truncated total. Vault and configuration changes revoke the old native publication before the new one becomes visible.

## Profile and managed icons

Profile metadata is a set of portable preferences in `vault_preferences`. It stores one canonical JSON value per registered key, or per child of a keyed map such as a sidebar order per project, with bounded key and value sizes. Profile and project images use bounded feature-owned asset paths. Rows store a managed relative identity, never an absolute or hardcoded vault path. The `profile.image` preference is an object of exactly `path` (`profile/{sha256}.{png|jpg|webp}`) and `byteSize`, so sync can fetch and verify the file. Replacing an image stages validated bytes and swaps the reference atomically. The old asset is removed only after its references are checked again.

## Contacts

[Contacts and contact requests](../sync.md#contacts-and-contact-requests) owns key storage and delivery. The private key is never stored in the vault.

- **Local identity.** One row with the person public key, written once and never changed or deleted. It travels only with snapshots.
- **Card.** One `contact_card` row with the current card nonce and card revision. Regenerating the card changes only these two values, so existing contacts keep working and earlier cards stop admitting requests.
- **Contacts.** Rows keyed by the contact's public key, with a derived id, a state of active, removed, or blocked, two independent trust scopes with optional expiry, and the last verified card the person handed over. That card pins their encryption key and mailbox, and a newer card with another encryption key is refused. Removing or unblocking a contact keeps the row as removed with no trust, which readers treat as no contact, so the removal merges with concurrent edits. Blocking keeps the row as blocked, so later requests from that key are dropped silently.
- **Contact requests.** Rows in either direction with the peer's signed card, delivery hint, expiry, and last delivery error. A received request keeps its own random id and stores the requester's id in `peer_request_id`, which is unique only for that person. A pending request past its expiry reads as not pending, without a write. Two devices can each hold a pending row for one person and direction, so pending rows have no uniqueness rule and readers take the newest.

Contacts and requests carry a revision, and every mutation names the revision it expects. Contacts, requests, and the card replicate concurrently between enrolled devices.

## Domain evolution

Split a domain into its own page when it gains a distinct set of identity, retention, recovery, or interoperability rules that maintainers need to understand together, not merely to list more columns.
