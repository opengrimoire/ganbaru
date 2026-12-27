# Dependency audit posture

This file records the reviewed Rust and npm advisory exceptions and the allowed warnings. Lockfiles and current command output are authoritative. An old date or an earlier clean result is not evidence for the current lockfile.

As of 2026-12-27, `pnpm -w run audit:deps` reports no known npm vulnerabilities beyond the two reviewed ignores below. `pnpm -w run audit:rust` exits successfully with the two reviewed ignores and the six allowed warnings below.

A successful Rust audit exit does not mean there are no warnings. The cargo-audit output policy allows warnings, so maintainers must review new unsound, unmaintained, and yanked findings separately.

## Commands and gates

- `pnpm -w run audit:deps` checks workspace npm dependencies.
- `pnpm -w run audit:rust` checks `Cargo.lock` using `.cargo/audit.toml`.
- `pnpm -w run audit` runs both.
- `pnpm -w run validate:full` runs the audits followed by the normal code gate.

Run `validate:full` for dependency, lockfile, release, audit, and other security-sensitive work. Never add or broaden an ignore only to make the command pass.

## Configured vulnerability ignores

`.cargo/audit.toml` ignores only the Rust advisories below. Add an ignore only after a path review recorded here. Remove it when its assumptions stop holding.

### RUSTSEC-2026-0459, SQLite uninitialized page-cache read

SQLite before 3.54.0 (CVE-2026-119375) can return uninitialized page-cache memory through ordinary queries. This happens when it opens a database beside a `-wal` file with a different page size. The fix needs `libsqlite3-sys` 0.39, and sqlx-sqlite 0.9.0, the latest release, requires `libsqlite3-sys` below 0.38.

Ganbaru opens a foreign `-wal` only when the user opens a vault folder that someone else prepared. The leaked bytes then land only in that vault's own query results. Bundles never carry a `-wal` file:

- Archives and backups are written with `VACUUM INTO`.
- Extraction admits only the vault marker, `ganbaru.sqlite`, `assets/`, and `projects/`.
- Replacing a vault removes the database sidecars of the target.

The relay never opens peer databases. Remove the ignore and upgrade when a sqlx release accepts `libsqlite3-sys` 0.39 or later.

### RUSTSEC-2026-0724, D-Bus connection cut by an unknown header field

zbus before 6.9.0 stops reading a connection after a message whose header has an unknown field. Any peer that can send a message to the program can cause this. The latest Tauri notification, opener, and single-instance plugins require zbus 5, which has no fixed release. The latest stable keyring 4 does too, and its zbus 6 store needs the keyring 5 prerelease.

Ganbaru uses zbus only on Linux and only on the session bus, where the peers are programs of the same user. It never uses zbus on the system bus, and its root helpers do not link it. The flaw exposes and changes no data. A cut connection can stop notification actions, keyring access, or the handover from a second launch until the app restarts. The keyring store reports the cut as an error, not as a missing entry, so Ganbaru does not replace a stored key.

Remove the ignore when the plugins and a stable keyring release move to zbus 6.9 or later.

## Configured npm ignores

`auditConfig.ignoreGhsas` in `pnpm-workspace.yaml` ignores these advisories after path review.

### GHSA-gcqx-w48m-w2h4, deepmerge prototype poisoning

deepmerge 4.3.1 lets a merged source object poison the prototype of the returned object. No fixed release exists. Only `@sveltejs/vite-plugin-svelte` reaches it, as a development dependency. The plugin uses it once at build time to merge options from the repository's own Svelte and Vite configuration. No user, vault, or network data reaches it, and the app does not ship it. Remove the ignore when a fixed deepmerge ships or the plugin drops it.

### GHSA-fc5q-39xc-vjpf, picomatch extglob ReDoS

picomatch 4.0.7 and earlier backtrack exponentially on single-branch repeated extglobs such as `+(*)`. A crafted glob pattern can therefore block the event loop. No fixed release exists. Only Vite, Vitest, Tailwind, and their file globbing and watching reach it, as a development dependency (`pnpm why picomatch --prod` finds no path). These tools match only the repository's own configuration globs at build and test time. No user, vault, or network data supplies a pattern, and the app does not ship it. Remove the ignore when a fixed picomatch ships.

## Allowed upstream warnings

### chrono

