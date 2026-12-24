# Performance

Performance docs keep the repeatable method apart from the recorded evidence. The harness doc owns the method, and the records doc owns the measured rows. Recorded rows are historical evidence: do not present them as the performance of the current repository head without a new comparable run.

- [Benchmark harness](harness.md): dataset versions, scenarios, the run state machine, the copied output, seeded vaults, headless release app runs, the stability probe, action contracts, and the scale guards that measure cost against vault age.
- [Performance records](results.md): immutable benchmark rows and package size history.
- [Calendar migration CPU measurements](calendar-migration.md): dated engine CPU records from before and after recurrence expansion and edit preview moved to Rust. They are separate from release interaction benchmarks.

## Principles

- Measure installed release builds, not development mode.
- Keep benchmark data isolated from the user's active vault.
- Compare runs only when machine, operating system, WebView, power mode, window state, harness version, and dataset are compatible.
- Treat startup, idle memory, memory after interaction, visible latency, and operation throughput as different questions.
- Fix measured cost instead of hiding warnings or raising limits.
- Bound hot paths by the visible window or requested page, not by total stored history.
- Keep uncommon diagnostics, editors, transfer flows, grammars, and large catalogs lazy, unless a measured common interaction justifies keeping them resident.
- Record exact methodology changes before you compare results across versions.

## Recording a run

1. Build and install a release package, then open diagnostics as the [benchmark harness](harness.md) describes.
2. Use the isolated benchmark vault and one registered dataset identifier.
3. Run the complete scenario contract for the measurement you record.
4. Copy the normalized Markdown that the harness produces.
5. Replace the `YYYY-MM-DD-ID` placeholder with the next zero-padded run suffix for that date.
6. Add rows to [performance records](results.md). Do not rewrite earlier runs.
7. Record the platform metric and the environment notes that a comparison needs.

Do not bump `HARNESS_VERSION`, `DENSE_DATASET_VERSION`, or a recorded dataset profile while you tune an unrecorded shape. Bump one only when a methodology or workload change makes new rows incomparable with existing records.

## First-use contracts

First-use contracts are deterministic structural budgets, not elapsed-time benchmarks. They cap the cost of opening the empty Projects, Notes, and Chat surfaces: critical IPC calls, SQL reads and writes, serialized response bytes, and the source modules in each route's bundle closure. Chat has a module ceiling but no backend baseline yet.

The budgets live in code:

- `apps/client/scripts/bundle-contracts/baselines/first-use.json` owns route module ceilings and the no-vault startup boundary.
- `apps/client/src-tauri/app/src/first_use_contracts.rs` owns backend call, statement, and payload limits.
- `apps/client/scripts/bundle-contracts/baselines/android.json` owns the Android destination module ceilings.
- Both baselines own raw and gzip byte budgets for the desktop and Android startup closures. These budgets only move down; see [validation infrastructure](../testing/validation-infrastructure.md).
- Bundle contract scripts own route closures, required resident modules, and forbidden platform imports.

A ceiling is not a target to fill. A change that raises one must explain the user-visible benefit and keep intentional lazy boundaries. The scale guards apply the same rule to vault age: a hot read, background owner, or device-local table whose cost grows with the vault fails the gate, unless an entry accepts it with a reason.

## Memory metrics

Use the most meaningful implemented platform metric:

| Platform | Metric | Interpretation |
| --- | --- | --- |
| Linux | Proportional set size, with RSS fallback | Preferred estimate of total physical cost including a fair share of shared pages |
| Windows | Working set | Resident physical pages, with shared pages potentially counted per process |
| macOS | Physical footprint | Required future metric; do not record misleading substitutes as canonical rows |

Do not compare Linux PSS and Windows Working Set as if they were the same measure.

Memory has three process buckets:

- Backend: Rust, Tauri, SQLite, and native services.
- Frontend: WebView renderer, Svelte, DOM, CSS, and JavaScript heap.
- Network: the WebView network process, where the platform exposes it.

The frontend bucket includes the browser engine. At runtime it cannot be split cleanly into an engine baseline and Ganbaru code. On Linux, the live Diagnostics chart also includes direct child processes, so a provider executable that Chat starts appears as a separate column.

## Output rules

Use normalized tables with one value per column. Keep median and P95 for repeated latency. Use min, max, and end for sampled memory windows. Keep raw averages and internal counters as diagnostics, unless the benchmark question is about them.

The harness doc owns fixed scenario details. Historical rows hold only the identifiers and context that a reader needs to interpret the measurement.
