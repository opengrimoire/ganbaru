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

Usage Access and Accessibility each have a localized disclosure that shows immediately before the app opens system settings. Each disclosure states what is observed, what is not observed, the action performed, and that the user can revoke access. Onboarding asks for each access on its own screen, which is its disclosure. Distractions settings show the same disclosure beside the button that opens the system settings, only while the permission is missing.

Returning from settings refreshes the actual platform state. Manufacturer autostart settings have no reliable enabled query, so the app records only that the user reviewed the page and never shows a false granted state.

## Accessibility boundary

The anti-distraction service requests only the event stream it needs to identify package window changes. It does not retrieve view content, text, gestures, keystrokes, notifications, screen images, or browsing data.

Enforcement uses the standard Home global action for a fresh, explicitly selected package. It does not use overlays, gesture injection, screen capture, or device-owner authority.

This capability requires store-policy review and the appropriate Play declaration before release.

## Package visibility

The app uses targeted launchable-activity queries for the selected-app picker and for the app list it shares with the other devices of the vault. It does not request `QUERY_ALL_PACKAGES`. The list holds app names and packages only, and [replication](../../data/sync/replication.md#distraction-rules-usage-and-block-events) owns who receives it.

The app rejects unknown packages, system UIDs, Ganbaru, Home, Settings, dialer, and protected apps.

## Storage authority

The app does not request `MANAGE_EXTERNAL_STORAGE` or legacy broad shared-storage access. Live vault data stays application-private. System pickers grant only user-selected inputs and destinations.

The app keeps persisted document permissions only for sources that need ongoing access, such as the selected Music tree and chosen artwork. Native Music reads a document URI only inside a persisted grant, so a supplied locator cannot reach other providers, including the app's own.

## Other excluded permissions

Current features do not request contacts, location, screen capture, system overlay, device-owner status, or VPN consent.

- The app requests the camera permission only when the QR scanner shows. It processes preview frames in memory and stops the stream once it decodes a code or the scanner closes.
- The app requests the microphone permission only when the user starts a Quick note voice recording. It captures audio only while the recorder shows that it is recording, and keeps it only if the user saves the note.
- New authority enters the manifest only with a spec, a localized disclosure, denial behavior, tests, and policy review.

## WebView and bridge

The mobile capability grants only the commands that shared features and Android adapters need. It does not expose a generic filesystem, process, shell, network, or event capability. Document picker, download, background sync, and APK updater plugin commands are native-only, and the webview cannot call them.

The app validates untrusted file and native responses before they become typed frontend state. External URL opening is limited to safe schemes and explicit user action. The production content policy does not allow remote script or image authority.

The app WebView denies every frame source, so no remote or loopback page loads inside the WebView that holds the Tauri bridge.

YouTube playback and link resolution run in separate native WebViews that the mobile media plugin owns:

- They have no JavaScript interface and no injected scripts.
- They deny file, content, geolocation, pop-up, and permission access.
- They load only the Rust-built player page from an app-asset origin, and reach the app only through a message listener restricted to that origin and the main frame. Rust validates every command before it reaches the page.

Android does not start the loopback Music server, and has no inline YouTube embed in the playlist builder.

Release builds restrict the bridge scripts that Tauri injects to the `tauri.localhost` origins, and the build fails if the generated source changes shape. Debug builds keep every origin for the development server, and frame denial keeps those scripts out of embedded content.

The app WebView grants a permission request only for camera capture alone or microphone capture alone, from the app origin or, in debug builds, the development server origin. QR scanning and voice recordings need exactly this. It denies every other resource and origin, and always denies geolocation.

## Native component exposure

Services, receivers, providers, and activities are non-exported unless an operating-system integration requires exposure. Internal broadcasts use an app-signature permission.

- The Music playback service stays exported for system media controllers. Android lets every app send media button commands such as play and pause. Only the app and trusted controllers get the full media session. The app holds a binding to the running service, so another app cannot stop playback with `stopService`.
- Notification actions and taps reach the app through immutable pending intents and non-exported components. The exported launcher ignores routing extras, so other apps cannot steer navigation.
- The app opens only `content` URIs that another app serves from a document picker result, never file paths or the app's own providers.

Background sync runs as WorkManager work and never as a foreground service.

- A bundle contract fails if a merged manifest declares the WorkManager foreground service.
- WorkManager merges its own wake lock, boot completed, and foreground service permissions. Its only exported components are the job service, guarded by the system job binding permission, and the diagnostics receiver, guarded by the dump permission.
- The worker reaches Rust through one bounded JNI entry; [unsafe Rust](../../data/security/unsafe-rust.md#android-background-sync-entry) owns its contract.
- Background passes only dial. The app serves other members on the LAN only while it is in the foreground, on IPv4, and never answers proposals, pairing, enrollment, or contact requests; see [Exchange](../../data/sync/exchange.md).

The webview reaches the APK updater only through the app update commands, which take just a version newer than the installed one.

- Rust builds every download URL, accepts each redirect, and verifies the signed checksums.
- Kotlin makes single HTTPS requests without following redirects and writes only inside the app-private update folder.
- The install status goes to a non-exported receiver with a random token per attempt.
- The installer hashes the APK again and refuses a package whose name, version, or signer differs from the installed app; see [Android validation and release](validation-and-release.md#distribution-and-updates).

## Secrets

The device pairing TLS key, the person key, the sync device key, and the device root secret live as files in application-private storage, outside the vault and the frontend configuration. The app seals each file with AES-256-GCM under a non-exportable Android Keystore key, StrongBox-backed when available.

- The Keystore keys require no user authentication, so a background pass can use them. They protect the files against file-level copies, not against code that runs as the app.
- Android cloud backup and device transfer exclude all app data. A sealed file copied to another device cannot be opened there.
- Losing a Keystore key that the enrollment depends on removes the device from sync. The app replaces the affected keys and never falls back to unsealed storage.
- The Keystore is the boundary for every Android credential; see [network and privacy](../../data/security/network-and-privacy.md).

A recovery kit code shows, or is typed for a restore, only while the window carries `FLAG_SECURE`, so screenshots, recents previews, and screen capture do not record it. If Android refuses the flag, the code still shows, so the person is never locked out. Accessibility services can still read the window. The app offers no printing. The person saves the kit text file through the system document picker, and the file has the protection of that place.

## Failure behavior

Permission loss never widens access or falls back to a broader permission. Native projections expire or fail safe. Selected-app blocking stops when its authority or state is stale. Canonical data stays available to unaffected local features.
