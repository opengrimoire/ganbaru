# Release distribution

GitHub Releases is the artifact source. Desktop self-updates, Linux repositories, AUR, and direct Android installation are different delivery channels. Do not describe them as interchangeable.

## Desktop updater

Release builds generate an ignored `src-tauri/tauri.release.conf.json`. It embeds the public updater key and points at the `latest.json` asset of the repository's latest release.

The desktop build produces installers with the public updater configuration. A protected job signs the updater artifacts and writes `latest.json` with tag-specific asset URLs. Android does not use this feed.

Automatic checks run at most once per day by default. The user can turn them off in Settings > About > Build. A check on request also resets that day. Checks never download or install without an explicit user action.

Rust owns the update check, download, and install. Webviews have no updater plugin access. They can only ask Rust to check, or to install the update that Rust already offered. Before it installs, Rust requires the trusted comment of the verified signature to name an asset file with the offered version (`_<version>_`). So a validly signed older asset cannot pass as a newer version in `latest.json`.

The update path depends on the installation type:

- AppImage and Windows installations can use Tauri's signed update path.
- Package-manager installations show the correct update command instead of trying to install an AppImage.
- Installed apt, dnf, and zypper packages can also update from the app. After an explicit action, the operating system asks for the administrator password. The root `ganbaru-package-update` helper then upgrades only the `ganbaru` package from the configured repositories. Package signature checks stay with the package manager. See [Application security boundaries](../../data/security/application-boundaries.md#privileged-linux-helpers).
- After a package update, the app restarts to run the new version. The app reports a dismissed password prompt separately from a package manager failure.
- Ganbaru copies yay or paru commands, but never runs them.

## Linux package repositories

Published releases update:

- APT: `https://opengrimoire.github.io/ganbaru/packages/apt`
- RPM: `https://opengrimoire.github.io/ganbaru/packages/rpm`

The packages also configure their own repository:

- The published `.deb` can install a Deb822 source file and the repository key.
- The published `.rpm` can install dnf or zypper repository configuration and its verification key. It sets `gpgcheck=1`, so dnf and zypper require the package signature as well as the metadata signature.
- A first install enables the repository.
- Upgrades and reinstalls refresh the key and rewrite an existing repository file. They keep `Enabled: no` or `enabled=0`, and never recreate a file that the user removed.
- Package scripts remove the configuration only on a full removal or purge.

The package-repository job runs only after the GitHub Release is published:

1. Download the released packages with `SHA256SUMS` and `SHA256SUMS.asc`.
2. Stop unless the signature is valid for the package repository key and every downloaded file matches.
3. Rebuild the pool, regenerate the metadata, and sign the apt and RPM metadata.
4. Update the `gh-pages` branch.

The job rebuilds the pool only from two sources: the new release, and the files with the same digest in the signed `packages/pool-SHA256SUMS` from the previous publication. So the job removes, and does not sign, a file placed on `gh-pages` outside this job. When neither the pool manifest nor its signature exists, the job publishes only the new release. When only one exists or the signature is invalid, the job stops for a maintainer to inspect the branch.

The signing job signs each `.rpm` with the package repository key before it writes `SHA256SUMS`. It fails unless `rpmkeys` accepts the signature with a keyring that holds only the committed package repository public key. RPMs published before package signing stay unsigned in the pool, so dnf and zypper refuse to downgrade to them.

### Metadata expiry

The signed apt `Release` carries `Valid-Until` 90 days after signing, so clients stop accepting a replayed old `Release`.

- Each release signs the `Release` again.
- On the first day of each month, the `package repo refresh` workflow signs it again from the verified pool. It runs in the `release` environment, so a maintainer approves each run. After two missed months, clients still have a valid `Release`.
- The refresh stops instead of pruning when the pool holds a file that the signed manifest does not list.

RPM metadata has no signed expiry. On dnf and zypper, the in-app update notice is the signal that the repository has stopped advancing.

## AUR

`ganbaru-bin` repackages the released `.deb` and removes the Debian-specific repository files. A dedicated job after publication verifies the `.deb` against the signed `SHA256SUMS` before it updates the AUR package.

The app can suggest `yay -Syu ganbaru-bin` or `paru -Syu ganbaru-bin`, based on the detected helper. It does not run the command.

## Android

The release workflow builds a signed universal APK for direct installation and a signed AAB for future store submission. A direct APK update requires the same package identifier and signing certificate.

The direct APK updates itself in the app from the release's universal APK. It installs that APK only after it verifies the signed `SHA256SUMS` against the committed package repository key. The asset names `SHA256SUMS`, `SHA256SUMS.asc`, and `Ganbaru_<version>_android_universal.apk` are part of that contract.

A future store channel follows that store's signing and update policy. Store builds turn off the `direct-apk-updates` Cargo feature, which removes the in-app updater and its install permission. Google Play forbids self-updates. See [Android validation and release](../../platforms/android/validation-and-release.md#distribution-and-updates).

Android release acceptance must verify the signature, application identity, coexistence with the `.dev` build, offline startup, data behavior, and the supported ABI set.

## Self-hosted server

Each release attaches static musl builds of the self-hosted `ganbaru-server` binary for Linux on x86_64 and aarch64 (`ganbaru-server_<version>_linux_<arch>`). Native runners build each architecture, and the signed `SHA256SUMS` covers the binaries.

After the release is published, a separate job verifies those binaries against the signature. It then publishes a multi-architecture image to `ghcr.io/<owner>/ganbaru-server:<version>` from `crates/ganbaru-server/Containerfile`. This `scratch` image runs the binary as user 65532, with one `/data` volume, port 43823, and no default mode.

A stable release also moves the `latest` tag, which automatic container updates follow. Pre-releases do not move it. The job summary records the index digest for operators who pin by digest. The server never updates itself.

## Recovery boundaries

- Losing the Tauri private key breaks trust for the desktop updater until users install through a separately trusted path.
- Losing the Android app-signing key prevents updates to direct installations with that identity.
- Losing the package-repository key requires users to trust a replacement key.
- Losing the AUR key affects publication access but does not alter installed package identity.
- Never move a published release tag. Correct a bad release with a new version and a documented recovery path.

[Release process](README.md) owns the release procedure and inspection checklist. [Signing](signing.md) owns credential setup.
