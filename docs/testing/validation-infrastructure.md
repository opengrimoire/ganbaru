# Validation infrastructure

This document explains the resource, ordering, caching, and production-build rules behind the commands in [Testing](README.md).

## Rust baseline

The workspace uses Rust edition 2024 and Cargo resolver 3.

- `Cargo.toml` declares Rust 1.98 as the supported minimum.
- `rust-toolchain.toml` pins compiler 1.98.0 with Clippy and rustfmt for local, pull request, and release validation.
- Packages inherit shared metadata from the workspace, but each package keeps its own version.
- `rustfmt.toml` selects the 2024 formatting style, so CLI and editor output match. Format the whole workspace with `cargo fmt --all`.

Run commands through rustup without a conflicting toolchain override. CI installs the selected toolchain with `rustup show`, then adds the targets that each job needs. A Linux gate does not replace the independent Windows composition check or the Android APK build. These jobs do not validate macOS and iOS, which are future platforms.

Toolchain or edition changes require `validate:full` and the platform checks. Review compatibility diagnostics for temporary lifetimes, lock and resource cleanup, and native unsafe boundaries. Do not fix them mechanically only to suppress warnings.

The shared Clippy policy allows `collapsible_if`. Nested guards and edition-2024 let-chains are both valid; choose the form that makes control flow and resource scope clearest. Other compiler and Clippy warnings stay errors in the normal gate.

## Root execution order

The complete normal gate runs in this order. The validation profile below sets the concurrency.

1. Rust formatting and Clippy.
2. Rust workspace tests: one `cargo test --workspace --no-run` build, then the test binaries in parallel lanes. Lanes start the longest binaries first, by the durations in `target/debug/rust-test-durations.json` (executable size on a fresh target). A failing binary stops new binaries from starting, as in `cargo test`.
3. Provider protocol snapshot checks, Svelte Check with a 3,072 MiB Node old-space limit, then TypeScript checking.
4. Sequential Vitest shards, excluding benchmark-harness tests.
5. Tailwind diagnostics through Turbo.
6. Desktop and Android production builds and bundle contracts through Turbo.

Rust runs first because compiler and linker peaks are less predictable. Rust and frontend tools do not overlap. Sequential Vitest shards release transformed module graphs between groups.

Running test binaries use far less memory than compiling them. The Sync engine suite is the largest: 1 to 3 GB, and about half of all Rust test time. Its SQLite and cryptography dependencies already run optimized, and optimizing its other dependencies changes nothing. The `ganbaru-sync` crate itself stays unoptimized. Optimizing it cuts the suite from 440 to 315 seconds, but the cold test build then takes 150 instead of 80 seconds and peaks at 3.4 instead of 2.7 GB.

### Validation profiles

`GANBARU_VALIDATE_PROFILE` selects the concurrency of Clippy, Rust tests, and Vitest. `apps/client/scripts/validation/run-profiled.mjs` owns the exact values and rejects unknown names. Lanes never exceed logical cores divided by test threads, so a four-core runner runs one binary at a time.

| Profile | Cargo build jobs | Rust test threads | Rust test lanes | Vitest |
| --- | --- | --- | --- | --- |
| `standard` (default) | 4 | 4 | 2 | Two sequential two-worker shards |
| `low-memory` | 1 | 4 | 2 | Two sequential two-worker shards |

The low-memory profile limits only Cargo jobs, because the compiler sets the peak:

- Its peak is one compiler process: about 5 GB for the Tauri app test target, which left 2.1 GB available on the measured machine.
- Two lanes of four-thread tests need under 2.5 GB, and the Vitest shards about 1.5 GB.
- Fewer lanes, threads, or workers would cost time without lowering the peak.
- A cold low-memory `validate:full` on that machine takes 54 minutes and keeps about 2 GB available.

The standard profile is the default and is what CI runs, so local and CI results match. Most contributor machines have the memory free. A cold standard `validate:full` on a 7.6 GiB, eight-core machine running nothing else took 33 minutes in each of two runs. Its peak is the test build that compiles the Tauri app, Notes, Sync, and Calendar test targets together. That peak left 0.3 to 1.1 GB available for under a minute and pushed 1.6 to 3.1 GB to swap, without the out-of-memory killer in three runs.

Set `low-memory` permanently in the shell environment of a machine that cannot spare that memory while a browser or other applications run. It trades wall time for one compiler process at a time. The machine owner chooses the profile; the scripts do not detect it, because free memory changes during a run.

Hosted Linux CI runs the same complete gate as two parallel jobs, `validate:rust` and `validate:frontend`, on separate 16 GiB runners with the standard profile. Each job reports the runner memory peak. CI does not replace regression tests or bundle contracts with static checks.

