# Testing

This document is the command and gate reference for validation. Validation covers the Svelte frontend, the Rust workspace, SQLite persistence, the browser extension, the Android project, production bundles, and the dependency graph. Supporting documents cover:

- [Validation infrastructure](validation-infrastructure.md): ordering, resource limits, caching, bundle contracts, and topology changes.
- [Test authoring](test-authoring.md): useful frontend, Rust, SQLite, authorization, and UI tests.
- [Android acceptance](android.md): physical-device, emulator, permission, lifecycle, and release cases.
- [Device sync](device-sync.md): physical desktop and Android enrollment, snapshot bootstrap, and replication acceptance and result record.
- [Collaboration](collaboration.md): two-person sharing acceptance on desktops, the phone, and a relay mailbox, with result columns per network.
- [Chat provider trust](chat-provider-trust.md): project provider configuration in trusted and untrusted folders, with marker hooks.
- [Calendar recurrence](calendar-recurrence.md): recurrence edit, protection, deletion, and Undo matrices.
- [Notes editor](notes-editor.md): editor, database, transfer, clipboard, and recovery acceptance.
- [Project dependency cascades](project-dependency-cascades.md): dependency date review, apply, retry, and Gantt acceptance.
- [Distraction blocker runtime](distractions.md): desktop and Android runtime acceptance without the WebView.
- [Music desktop](music.md): real audio, lifecycle, and automation acceptance.
- [Desktop windows](desktop-windows.md): detached tab windows, Focus overlays, and Chat previews under per-window permissions.
- [Performance harness](../performance/harness.md): benchmark-only contracts outside normal validation.

## Goals

Validation protects durable user data and security boundaries. It catches behavior and build regressions, keeps the code portable across platforms, and stays predictable on machines with little memory.

Test count and coverage percentage are not quality targets. Coverage follows product risk, state complexity, interoperability, and the cost of failure.

## Validation layers

- **Frontend tests:** Vitest tests next to source. They use Node by default and jsdom only for real DOM behavior. Scripts under `apps/client/scripts/` keep their `.test.mjs` files beside them in the same suite.
- **Rust tests:** domain, persistence, provider, platform, migration, transaction, recovery, and command-boundary tests in the owning crate.
- **Provider replay transcripts:** recorded and authored provider protocol transcripts. They run against the real Chat drivers in the normal Rust tests. Recording a new transcript is a manual step that needs a real provider CLI and never runs in CI.
- **Static checks:** Svelte Check, TypeScript, Rust formatting, Clippy, provider protocol snapshots, and Tailwind diagnostics.
- **Production bundle contracts:** real Vite builds that verify route closures, source-module ceilings, platform composition, and forbidden eager imports.
- **Android project and build contracts:** generated-project policy, an isolated Android frontend graph, and an independent ARM64 pull request build.
- **Dependency audits:** pnpm advisories and RustSec. [Dependency audits](../data/security/dependency-audits.md) documents the reviewed Rust exceptions.
- **Manual platform acceptance:** real Tauri and Android behavior that automated tests cannot represent faithfully.

## Root commands

Always use the workspace flag for root scripts.

| Command | Purpose |
| --- | --- |
| `pnpm -w run check` | Rust formatting and Clippy, then the workflow signing-isolation, unsafe inventory, and native confirmation checks, provider protocol snapshots, Svelte Check, and TypeScript |
| `pnpm -w run test` | Rust tests, then normal frontend tests in sequential shards |
| `pnpm -w run test:benchmark-contracts` | Explicit benchmark fixture and harness contracts, excluded from normal validation |
| `pnpm -w run editor-check` | Tailwind editor-style diagnostics |
| `pnpm -w run bundle-contracts` | Desktop and Android production-build contracts |
| `pnpm -w run audit` | pnpm and Rust dependency audits |
| `pnpm -w run validate` | Complete normal code gate |
| `pnpm -w run validate:rust`, `validate:frontend` | The two halves of `validate`, run as separate CI jobs |
| `pnpm -w run validate:full` | Dependency audits followed by the normal code gate |

`validate` is the normal comprehensive gate. `validate:full` is required for dependency or lockfile changes, security-sensitive dependency work, releases, and explicit full-security requests.

