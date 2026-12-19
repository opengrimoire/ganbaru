# Test authoring

Useful tests protect behavior, invariants, failure modes, security boundaries, and user-visible contracts. They do not exist only to raise a count or percentage.

## General cases

Consider:

- Boundary values and realistic maximum sizes.
- Invalid, missing, stale, truncated, duplicated, and unknown input.
- Transaction rollback and partial failure.
- Restart, recovery, retry, cancellation, and idempotency.
- Ordering, pagination, deduplication, and stable identity.
- Permission, path, URL, protocol, redaction, and disclosure boundaries.
- Import and export round trips and interoperability fixtures.
- State-machine transitions and forbidden transitions.
- Cross-platform path, timing, and process behavior.

Inspect nearby tests before adding a new one and match their fixture style and depth.

## Frontend

Frontend tests use Vitest and live next to source with a `.test.ts` suffix. Keep the Node environment unless DOM behavior is part of the contract. jsdom adds startup and memory cost.

Pure domain decisions are the preferred boundary. Extracting a pure function is valuable when it clarifies behavior, not only to make a test possible. Use component tests for rendering, events, accessibility, loading, focus, or Svelte state integration.

Mock the narrowest external boundary. Keep representative integration tests for important first-use and component flows. Do not globally disable Vitest isolation without auditing Svelte stores, module caches, timers, DOM globals, and mocks for order dependence.

Production wiring and chunk placement belong to type checks and bundle contracts, not broad component-registry imports in unit tests.

## Rust and SQLite

Use library tests unless behavior belongs specifically to a binary. Add `--lib` to focused Cargo commands so unrelated targets are not built.

Persistence tests use isolated temporary databases with the current schema. Building the schema is costly in a debug build. A test that only needs a migrated database copies a template that the `test-support` feature of `ganbaru-db` migrates once per test process. The copy is in memory, or written to a new vault file with `write_migrated_database`. Tests of database creation, migration on open, and the schema invariants run the real migrations. Migration tests exercise actual migration files and SQLx checksums.

`crates/ganbaru-db/schema-catalog.txt` holds the schema catalog of the complete migration chain. Schema validation uses it instead of rebuilding the chain. After you add a migration, regenerate the catalog and commit the result:

```sh
GANBARU_WRITE_SCHEMA_CATALOG=1 cargo test -p ganbaru-db --lib committed_snapshot_matches_the_migration_chain
```

Without a regenerated catalog, that test fails and validation of current vaults falls back to running the chain.

Fixture optimizations must preserve isolation, foreign keys, migration order, transaction semantics, and cleanup on supported platforms. Do not rewrite an applied migration to simplify a test.

Standard Cargo commands remain portable. An optional linker optimization must retain the standard linker fallback and be measured before repository-wide use.

Provider probe tests must configure their own temporary provider homes and explicit executable paths. They must not depend on installed CLIs, `PATH`, or a developer's home directory. Cover invalid-home and missing-executable results separately, because configuration validation can fail before executable discovery.

## Authorization and security

Authorization tests exercise intersections, not isolated positive flags. For Chat, the intersection includes:

- Participant capability.
- The effective access level with its provider downgrade.
- Destination audience.
- Folder capability.
- Execution target.
- Scratch generation.
- Immutable authorization revision.
- Provider enforcement.
- Host-tool scope.
- Continuation, revocation, and result publication.

Cross-channel tests must prove that references, summaries, schedules, and retained context do not widen the destination audience. Filesystem tests cover traversal, symbolic links, absolute paths, worktrees, secondary folders, and cleanup.

The normative model is [Chat access control](../data/access-control.md).

Do not shrink realistic security, data-volume, or interoperability bounds only to shorten a suite. Isolate an expensive workload behind an explicit command when it should not run in normal validation.

## UI and platform acceptance

Automated tests do not prove that the real Tauri or Android app looks and behaves correctly. Native windows, WebViews, system services, input methods, display configurations, and operating-system settings all affect the result.

Use focused checks while you iterate. User or maintainer acceptance covers real target platforms and the feature-specific matrices under `docs/testing/`.

Do not launch a development server, Tauri app, or HTTP smoke check as a substitute for requested visual inspection. Pure responsive helper tests are useful when layout depends on measured space, anchors, or collision decisions.

## Coverage

Generate frontend coverage with:

```sh
pnpm --dir apps/client run test:coverage
```

Coverage is a diagnostic. Use it to find untested decisions and branches. Do not use it to justify shallow assertions or to chase a percentage without regard to risk. The repository does not define a root Rust coverage command.
