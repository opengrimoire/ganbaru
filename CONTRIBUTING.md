# Contributing

Ganbaru uses pull requests for review, CI history, and release notes. Keep changes focused, and use the smallest branch that describes the work.

The code of conduct in `.github/CODE_OF_CONDUCT.md` governs participation in issues, pull requests, and other project spaces.

## Why restrictions exist

Branch and release restrictions are supply-chain controls, not a judgment about individual contributors. Signed desktop artifacts, updater metadata, release tags, workflow files, and CI state are privileged paths.

The May 2026 TanStack npm compromise showed how a CI trust-boundary issue can become a package release compromise. That issue included GitHub Actions cache poisoning through `pull_request_target`. For that reason, this repository keeps normal contribution review, integration, and release authority separate. See TanStack's postmortem: <https://tanstack.com/blog/npm-supply-chain-compromise-postmortem>.

## Rust toolchain

Install Rust through rustup. Repository commands use the exact compiler, Clippy, and rustfmt components in `rust-toolchain.toml`. CI and release jobs use that same file instead of the floating stable channel.

Rust 1.98 is the supported minimum compiler version, and 1.98.0 is pinned for reproducible validation. This is the tested project baseline. It does not claim that earlier compilers cannot compile individual crates.

All workspace packages inherit Rust edition 2024, the compiler requirement, authors, and license from `[workspace.package]`. Package versions stay local, because the app, internal libraries, and mobile plugins have different version histories.

Cargo resolver 3 prefers dependencies that are compatible with the declared compiler requirement. Keep `Cargo.lock` committed, and use locked builds in CI. The resolver does not replace dependency review or security audits.

Toolchain upgrades are deliberate maintenance changes. To upgrade:

1. Update the pin and the supported compiler requirement together.
2. Run `pnpm -w run validate:full`.
3. Verify Linux, Windows, and Android builds.
4. When you change editions, review platform-specific code as well as host compatibility diagnostics.

Rustfmt uses the 2024 style edition in `rustfmt.toml`, which matches the workspace language edition. Run `cargo fmt --all` to format the Rust workspace with the pinned toolchain.

## Branch flow

- `main` is the release source branch. It moves through release pull requests from `dev`, by merge queue.
- `dev` is the integration branch for accepted work between releases.
- Normal work happens on short-lived topic branches created from `dev`.
- Topic branches open pull requests into `dev`.
- Topic pull requests merge into `dev` with merge commits. So their signed commits, authorship, timestamps, and Git topology stay part of the repository history.
- Release preparation changes, such as version bumps, go through normal pull requests into `dev` before `dev` is promoted to `main`.
- Releases come from `app-v*` tags on the release commit, not from every merge to `main`.

Do not push directly to `main` or `dev`. Changes enter through pull requests. Neither protected branch has a bypass actor, so any emergency exception first requires a deliberate, reviewed ruleset change.

Only organization admins may merge release pull requests into `main`, create or update `app-v*` tags, approve the protected release environment, or publish GitHub Releases. Today that means the organization owner, unless release authority is explicitly delegated. [Repository policy](docs/operations/repository-policy.md) documents the exact intended GitHub rulesets.

## Pull requests

Use concise PR titles that read well in release notes. Conventional prefixes are preferred, for example:

- `feat(vault): add setup language selector`
- `fix(calendar): preserve imported attendee status`
- `docs(release): clarify branch flow`

Before you open a PR:

1. Make sure the branch is based on current `dev`.
2. Keep unrelated edits out of the branch.
3. Update the owning doc when the change alters intended behavior, a data or security invariant, a public contract, or an important decision. See the maintenance rules in [docs/README.md](docs/README.md).
4. Run the relevant local gate from `AGENTS.md`. For normal code and UI changes, use `pnpm -w run validate`.
5. Include a short PR summary, and note any checks that you did not run.

To keep a PR out of generated release notes, add the `skip-changelog` or `ignore-for-release` label.

## Release pull requests

- Release PRs come directly from `dev` into `main` and land through the `main` merge queue. So `dev` never needs to be updated with `main`.
- Do not enable auto-merge on a release PR. Add it to the `main` merge queue instead.
- Version bumps happen before that, through a normal pull request into `dev`.
- After the release commit lands, an organization admin tags it with `app-v*`. The tag builds a draft GitHub Release.
- Publishing that draft updates the apt, RPM, and AUR packages.
- Retarget to `dev`, or close, any pull request that targets `main` and does not come from `dev`.

The [release guide](docs/operations/release/README.md) owns the full procedure.
