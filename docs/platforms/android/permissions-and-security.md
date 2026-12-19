# Android permissions and security

Android requests access in context, only after the user enables a feature that needs it. Denial, revocation, or missing system support leaves a truthful state and a direct recovery action. This document holds the permission plan, the boundaries of special access, the WebView and native component exposure, and how the app stores secrets.

## Permission plan

| Access | Purpose | Denied behavior |
| --- | --- | --- |
| Notification runtime permission | Calendar and Quick note reminders, Chat messages and Notes mentions, Pomodoro state, Music media, and selected-app explanations on Android 13 or newer | Feature remains usable without delivery; settings explain how to enable notifications later. |
| Exact alarm special access | Precise Calendar focus reminders, Quick note reminders, and documented deadline cases on Android 12 or newer | Use the documented inexact idle-aware fallback and explain that delivery can be late. |
| Foreground service declarations | Active Pomodoro, Media3 playback, and soundscape playback | Service-backed background behavior is unavailable when the corresponding feature cannot start truthfully. |
| Usage Access | Count explicitly selected packages and reconcile selected-app limits | No Android usage counting or limit enforcement; configuration remains readable. |
| Accessibility Service | Observe selected package transitions and perform Home for matching rules | No selected-app blocking; usage counting may remain if Usage Access is granted. |
| Document tree and file grants | Import, restore, selected Music tree, and managed files | Only the selected action fails; no broad storage fallback is requested. |
| Camera runtime permission | Scan a desktop pairing QR code or a server setup QR code while the user is on the add-device screen | Adding the phone remains available later from Data settings; no image or video is stored. |
| Microphone runtime permission (`RECORD_AUDIO`, with the normal `MODIFY_AUDIO_SETTINGS`) | Record a voice recording into a Quick note after the user starts one | Recording fails with an explanation; typed text, drawings, and images stay available, and nothing is captured. |
| Network state (`ACCESS_NETWORK_STATE`, normal permission) | Background sync network constraints and default network change triggers | Granted at install; there is no denial path. |
| Install unknown apps (`REQUEST_INSTALL_PACKAGES`), direct APK channel only | Install a verified newer release of Ganbaru itself after the user confirms Update | The update stops with an explanation; the APK download and release page stay available. |

## Special-access disclosure

Usage Access and Accessibility each have a localized disclosure that shows immediately before the app opens system settings. Each disclosure states what is observed, what is not observed, the action performed, and that the user can revoke access. The Focus onboarding asks for each access on its own screen, with a short reason and an animated guide of the system screens. The Usage Access and Accessibility screens are their disclosures. Settings pages use a confirmation dialog as the disclosure.

Returning from settings refreshes the actual platform state. Manufacturer autostart settings have no reliable enabled query. The app therefore records only that the user reviewed the page, and never shows a false granted state.

## Accessibility boundary

The anti-distraction service requests only the event stream it needs to identify package window changes. It does not retrieve view content, text, gestures, keystrokes, notifications, screen images, or arbitrary browsing data.

Enforcement uses the standard Home global action for a fresh, explicitly selected package. It does not use overlays, gesture injection, screen capture, or device-owner authority.

This capability requires store-policy review and the appropriate Play declaration before release.

## Package visibility

The app uses targeted launchable-activity queries for the on-demand selected-app picker. It does not request `QUERY_ALL_PACKAGES`.

The app rejects unknown packages, system UIDs, Ganbaru, Home, Settings, dialer, and protected apps.

## Storage authority

The app does not request `MANAGE_EXTERNAL_STORAGE` or legacy broad shared-storage access. Live vault data stays application-private. System pickers grant only user-selected inputs and destinations.

The app retains persisted document permissions only for sources that need ongoing access, such as the selected Music tree and chosen artwork. Native Music reads a direct document URI only when the URI is itself a persisted read grant or lies inside a persisted tree grant. A supplied locator therefore cannot reach other providers that the app can read implicitly, including its own.

## Other excluded permissions

Current features do not request contacts, location, screen capture, system overlay, device-owner status, or VPN consent.

- The app requests the camera permission only when the QR scanner shows. It processes preview frames in memory and stops the stream once it decodes a code or the scanner closes.
- The app requests the microphone permission only when the user starts a Quick note voice recording. It captures audio only while the recorder shows that it is recording, and keeps it only if the user saves the note.
- New authority enters the manifest only with a spec, a localized disclosure, denial behavior, tests, and policy review.

## WebView and bridge

The mobile capability grants only the commands that shared features and Android adapters need. It does not expose a generic filesystem, process, shell, network, or event capability. Document picker and download plugin commands are native-only: Rust derives the app-private paths they read or write, and the webview cannot call them.

The app validates untrusted file and native responses before they become typed frontend state. External URL opening is limited to supported safe schemes and explicit user action. The production content policy does not allow arbitrary remote script or image authority.

The app WebView denies every frame source in the production and development CSP. No remote or loopback page therefore loads inside the WebView that holds the Tauri bridge.

YouTube playback and link resolution run in separate native WebViews that the mobile media plugin owns:

