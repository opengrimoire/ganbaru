# Supply-chain security

Ganbaru's build and release systems can access source code, user-facing binaries, package repositories, and signing material. Dependency and CI choices therefore receive the same scrutiny as runtime code.

## Dependency installation

The repository uses pnpm for web work. Dependency lifecycle scripts are disabled by default; a package that needs a build script must be reviewed and explicitly allowed (`allowBuilds` in `pnpm-workspace.yaml`) rather than weakening the global protection.

The workspace release-age gate (`minimumReleaseAge`) rejects very recent npm versions so compromised releases have time to be detected before entering the lockfile. Do not bypass it for convenience.

Python tooling accepts only binary distributions instead of running arbitrary source setup during install. Rust dependencies are checked with cargo-audit through the root audit commands, and reviewed advisory exceptions are documented in [Dependency audits](dependency-audits.md).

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

An official package is preferred when it has clear governance and equivalent capability. Popularity alone is not evidence of safety. Remove unused packages and features; do not keep broad optional dependencies for hypothetical future work.

A crate that parses peer-supplied bytes also needs its decoder reviewed for unbounded recursion, allocation, arithmetic overflow, and panics; when it is not safe on hostile input, peer bytes reach it only through a first-party bounding wrapper. Reviews of individual crates, such as `yrs` for collaborative text, are recorded in [Dependency audit posture](dependency-audits.md#collaborative-text-crdt).

## CI and release boundaries

Normal changes enter through pull requests. Protected branches, release tags, environments, and published releases are administrator-controlled because they affect signed installers and update feeds. The workflow is documented in [Contributing](../../../CONTRIBUTING.md), [Release](../../operations/release/README.md), and [Repository policy](../../operations/repository-policy.md).

Release jobs follow least privilege:

- Checkout credentials are not persisted, and jobs that push give the workflow token to each git command as a per-command header and to `gh` only in the step that uses it; no token is written into a remote URL or `.git/config`, which `check:workflows` enforces.
- Third-party actions use reviewed immutable commit pins, and `check:workflows` rejects any `uses:` that is not pinned to a full commit SHA.
- Pull request code never runs in a privileged `pull_request_target` context.
- Build, signing, release publication, package-repository publication, and AUR publication use separate jobs and credentials.
- Signing keys are present only in the protected signing job, which never installs workspace dependencies or runs repository build code. Unprivileged jobs build unsigned desktop and Android artifacts; the signing job checks each artifact against the SHA-256 digest its build job recorded, signs Android output with `apksigner` and `jarsigner`, and signs updater assets with the Tauri CLI version from `pnpm-lock.yaml`, downloaded directly and checked against the lockfile integrity. `pnpm -w run check:workflows` fails if a job holding signing or publishing secrets runs a package manager, Cargo, Gradle, or Vite, or uses an action outside a small allowlist.
- Artifacts are handed between jobs explicitly.
- Build tools fetched outside a package manager are pinned by checksum: workflows check the Android command line tools archive with `sha256sum -c` before unpacking it, and the Gradle wrapper verifies its distribution with `distributionSha256Sum`. `check:workflows` rejects a workflow download that is not immediately checksum-verified, and `check:android-project` pins the distribution checksum and the committed wrapper JAR. Gradle dependency verification metadata is not yet recorded; Gradle plugins and libraries rely on the pinned versions and HTTPS repositories.
- The signing job signs each RPM with the package repository key, then writes `SHA256SUMS` over every release asset and signs it with the same key. Package-repository and AUR publication run after the draft is published and download assets again, so they verify that signature with `gpgv` against the package repository public key committed in `apps/client/src-tauri/release-keys/` and require every downloaded file to match before using it. The package repository signs metadata only for pool files its previous signed pool manifest lists with the same digest.
- The relay container image is published by its own job after the release is published. It holds only the workflow token with `packages: write`, never enters the `release` environment, so no signing secret is reachable, uses no action besides checkout and setup-node, and builds nothing from source: it verifies the relay binaries against the signed `SHA256SUMS` and copies them into a `scratch` image, built per architecture with the default builder so no builder image or emulator is pulled. `check:workflows` enforces each of these rules for every job that can write packages.
- Untrusted builds cannot populate a trusted release cache.
- Mutable tags and unverified host keys are rejected.

Do not combine privileged publication with dependency installation or arbitrary build execution to shorten a workflow.

## Cache poisoning

CI caches are executable supply-chain inputs when they contain package output, build scripts, binaries, or generated code. A less-trusted workflow must not write a cache later restored by a privileged workflow.

Why: the 2026 TanStack npm compromise chained privileged workflow behavior, cache poisoning, runner token access, and malicious publication. The repository therefore treats workflow files, cache keys, release tags, environment approvals, artifact provenance, and signing material as one connected boundary. See the [TanStack postmortem](https://tanstack.com/blog/npm-supply-chain-compromise-postmortem).

## Code copied from external sources

Code from a web page, issue, answer, repository, generated response, or pasted terminal transcript is untrusted until reviewed. Before running or committing it:

1. Read it line by line.
2. Identify filesystem, network, environment, credential, and subprocess effects.
3. Check for hidden Unicode, encoded payloads, command substitutions, install hooks, and destructive paths.
4. Explain any material risk.
5. Obtain explicit permission before executing externally sourced code.

Attribution and license obligations still apply. Reimplement a small idea when copying would bring unclear licensing or a large unaudited block.

## Generated and downloaded artifacts

Generated schemas, platform projects, extension copies, package metadata, and release assets need a declared source and reproduction path. Do not hand-edit generated output unless the repository explicitly owns that file as an input.

Downloaded tools or binaries require checksum or signature verification from an authoritative source. Never commit credentials, signing material, or a local provider home into a generated artifact.

## Review triggers

Run the full dependency and code gate for dependency, lockfile, audit, release, or security-sensitive changes. Re-review this boundary when:

- A package adds a script or native component.
- Ownership or publisher identity changes.
- An advisory affects a reachable path.
- An ignored advisory's assumptions change.
- CI permission, cache, environment, or artifact flow changes.
- A new publication target or signing key is introduced.