The Rust job restores registry, Git, and dependency build artifacts from a cache keyed by the toolchain and `Cargo.lock`. Only trusted pushes to `dev` save the cache, after they remove workspace crate artifacts. A push without an exact match builds cold, so stale artifacts never accumulate.

Benchmark fixture and harness contracts stay outside `validate` on purpose. Run `pnpm -w run test:benchmark-contracts` when you change the harness. Performance measurement stays manual release-build work.

## Resource policy

### Svelte Check heap

The 3,072 MiB Svelte Check heap leaves headroom over the measured live heap of about 1,916 MiB after a full collection. The whole-process resident peak is about 2.5 GiB under this limit. A limit within a few hundred MiB of the live heap fails intermittently, because survival then depends on collection timing. The checked program holds only app source, tests, and the libraries they import, so the heap grows with the codebase. Treat exhaustion as a controlled failure. Investigate graph growth and checker topology before you raise the limit again.

### Cargo memory

Cargo development builds keep only line tables as debug information. The test profile inherits that setting, so tests and development builds reuse the same dependency artifacts. The Notes HTML sanitizer dependencies build with full optimization in both, because unoptimized parsing makes import tests several times slower.

One-job builds prevent competing compiler or linker peaks, but they cannot bound a single crate:

- A cold rebuild of the Tauri app test target peaks at about 5.5 GB in one compiler process. An incremental rebuild peaks at about 3 GB.
- The library without its tests already reaches 5 GB. Memory grows evenly through type checking, borrow checking, metadata, and code generation over about 190,000 lines. The peak tracks crate size, and changing codegen units does not lower it.
- Incremental compilation stays on. Turning it off saves disk but makes the cold build slower with the same peak.
- The cold test build overlaps that process with the Notes, Sync, and Calendar test targets.

Two alternatives do not help. A separate Cargo invocation that builds the other test targets first would exclude the Tauri app crate, which changes the features of tauri, Chat, and Sync replica, so their trees would build twice. Three build jobs instead of four gave 0.9 GB available and 1.6 GB of swap, inside the range of four-job runs, and cost 15% more time.

The Chat adapters are half of the Tauri app crate. Moving Tauri-free Chat logic into workspace crates is the lever for this peak. Put new Tauri-free logic in workspace crates so the peak does not keep growing.

Restore full native debug information only for a concrete debugging session:

```sh
CARGO_PROFILE_DEV_DEBUG=full CARGO_BUILD_JOBS=1 pnpm --dir apps/client tauri dev
```

### Development wrapper

The repository Tauri wrapper sets one Cargo build job for development commands when the caller does not supply one. On Wayland it removes an inherited exact `GDK_BACKEND=x11` override unless `GANBARU_DEV_PRESERVE_GDK_BACKEND=1` is set. Android commands select JDK 21; `GANBARU_ANDROID_JAVA_HOME` is the explicit override. The Android Gradle daemon stops after ten idle minutes, so its heap does not stay resident during later gates.

### Swap, kills, and disk

Persistent swap is a system safety margin, not a replacement for bounded jobs. Do not clear Cargo or Turbo caches as a routine memory fix.

On Linux desktops, `systemd-oomd` kills by memory pressure and kills a whole cgroup, usually the terminal that started the gate. Run a broad gate in its own scope to limit such a kill to the gate, for example `systemd-run --user --scope pnpm -w run validate`.

Cargo never removes stale artifacts. Version bumps, lockfile and toolchain updates, per-package feature sets, and each Android ABI leave separate copies. `target/` grows by tens of gigabytes per month of active work. Run `pnpm -w run clean:rust` when it grows large, with no dev run or gate active. The next build is a cold rebuild.

## Cache behavior

Cargo reuses compatible compilation artifacts, but tests still run. Turbo hashes declared inputs, configuration, environment inputs, and command arguments. Each Vitest shard has a distinct cache key. Bundle contracts cache their declared build output.

A warm run may restore frontend tasks, while a cold or changed run does much more work. A fast cached result does not show that a cold build has the same resource profile.

When you change validation topology, measure at least one affected cache-miss run and one warm repeat. Confirm both coverage and invalidation.

## Production bundle contracts

Unit tests cannot prove the final production import graph. The bundle contract runs real Vite builds and inspects the emitted module metadata. Checks identify emitted source modules and dependency package paths, so renaming or regrouping chunks cannot bypass a boundary.

Desktop contracts inspect the transitive static imports of three roots: the entry, vault setup, and the setup-time onboarding prewarm. These closures must not contain:

