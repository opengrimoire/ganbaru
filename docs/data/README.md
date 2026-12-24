# Data documentation

This directory defines how Ganbaru owns, protects, and changes durable data. It explains decisions that the schema or source code does not make obvious. SQL migrations and schema tests stay authoritative for exact columns, indexes, triggers, and foreign keys.

These documents describe the intended contract. When current code does not meet it, the document names the gap. It does not change the contract to match an accidental implementation detail.

## Start here

- [Architecture](architecture.md) defines sources of truth, portability, and the boundary between files, SQLite, and device-local state.
- [Schema](schema/README.md) indexes the durable SQLite domains and migration policy.
- [Access control](access-control.md) is the normative authorization specification for organizational Chat.
- [Invariants](invariants.md) lists conditions that must remain true across writes, recovery, imports, and refactors.
- [Hazards](hazards.md) records cross-cutting failure scenarios that are easy to miss in ordinary feature work.
- [Security](security/README.md) defines the threat model and security boundaries.
- [Sync](sync.md) gives the overview of device sync and shared spaces. Its parts own the detail: [enrollment](sync/enrollment.md), [replication](sync/replication.md), [authority](sync/authority.md), [people and spaces](sync/people-and-spaces.md), and [exchange](sync/exchange.md).
- [Version policy](version-policy.md) defines how wire and stored formats evolve across devices running different versions.

## Authority map

| Question | Authoritative source |
| --- | --- |
| Which storage mechanism owns a kind of data? | [Architecture](architecture.md) |
| What tables and relationships exist now? | SQL migrations and schema tests, summarized under [Schema](schema/README.md) |
| Who may see or operate on Chat resources? | [Access control](access-control.md) |
| What must never become false? | [Invariants](invariants.md) |
| What failure sequences require explicit handling? | [Hazards](hazards.md) |
| What is trusted, untrusted, or future security work? | [Security](security/README.md) |
| How may a wire or stored format change between versions? | [Version policy](version-policy.md) |
| How do adding devices and concurrent sync work? | [Sync](sync.md) |

Feature documents own user-visible behavior. Algorithm documents own pure decision rules. Data documents own durable identity, authority, persistence, migration, and recovery contracts. Do not copy the same rule into all three layers.

## Change discipline

The app has no external users yet. Old development vaults, internal exports, and device state therefore get no compatibility readers or migration shims. See [Migration policy](schema/README.md#migration-policy).

Do not document routine fields only to mirror DDL. Keep the reason for non-obvious identity, ownership, deletion, ordering, history, portability, and security decisions.
