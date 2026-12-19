# Sync engine schema

**Status: Implemented** in source. The sync engine stores its metadata in `sync_*` tables beside the domain tables in the vault database. Migrations in `crates/ganbaru-db/migrations/` are authoritative for exact columns, constraints, and indexes. The engine manifest in `crates/ganbaru-sync/` classifies every other table. [Sync](../sync.md) owns replication behavior, and [Sync merge rules](../../algorithms/sync/README.md) owns merge semantics.

## Tables

| Table | Holds |
| --- | --- |
| `sync_spaces` | The replication spaces the vault takes part in: exactly one personal space, whose id derives from the vault id, and shared spaces (`kind`). A shared space is carved out of a `parent_space_id`, which is not a foreign key because a guest holds a child space without its parent. Each space has a `membership` (explicit or inherited from the parent) and a `state` (active or closed). Sharing a Notes page, project, Chat channel, or Chat conversation founds a shared space. This is implemented in source, with physical two-person acceptance pending. Sync refuses to start on a database that holds another vault's space, such as one copied from another vault folder, until Reset sync state clears it. `charter` holds the person-signed space charter, revision 0 of the authorization log; a space without one stores no remote writers. |
| `sync_apply_state` | A singleton `applying` flag that suppresses capture while the engine materializes remote changes. |
| `sync_capture` | Local changes not yet sealed: one row per changed domain row with its changed group mask, groups forced by a conflict resolution, and created and deleted flags. `held_until_ms` ends a [deletion hold](../../algorithms/sync/README.md#deletion-holds), which keeps a delete and the deletes it cascaded to unsealed. |
| `sync_seeded_tables` | Replicated tables whose existing rows capture seeding has captured. |
| `sync_writers` | Every known writer of a space: public key, device, certificate, state (`active`, `revoked`, `forked`) with its cutoff, and the cutoff that ends it on the selected chain with that cut's revision. The cut is a removal of its device, a narrowing of its person, or its first operation below its floor. It also holds the stored, applied, and compacted sequences, and the head hash and clock of its chain. The state derives from fork evidence and that cutoff, and a fork wins. A CHECK keeps the state and both cutoffs consistent. |
| `sync_ops` | Every stored operation as its exact signed envelope, with its full causal context and state (`waiting`, `applied`, `held` with a reason). `authorization_revision` copies the revision from the signed header. `excluded_revision` names the removal that excludes the operation, and a CHECK keeps it held as invalid while excluded. Every state change runs one legal move whose SQL guard names the states it leaves, so a stale writer changes no row and fails. `stored_at_ms` is the wall clock at storage, which acknowledgement intervals and dormancy measure. `stored_order` numbers stored operations per space and orders chain opening. An operation at or below its writer's `compacted_seq` can have an empty envelope; above it, an empty envelope is corruption. |
| `sync_stable` | On a client, the stable vector it last received from the coordinator, which bounds its compaction. |
| `sync_rows` | Merge state for every published row of a replicated table: its home space (`space_id`, exactly one, removed with the space), live or tombstoned, a recovery flag, and a conflict mask. |
| `sync_scopes` | The only record of which row roots a shared space: one row per scope root (`project`, `notes_folder`, `notes_page`, `chat_channel`, or `chat_conversation`, and its root key), at most one per space. A scope is `pending` until it is bound at an authorization revision (`active`). |
| `sync_binds`, `sync_bind_cutoffs` | The child space and scope bind entries of each space's selected chain: the revision, the space a root moves into, the root, and the cutoff of each writer of the log's space. Derived on every selection. A bind applies once its root's `sync_scopes` row is active at that revision. `fresh` marks an applied bind of a root that did not live in the log's space. |
| `sync_held_roots` | Scope roots, by kind and root key, that the device holds back from every seal from their creation until a bind applies them or the person releases them. Never replicated; snapshot copies and Reset sync state keep it. |
| `sync_superseded_binds` | Applied binds a later chain selection dropped, by log space and revision, with the bound space and root. A recovery entry; it closes the bound space and its descendants. |
| `sync_denied_edits` | Local edits the write rules denied at seal, one per row by space, table, and row key, with the reason. A recovery entry; the domain row keeps the edit on this device only. |
| `sync_key_collisions` | Creations that apply skipped because an operation of one space carried them for a key homed in another space, or for a row that resolves through one: the space, the row, and the writer and sequence of the creation. A recovery entry; later changes it covers are skipped. |
| `sync_baseline_verdicts` | One verdict per uncovered row of a shared space, judged once from the base its bind froze: restatable (no reason) or excluded with a reason. An excluded row is a recovery entry, never sealed into the space or carried by its checkpoint. Local and derived from merge state, so a snapshot copy judges again. |
| `sync_checkpoint_keys` | The space key, sealed to this device, that the imported checkpoint of a joined space carried, with its epoch. Read only while the selected chain announces it and no envelope of the device's own opens that epoch or a newer one. Local. |
| `sync_register_versions` | Concurrent versions of each group of each published row, at most one per writer, with the encoded value and its hash. A winning value that the domain row holds is elided to null. Readers take it from the domain row when the hash matches, otherwise from the operation body. Materialization stores it again before the domain row changes or is deleted. |
| `sync_version_refs` | The non-null reference values of each retained version, one row per reference column, indexed by referenced key so redirects and deletions find their referrers. |
| `sync_version_assets`, `sync_version_asset_rules` | The asset references (class, digest, content type, size) that each retained version's asset groups hold. They decide asset reach per space for rows that are live or offered for recovery. The rules table holds the fingerprint of the asset rules the index was built for; a different fingerprint rebuilds it. |
| `sync_tombstones` | Tombstones of published rows, keyed by the deleting operation, with an optional redirect or an optional cause (`cause_table`, `cause_row`) that names the deleted root a cascade repair followed. |
| `sync_auth_envelopes` | The authorization record store: every authorization record, writer certificate (genesis), and fork evidence envelope that passes its intrinsic checks, by envelope hash and role. Rows never leave because of selection, writer slot state, or arrival order, and authority reads only this table. Envelopes of a writer without a stored certificate wait unverified. |
| `sync_auth_wanted` | Entry hashes, envelope hashes, and writers the record store names but lacks, derived from it. |
| `sync_auth_refetch` | Envelope hashes whose pending copy failed verification when the certificate arrived, requested again until a verified copy is stored. |
| `sync_auth_selected` | The selected chain past the charter, one row per revision with its entry, proposal, and carrying envelope hash, derived on every selection. |
| `sync_narrowing_cutoffs` | Per writer, the first narrowing of its person on the selected chain that named it: the revision, the cutoff, and the floor the writer kept before it, derived on every selection. |
| `sync_devices` | Devices the selected chain enrolls: device key, TLS fingerprint, kind, role and admin key, label, the revisions that enrolled and removed the device, the floor below which its writers' operations are cut, the person it belongs to, and whether an unresolved handover contest holds its data. |
| `sync_people` | People the selected chain names: the owner, and each admitted person with the direct grant and the grant mirrored from the parent space (capabilities and end date), the revision that admitted them, and the revision that removed them once no grant remains. |
| `sync_person_access` | The effective capabilities and membership of each person from each revision that changed them, derived from the selected chain. Membership at a revision is the latest row at or below it. |
| `sync_space_owners` | The owner of each space from each revision of the selected chain: the founder from revision 0, then the person each transfer names, derived with `sync_people`. |
| `sync_space_closures` | The revision at which the selected chain closed each closed space, derived with `sync_people`. A closed space seals and applies no operation and exchanges authorization records only; its rows stay. |
| `sync_displaced_versions` | Versions that an operation past the anchor mark superseded, kept until the anchor confirms it, so excluding it can restore them. Also the values of Creates that an Immutable group left out: one row per Create, naming its own operation as the displacing one, kept until a cutoff excludes that Create or an exclusion lets it enter. |
| `sync_merge_bases` | Superseded versions, with whole values, of the groups the manifest declares [merge bases](../../algorithms/sync/README.md#merge-bases) for, bounded per row and group and per space. Only versions by writers of the row's home space. They never replicate as operations, go with their row and space, and are cleared when a bind moves the row. Compaction leaves them, and snapshot copies of the vault carry them. |
| `sync_merge_base_frontier` | Per row, group, and writer, the highest sequence that the bounds evicted from `sync_merge_bases`, with the same lifetime as the row's merge bases. |
| `sync_merge_base_floor` | Per space and writer, the sequence up to which merge bases of any row can be missing without a frontier entry. It rises when a row is dropped, purged, or moved, or when an operation applies with a change skipped. It only rises and goes with the space. |
| `sync_late_changes` | Rows a removed or narrowed writer changed past its cutoff, per removal or narrowing revision, until an admin restores or discards them. |
| `sync_fork_evidence` | Two signed operations of one writer at one sequence with different hashes, kept without their bodies, which drive the exclusion of both branches of the data lane. |
| `sync_row_creations` | The applied operations that created each published row, so excluding a forked branch can tell whether another operation still creates a row. `sync_rows.creation_pending` marks a row that holds honest changes but no creation and stays hidden until an operation creates it. |
| `sync_stale_rows` | Rows whose domain state storing an excluded operation may have made stale, and rows an applied chain group left for repair. Engine writes take them back a bounded number at a time once no chain is between groups. |
| `sync_unique_classes` | Each live row's class under each duplicate rule of its table, as a fixed-size digest of the folded unique values, derived from merge state and refreshed for dirty rows before duplicate repair reads it. |
| `sync_contested_classes` | The classes of `sync_unique_classes` with two or more rows, so duplicate repair reads only them. |
| `sync_unique_class_rules` | A fingerprint of the duplicate rules and collation folds the class index was built under. When the engine's rules differ, or no fingerprint is stored, the index is rebuilt from merge state. |
| `sync_refused_rows` | Rows a domain constraint refused while applying, `hidden` for a refused write and `kept` for a refused delete or a refused write of a never-deleted row, with the reason and the retry order. Device-local; never replicates, and nothing that derives from merge state reads it. |
| `sync_anchor_marks` | Per writer, the highest sequence the anchor confirmed storing. Device-local; never replicates. |
| `sync_released_marks` | Per writer of another device, the highest sequence this replica applied while it was the anchor, so it seals the groups those operations wrote again if they are excluded later. Device-local; never replicates. |
| `sync_restated_groups` | Per group, the value hash the anchor sealed again without a newer edit, so restoring a late change does not count that version as newer. Kept while the row has an undecided late change. Device-local; never replicates. |
| `sync_space_keys` | Per key epoch of the selected chain: the chain link that wraps the previous epoch key (none for epoch 1), the envelope sealed to this installation's device encryption key when the epoch has one, and the revision that sequenced the epoch. Derived from the selected chain at every selection and at service start. Device-local, never replicates, and emptied in snapshot copies. |
| `sync_recovery_kit` | A singleton with the public keys of the vault's recovery kit: the recovery admin key and the recovery encryption key. Written when a kit is created before the vault enrolls another device, and replaced by regeneration. Founding reads it to name the kit in the charter. Never holds the seed; never replicates, and Reset sync state keeps it. |

## Invariants

- **Engine metadata is not a parallel store.** The UI reads domain tables, and the engine materializes winners into them. Display never queries engine tables, except for conflict, recovery, and status views.
- **Single connection.** Every vault pool has exactly one connection, so nothing interleaves inside an engine transaction. Capture suppression through `applying` and the seal-then-apply order depend on this. `applying` is reset to 0 at service start and in snapshot copies.
- **Captures commit with the change.** Capture triggers write `sync_capture` in the same transaction as the domain write. Deleting a row supersedes its group marks. Seal drops a row created and deleted before it was ever published.
- **Contiguous chains.** A writer's stored operations are contiguous from 1 and linked by hash. `applied_seq` never exceeds `stored_seq`. An operation is stored at most once. Storing the same operation again is a no-op, and a different operation at a stored sequence is a fork.
- **Envelopes are kept whole.** Peers get the exact signed bytes, so stored envelopes are never re-encoded. Compaction only empties applied, stable change and acknowledgement envelopes below a writer's head, after it hydrates every version that still reads them. A peer that needs an emptied envelope must bootstrap.
- **Held means stored.** A held operation keeps its reason and blocks its writer's later operations and everything that depends on them. It is never dropped and is still forwarded.
- **Versions are mutually concurrent.** After every apply, the versions of one group are exactly those that no newer applied version's context covers. A local seal leaves its own version as the only one.
- **Retained state.** Versions of a tombstoned row stay as retained state for recovery. Only a tombstoned row can carry the recovery flag, and only a live row can carry a conflict mask.
- **Redirects point down.** A tombstone redirect is always a lower row key than the tombstoned row, so redirect chains terminate.
- **Causes exclude redirects.** A tombstone carries a redirect or a cause, never both. A cause names the root of a cascade, and recovery groups the tombstoned row under that root and checks it against the root's coverage.
- **Published keys are permanent.** A key in `sync_rows` cannot be inserted again locally when its domain row is gone, which prevents resurrection and key reuse. A [derived-key table](../../algorithms/sync/README.md#derived-keys) is the exception: its rows are removed and added again through an existence register, never tombstoned.
- **Device-local state stays outside.** The vault database is copied whole to other devices, so device-local state lives in the app config directory. That state is the device key, the device root secret that derives each space's writer and admin keys, and a recovery seed that waits for its kit to be saved. It also holds the writer record with its sequence reservation and authorization high-water mark (charter, epoch, revision, and entry hash). The rest is the proposal outbox, the quarantine list, the peer book, the anchor pin, the vault discovery keys, pause state, and carry-forward bundles.
- **Atomic device state.** Device state that must change atomically with vault data lives in local tables and columns. Snapshot copies empty or reset them, and a replacement restores them from the receiver's live database.
- **Vault lock.** The vault root's `vault.lock` holds only the process lock, never data, and stays out of every archive.

## Replicated domain tables

A replicated table carries capture triggers, immutability guards for the row key and creation time, a re-create guard, and value guards that enforce operation bounds on every local write. A table with a [publication predicate](../../algorithms/sync/README.md#publication) also has a guard that refuses to turn a published row back into a draft. Its capture triggers, and those of its `published_with` children, skip draft rows.

The engine renders these objects from the manifest and stores them as schema objects. A conformance test fails when:

- They differ from the current rendering.
- A table or column is unclassified, or a table id falls outside its domain's range.
- A UNIQUE index or multi-column CHECK on a replicated table has no declared resolution.
- An owned table's unique indexes differ from its declared unique columns, or it has a multi-column CHECK.
- A replicated column is a real number, or a hook column is neither nullable nor defaulted.
- An owned codec does not round trip through the schema: sample rows are encoded, decoded, written, read back, and encoded to identical bytes.
- A foreign key into a replicated table neither cascades nor clears on delete, or a replicated table's foreign keys differ from its declared references and delete actions.
- Tables are not listed in [dependency order](../../algorithms/sync/README.md#references).

### Keys and row owners

A replicated table with a composite primary key carries a `sync_key TEXT NOT NULL UNIQUE` key column, which `ganbaru_sync_contracts::derived_key` derives from the primary key columns with a table prefix. Its primary key columns form a required immutable identity group.

A table whose rows belong to one device declares a `RowOwner` in its manifest, which binds the row key to the writer's certified device:

- `KeyIsDevice`: the key is the device id (`pomodoro_device_activity`).
- `KeyTag`: the key carries the device's owner tag, the first 16 hex characters of the SHA-256 of the device id. `distractions_usage_totals` keys are `usage:{tag}:{digest}`, where the digest comes from `derived_key` over the device id, source type, source key, and local date.

The owner's device column is the key or an immutable column, and a create must name the writer's device in it. See [Writers](../sync.md#writers).

### Columns

Every column of a replicated table is one of these:

- A key, or a member of exactly one field group.
- Local. It declares the value it takes when the engine materializes a row and when a snapshot copy resets it.
- Derived, or a hook column that a [materialize hook](../../algorithms/sync/README.md#materialize-hooks) maintains.
- Key-derived: a fixed prefix followed by the row key. Materialize writes it on insert, and a `CHECK` against the key pins it. Its unique index and that `CHECK` need no resolution, and it stays out of codecs and summaries.

Every column of an [owned table](../../algorithms/sync/README.md#owned-tables) is its owner column, an ordinal, or a declared data column. The optimistic `revision` column is local. Each replica bumps it when it materializes a content change, never for order or `updated_at`.

### Assets and triggers

A domain whose values reference managed files declares their asset classes in its manifest. A class name is a relative path of lowercase segments that fixes the directory of its files under `assets/`. Its size bound is between 1 byte and 64 MiB, and class names are unique across domains. Files are named `{sha256}.{ext}` from the referenced digest and content type, so no stored value chooses a path. Manifest validation fails on a class that breaks these rules and on asset groups in a domain that declares no class. Quick note images are the `quick-notes/images` class.

Every other trigger on a synced, local, or engine table declares a policy in its domain manifest: derived index maintenance, same-row bookkeeping, gated on the engine not applying, visible to the applier, or a device queue that only inserts into local tables. Conformance fails on an undeclared trigger, a trigger that breaks its policy, and an ungated trigger on an undeclared table that writes a synced table. Quick notes search index triggers are derived index maintenance.

### Currently replicated

- Quick notes with their tags, checklist items, and reminders.
- Portable preferences, with the profile picture in the `profile` class.
- User themes with their owned token and palette tables.
- Contacts with contact requests and the contact card.
- The Music library (tables 48 to 63, with root device links in table 63), with artwork in the `music/artwork` class.
- Projects with working folder bindings (tables 96 to 114), with images in the `project-icons` class.
- Calendar (tables 160 to 166) with its task and event links.
- Distraction rules (tables 272 to 277), daily distraction usage totals (table 278), and distraction block history (table 279, published with its closed Focus run).
- Focus history (tables 224 to 227): closed runs with their owned rhythm and pause rows, segments, and run events, and one activity row per device.
- Notes structure, databases, comments, suggestions, and assets (tables 289 to 300, 302, and 304 to 309), with asset bytes in the `notes/page-icons`, `notes/page-covers`, and `notes/files` classes.
- Chat identity and agent settings (tables 352 to 354, 357, and 358, with 355 and 356 unused).
- Chat conversations, channels, and their memberships and approvals (tables 360 to 362, 364, and 365, with 363 unused), and channel notes (table 400). AI channel memberships and standing push approvals carry derived keys.
- The Chat timeline (tables 370 to 381).
- Chat coordination: scheduled messages with owned attachment and reference rows, recurrences, work assignments, assignment inputs, and semantic updates (tables 390, 401, and 395 to 397).
- Daily Chat agent usage (table 399), one row per executing device.
- Device enrollment requests (table 448, personal), keyed by a digest of the space and device id. Each holds the charter of a shared space, the person-signed certificate of a device the space should admit, and the device's signed person device proposal.
- Collaboration records (table 449, personal): the invitations and codes the person issued, the invitations the person received, and the person's joins of shared spaces. Each is a written-once record and a state whose leading rank merges ahead of the clock.

Their schema rules are in [Supporting domains](supporting-domains.md#quick-notes), [Themes](supporting-domains.md#themes), [Profile and managed icons](supporting-domains.md#profile-and-managed-icons), [Contacts](supporting-domains.md#contacts), [Music](supporting-domains.md#music), [Distraction blocker](supporting-domains.md#distraction-blocker), [Notes and Projects](notes-and-projects.md), [Calendar](calendar.md), [Focus](pomodoro.md), and [Chat](chat.md#authorization-revisions).

The person identity in `contacts_local_identity` is an engine table. It anchors the sync space and never travels as an operation.
