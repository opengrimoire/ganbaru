# Android validation and release

Android is release-ready only when a signed, minified release artifact passes the build, device, lifecycle, permission, policy, upgrade, and data-recovery gates below. Source implementation or a debug install alone is not release readiness.

## Build baseline

- Tauri `~2.12.5`.
- Minimum API level 29 (Android 10), compile and target API level 36.
- Gradle wrapper 8.14.3 and NDK 30.0.15729638.
- ARM64, ARMv7, x86, and x86_64 release libraries.

Manifests and build files are authoritative. Update this summary when the baseline changes instead of keeping version history.

## Artifacts and signing

Pull request CI builds a bounded ARM64 debug APK for feedback. The release workflow builds the signed universal APK and AAB for all supported ABIs. Signing credentials, keystore handling, and identity continuity are documented in [release signing](../../operations/release/signing.md); debug keys never sign production artifacts, and debug builds use the separate `.dev` application identifier.

Generated Android project changes are reviewed as source. Regeneration is deliberate and followed by a diff, so permission, provider, service, signing, backup-rule, and manifest changes cannot disappear unnoticed.

Packaged native libraries must load on devices with 16 KiB pages. A successful Rust target compile is not sufficient evidence.

## Release gates

The release candidate must pass:

- Clean install and supported upgrade paths.
- First use, app-private vault creation, folder import, backup, restore, and reinstall recovery.
- Offline launch and behavior for the promised local feature set.
- Process death, Activity recreation, reboot, package replacement, clock, and timezone recovery.
- Notification, alarm, foreground-service, Music, and anti-distraction special-access grant, denial, revocation, and recovery.
- Compact, wide, phone portrait lock, tablet landscape, keyboard, cutout, gesture navigation, and system Back behavior.
- Minified WebView bridge and capability operation.
- No desktop-only providers, binaries, capabilities, or assets in the artifact.
- Store-policy review for Accessibility and other declared special access.
- Privacy, backup, data-safety, license, and distribution disclosures that match actual behavior.

## Current validation state

Reference-device checks cover the Android 10 shell, lifecycle, layout, navigation, and core feature flows. Still required before delivery: predictive Back, broader OEM background management, complete special-access revocation, all supported ABIs, physical cross-process Pomodoro and distraction blocker acceptance, multi-device sync, signed minified artifacts, and the full release matrix. The detailed scenario matrix lives in [Android testing](../../testing/android.md).

## Distribution and updates

The distribution source owns installation and updates; Android does not package the desktop self-updater. Direct GitHub installations check the latest published release through the GitHub API, when the app starts and then once a day while it is used. When a newer release exists, a release build of the direct APK offers Update: after the user confirms that the app closes for a moment, it downloads the exact versioned universal APK into app-private cache, verifies it, and installs it through a `PackageInstaller` session, asking for the install-unknown-apps access first when it is missing. Debug builds and builds without the direct APK channel show the APK download link instead, and the release page stays available as the fallback.

The in-app update installs only an APK that passes every check, in order: the release's `SHA256SUMS` carries a valid signature by the package repository key committed in `apps/client/src-tauri/release-keys/`, the APK's SHA-256 matches its signed entry, the archive has this app's package name, the expected version name, and a higher version code, and it is signed by the installed app's certificate (or a rotation its signing lineage proves). Android then applies its own package and signature checks. Downloads use HTTPS only, start at the release's `github.com` download URL, follow redirects only to GitHub's release asset hosts, and are size-bounded; the files are deleted when the attempt ends and on the next launch.

Only the direct APK channel updates itself. The `direct-apk-updates` Cargo feature of the `ganbaru` package, on by default, adds the updater plugin and with it the `REQUEST_INSTALL_PACKAGES` permission. A store build must disable default features, which leaves out both, because store policy forbids an app from updating itself outside the store; the release AAB is built with the same features as the APK today, so a store submission needs that separate build.

Release promotion follows the [release process](../../operations/release/README.md).