- They have no JavaScript interface and no document-start scripts.
- They deny file, content, geolocation, pop-up, and permission access.
- They load only the Rust-built player page from an app-asset origin.
- They reach the app only through a web message listener restricted to that origin and the main frame.
- Rust validates every command before it reaches the page.

Android does not start the loopback Music server, and the inline YouTube embed of the playlist builder is not available on Android.

Release builds restrict the document-start scripts that Tauri generates to the `tauri.localhost` origins. A Gradle task applies the restriction and fails the build if the generated source changes shape. Debug builds keep every origin so the development server works; frame denial keeps those scripts out of embedded content there.

The app WebView grants a permission request only when it asks for camera capture alone or microphone capture alone. The request must come from the app origin, or the development server origin in debug builds. Device-link QR scanning and Quick note voice recordings need exactly this. The WebView denies every other resource and origin, and always denies geolocation. A Gradle task fails the build if the generated chrome client starts to handle callbacks that the permission wrapper does not forward.

## Native component exposure

Services, receivers, providers, and activities are non-exported unless an operating-system integration requires exposure. Internal broadcasts use an app-signature permission.

- The Music playback service stays exported for system media controllers. They reach the media session only when they are the app or a trusted controller.
- The app holds a binding to the running Music service, so another app cannot stop playback with `stopService`. The app releases the binding when task removal stops a paused service that the app started.
- The soundscape playback service is not exported. Its notification actions reach it through immutable pending intents.
- Notification taps reach the app through non-exported route activities. They record the tap target before they open the launcher. The exported launcher ignores routing extras, so other apps cannot steer navigation.
- The app validates document picker results before it reads them. It opens only `content` URIs that another app serves, never file paths or the app's own providers. The provider chooser for text imports stays available.

Background sync runs as WorkManager work and never as a foreground service.

- The app manifest removes the WorkManager foreground service, and a bundle contract fails if a merged manifest still declares it.
- WorkManager merges its own wake lock, boot completed, and foreground service permissions and its job components. The only exported ones are the job service, guarded by the system job binding permission, and the diagnostics receiver, guarded by the dump permission.
- The worker reaches Rust through one JNI entry. It takes the app config directory, at most 4 KiB, and optional discovery records, at most 16 KiB and 16 records with at most 8 addresses each.
- The JNI entry validates its inputs before use, reports panics as a failed pass, and keeps no JNI references after it returns.
- The commands of the plugin are native-only, and the mobile capability grants none of them.
- Taps on its message and mention notifications reach a non-exported activity through immutable PendingIntents, so another app cannot fake one.
- Background passes only dial.
- The app serves other members on the LAN only while it is in the foreground, on IPv4. The listener runs from when the frontend reports the app visible until it is hidden.
- That listener never answers authorization proposals, pairing, enrollment, or contact requests; see [Exchange](../../data/sync.md#exchange).

The commands of the APK updater plugin are also native-only. The webview reaches the updater only through the app update commands, which take just a version that must be newer than the installed one.

- Rust builds every download URL, accepts each redirect, and verifies the signed checksums.
- Kotlin performs single HTTPS requests without following redirects and writes only inside the app-private update folder.
- Kotlin installs through a `PackageInstaller` session. Its status broadcast goes to a non-exported runtime receiver and carries a random per-attempt token.
- The installer hashes the APK again while it writes it into the session. It refuses a package whose name, version, or signer differs from the installed app; see [Android validation and release](validation-and-release.md#distribution-and-updates).

## Secrets

Android does not run local provider processes. The app stores these secrets as files in application-private storage, outside the vault and the frontend configuration:

- The device pairing TLS key.
- The person key.
- The sync device key.
- The device root secret, which derives writer and admin keys.

The app seals each file with AES-256-GCM under a non-exportable Android Keystore key. The key is StrongBox-backed when StrongBox accepts it and backed by the regular Keystore otherwise.

- The Keystore keys require no user authentication, so a background pass can use them. They protect the files at rest against file-level copies, not against code that runs as the app.
- Android cloud backup and device transfer exclude every application data domain. A sealed file copied to another device cannot be opened there.
- Rust reaches the Keystore through a small Kotlin bridge in the background sync plugin.
- Losing a Keystore key that the enrollment depends on removes the device from sync. The app replaces the affected keys and never falls back to unsealed storage; see [sync](../../data/sync.md).
- The Keystore is the boundary for every Android credential, including future remote execution credentials; see [network and privacy](../../data/security/network-and-privacy.md).

A recovery kit code appears, or is typed for a backup restore, only while the window carries `FLAG_SECURE`. Screenshots, recents previews, and screen capture therefore do not record it. If Android refuses the flag, the code still shows, so the person is never locked out of the kit. Accessibility services can still read the window. The app offers no printing. The person saves the kit text file through the system document picker to a place they choose, and the file has the protection of that place.

## Failure behavior

Permission loss never widens access or falls back to a broader permission. Native projections expire or fail safe. Selected-app blocking stops when its authority or state is stale. Canonical data stays available to unaffected local features.
