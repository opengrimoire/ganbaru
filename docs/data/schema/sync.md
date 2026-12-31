# Sync engine schema

**Status: Implemented** in source. The sync engine stores its metadata in `sync_*` tables beside the domain tables in the vault database. Migrations in `crates/ganbaru-db/migrations/` own exact columns, constraints, and indexes. The engine manifest in `crates/ganbaru-sync/` classifies every other table. [Sync](../sync.md) owns replication behavior, and [Sync merge rules](../../algorithms/sync/README.md) owns merge semantics.

## Tables

The tables fall into five groups. "Derived" means the engine rebuilds the table from other engine state, usually at every chain selection. "Local" means the table never replicates.

### Spaces and capture

| Table | Holds |
| --- | --- |
| `sync_spaces` | The spaces the vault takes part in: exactly one personal space, whose id derives from the vault id, and shared spaces. A shared space names its parent space, but not as a foreign key, because a guest holds a child space without its parent. `membership` says whether a child follows the people of its parent (`inherit`) or keeps its own list (`explicit`). The bind in the parent's log sets it, and `membership_revision` is null then. An entry in the child's own log can replace it, and `membership_revision` holds the revision of that entry. `charter` holds the person-signed charter, revision 0 of the authorization log. Sync refuses to start while the database holds another vault's space, until Reset sync state clears it. |
| `sync_apply_state` | A singleton `applying` flag that suppresses capture while the engine materializes remote changes. |
| `sync_capture` | Local changes not yet sealed, one row per changed domain row. A [deletion hold](../../algorithms/sync/README.md#deletion-holds) keeps a delete and its cascade unsealed until it ends. |
| `sync_seeded_tables` | Replicated tables whose existing rows capture has already seeded. |
| `sync_scopes` | The only record of which row roots a shared space, at most one per space. A scope is pending until an authorization revision binds it. |
| `sync_binds`, `sync_bind_cutoffs` | Derived. The bind entries of each space's selected chain. A bind applies once its scope is active at that revision. `base` records whether the child [restates, keeps, or dropped](../../algorithms/sync/spaces.md#kept-base) the rows it moved. |
| `sync_held_roots` | Local. Scope roots that the device keeps out of every seal until a bind applies them or the person releases them. Snapshot copies and Reset sync state keep it. |

### Writers and operations

| Table | Holds |
| --- | --- |
| `sync_writers` | Every known writer of a space: public key, device, certificate, state (`active`, `revoked`, `forked`) with its cutoff, and its chain position. Fork evidence wins over a cutoff. |
| `sync_ops` | Every stored operation as its exact signed envelope, with its causal context and state (`waiting`, `applied`, or `held` with a reason). An operation that a removal excludes stays held. Each state change is a guarded move, so a stale writer changes no row and fails. |
| `sync_stable` | On a client, the stable vector from the coordinator, which bounds compaction. |
| `sync_fork_evidence` | Two signed operations of one writer at one sequence with different hashes. They drive the exclusion of both branches. |
| `sync_late_changes` | Rows that a removed or narrowed writer changed past its cutoff, until an admin restores or discards them. Each entry belongs to one space. |
| `sync_anchor_marks`, `sync_released_marks`, `sync_restated_groups` | Local. The anchor's confirmed sequences per writer, and the state that lets a later exclusion or late change restore the right versions. |

### Row merge state

| Table | Holds |
| --- | --- |
| `sync_rows` | Merge state for every published row: exactly one home space, live or tombstoned, a recovery flag, and a conflict mask. |
| `sync_register_versions` | Concurrent versions of each group of each published row, at most one per writer. A winning value that the domain row holds is stored as null and read from the domain row. |
| `sync_version_refs` | The reference values of each retained version, so redirects and deletions find their referrers. |
| `sync_version_assets`, `sync_version_asset_rules` | The asset references of each retained version, which decide asset reach per space. A change of asset rules rebuilds the index. |
| `sync_tombstones` | Tombstones of published rows, with an optional redirect or an optional cascade cause. |
| `sync_row_creations` | The applied operations that created each row, so excluding a forked branch can tell whether another operation still creates it. A row without a creation stays hidden. |
| `sync_displaced_versions` | Versions that an unconfirmed operation superseded, and Create values that an Immutable group left out. They let an exclusion restore what it undoes. |
| `sync_merge_bases`, `sync_merge_base_frontier`, `sync_merge_base_floor` | Bounded superseded versions for the groups that declare [merge bases](../../algorithms/sync/README.md#merge-bases), and the sequences below which bases can be missing. They never replicate as operations, but snapshot copies carry them. |
| `sync_stale_rows` | Rows that an exclusion or an interrupted chain group left for repair. |
| `sync_unique_classes`, `sync_contested_classes`, `sync_unique_class_rules` | Derived. A digest of each live row's unique values per duplicate rule, so duplicate repair reads only contested classes. A rule change rebuilds the index. |
| `sync_refused_rows` | Local. Rows that a domain constraint refused while applying, with the reason. Nothing that derives from merge state reads it. |

### Recovery entries

These tables record rows the engine kept out of a space. Each shows in recovery.

| Table | Holds |
| --- | --- |
| `sync_superseded_binds` | Applied binds that a later chain selection dropped. It closes the bound space and its descendants. |
| `sync_denied_edits` | Local edits that the write rules denied at seal. The domain row keeps the edit on this device only. |
| `sync_key_collisions` | Creations that apply skipped, because an operation carried a key homed in another space. |
| `sync_baseline_verdicts` | Local and derived. One verdict per uncovered row of a shared space, judged once from the base its bind froze. An excluded row is never sealed into the space. |

### Authorization

| Table | Holds |
| --- | --- |
| `sync_auth_envelopes` | The authorization record store: every record, writer certificate, and fork evidence envelope that passes its intrinsic checks. Rows never leave because of selection or arrival order, and authority reads only this table. |
| `sync_auth_wanted`, `sync_auth_refetch` | Derived. Envelopes that the store names but lacks, or whose copy failed verification. |
| `sync_auth_selected` | Derived. The selected chain past the charter, one row per revision. |
| `sync_narrowing_cutoffs` | Derived. Per writer, the first narrowing of its person on the selected chain. |
| `sync_devices` | Derived. Devices the selected chain enrolls, with keys, role, person, removal, and floor. |
| `sync_people`, `sync_person_access` | Derived. People the selected chain names, their grants, and their effective capabilities at each revision. |
| `sync_space_owners`, `sync_space_closures` | Derived. The owner of each space at each revision, and the revision that closed it. A closed space applies no operation, and its rows stay. |
| `sync_space_keys` | Local and derived. Per key epoch, the chain link and the key envelope sealed to this installation. Snapshot copies empty it. |
| `sync_checkpoint_keys` | Local. The space key that the imported checkpoint of a joined space carried, read only until the device holds that epoch itself. |
| `sync_recovery_kit` | Local. The public keys of the vault's recovery kit, which founding names in the charter. It never holds the seed, and Reset sync state keeps it. |

## Invariants

- **Engine metadata is not a parallel store.** The UI reads domain tables, and the engine materializes winners into them. Display reads engine tables only for conflict, recovery, and status views.
- **Single connection.** Every vault pool has exactly one connection, so nothing interleaves inside an engine transaction. Capture suppression and the seal-then-apply order depend on this.
- **Captures commit with the change.** Capture triggers write `sync_capture` in the same transaction as the domain write.
- **Contiguous chains.** A writer's stored operations are contiguous from 1 and linked by hash. Storing the same operation again is a no-op. A different operation at a stored sequence is a fork.
- **Envelopes are kept whole.** Peers get the exact signed bytes, so stored envelopes are never re-encoded. Compaction only empties applied, stable envelopes below a writer's head. A peer that needs an emptied envelope must bootstrap.
- **Held means stored.** A held operation blocks its writer's later operations and their dependents. It is never dropped and is still forwarded.
- **Versions are mutually concurrent.** After every apply, the versions of one group are exactly those that no newer applied version covers.
- **Retained state.** A tombstoned row keeps its versions for recovery. Only a tombstoned row carries the recovery flag, and only a live row carries a conflict mask.
- **Redirects point down.** A tombstone redirect is always a lower row key, so redirect chains end. A tombstone carries a redirect or a cause, never both.
- **Published keys are permanent.** A key in `sync_rows` cannot be inserted again locally, which prevents resurrection and key reuse. A [derived-key table](../../algorithms/sync/README.md#derived-keys) is the exception.
- **Device-local state stays outside.** Snapshot copies carry the vault database whole, so device keys, root secrets, writer records, the outbox, quarantine, the peer book, and the anchor pin live in the app config directory.
- **Atomic device state.** Device state that must change atomically with vault data lives in local tables and columns. Snapshot copies empty or reset them, and a replacement restores them from the receiver's live database.
- **Vault lock.** `vault.lock` holds only the process lock, never data, and stays out of every archive.

## Replicated domain tables

A replicated table carries capture triggers, immutability guards for the row key and creation time, a re-create guard, and value guards that enforce operation bounds on local writes. A table with a [publication predicate](../../algorithms/sync/README.md#publication) refuses to turn a published row back into a draft, and its capture skips drafts.

The engine renders these objects from the manifest. A conformance test fails when the schema and the manifest disagree, for example:

- A table or column is unclassified, or a rendered object differs.
- A UNIQUE index or multi-column CHECK has no declared resolution.
- A replicated column is a real number.
- A codec does not round trip through the schema.
- A foreign key into a replicated table neither cascades nor clears on delete.
- Tables are not listed in [dependency order](../../algorithms/sync/README.md#references).

### Keys and row owners

A table with a composite primary key replicates under a derived `sync_key`, as [Derived keys](../../algorithms/sync/README.md#derived-keys) describes.

A table whose rows belong to one device declares a row owner in its manifest. The row key is the device id, or it carries the device's owner tag. A create must name the writer's certified device, and that column never changes. See [Owner-bound rows](../sync/authority.md#owner-bound-rows).

### Columns

Every column of a replicated table is one of these:

- A key, or a member of exactly one field group.
- Local, with a declared value for materialized rows and snapshot copies.
- Derived, or maintained by a [materialize hook](../../algorithms/sync/README.md#materialize-hooks).
- Key-derived: a fixed prefix followed by the row key, pinned by a `CHECK`.

Every column of an [owned table](../../algorithms/sync/README.md#owned-tables) is its owner column, an ordinal, or a declared data column. The optimistic `revision` column is local, and each replica bumps it on a content change.

### Assets and triggers

A domain that references managed files declares their asset classes in its manifest. A class fixes a directory under `assets/` and a size bound of at most 64 MiB. Files are named `{sha256}.{ext}`, so no stored value chooses a path.

Every other trigger on a synced, local, or engine table declares a policy in its domain manifest, such as derived index maintenance or gated on the engine not applying. Conformance fails on an undeclared trigger or one that breaks its policy.

### Currently replicated

- Quick notes with their tags, checklist items, and reminders.
- Portable preferences, with the profile picture in the `profile` class.
- User themes with their owned token and palette tables.
- Contacts with contact requests and the contact card.
- The Music library (tables 48 to 63), with artwork in the `music/artwork` class and the files of chosen playlists in the `music/tracks` class.
- Projects with working folder bindings (tables 96 to 114), with images in the `project-icons` class.
- Calendar (tables 160 to 166) with its task and event links.
- Distraction rules (tables 272 to 277 and 281 to 283), daily usage totals (278), block history (279, published with its closed Focus run), and phone app lists (280, written only by the phone each row names).
- Focus history (tables 224 to 228): closed runs with their rows and events, and one activity row and one control request row per device.
- Notes structure, databases, comments, suggestions, and assets (tables 289 to 300, 302, and 304 to 309), with bytes in the `notes/page-icons`, `notes/page-covers`, and `notes/files` classes.
- Chat identity and agent settings (tables 352 to 354, 357, and 358).
- Chat conversations, channels, memberships, and approvals (tables 360 to 362 and 364 to 366), and channel notes (400).
- The Chat timeline with message references and reactions (tables 370 to 384).
- Chat coordination: scheduled messages with their rows and recurrences, work assignments, inputs, and semantic updates (tables 390, 401, and 395 to 397).
- Daily Chat agent usage (table 399) and provider status (table 402), written only by the device each row names.
- Device enrollment requests (table 448, personal), each with a shared space's charter and the certificate of a device that the space should admit.
- Collaboration records (table 449, personal): the invitations the person issued and received, and the person's joins of shared spaces.

Their schema rules are in [Supporting domains](supporting-domains.md#quick-notes), [Themes](supporting-domains.md#themes), [Profile and managed icons](supporting-domains.md#profile-and-managed-icons), [Contacts](supporting-domains.md#contacts), [Music](supporting-domains.md#music), [Distraction blocker](supporting-domains.md#distraction-blocker), [Notes and Projects](notes-and-projects.md), [Calendar](calendar.md), [Focus](pomodoro.md), and [Chat](chat.md#authorization-revisions).

The person identity in `contacts_local_identity` is an engine table. It anchors the sync space and never travels as an operation.
