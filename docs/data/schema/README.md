# SQLite schema

Ganbaru stores structured application data and document graphs in the `ganbaru.sqlite` database of the active vault. This directory explains durable domain relationships and constraints that SQL alone does not make clear. It is not a handwritten copy of every column or index.

The ordered migration set in `crates/ganbaru-db/migrations/` is the authoritative schema. The `ganbaru-db` crate embeds it with SQLx and owns the pool and migration services. Schema invariant tests verify the resulting database.

## Domain map

- [Calendar](calendar.md) covers calendars, events, recurrence, import preservation, notifications, and project scheduling links.
- [Pomodoro](pomodoro.md) covers configuration snapshots, runs, segments, pauses, recovery evidence, and adaptive decisions.
- [Notes and projects](notes-and-projects.md) covers the Notes graph, databases, assets, history, project planning, tasks, templates, and managed working folders.
- [Chat](chat.md) covers organizational channels, provider execution, assignments, working-folder identity, canonical events, attachments, checkpoints, and cleanup.
- [Supporting domains](supporting-domains.md) covers Quick notes, themes, Music, the distraction blocker, and other smaller persisted surfaces.
- [Collaboration](collaboration.md) covers invitation records, shared space members and context, and the device-local exchanges of joins, codes, and ownership offers.
- [Sync engine](sync.md) covers replication spaces, local capture, writers, the operation log, register versions, tombstones, and the guards on replicated tables.
- [Query plans](query-plans.md) records latency-sensitive reads whose index use tests protect.

## Migration policy

The app has no external users yet. `20261218193604_baseline_schema.sql` is the consolidated pre-user schema.

- Name later migrations `YYYYMMDDHHMMSS_description.sql` with a UTC timestamp. Make them additive.
- Do not register migrations manually. SQLx discovers them at compile time.
- Older development databases, internal exports, and device state are unsupported when their contracts change. Recreate them explicitly.
- Do not keep compatibility readers or upgrade shims for them. Never delete local vaults automatically.
- Do not change a migration after a user-capable release can have applied it.
- A schema squash requires explicit maintainer approval.

Every migration slows the first vault open on a new version and every test process that builds the schema. A table rebuild costs far more than an added column, because SQLite parses the whole schema again after each `ALTER TABLE`. Prefer `ADD COLUMN` to a table rebuild, and put unavoidable rebuilds in one migration.

When you add or change a migration, regenerate `crates/ganbaru-db/schema-catalog.txt`. Read-write opens compare against this committed catalog. See [test authoring](../../testing/test-authoring.md#rust-and-sqlite).

Before you change persistent state, check:

- Partially populated rows in the current format.
- Supported external imports and current internal exports.
- Config and JSON validation.
- Seed and repair paths.
- Stale rows and derived indexes.
- Cleanup after interrupted filesystem work.

## Encoding rules

Each domain owns its identity and time encodings. They are not global assumptions.

Many user-authored entities use client-generated UUID text. Stable semantic IDs, hashes, compound source identities, singleton IDs, and built-in values such as the local calendar are also valid. A new ID must be globally stable where sync or import requires it. Its guessability must not expose authority.

Timestamps follow these rules:

- Calendar, Pomodoro, Notes, Projects, and Chat mostly use normalized text timestamps named `*_at`.
- Integer Unix epoch milliseconds always carry an `_ms` suffix, such as `created_at_ms` and `review_deferred_until_ms`. The Rust and TypeScript contracts keep the suffix too (`createdAtMs`), so the name shows the encoding.
- Music, themes, and distraction usage samples use integer milliseconds.
- Notes pages and blocks keep `created_time` and `last_edited_time`, because they mirror the Notion object model.
- A new field follows its domain convention and documents its timezone or precision. Do not claim that every timestamp has a Z suffix.

Every connection must enforce SQLite foreign keys. Constraints and triggers protect invariants that must hold for every caller. Application services still validate first, so users get domain errors instead of raw constraint failures.

A foreign key that must block the delete of a referenced row uses `ON DELETE NO ACTION`, not `RESTRICT`. SQLite checks `RESTRICT` immediately, so a cascade that removes both rows in one statement can fail, depending on table creation order. SQLite checks `NO ACTION` at the end of the statement, so deletes do not depend on table order.

## Naming and layout

Table names are plural snake case and start with their owner. Domains with many independent aggregates use the domain name (`notes_`, `music_`, `chat_`, `pomodoro_`, `distractions_`, `calendar_`). Child tables of a single aggregate root use the root in singular form (`project_tasks`, `quick_note_tags`, `theme_tokens`). Preserved iCalendar data uses `icalendar_`, because it mirrors RFC 5545 objects instead of app concepts. Booleans are `INTEGER` 0 or 1 with a `CHECK`. Index names follow `idx_<table>_<purpose>`.

The baseline groups tables by domain. Each domain section has its tables with their indexes, then its seed rows, then its views and triggers. Tables are in name order, but a table comes after the tables of its section that it references. Columns have one order: primary key, sync key, attributes, ordering key, revision, creation time, update time. New migrations use the same naming scheme and column order.

## Canonical, derived, and device-local state

Canonical tables hold user-authored state or durable execution evidence. Search indexes, projections, and summaries can be persisted, but they stay rebuildable from canonical rows. A derived table needs an invalidation and rebuild path.

External absolute paths, provider homes, executable paths, process state, and native credential material are device-local. They do not belong in the vault database. Portable rows refer to logical identities, and the app checks the current device binding again before use.

A command receipt makes a retried command return its first result. Receipts are device-local and never replicate. The app prunes receipts older than seven days at vault open and hourly in small batches, because a client retries within seconds. This applies to Calendar, Notes, Music session and transfer, Focus execution, and Projects bulk, reorder, and dependency cascade receipts. Chat command receipts keep the same week, counted from when they settle, as [Chat](chat.md#coordination-and-command-receipts) describes.

See [Data architecture](../architecture.md) for the complete source-of-truth model and [Data invariants](../invariants.md) for cross-domain rules.

## Documentation rule

Add a schema note when SQL alone does not make a relationship, identity, deletion effect, migration decision, or recovery rule safe to infer. Do not add routine field inventories. When a migration changes one of these contracts, update the smallest domain document in the same change.
