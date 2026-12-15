# Testing

Ganbaru uses layered validation across the Svelte frontend, Rust workspace, SQLite persistence, browser extension, Android project, production bundles, and dependency graph.

This document is the command and gate-selection reference. Supporting documents cover:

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

Validation should protect durable user data and security boundaries, catch behavior and build regressions, preserve platform portability, and remain predictable on resource-constrained machines.

Test count and coverage percentage are not quality targets. Coverage follows product risk, state complexity, interoperability, and the cost of failure.

## Validation layers

- **Frontend tests:** Vitest tests next to source, using Node by default and jsdom only for real DOM behavior. Release and validation scripts under `apps/client/scripts/` keep their `.test.mjs` files beside them in the same suite.
- **Rust tests:** domain, persistence, provider, platform, migration, transaction, recovery, and command-boundary tests in the owning crate.
- **Provider replay transcripts:** recorded and authored provider protocol transcripts that run against the real Chat drivers as part of the normal Rust tests. Recording a new transcript is a manual developer step that needs a real provider CLI and never runs in CI.
- **Static checks:** Svelte Check, TypeScript, Rust formatting, Clippy, provider protocol snapshots, and Tailwind diagnostics.
- **Production bundle contracts:** real Vite builds that verify route closures, source-module ceilings, platform composition, and forbidden eager imports.
- **Android project and build contracts:** generated-project policy, isolated Android frontend graph, and an independent ARM64 pull request build.
- **Dependency audits:** pnpm advisories and RustSec, with reviewed Rust exceptions documented under [dependency audits](../data/security/dependency-audits.md).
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

For pull requests and the merge queue, `.github/workflows/check.yml` runs `validate:rust` and `validate:frontend` as parallel Linux jobs with the standard validation profile, and the required `linux validation` check passes only when both pass. Together they are exactly local `validate`. The Rust job restores a dependency cache that only pushes to `dev` save. The independent Android job builds an ARM64 debug APK, while the Windows job runs `cargo check -p ganbaru` without producing an installer.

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

### Focused sync behavior

```sh
cargo test -p ganbaru-sync-contracts --lib -j 4 -- --test-threads=4
cargo test -p ganbaru-sync --lib -j 4 conformance -- --test-threads=4
cargo test -p ganbaru-sync --lib -j 4 sim -- --test-threads=4
cargo test -p ganbaru-sync-replica --lib -j 4 -- --test-threads=4
cargo test -p ganbaru-tauri-app --lib -j 4 sync -- --test-threads=4
```

Music covers and queue paths can be audited against a real collection, which the repository cannot hold. The ignored test refreshes the library in a copy of a vault database and prints what each playlist entry would show: `GANBARU_MUSIC_AUDIT_DATABASE=<copy> GANBARU_MUSIC_AUDIT_FOLDER=<music folder> cargo test -p ganbaru-music-library --lib -j 4 real_collection -- --ignored --nocapture`. Never point it at a live vault.

The contracts crate owns golden operation vectors, mutation tests, and order key fuzzing. A golden vector mismatch means the operation encoding changed by accident, because every stored log depends on it; regenerate vectors with `GANBARU_SYNC_BLESS_VECTORS=1` only when deliberately introducing a new format version. The sync network crate freezes control frames the same way in `src/protocol/tests/control-frames.jsonl`; regenerate them with `GANBARU_SYNC_NETWORK_BLESS_FIXTURES=1` only when bumping the LAN sync protocol or adding a message. To refresh either set, run the focused golden test once with the variable set, review the diff, then run it again without the variable. [Version policy](../data/version-policy.md) owns the rules a format change must follow. The engine's conformance tests compare every table, column, and capture trigger of a freshly migrated database with the sync manifest.

The engine simulation replays seeded runs of several installations that edit Quick notes, partly offline, through a hub over a network that drops, duplicates, and reorders messages, with crash failpoints, clock skew, and revocations. It checks database invariants after every step and identical replicated state at quiescence. A second, peer topology simulation has the anchor, two admin desktops, and phones exchange with random peers under partitions, crashes, and anchor outages, while admins remove members that keep editing, remove each other, race handovers, restore or clone the anchor, quarantine members, and resolve late changes; every installation still enrolled must converge, including authorization state and late changes. Each simulation runs 24 seeds of 60 steps in four shards during normal validation, and the peer shards together must reach every listed scenario. `GANBARU_SYNC_SOAK_SEEDS` sets a larger seed count for a soak run, and `GANBARU_SYNC_SEED` replays the single seed that a failing run prints. The simulation keeps one replica set in memory at a time, so a soak run stays within the single-thread memory budget.

