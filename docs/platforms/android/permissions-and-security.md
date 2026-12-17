# Android permissions and security

Android requests access in context, only after the user enables a feature that needs it. Denial, revocation, or unavailable system support leaves a truthful state and direct recovery action.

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

Usage Access and Accessibility have separate localized disclosures immediately before opening system settings. Each states what is observed, what is not observed, the action performed, and that access can be revoked. The Focus onboarding asks for each access on its own screen, with a short reason and an animated guide of the system screens it opens; the screens for Usage Access and Accessibility are their disclosures. Settings pages keep a confirmation dialog as the disclosure.

Returning from settings refreshes actual platform state. Manufacturer autostart settings have no reliable enabled query, so the app records only that the user reviewed the page and never displays a false granted state.

## Accessibility boundary

The anti-distraction service requests only the event stream needed to identify package window changes. It does not retrieve view content, text, gestures, keystrokes, notifications, screen images, or arbitrary browsing data.

Enforcement uses the standard Home global action for a fresh explicitly selected package. It does not use overlays, gesture injection, screen capture, or device-owner authority.

This capability requires store-policy review and the appropriate Play declaration before release.

## Package visibility

The app uses targeted launchable-activity queries needed for the on-demand selected-app picker. It does not request `QUERY_ALL_PACKAGES`.

Unknown packages, system UIDs, Ganbaru, Home, Settings, dialer, and protected apps are rejected.

## Storage authority

The app does not request `MANAGE_EXTERNAL_STORAGE` or legacy broad shared-storage access. Live vault data stays application-private. System pickers grant only user-selected inputs and destinations.

Persisted document permissions are retained only for sources that require ongoing access, such as the selected Music tree and chosen artwork. Native Music reads a direct document URI only when it is itself a persisted read grant or lies inside a persisted tree grant, so a supplied locator cannot reach other providers the app can read implicitly, including its own.

## Other excluded permissions

Current features do not request contacts, location, screen capture, system overlay, device-owner status, or VPN consent. The camera permission is requested only when the QR scanner is shown; preview frames are processed in memory and the stream stops once a code is decoded or the scanner closes. The microphone permission is requested only when the user starts a Quick note voice recording; audio is captured only while the recorder shows that it is recording, and is kept only if the user saves the note. New authority enters the manifest only with a spec, localized disclosure, denial behavior, tests, and policy review.

## WebView and bridge

The mobile capability grants only commands required by shared features and Android adapters. It does not expose a generic filesystem, process, shell, network, or event capability. Document picker and download plugin commands are native-only: Rust derives the app-private paths they read or write, and the webview cannot call them.

Untrusted file and native responses are validated before becoming typed frontend state. External URL opening is limited to supported safe schemes and explicit user action. Production content policy does not allow arbitrary remote script or image authority.

The app WebView denies every frame source in production and development CSP, so no remote or loopback page loads inside the WebView that holds the Tauri bridge. YouTube playback and link resolution run in separate native WebViews owned by the mobile media plugin. Those views have no JavaScript interface or document-start scripts, deny file, content, geolocation, pop-up, and permission access, and load only the Rust-built player page from an app-asset origin. They reach the app only through a web message listener restricted to that origin and the main frame, and Rust validates every command before it reaches the page. Android does not start the loopback Music server, and the playlist builder's inline YouTube embed is not available on Android.

Release builds restrict Tauri's generated document-start scripts to the `tauri.localhost` origins through a Gradle task that fails the build if the generated source changes shape. Debug builds keep every origin so the development server works; frame denial keeps those scripts out of embedded content there. The app WebView grants a permission request only when it asks for camera capture alone or microphone capture alone from the app origin (or the development server origin in debug builds), which is what device-link QR scanning and Quick note voice recordings need; every other resource and origin is denied, and geolocation is always denied. A Gradle task fails the build if the generated chrome client starts handling callbacks the permission wrapper does not forward.

## Native component exposure

Services, receivers, providers, and activities are non-exported unless an operating-system integration requires exposure. Internal broadcasts use an app-signature permission. The Music playback service stays exported for system media controllers, which reach the media session only when they are the app or a trusted controller. The app holds a binding to the running service, so another app cannot stop playback with `stopService`; the binding is released when task removal stops a paused service the app started. The soundscape playback service is not exported; its notification actions reach it through immutable pending intents. Notification taps reach the app through non-exported route activities that record the tap target before opening the launcher, and the exported launcher ignores routing extras, so other apps cannot steer navigation. Document picker results are validated before they are read: only `content` URIs served by another app are opened, never file paths or the app's own providers. The provider chooser for text imports stays available.

Background sync runs as WorkManager work and never as a foreground service: the app manifest removes WorkManager's foreground service, and a bundle contract fails if a merged manifest still declares it. WorkManager merges its own wake lock, boot completed, and foreground service permissions and its job components; the only exported ones are the job service, guarded by the system's job binding permission, and the diagnostics receiver, guarded by the dump permission. The worker reaches Rust through one JNI entry that takes the app config directory (at most 4 KiB) and optional discovery records (at most 16 KiB and 16 records, each with at most 8 addresses), validates them before use, reports panics as a failed pass, and keeps no JNI references after it returns. The plugin's commands are native-only; the mobile capability grants none of them. Taps on its message and mention notifications reach a non-exported activity through immutable PendingIntents, so another app cannot fake one. Background passes only dial. The app serves other members on the LAN only while it is in the foreground, on IPv4, from after the frontend reports it visible until it is hidden, and that listener never answers authorization proposals, pairing, enrollment, or contact requests (see [Exchange](../../data/sync.md#exchange)).

The APK updater plugin's commands are native-only as well; the webview reaches it only through the app's update commands, which take just a version that must be newer than the installed one. Rust builds every download URL, accepts each redirect, and verifies the signed checksums; Kotlin performs single HTTPS requests without following redirects, writes only inside the app-private update folder, and installs through a `PackageInstaller` session whose status broadcast goes to a non-exported runtime receiver and carries a random per-attempt token. The installer re-hashes the APK while writing it into the session and refuses a package whose name, version, or signer differs from the installed app (see [Android validation and release](validation-and-release.md#distribution-and-updates)).

## Secrets

Android currently does not run local provider processes. The device pairing TLS key, the person key, the sync device key, and the device root secret that derives writer and admin keys are stored as files in application-private storage, outside the vault and the frontend configuration, each sealed with AES-256-GCM under a non-exportable Android Keystore key that is StrongBox-backed when StrongBox accepts the key and backed by the regular Keystore otherwise. The Keystore keys require no user authentication so a background pass can use them; they protect the files at rest against file-level copies, not against code running as the app. Android cloud backup and device transfer exclude every application data domain, and a sealed file copied to another device cannot be opened there. Rust reaches the Keystore through a small Kotlin bridge in the background sync plugin; losing a Keystore key its enrollment depends on removes an enrolled device from sync, and the affected keys are replaced instead of falling back to unsealed storage (see [sync](../../data/sync.md)). The Keystore is the boundary for every Android credential, including future remote execution credentials (see [network and privacy](../../data/security/network-and-privacy.md)).

A recovery kit code appears, or is typed for a backup restore, only while the window carries `FLAG_SECURE`, so screenshots, recents previews, and screen capture do not record it; if Android refuses the flag, the code still shows so the person is never locked out of the kit. Accessibility services still read the window. Printing is not offered; the kit text file is saved through the system document picker to a place the person chooses, and has that location's protection.

## Failure behavior

Permission loss never widens access or falls back to a broader permission. Native projections expire or fail safe, selected-app blocking stops when authority or state is stale, and canonical data remains available to unaffected local features.
