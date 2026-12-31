# Supply-chain security

Ganbaru's build and release systems can access source code, user-facing binaries, package repositories, and signing material. Dependency and CI choices therefore get the same scrutiny as runtime code. This page covers dependency installation and selection, CI and release boundaries, copied code, and generated artifacts.

## Dependency installation

The repository uses pnpm for web work. Dependency lifecycle scripts are off by default. Review a package that needs a build script and allow it explicitly with `allowBuilds` in `pnpm-workspace.yaml`. Do not weaken the global protection.

The workspace release-age gate (`minimumReleaseAge`) rejects very recent npm versions. This gives time to detect a compromised release before it enters the lockfile. Do not bypass it for convenience.

Python tooling accepts only binary distributions, so an install never runs arbitrary source setup. The root audit commands check Rust dependencies with cargo-audit. [Dependency audits](dependency-audits.md) records the reviewed advisory exceptions.

Blocked scripts, binary-only failures, audit findings, yanked releases, and unusual maintainer changes are security signals. Do not disable protections without explicit maintainer approval after explaining the risk.

## Selecting dependencies

Prefer standard-library or platform APIs when they are sufficient. Add a dependency only when its benefit exceeds the maintenance and compromise surface.

Review:

- Project ownership and governance.
- Maintainer and publisher history, including recent account changes.
- Release cadence, downloads, and evidence of real use.
- Unresolved security advisories.
- Transitive dependency breadth.
- Install scripts and native code.
- Runtime permissions and network behavior.
- License compatibility.
- Whether a small local implementation is safer.

Every shipped package must have a license that is compatible with AGPL-3.0. `pnpm -w run check` fails when a package has no compatible license, or when `third-party-notices/` does not match the shipped packages. To update the Rust and npm notices, run `pnpm --dir apps/client run generate:third-party-notices`. Edit `third-party-notices/other.txt` by hand for Android libraries and other software that these registries do not hold. Add each name with its license to the list at the top, and to the heading of each text that applies to it.

Prefer an official package when it has clear governance and equal capability. Popularity alone is not evidence of safety. Remove unused packages and features. Do not keep broad optional dependencies for possible future work.

A crate that parses peer-supplied bytes also needs a review of its decoder for unbounded recursion, allocation, arithmetic overflow, and panics. When the decoder is not safe on hostile input, peer bytes reach it only through a first-party bounding wrapper. [Dependency audit posture](dependency-audits.md) records reviews of individual crates.

## CI and release boundaries

Normal changes enter through pull requests. Administrators control protected branches, release tags, environments, and published releases, because they affect signed installers and update feeds. [Contributing](../../../CONTRIBUTING.md), [Release](../../operations/release/README.md), and [Repository policy](../../operations/repository-policy.md) describe the workflow.

Release jobs follow least privilege. `pnpm -w run check:workflows` (`check:workflows` below) enforces many of these rules.

- Checkout credentials are not persisted. A job that pushes gives the workflow token to each git command as a per-command header. It gives the token to `gh` only in the step that uses it.
- No token is written into a remote URL or `.git/config`. `check:workflows` enforces this.
- Third-party actions use reviewed immutable commit pins. `check:workflows` rejects any `uses:` that is not pinned to a full commit SHA.
- Pull request code never runs in a privileged `pull_request_target` context.
- Build, signing, release publication, package-repository publication, and AUR publication use separate jobs and credentials.
- Artifacts move between jobs explicitly.
- Untrusted builds cannot populate a trusted release cache.
- Mutable tags and unverified host keys are rejected.

### Signing job

- Signing keys are present only in the protected signing job. This job never installs workspace dependencies or runs repository build code.
- Unprivileged jobs build unsigned desktop and Android artifacts. The signing job checks each artifact against the SHA-256 digest that its build job recorded.
- The signing job signs Android output with `apksigner` and `jarsigner`.
- It signs updater assets with the Tauri CLI version from `pnpm-lock.yaml`. It downloads that CLI directly and checks it against the lockfile integrity.
- `check:workflows` fails if a job that holds signing or publishing secrets runs a package manager, Cargo, Gradle, or Vite. It also fails if such a job uses an action outside a small allowlist.
- The signing job signs each RPM with the package repository key. It then writes `SHA256SUMS` over every release asset and signs it with the same key.