- The full App surfaces.
- Terminal packages.
- Markdown rendering and sanitization.
- Editor packages.
- The review runtime and its helper dependencies.

Chat may load Markdown for messages, but terminal and review dependencies stay behind their existing dynamic imports. Common App surfaces stay resident after vault activation.

Desktop and Android builds use different platform entries. The Android wrapper sets the platform before the Vite configuration loads and writes to the isolated `.bundle-contracts/android/` directory. Contracts verify required roots and platform adapters, follow static imports transitively, enforce source-module ceilings, and reject desktop-only authority from the mobile artifact.

The Android artifact includes mobile anti-distraction, notification, document, and media adapters on purpose. It rejects:

- Desktop anti-distraction process control.
- The desktop App shell, PTYs, and tray and title bar code.
- Git and provider execution.
- Rodio and desktop media controls.
- Benchmark surfaces and desktop working-folder tools.
- Heavy editor graphs that are not part of the mobile route.

Both contracts reject emitted chunks that statically import each other in a cycle. Production chunks initialize their modules lazily, so a chunk cycle can call an initializer before assignment and fail only in release builds. The usual cause is a module imported both statically and dynamically. Route the dependency through a registration module instead.

These files are authoritative for the ceilings and the required or forbidden module sets:

- `apps/client/scripts/bundle-contracts/baselines/first-use.json`
- `apps/client/scripts/bundle-contracts/baselines/android.json`

Both checks fail before they inspect the build when a baseline names an application source path that does not exist. A renamed or deleted module therefore cannot silently disable a rule. The checks do not look for dependency package entries on disk, because forbidden packages may be absent on purpose.

Both baselines also carry `byteBudgets`: raw and gzip byte ceilings for two static closures per platform.

- Desktop: the entry, and `App`.
- Android: the entry, and the startup union of the entry, `MobileApp`, and `CalendarView`.

The bytes are the emitted JavaScript chunks of each closure, with gzip measured per chunk at the zlib default level. A budget is the measurement plus 0.5 percent and only moves down. Bundle growth therefore fails the contract even when the module count holds.

Ceilings equal the measured import graph without extra headroom, so an unexpected eager import fails the contract. Raising a ceiling requires a concrete user-visible reason. Record the reason in the change, not as a chronology in this document. Uncommon panels and heavy layouts stay behind lazy boundaries so initial routes stay small. Examples are Notes database layouts, link editing, and deletion confirmation.

## Android project and pull request build

The generated-project contract verifies pinned Gradle, Android Gradle Plugin, Kotlin, SDK, NDK, Java, application identifiers, manifests, backup exclusions, provider paths, and Rust task behavior.

The independent pull request job builds one ARM64 debug APK on the pinned Ubuntu and Android toolchain, with Rust warnings denied. It targets only the reference-device ABI to bound pull request cost. The protected release workflow builds every supported ABI into signed universal APK and AAB artifacts.

Run the direct Android package contract with:

```sh
pnpm --dir apps/client run check:android-bundle
```

The root bundle contract builds desktop first, then Android through Turbo.

## Provider protocol snapshots

Routine checks validate the committed Codex app-server schema and OpenCode OpenAPI contract without globally installed tools. A recorded CLI version is provenance for a snapshot, not an installation requirement.

To compare an installed Codex app-server schema with the committed snapshot, run:

```sh
pnpm --dir apps/client run check:codex-protocol-installed
```

The scripts under `apps/client/scripts/provider-protocols/` check by default and regenerate only with `--write`. The OpenCode script also needs `--source <path-or-url>` to compare or regenerate. Use `generate:codex-protocol` or `generate:opencode-protocol` only after a reviewed protocol change.

## Changing validation topology

Before you change concurrency, sharding, ordering, heap limits, cache inputs, profiles, or target selection:

1. Record the current command topology and task counts.
2. Run the proposed command with representative changed inputs.
3. Confirm that no test files, Cargo targets, bundle roots, or platform checks disappear.
4. Compare wall time, peak memory, and swap use.
5. Repeat with warm caches.
6. Preserve portable standard-toolchain behavior.
7. Update root scripts, task configuration, `AGENTS.md`, and documentation together.

Prefer orchestration and bounded execution changes before you remove coverage.

## Troubleshooting

Reproduce the first failed broad stage with the narrowest relevant command. Do not start another broad command while the original gate is active.

- If a focused Vitest command collects the full suite, stop it and correct its path or argument placement.
- If a Turbo result appears stale, inspect the declared inputs and the task hash before you disable caching.
- If Cargo work becomes unexpectedly large, confirm the intended package and library or binary target. Keep frontend tools stopped during diagnosis.
