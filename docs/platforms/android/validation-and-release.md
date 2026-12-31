# Android validation and release

Android is release-ready only when a signed, minified release artifact passes the build, device, lifecycle, permission, policy, upgrade, and data-recovery gates below. Source implementation or a debug install alone is not release readiness.

## Build baseline

- Tauri `~2.12.5`.
- Minimum API level 29 (Android 10), compile and target API level 36.
- Gradle wrapper 8.14.3 and NDK 30.0.15729638.
- ARM64, ARMv7, x86, and x86_64 release libraries. ARMv7 devices need NEON.

Manifests and build files are authoritative. Update this summary when the baseline changes, and keep no version history.

## Artifacts and signing

Pull request CI builds a bounded ARM64 debug APK for feedback. It also compiles the speech recognizer for the other ABIs, because that code differs for each processor. The release workflow builds the signed universal APK and AAB for all supported ABIs. [Release signing](../../operations/release/signing.md) documents signing credentials, keystore handling, and identity continuity. Debug keys never sign production artifacts, and debug builds use the separate `.dev` application identifier.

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

Reference-device checks cover the Android 10 shell, lifecycle, layout, navigation, and core feature flows. These remain before delivery:

- Predictive Back.
- Broader OEM background management.
- Complete special-access revocation.
- All supported ABIs.
- Physical cross-process Pomodoro and distraction blocker acceptance.
- Multi-device sync, including WorkManager background sync passes on a physical device.
- Signed minified artifacts and the full release matrix.

[Android testing](../../testing/android.md) holds the detailed scenario matrix.

## Distribution and updates

The distribution source owns installation and updates. Android does not package the desktop self-updater.

Direct GitHub installations check the latest published release through the GitHub API when the app starts, and then once a day while it is used. When a newer release exists, a release build of the direct APK offers Update in a prompt above the bottom bar, in Notifications, in Settings > About, and in one silent system notification. A tap on the notification opens the app and asks to install. A newer version replaces the notification of an older one, and each version posts it once. After the user confirms that the app closes for a moment, the app does these steps:

1. Ask for the install-unknown-apps access when it is missing.
2. Download the exact versioned universal APK into the app-private cache.
3. Verify it.
4. Install it through a `PackageInstaller` session.

Some phones, such as those with MIUI, refuse install sessions from an app that is not a store. When the phone refuses the session before it asks the user, the app opens the same verified file in the install screen of Android. A provider that is not exported shares only the update folder, with one read grant. Other failures stay failures, because they would repeat in that screen.

Debug builds and builds without the direct APK channel show the APK download link instead. The release page stays available as the fallback.

The in-app update installs only an APK that passes every check, in this order:

1. The `SHA256SUMS` file of the release carries a valid signature by the package repository key committed in `apps/client/src-tauri/release-keys/`.
2. The SHA-256 of the APK matches its signed entry.
3. The archive has the package name of this app, the expected version name, and a higher version code.
4. The installed app certificate signs it, or a rotation that its signing lineage proves.

Android then applies its own package and signature checks. Downloads use HTTPS only and are size-bounded. They start at the `github.com` download URL of the release and follow redirects only to the GitHub release asset hosts. The app deletes the files when the attempt ends and again on the next launch.

Only the direct APK channel updates itself. The `direct-apk-updates` Cargo feature of the `ganbaru` package is on by default. It adds the updater plugin and with it the `REQUEST_INSTALL_PACKAGES` permission. A store build must disable default features, which leaves out both, because store policy forbids an app to update itself outside the store. The release AAB currently uses the same features as the APK, so a store submission needs that separate build.

Release promotion follows the [release process](../../operations/release/README.md).