For pull requests and the merge queue, `.github/workflows/check.yml` runs `validate:rust` and `validate:frontend` as parallel Linux jobs. Together they are exactly local `validate`. The required `linux validation` check passes only when both jobs pass. [Validation infrastructure](validation-infrastructure.md#validation-profiles) describes their profile and cache. The independent Android job builds an ARM64 debug APK. The Windows job runs `cargo check -p ganbaru` without producing an installer.

## Choosing a gate

Start with the narrowest command that can catch a plausible regression.

### Focused frontend behavior

```sh
pnpm --dir apps/client exec vitest run src/path/to/file.test.ts --maxWorkers=1
```

Confirm that Vitest reports only the requested files. Stop and correct the command if the full suite starts.

### Focused Rust behavior

```sh
cargo test -p ganbaru-chat --lib -j 4 test_name -- --test-threads=4
cargo test -p ganbaru-notes --lib -j 4 test_name -- --test-threads=4
cargo test -p ganbaru-db --lib -j 4 test_name -- --test-threads=4
cargo test -p ganbaru-tauri-app --lib -j 4 test_name -- --test-threads=4
```

Substitute `ganbaru-chat-contracts`, `ganbaru-chat-providers`, `ganbaru-pomodoro`, `ganbaru-working-folders`, `ganbaru-contacts`, `ganbaru-sync-contracts`, `ganbaru-sync`, or `ganbaru-sync-replica` when that crate owns the behavior.

Use the binary target only for binary-local tests:

```sh
cargo test -p ganbaru-sync-firewall --bin ganbaru-sync-firewall -j 4 test_name -- --test-threads=4
cargo test -p ganbaru-native-messaging --bin ganbaru-native-messaging -j 4 test_name -- --test-threads=4
```

Check desktop composition after you change a core crate or Tauri adapter:

```sh
cargo check -p ganbaru --bin ganbaru -j 4
```

An ignored test audits Music covers and queue paths against a real collection, which the repository cannot hold. It refreshes the library in a copy of a vault database and prints what each playlist entry would show. Never point it at a live vault.

```sh
GANBARU_MUSIC_AUDIT_DATABASE=<copy> GANBARU_MUSIC_AUDIT_FOLDER=<music folder> cargo test -p ganbaru-music-library --lib -j 4 real_collection -- --ignored --nocapture
```

### Focused sync behavior

```sh
cargo test -p ganbaru-sync-contracts --lib -j 4 -- --test-threads=4
cargo test -p ganbaru-sync --lib -j 4 conformance -- --test-threads=4
cargo test -p ganbaru-sync --lib -j 4 sim -- --test-threads=4
cargo test -p ganbaru-sync-replica --lib -j 4 -- --test-threads=4
cargo test -p ganbaru-tauri-app --lib -j 4 sync -- --test-threads=4
```

#### Golden vectors and conformance

The contracts crate owns golden operation vectors, mutation tests, and order key fuzzing. A golden vector mismatch means that the operation encoding changed by accident, and every stored log depends on that encoding. The sync network crate freezes control frames the same way in `src/protocol/tests/control-frames.jsonl`.

- Regenerate operation vectors with `GANBARU_SYNC_BLESS_VECTORS=1` only when you deliberately introduce a new format version.
- Regenerate control frames with `GANBARU_SYNC_NETWORK_BLESS_FIXTURES=1` only when you bump the LAN sync protocol or add a message.
- To refresh either set, run the focused golden test once with the variable set. Review the diff. Then run the test again without the variable.

[Version policy](../data/version-policy.md) owns the rules for a format change. The engine conformance tests compare every table, column, and capture trigger of a freshly migrated database with the sync manifest.

#### Engine simulations

The engine has two seeded simulations. Each runs 24 seeds of 60 steps in four shards during normal validation.

- **Hub simulation:** several installations edit Quick notes, partly offline, through a hub. The network drops, duplicates, and reorders messages, with crash failpoints, clock skew, and revocations. The simulation checks database invariants after every step and identical replicated state at quiescence.
- **Peer topology simulation:** the anchor, two admin desktops, and phones exchange with random peers under partitions, crashes, and anchor outages. Admins remove members that keep editing, remove each other, race handovers, restore or clone the anchor, quarantine members, and resolve late changes. Every installation that is still enrolled must converge, including authorization state and late changes. The peer shards together must reach every listed scenario.

`GANBARU_SYNC_SOAK_SEEDS` sets a larger seed count for a soak run. `GANBARU_SYNC_SEED` replays the single seed that a failing run prints. The simulation keeps one replica set in memory at a time, so a soak run stays within the single-thread memory budget.

#### Text simulation

The text simulation (`sim::text`) settles concurrent edits of block texts with the Notes word merge and the retained base. Runs include partitions, an offline device, reordering, compaction, restored backups, and new installations of all replicas but one.

- Two of every three seeds of a shard add a hostile writer that omits contexts and equivocates.
- One of every three seeds of a shard retains so few bytes that versions are evicted.
- A second set of seeds lifts a removal after operations were sealed without the excluded one.
- Fixed schedules cover a row shared into another space, a checkpoint import after the true base was displaced, and texts of maximum size.

Checks:

- Each base is checked against every operation of the run.
- Replicas that settle equal versions use the same base and write the same bytes.
- Replicas that stored and applied the same operations hold the same state.
- A run converges within a bounded number of exchanges.

Random runs sample schedules, so they prove none of this for all schedules. A run where one device merges and another leaves the conflict open is not a failure: the simulation counts it.

With `--nocapture`, the measured sessions report how many honest concurrent edits merge and why the others stay conflicts. The fractions are never asserted. The default run measures one short session of each scenario. A soak run measures whole sessions and their variants, one per 50 seeds. A soak run also measures texts that two people edited in separate places, hours apart, with one session per seed. It reports how many end without a conflict card at several retention caps (filter `measured_absences`).

No shipped group keeps bases, so the text simulation exercises inert support ([Merge bases](../algorithms/sync/README.md#merge-bases)), not app behavior. In the modelled workload of two people editing separate words hours apart, a trial cap of 32 kept versions per text left 717 of 751 texts without a conflict card. The current cap is 8. On seeds not used to choose the cap, the result was 421 of 450. The cap was chosen after seeing the first number.

Known failure: four of 1,000 soak seeds (107, 345, 369, and 788) fail the check that replicas with the same stored and applied operations hold the same state. They fail at the current cap of 8. At a cap of 32 the same four fail, and 107 is the only failure among the first 200 seeds; the other 797 seeds were not run at 32. The check exempts none of them, so a soak run that reaches one fails.

All four, traced at 32, are the window that [fork exclusion](../data/sync/authority.md#forks-and-cloned-installations) has without merging. One device released the versions that a confirmed fork branch displaced; the other still holds them (345 and 369 applied the same branch, 107 and 788 only the other one). Both devices have the same operations, evidence, and anchor marks. The anchor's next re-seal or another edit of the row ends the difference, except on an owner-bound row, where it can stay. `text_run_107_holds_one_state_at_every_moment` is an ignored test of this case. `members_that_excluded_a_confirmed_branch_differ_until_the_anchor_publishes_its_state` shows it without a merge, so any register can meet it. Reading the released versions back from stored operations cannot close the gap, because compaction may have emptied those operations on the releasing device.

#### Performance budgets

The engine desktop performance budgets are ignored tests. They assert only in the release profile, on the median of several runs:

```sh
cargo test -p ganbaru-sync --lib --release -j 1 budgets -- --ignored --nocapture --test-threads=1
```

- Capture overhead per write.
- The seal of 100 changed notes.
- One apply transaction of a full 16-operation batch of Quick notes, of Projects tasks, and of one 16-change operation.
- A removal that excludes 1,024 applied operations.
- A fork exclusion of 1,024 applied operations on a member and on the anchor.
- The apply cost of retaining displaced versions, checked on the median ratio of 11 alternating member and anchor runs.

These measurements are recorded, never asserted:

- The Calendar import budgets, in the same command: seal 1,000 imported events under 3 s, and apply them on a second replica under the 10 s Android budget.
- The first seal of the dense benchmark Music library, without a budget: `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' first_seal -- --ignored --nocapture`.
- Shared-space costs: seal and apply in a shared space against a personal-space control, and checkpoint build and import for a small, a typical, and a large project. Run `cargo test -p ganbaru-sync --lib --release -j 1 checkpoint::budgets -- --ignored --nocapture --test-threads=1`. The `budgets` filter above runs them too.
- The in-process checkpoint transfer: set `GANBARU_CHECKPOINT_DIR` on the checkpoint budgets run so that it writes its checkpoints there, then run `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' checkpoint_transfer -- --ignored --nocapture`.
- The service pass with 1, 10, and 50 idle shared spaces and with 5 active ones. Each scenario runs in its own process, so each memory peak stands alone: `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' service::space_pass::tests::budgets::<name> -- --ignored --exact --nocapture`.

Replica measurements carry the `--config` flag because the replica tests enable `test-shareable-scopes`. That feature refuses to compile without debug assertions, and the flag turns them on for `ganbaru-collaboration` alone.

### Focused static feedback

```sh
pnpm --dir apps/client run check
cargo fmt --check
cargo clippy --workspace -j 4 -- -D warnings
pnpm -w run editor-check
```

### Small UI and documentation changes

Do not run the complete gate only because a small UI or documentation edit is finished. Use static checks when the edit can affect Svelte, TypeScript, Tailwind, or shared UI structure. Add focused tests when behavior changes.

Mechanically obvious prose, copy, or link changes need no code validation unless a workflow requires it.

### Data-sensitive changes

Backend persistence, SQLite, import, export, migrations, membership, note saving, and other data-loss-sensitive changes need focused tests during implementation. They also need a broader completion gate in proportion to the risk.

Tests must cover current-format state, stale rows, unknown values, supported external imports, rollback, partial failure, and idempotency. Reject unsupported pre-user internal formats explicitly; do not keep compatibility fixtures for them. Keep regression fixtures that exercise current production behavior.

### Pull requests and releases

Run `pnpm -w run validate` before a normal pull request and before other risk-sensitive integration work. Run `pnpm -w run validate:full` when dependencies, lockfiles, audits, release security, or explicit instructions require it.

If a batch already passed the required gate, do not repeat it unless later changes materially affect covered behavior.

## Execution constraints

Broad root scripts run Rust and frontend work one after the other. Do not start Cargo, Vitest, Svelte Check, Turbo, or another broad validation command while `check`, `test`, `validate`, or `validate:full` is active.

Focused Cargo commands use four build jobs and four test threads, or one build job under the low-memory validation profile. Focused Vitest uses one worker. Do not increase broad concurrency, combine Rust and frontend stages, or remove sharding without measuring peak memory and confirming unchanged coverage.

See [Validation infrastructure](validation-infrastructure.md) for ordering, heap limits, caches, bundle contracts, and topology changes.

## Performance measurements

The [benchmark harness](../performance/harness.md) owns the seeded vaults and their measurements. The normal Rust and frontend tests run everything that fits in seconds:

- The `tiny` seeded vault.
- The plan guard and hot query registry.
- The growth registry.
- The idle ledger on `tiny`.

The frontend count and hot path tests under `apps/client/src/lib/benchmark/` stay outside normal validation with the other harness tests. Run them with `pnpm -w run test:benchmark-contracts`.

Run everything on `y1` or `y4` or in a real window by hand, under the build lock, when you record a measurement:

- `pnpm -w run seed:vault`
- `pnpm -w run action-contracts`
- The ignored `y1` idle ledger and seeded vault tests
- `node apps/client/scripts/validation/app-run.mjs`
- `node apps/client/scripts/validation/stability-probe.mjs`

Approximate durations on the reference mini PC:

| Task | Duration |
| --- | --- |
| Seed `y1` on a cold cache | About 16 minutes |
| App run on `y1` with the tour | About 8 minutes |
| `y1` long run with 30 idle minutes and 5 rounds | About 1.5 hours |
| Stability probe run, once built | 8 to 10 minutes |

## Writing tests

Test names describe observable behavior. Prefer pure decisions and narrow external boundaries. Cover invalid input, boundaries, ordering, recovery, permissions, transactions, interoperability, and forbidden transitions, not shallow existence.

See [Test authoring](test-authoring.md) for frontend, Rust, SQLite, security, UI, and coverage guidance.