RUSTSEC-2026-0543 reports chrono as unmaintained and suggests jiff and time as successors. It is not a vulnerability. Most Ganbaru crates use chrono to parse and format timestamps. rmcp and schemars also depend on it, so a first-party replacement alone would not remove it. Revisit when those dependencies offer a chrono-free build or a chrono vulnerability is reported. Then migrate first-party code to jiff.

### GTK3 and GLib

- RUSTSEC-2024-0429: unsound iteration in glib 0.18.
- RUSTSEC-2024-0370: unmaintained proc-macro-error.

Both come through the Linux Tauri and Wry WebKit stack and native Linux integrations. Ganbaru does not use the affected glib `VariantStrIter` API. Remove them when the upstream stack can move to maintained bindings without a broader or less trustworthy runtime.

### D-Bus split crates

RUSTSEC-2026-0370, RUSTSEC-2026-0371, and RUSTSEC-2026-0372 report zvariant, zbus_names, and zvariant_derive as unmaintained because zbus 6 absorbed them. zbus 5 reaches them through these dependencies:

- notify-rust (Linux notifications).
- secret-service (the Linux keyring store).
- The Tauri opener and single-instance plugins.

notify-rust 4.19 already uses zbus 6, but moving it alone would ship both zbus stacks. Remove these warnings when the others move to zbus 6.

## Bundled SQLite

SQLite CVEs are not RustSec advisories, so neither audit reports them. Track the bundled version by hand. sqlx builds SQLite from the source vendored in `libsqlite3-sys`. Confirm the version from that crate's `sqlite3/sqlite3.h`, not from its release notes.

- Current: SQLite 3.51.3 through `libsqlite3-sys` 0.37.0 and sqlx 0.9.0. It fixes CVE-2025-7709 (FTS5 corrupt index, reachable from database content), CVE-2025-6965, CVE-2025-29087, and CVE-2025-3277. `ganbaru-db` tests assert this minimum.
- Open: SQLite 3.53.2 fixes CVE-2026-11822 and CVE-2026-11824. It needs `libsqlite3-sys` 0.38, which sqlx 0.9.0 does not allow. Both CVEs need arbitrary SQL with defensive mode off, so the defensive build below mitigates them. CVE-2026-119375 is the reviewed ignore above. Upgrade when a sqlx release accepts `libsqlite3-sys` 0.39.
- Build: `.cargo/config.toml` compiles SQLite with `SQLITE_DEFAULT_DEFENSIVE` and `SQLITE_TRUSTED_SCHEMA=0` through `LIBSQLITE3_FLAGS`. It also sets `SQLITE_DEFAULT_MEMSTATUS=0`, because allocation statistics take one process-wide mutex on every allocation and nothing reads them.
- Pools: `ganbaru-db` pools set `trusted_schema=OFF` and `cell_size_check=ON`. They validate untrusted schema catalogs as [Application boundaries](application-boundaries.md#vault-and-configuration) describes.

## Updater archive extraction

`tauri-plugin-updater` builds without its default `zip` feature. Released updater assets are a raw AppImage and Windows installers, so the plugin never extracts a zip or AppImage tarball. The feature would only add an archive extraction path. Re-enable it only if the release feed ships archived updater assets, and only with a zip release free of extraction advisories.

## Generated catalog sources

Codegen scripts that download upstream data name an exact version. They check the bytes against the SHA-256 recorded in `apps/client/scripts/codegen/pinned-sources.json`. The vscode-icons generator pins a Git commit instead. The scripts refuse a changed digest for a pinned URL. They record a new upstream version only when the maintainer passes `--pin-new-source`. Review the generated diff before commit.

## Review procedure

For a new finding:

1. Record the advisory, affected version, and finding class.
2. Use `cargo tree` with the exact package version to identify every reverse path.
3. Determine whether the vulnerable API is compiled, shipped, and reachable from untrusted input.
4. Prefer a compatible upstream update and run the full dependency gate.
5. If no safe update exists, document the unreachable or mitigated path and the condition that ends the exception.
6. Add a configured ignore only for a vulnerability advisory with a reviewed rationale. Never ignore broad warning categories.
7. Revisit every exception during dependency work and before releases.

Keep this page limited to active exceptions and material warnings. Remove an entry when the audit no longer reports it.
