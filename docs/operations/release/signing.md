# Release signing

Release credentials belong in the protected `release` GitHub environment. Never expose them to pull request builds, ordinary test jobs, development APKs, logs, artifacts, or source control.

## Environment secrets

| Secret | Purpose |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Tauri desktop updater signatures |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Optional updater key password |
| `ANDROID_KEYSTORE_BASE64` | Complete Android release keystore encoded as canonical base64 |
| `ANDROID_KEYSTORE_PASSWORD` | Android keystore password |
| `ANDROID_KEY_ALIAS` | Release key alias |
| `ANDROID_KEY_PASSWORD` | Release key password |
| `GANBARU_PACKAGE_REPO_GPG_PRIVATE_KEY` | ASCII-armored key that signs RPM packages, apt and RPM metadata, the package pool manifest, and release `SHA256SUMS` |
| `GANBARU_PACKAGE_REPO_GPG_PASSPHRASE` | Package repository key passphrase |
| `AUR_SSH_PRIVATE_KEY` | Dedicated AUR publishing key |

## Public keys

The public keys `tauri-updater.pub` and `ganbaru-package-repo.asc` are committed in `apps/client/src-tauri/release-keys/`. So a change to the key that installed apps and package managers trust is a reviewed source change. Release scripts read only those files.

The optional repository variables `TAURI_UPDATER_PUBLIC_KEY` and `GANBARU_PACKAGE_REPO_PUBLIC_KEY` are copies. When a variable is set, a release fails unless it matches the committed key.

To rotate a key:

1. Change the committed file through a pull request.
2. Update or clear the matching variable.

## Tauri updater key

1. On a trusted maintainer machine, generate the updater key pair:

   ```sh
   pnpm -C apps/client tauri signer generate -w ~/.tauri/ganbaru.key
   ```

2. Back up the private key and password in a durable protected store.

If the key is lost, existing users cannot accept later updates through the current updater identity. Rotating the key requires an explicit user migration path.

This key signs updater artifacts. It is not Windows Authenticode signing, so Windows reputation warnings are a separate concern.

## Android signing identity

The package identifier and signing certificate together form the permanent direct-install identity. A later APK updates an existing installation only when both match.

Create the production keystore once:

1. On a trusted machine, generate the keystore. The command is interactive on purpose, so secrets do not enter shell history:

   ```sh
   mkdir -p ~/.config/ganbaru
   keytool -genkeypair -v -keystore ~/.config/ganbaru/android-release.jks -storetype PKCS12 -keyalg RSA -keysize 4096 -validity 10000 -alias ganbaru
   ```

2. Before you distribute the first production APK, back up the keystore and passwords in two access-controlled locations. If a self-managed signing key is lost, direct installations cannot get normal updates.

For a local signed build:

1. Create the ignored `apps/client/src-tauri/gen/android/keystore.properties`:

   ```properties
   storeFile=/absolute/path/to/android-release.jks
   storePassword=replace-with-keystore-password
   keyAlias=ganbaru
   keyPassword=replace-with-key-password
   ```

2. Run the build:

   ```sh
   pnpm --dir apps/client tauri android build --ci
   ```

Debug builds stay independent and use the `.dev` application identifier.

For GitHub Actions, encode the keystore without line wrapping:

```sh
base64 -w 0 ~/.config/ganbaru/android-release.jks
```

### Signing in CI

CI never builds with the keystore present.

- An unprivileged job builds minified unsigned universal artifacts with `GANBARU_ANDROID_UNSIGNED_RELEASE=true`. This setting lets Gradle produce a release build without `keystore.properties`.
- The protected job installs only Java and the Android build tools. It decodes the keystore into a temporary runner directory.
- It aligns and signs the APK with `apksigner`, signs the AAB with `jarsigner`, and verifies both. Then it removes the temporary directory.
- Passwords reach the tools only through environment variables.

Android release certificates are normally self-signed. So strict AAB verification uses the same protected keystore as its explicit trust anchor, and requires the configured signing alias. It does not rely on the public Java certificate-authority store.

If Google Play is introduced, decide the Play App Signing and upload-key strategy before the first store release. When direct and store installations must share an update identity, keep certificate compatibility.

## Package repository key

The apt and RPM repositories require a stable OpenPGP key. Store the armored private key and passphrase in the release environment. Commit the armored public key as `apps/client/src-tauri/release-keys/ganbaru-package-repo.asc`, as [Public keys](#public-keys) describes. The `GANBARU_PACKAGE_REPO_PUBLIC_KEY` variable is an optional copy.

If this key is lost or rotated, package-manager users must trust the replacement before they can verify later repository metadata.

A rotation also requires you to remove `packages/pool-SHA256SUMS` and its signature from `gh-pages`. The reason: the next publication refuses a pool manifest that the new key did not sign. That publication then carries forward only the new release.

## AUR key

Use a dedicated SSH key with access only to `ssh://aur@aur.archlinux.org/ganbaru-bin.git`. Do not reuse a personal general-purpose SSH key. Rotate it immediately if it is exposed.