### Publication jobs

- Package-repository and AUR publication run after the draft is published and download the assets again.
- These jobs verify the `SHA256SUMS` signature with `gpgv` against the package repository public key committed in `apps/client/src-tauri/release-keys/`. Every downloaded file must match before use.
- The package repository signs metadata only for pool files that its previous signed pool manifest lists with the same digest.
- A separate job publishes the relay container image after the release is published. It holds only the workflow token with `packages: write`.
- The relay image job never enters the `release` environment, so no signing secret is reachable. It uses no action besides checkout and setup-node.
- The relay image job builds nothing from source. It verifies the relay binaries against the signed `SHA256SUMS` and copies them into a `scratch` image.
- The default builder builds the relay image per architecture, so the job pulls no builder image or emulator.
- `check:workflows` enforces each relay image rule for every job that can write packages.

### Build tool downloads

- Build tools fetched outside a package manager are pinned by checksum.
- Workflows check the Android command line tools archive with `sha256sum -c` before unpacking it.
- The Gradle wrapper verifies its distribution with `distributionSha256Sum`.
- `check:workflows` rejects a workflow download that is not checksum-verified immediately.
- `check:android-project` pins the distribution checksum and the committed wrapper JAR.
- Gradle dependency verification metadata is not recorded yet. Gradle plugins and libraries rely on the pinned versions and HTTPS repositories.

Do not combine privileged publication with dependency installation or arbitrary build execution to shorten a workflow.

## Cache poisoning

CI caches are executable supply-chain inputs when they hold package output, build scripts, binaries, or generated code. A less-trusted workflow must not write a cache that a privileged workflow restores later.

Why: the 2026 TanStack npm compromise chained privileged workflow behavior, cache poisoning, runner token access, and malicious publication. The repository therefore treats these as one connected boundary: workflow files, cache keys, release tags, environment approvals, artifact provenance, and signing material. See the [TanStack postmortem](https://tanstack.com/blog/npm-supply-chain-compromise-postmortem).

## Code copied from external sources

Code from a web page, issue, answer, repository, generated response, or pasted terminal transcript is untrusted until reviewed. Before you run or commit it:

1. Read it line by line.
2. Identify filesystem, network, environment, credential, and subprocess effects.
3. Check for hidden Unicode, encoded payloads, command substitutions, install hooks, and destructive paths.
4. Explain any material risk.
5. Obtain explicit permission before executing externally sourced code.

Attribution and license obligations still apply. Reimplement a small idea when copying would bring unclear licensing or a large unaudited block.

## Vendored source and models

`third-party/` holds copies of reviewed source that a registry does not offer in the needed version. `third-party/README.md` records the origin, commit, reason, changes, and update steps of each copy. Its license is in the shipped notices like that of any other crate. cargo-audit sees no advisory for a copied crate, so check its upstream repository for security fixes before a release.

The speech models are not in Git. The Tauri command wrapper downloads the ones that ship with the app before a build, at one fixed revision, and `apps/client/scripts/speech-models/` pins the digest of each archive and of each model. A build stops when a digest differs. The app downloads the models of other languages itself, and `crates/ganbaru-dictation/src/language.rs` pins their digests.

## Generated and downloaded artifacts

Generated schemas, platform projects, extension copies, package metadata, and release assets need a declared source and reproduction path. Do not hand-edit generated output unless the repository explicitly owns that file as an input.

Verify downloaded tools or binaries with a checksum or signature from an authoritative source. Never commit credentials, signing material, or a local provider home into a generated artifact.

## Review triggers

Run the full dependency and code gate for dependency, lockfile, audit, release, or security-sensitive changes. Re-review this boundary when:

- A package adds a script or native component.
- Ownership or publisher identity changes.
- An advisory affects a reachable path.
- An ignored advisory's assumptions change.
- CI permission, cache, environment, or artifact flow changes.
- A new publication target or signing key is introduced.