The text simulation (`sim::text`) settles concurrent edits of block texts with the word merge of Notes and their retained base, under partitions, an offline device, reordering, and compaction, restored backups, and new installations of all replicas but one. Two of every three seeds of a shard add a hostile writer that omits contexts and equivocates, and one retains so few bytes that versions are evicted. A second set of seeds lifts a removal after operations were sealed without the excluded one. Each base is checked against every operation of the run, replicas that settle equal versions must use the same base and write the same bytes, and replicas that stored and applied the same operations must hold the same state; a run converges within a bounded number of exchanges. The random runs sample schedules, so they prove none of this for all of them, and a run where one device merges and another leaves the conflict open is not a failure: it is counted. Fixed schedules cover a row shared into another space, a checkpoint import after the true base was displaced, and texts of maximum size. Its measured sessions report, with `--nocapture`, how many honest concurrent edits merge and why the others stay conflicts; the fractions are never asserted. The default run measures one short session of each scenario; a soak run measures whole sessions and their variants, one per 50 seeds. A soak run also measures, with one session per seed, how many texts that two people edited in separate places during hours apart end without a conflict card at several retention caps (filter `measured_absences`).

No shipped group keeps bases, so the text simulation and its measurements exercise inert support ([Merge bases](../algorithms/sync/README.md#merge-bases)), not behavior of the app. Under a modelled workload of two people editing separate words while hours apart, a trial cap of 32 kept versions per text instead of the current 8 left 717 of 751 texts without a conflict card, and 421 of 450 on seeds not used to choose the cap; the cap was chosen after seeing the first number.

At the current cap of 8, four of 1,000 soak seeds of the text simulation (107, 345, 369, and 788) failed on the check that replicas that stored and applied the same operations hold the same state. At a cap of 32, the same four fail, and 107 is the only one of the first 200 that does; the other 797 of the 1,000 were not run. The check exempts none of them, so a soak run that reaches one fails. At 32 all four were traced by operation to their first unequal moment, and they share one cause, which needs no merge: one device applied a fork branch that superseded every version of a text and learned that the anchor confirmed it, so it released those versions; excluding the branch then left it without a version, showing the branch text. The other device still holds the versions, because it applied the same branch and had not released them (345 and 369) or applied only the other branch (107 and 788). Both have the same operations, evidence, and anchor marks. `text_run_107_holds_one_state_at_every_moment` is an ignored test of it, and `members_that_excluded_a_confirmed_branch_differ_until_the_anchor_publishes_its_state` shows it without merging, so any register can meet it. The anchor's next publication or another edit of the row ends it, except on a row another device owns, which can stay unequal for good because the anchor cannot seal it. Reading the released versions back from stored operations cannot close it, because compaction may have emptied those operations on the device that released them while another device still keeps the value.

The engine's desktop performance budgets (capture overhead per write, seal of 100 changed notes, one apply transaction of a full 16-operation batch of Quick notes and of Projects tasks and of one 16-change operation, a removal excluding 1,024 applied operations, a fork exclusion of 1,024 applied operations on a member and on the anchor, and the apply cost of retaining displaced versions, checked on the median ratio of 11 alternating member and anchor runs) are ignored tests that assert only in the release profile, on the median of several runs: `cargo test -p ganbaru-sync --lib --release -j 1 budgets -- --ignored --nocapture --test-threads=1`. The Calendar import budgets (seal 1,000 imported events under 3 s, apply them on a second replica under the 10 s Android budget) run in the same command but are recorded, never asserted. The first seal of the dense benchmark Music library is recorded the same way, without a budget: `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' first_seal -- --ignored --nocapture`. Shared-space costs are recorded the same way, never asserted: seal and apply in a shared space against a personal-space control, and checkpoint build and import for a small, a typical, and a large project, with `cargo test -p ganbaru-sync --lib --release -j 1 checkpoint::budgets -- --ignored --nocapture --test-threads=1` (the `budgets` filter above runs them too). Setting `GANBARU_CHECKPOINT_DIR` writes those checkpoints for the in-process transfer measurement, `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' checkpoint_transfer -- --ignored --nocapture`. The service pass with 1, 10, and 50 idle shared spaces and with 5 active ones runs one scenario per process, so each memory peak stands alone: `cargo test -p ganbaru-sync-replica --lib --release -j 1 --config 'profile.release.package.ganbaru-collaboration.debug-assertions=true' service::space_pass::tests::budgets::<name> -- --ignored --exact --nocapture`. Replica measurements carry that `--config` flag because the replica's tests enable `test-shareable-scopes`, which refuses to compile without debug assertions; the flag turns them on for `ganbaru-collaboration` alone.

Use the native messaging binary only for binary-local tests:

```sh
cargo test -p ganbaru-sync-firewall --bin ganbaru-sync-firewall -j 4 test_name -- --test-threads=4
cargo test -p ganbaru-native-messaging --bin ganbaru-native-messaging -j 4 test_name -- --test-threads=4
```

Check desktop composition after changing a core crate or Tauri adapter:

```sh
cargo check -p ganbaru --bin ganbaru -j 4
```

### Focused static feedback

```sh
pnpm --dir apps/client run check
cargo fmt --check
cargo clippy --workspace -j 4 -- -D warnings
pnpm -w run editor-check
```

### Small UI and documentation changes

Do not run the complete gate solely because a small UI or documentation edit is finished. Use static checks when Svelte, TypeScript, Tailwind, or shared UI structure can be affected. Add focused tests when behavior changes.

Mechanically obvious prose, copy, or link changes need no code validation unless a workflow requires it.

### Data-sensitive changes

Backend persistence, SQLite, import, export, migrations, membership, note saving, and other data-loss-sensitive changes require focused tests during implementation and a broader completion gate proportional to risk.

Tests must cover current-format state, stale rows, unknown values, supported external imports, rollback, partial failure, and idempotency. Unsupported pre-user internal formats should be rejected explicitly, not maintained through compatibility fixtures. Preserve regression fixtures that exercise current production behavior.

### Pull requests and releases

Run `pnpm -w run validate` before a normal pull request and before other risk-sensitive integration work. Run `pnpm -w run validate:full` when dependencies, lockfiles, audits, release security, or explicit instructions require it.

If a batch already passed the required gate, do not repeat it unless later changes materially affect covered behavior.

## Execution constraints

Broad root scripts run Rust and frontend work one after the other. Do not start Cargo, Vitest, Svelte Check, Turbo, or another broad validation command while `check`, `test`, `validate`, or `validate:full` is active.

Focused Cargo commands use four build jobs and test threads, or one build job under the low-memory validation profile. Focused Vitest uses one worker. Do not increase broad concurrency, combine Rust and frontend stages, or remove sharding without measuring peak memory and confirming unchanged coverage.

See [Validation infrastructure](validation-infrastructure.md) for ordering, heap limits, caches, bundle contracts, and topology changes.

## Performance measurements

The [benchmark harness](../performance/harness.md) owns the seeded vaults and the measurements on them. The normal Rust and frontend tests run everything that fits in seconds: the `tiny` seeded vault, the plan guard and hot query registry, the growth registry, and the idle ledger on `tiny`. The frontend count and hot path tests under `apps/client/src/lib/benchmark/` stay outside normal validation with the other harness tests and run through `pnpm -w run test:benchmark-contracts`.

Everything on `y1` or `y4` or in a real window is run by hand, under the build lock, when a measurement is recorded: `pnpm -w run seed:vault`, `pnpm -w run action-contracts`, the ignored `y1` idle ledger and seeded vault tests, `node apps/client/scripts/validation/app-run.mjs`, and `node apps/client/scripts/validation/stability-probe.mjs`. On the reference mini PC, seeding `y1` takes about 16 minutes on a cold cache, an app run on `y1` with the tour about 8 minutes, the `y1` long run with 30 idle minutes and 5 rounds about 1.5 hours, and a stability probe run 8 to 10 minutes once built.

## Writing tests

Test names describe observable behavior. Prefer pure decisions and narrow external boundaries. Cover invalid input, boundaries, ordering, recovery, permissions, transactions, interoperability, and forbidden transitions, not shallow existence.

See [Test authoring](test-authoring.md) for frontend, Rust, SQLite, security, UI, and coverage guidance.
