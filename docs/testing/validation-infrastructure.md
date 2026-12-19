# Validation infrastructure

This document explains the resource, ordering, caching, and production-build rules behind the commands in [Testing](README.md).

## Rust baseline

The workspace uses Rust edition 2024 and Cargo resolver 3.

- `Cargo.toml` declares Rust 1.98 as the supported minimum.
- `rust-toolchain.toml` pins compiler 1.98.0 with Clippy and rustfmt for local, pull request, and release validation.
- Packages inherit shared metadata from the workspace, but each package keeps its own version.
- `rustfmt.toml` selects the 2024 formatting style. Format the whole workspace with `cargo fmt --all`.

Run commands through rustup without a conflicting toolchain override. A Linux gate does not replace the independent Windows composition check or the Android APK build. CI does not validate macOS and iOS, which are future platforms.

Toolchain or edition changes require `validate:full` and the platform checks. Review compatibility diagnostics for temporary lifetimes, lock and resource cleanup, and native unsafe boundaries. Do not fix them mechanically only to suppress warnings.

The shared Clippy policy allows `collapsible_if`, so choose nested guards or let-chains by clarity. Other compiler and Clippy warnings stay errors in the normal gate.

## Root execution order

The complete normal gate runs in this order. The validation profile below sets the concurrency.

1. Rust formatting and Clippy.
2. Rust workspace tests: one `cargo test --workspace --no-run` build, then the test binaries in parallel lanes, longest first. A failing binary stops new binaries from starting.
3. Provider protocol snapshot checks, Svelte Check with a 3,072 MiB Node old-space limit, then TypeScript checking.
4. Sequential Vitest shards, excluding benchmark-harness tests.
5. Tailwind diagnostics through Turbo.
6. Desktop and Android production builds and bundle contracts through Turbo.

Rust runs first because compiler and linker peaks are less predictable. Rust and frontend tools do not overlap. Sequential Vitest shards release transformed module graphs between groups.

The Sync engine suite is the largest test binary: 1 to 3 GB, and about half of all Rust test time. The `ganbaru-sync` crate stays unoptimized in tests, because optimizing it makes the cold test build slower and its memory peak higher.

### Validation profiles

`GANBARU_VALIDATE_PROFILE` selects the concurrency of Clippy, Rust tests, and Vitest. `apps/client/scripts/validation/run-profiled.mjs` owns the exact values and rejects unknown names. Lanes never exceed logical cores divided by test threads.

| Profile | Cargo build jobs | Rust test threads | Rust test lanes | Vitest |
| --- | --- | --- | --- | --- |
| `standard` (default) | 4 | 4 | 2 | Two sequential two-worker shards |
| `low-memory` | 1 | 4 | 2 | Two sequential two-worker shards |

The low-memory profile limits only Cargo jobs, because the compiler sets the peak:

- Its peak is one compiler process: about 5 GB for the Tauri app test target.
- Two lanes of four-thread tests need under 2.5 GB, and the Vitest shards about 1.5 GB.
- Fewer lanes, threads, or workers would cost time without lowering the peak.
- A cold low-memory `validate:full` on the measured machine takes 54 minutes.

The standard profile is the default and is what CI runs, so local and CI results match. It needs about 7 GB of free memory and a few GB of swap during a cold test build. A cold standard `validate:full` on a 7.6 GiB, eight-core machine took 33 minutes. Its peak is the test build that compiles the Tauri app, Notes, Sync, and Calendar test targets together.

Set `low-memory` permanently in the shell environment of a machine that cannot spare that memory while other applications run. The machine owner chooses the profile. The scripts do not detect it, because free memory changes during a run.

Hosted Linux CI runs the same complete gate as two parallel jobs, `validate:rust` and `validate:frontend`, on separate 16 GiB runners with the standard profile. Each job reports the runner memory peak.

The Rust job restores registry, Git, and dependency build artifacts from a cache keyed by the toolchain and `Cargo.lock`. Only trusted pushes to `dev` save the cache. A push without an exact match builds cold, so stale artifacts never accumulate.

Benchmark fixture and harness contracts stay outside `validate` on purpose. Run `pnpm -w run test:benchmark-contracts` when you change the harness. Performance measurement stays manual release-build work.

## Resource policy

### Svelte Check heap

The 3,072 MiB Svelte Check heap leaves headroom over the measured live heap of about 1,916 MiB. A limit within a few hundred MiB of the live heap fails intermittently. The heap grows with the codebase. Treat exhaustion as a controlled failure, and investigate graph growth and checker topology before you raise the limit again.

### Cargo memory

Cargo development builds keep only line tables as debug information. The test profile inherits that setting, so tests and development builds share dependency artifacts. The Notes HTML sanitizer dependencies build with full optimization, because unoptimized parsing makes import tests several times slower.

One-job builds prevent competing compiler peaks, but they cannot bound a single crate. A cold rebuild of the Tauri app test target peaks at about 5.5 GB in one compiler process, and the peak tracks crate size. Changing codegen units does not lower it, and three build jobs instead of four did not help.

The Chat adapters are half of the Tauri app crate. Put new Tauri-free logic in workspace crates so the peak does not keep growing.

