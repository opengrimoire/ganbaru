# Release process

An `app-v*` tag starts each Ganbaru release build, and the workflow stages the result as a draft GitHub Release. Publishing the draft makes the release public. Publication then updates the Linux package repositories and the AUR package.

## Workflow overview

The release workflow builds Linux x64 packages, Windows x64 installers, a signed Android universal APK, and a signed Android AAB. It signs the desktop updater assets and produces checksums and `latest.json`. All signing and publishing jobs stay behind the protected `release` environment.

Builds run in unprivileged jobs without secrets. The signing job only verifies, signs, and uploads the built artifacts. See [Signing](signing.md) and [Supply chain](../../data/security/supply-chain.md). This split takes effect with the next `app-v*` tag and has not yet run end to end.

## Authority and safety

- Normal work enters `dev` through topic-branch pull requests.
- A pull request from `dev` to `main` promotes a release.
- The `main` merge queue validates the merge result without merging `main` back into `dev`.
- A merge to `main` does not publish anything.
- Only an authorized organization administrator creates an `app-v*` tag, approves the `release` environment, and publishes the draft GitHub Release.
- Release jobs use fixed runner images, SHA-pinned actions, read-only default permissions, and no dependency caches.
- Signing, repository publication, and AUR credentials are scoped to the jobs that need them.

[Repository policy](../repository-policy.md) defines the intended enforcement. Before a public release, check the current GitHub settings against that document.

## Release targets

| Target | Artifact or channel |
| --- | --- |
| Linux x64 | `.deb`, `.rpm`, and `.AppImage` |
| Windows x64 | Tauri `.msi` and setup executable |
| Android 10 or newer | Signed universal APK and AAB with ARM64, ARMv7, x86, and x86_64 libraries |
| Self-hosted sync server | Static Linux binaries for x86_64 and aarch64, and a container image ([Distribution](distribution.md#self-hosted-server)) |
| macOS and iOS | Not part of the current release workflow |

Linux builds use Ubuntu 22.04 to keep broader glibc compatibility. Windows builds use the pinned Windows runner. Android release artifacts are separate from the desktop updater feed.

## Required repository setup

Before releasing:

1. Create the protected GitHub environment named `release`.
2. Configure its required reviewer and restrict it to `main` and `app-v*` deployment refs.
3. Add the signing secrets listed in [Signing](signing.md).
4. Commit the updater and package-repository public keys in `apps/client/src-tauri/release-keys/`, or confirm that they are current. The matching repository variables are optional copies ([Signing](signing.md#public-keys)).
5. Enable GitHub Pages from the `gh-pages` branch root.
6. Verify branch, tag, Actions, workflow, and environment protection against [Repository policy](../repository-policy.md).

## Version preparation

1. Open a normal pull request into `dev` that updates the version in `apps/client/package.json`, `apps/client/src-tauri/Cargo.toml`, and `apps/client/src-tauri/tauri.conf.json`.
2. Check whether release notes, migrations, generated artifacts, signing expectations, or platform compatibility statements also changed.

## Publishing checklist

1. Run `pnpm -w run validate:full` on the release candidate.
2. Open a release pull request from `dev` into `main`.
3. Review it and add it to the `main` merge queue after pull request checks pass.
4. Wait for the merge queue to validate and merge the release result.
5. Create `app-v<version>` at the release commit and push the tag.
6. Approve the protected `release` environment.
7. Wait for the release workflow to create and populate the draft GitHub Release.
8. Download and smoke-test the desktop installers and signed Android APK.
9. On Android, verify that production and `.dev` identities coexist and that the installed production build restarts offline.
10. Inspect generated release notes, `SHA256SUMS` and `SHA256SUMS.asc`, signatures, and `latest.json`. Do not edit or replace assets on the draft after the signing job. Publication jobs reject any asset that no longer matches the signed `SHA256SUMS`.
11. Publish the draft GitHub Release.
12. Verify the package-repository and AUR publication jobs.
13. Verify the GitHub Pages apt and RPM metadata and the released AUR version.
14. Verify that the `publish relay image` job passed. Then pull `ghcr.io/opengrimoire/ganbaru-server:latest` without a login. If the pull is refused, set the package to public in its settings on GitHub. This is necessary only once, and GitHub does not let you make it private again.

Do not publish when required checks, signatures, expected artifacts, environment protection, or update metadata are missing.

## Release trigger

A pushed, protected `app-v*` tag is the only build trigger. The release build has no manual dispatch entry, because the tag binds the workflow run directly to the reviewed release commit.

- Recovery must keep that tag and commit identity. Do not create a draft from an untagged branch run.
- Do not move or reuse a tag after a workflow failure before publication.
- Correct the release source through the normal pull request path, then use the next application version and tag.

## Release notes

The workflow prepends `.github/release-notes-template.md`. It then appends GitHub-generated notes, with categories from `.github/release.yml`.

Pull request titles become release entries, so keep them concise. Labels control categories. Use `skip-changelog` or `ignore-for-release` only to omit a pull request.

## After publication

Publishing starts the package repository, AUR, and server image jobs. The signed draft artifacts exist before publication, but the apt, RPM, and AUR channels must not update from an unpublished draft.

On the first day of each month, the `package repo refresh` workflow asks for `release` environment approval. Approve it, so the apt `Release` signature stays within its `Valid-Until` window. After 90 days without a release or an approved refresh, apt reports the repository as expired.

[Distribution](distribution.md) owns the channel details and recovery boundaries.