Restore full native debug information only for a concrete debugging session:

```sh
CARGO_PROFILE_DEV_DEBUG=full CARGO_BUILD_JOBS=1 pnpm --dir apps/client tauri dev
```

### Development wrapper

The repository Tauri wrapper sets one Cargo build job for development commands when the caller does not supply one. On Wayland it removes an inherited exact `GDK_BACKEND=x11` override unless `GANBARU_DEV_PRESERVE_GDK_BACKEND=1` is set. Android commands select JDK 21; `GANBARU_ANDROID_JAVA_HOME` is the explicit override.

### Swap, kills, and disk

Persistent swap is a system safety margin, not a replacement for bounded jobs. Do not clear Cargo or Turbo caches as a routine memory fix.

On Linux desktops, `systemd-oomd` can kill the whole terminal that started the gate. Run a broad gate in its own scope to limit such a kill to the gate, for example `systemd-run --user --scope pnpm -w run validate`.

Cargo never removes stale artifacts, so `target/` grows by tens of gigabytes per month of active work. Run `pnpm -w run clean:rust` when it grows large, with no dev run or gate active. The next build is a cold rebuild.

## Cache behavior

Cargo reuses compatible compilation artifacts, but tests still run. Turbo hashes declared inputs, configuration, environment inputs, and command arguments. Each Vitest shard has a distinct cache key. Bundle contracts cache their declared build output.

A fast cached result does not show that a cold build has the same resource profile. When you change validation topology, measure at least one affected cache-miss run and one warm repeat. Confirm both coverage and invalidation.

## Production bundle contracts

Unit tests cannot prove the final production import graph. The bundle contract runs real Vite builds and inspects the emitted module metadata. Checks use emitted source modules and dependency package paths, so renaming or regrouping chunks cannot bypass a boundary.

Desktop contracts inspect the transitive static imports of three roots: the entry, vault setup, and the setup-time onboarding prewarm. These closures must not contain:

- The full App surfaces.
- Terminal packages.
- Markdown rendering and sanitization.
- Editor packages.
- The review runtime and its helper dependencies.

Chat may load Markdown for messages, but terminal and review dependencies stay behind their existing dynamic imports. Common App surfaces stay resident after vault activation.

Desktop and Android builds use different platform entries. The Android build writes to the isolated `.bundle-contracts/android/` directory. Contracts verify required roots and platform adapters, enforce source-module ceilings, and reject desktop-only authority from the mobile artifact.

The Android artifact includes mobile anti-distraction, notification, document, and media adapters on purpose. It rejects:

- Desktop anti-distraction process control.
- The desktop App shell, PTYs, and tray and title bar code.
- Git and provider execution.
- Rodio and desktop media controls.
- Benchmark surfaces and desktop working-folder tools.
- Heavy editor graphs that are not part of the mobile route.

Both contracts reject emitted chunks that statically import each other in a cycle, because a chunk cycle can fail only in release builds. The usual cause is a module imported both statically and dynamically. Route the dependency through a registration module instead.

These files are authoritative for the ceilings, byte budgets, and the required or forbidden module sets:

- `apps/client/scripts/bundle-contracts/baselines/first-use.json`
- `apps/client/scripts/bundle-contracts/baselines/android.json`

Both checks fail when a baseline names an application source path that does not exist, so a renamed module cannot silently disable a rule.

Both baselines also carry `byteBudgets`: raw and gzip byte ceilings for two static closures per platform.

- Desktop: the entry, and `App`.
- Android: the entry, and the startup union of the entry, `MobileApp`, and `CalendarView`.

A budget is the measurement plus 0.5 percent and only moves down. Bundle growth therefore fails the contract even when the module count holds.

Ceilings equal the measured import graph without extra headroom, so an unexpected eager import fails the contract. Raising a ceiling requires a concrete user-visible reason. Record the reason in the change, not in this document. Uncommon panels and heavy layouts, such as Notes database layouts, stay behind lazy boundaries so initial routes stay small.

## Android project and pull request build

The generated-project contract verifies pinned Gradle, Android Gradle Plugin, Kotlin, SDK, NDK, Java, application identifiers, manifests, backup exclusions, provider paths, and Rust task behavior.

The independent pull request job builds one ARM64 debug APK with Rust warnings denied. It targets only the reference-device ABI to bound pull request cost. The protected release workflow builds every supported ABI into signed universal APK and AAB artifacts.

Run the direct Android package contract with:

```sh
pnpm --dir apps/client run check:android-bundle
```

The root bundle contract builds desktop first, then Android through Turbo.

## Provider protocol snapshots

Routine checks validate the committed Codex app-server schema and OpenCode OpenAPI contract without globally installed tools.

To compare an installed Codex app-server schema with the committed snapshot, run:

```sh
pnpm --dir apps/client run check:codex-protocol-installed
```

The scripts under `apps/client/scripts/provider-protocols/` check by default and regenerate only with `--write`. The OpenCode script also needs `--source <path-or-url>`. Use `generate:codex-protocol` or `generate:opencode-protocol` only after a reviewed protocol change.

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
