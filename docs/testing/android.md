# Android testing

**Status: Reference.** Android testing has four levels: source checks, emulator coverage, physical-device behavior, and signed release acceptance. [Android](../platforms/android/README.md) owns the platform contracts.

## Required targets

| Target | Coverage |
| --- | --- |
| Physical Android 10 ARM64 phone | Minimum-version behavior, storage providers, notifications, audio, background execution, process death, reboot, and system navigation |
| API 29 compact emulator | Install, rotation, Activity recreation, insets, keyboard, Back, denied permissions, offline startup, and core flows |
| API 33 emulator or device | Notification permission grant, denial, repeated denial, and Settings recovery |
| API 34 or newer emulator or device | Foreground-service policy, exact-alarm state, predictive Back, current WebView, and background restrictions |
| Wide or tablet configuration | Rail navigation, responsive overlays, multi-pane limits, rotation, and keyboard |
| Supported ABI release artifacts | Installation, startup, native-library loading, and 16 KiB page-size compatibility |

## Core offline flows

- Fresh install and `Start from zero`.
- Import a complete vault through a document tree.
- Create a portable backup, uninstall, reinstall, and restore.
- Cold and warm offline startup: the readiness indicator hands off to a usable Calendar, and other destinations open with no second app-wide loader.
- Calendar creation, editing, recurrence, reminders, and project links.
- Project task views, detail, settings, scheduling, and wide-view touch panning.
- Notes pages, blocks, databases, history, assets, Archive, and Trash.
- Provider-free Chat channels, messages, replies, search, drafts, and scheduling.
- Quick notes lifecycle and conflict-safe saves.
- Themes, localization, profile assets, Settings, and vault identity.

## Navigation and layout

- Compact and wide primary navigation.
- Portrait and landscape safe areas, cutouts, and system-bar contrast.
- Three-button and gesture navigation.
- Keyboard open, resize, rotate, dismiss, and focused-field recovery.
- Android Back through dialogs, sheets, builders, hierarchy, editors, task detail, and destination roots.
- Predictive Back on a supported newer target.
- Split-screen and Activity recreation.

## Lifecycle and data

- Activity background and removal keep drafts intact.
- Process death with and without final lifecycle callbacks.
- Vault switch, failed activation, and rollback.
- SQLite pool closure during restore.
- Low storage and interrupted import or restore.
- Reboot, package replacement, clock change, and timezone change.
- Missing or revoked document-tree permission.
- Managed asset selection with oversized, mislabeled, malformed, and missing files.

## Calendar and Pomodoro

The rule under test: Calendar alarms are reminders, and only committed native execution creates runs or focus history.

- Notification permission grant, denial, revocation, and app-settings recovery.
- Exact-alarm granted, and the fallback when denied.
- Calendar test notification and channel behavior.
- Event edits cancel and rebuild native deliveries.
- A due commitment while the Activity is absent or the PC is off gives a reminder, with no run or focus history.
- A due event starts on its own while the app is in the foreground. Opening the app after the event began starts it then and records that actual start, not the Calendar boundary.
- Phase deadlines, missed break returns, and repeated recovery add no extra focus phases. A late alarm for a closed phase never replaces a newer phase's notification.
- A delayed Guardian phase publication is rejected after the run stops or the vault is replaced. Check after process death and in a minified release build.
- Changing notification language never restores execution state or a run from notification storage.
- Foreground-service start, ongoing notification, pause, resume, stop, process recreation, and event deadline.
- Notification taps validate identifiers and open the correct context.
- Manufacturer battery or autostart guidance never claims an unobservable enabled state.

## Music

The native player owns the queue and decoder; the WebView only shows them.

- Select, keep, revoke, and reselect a Music document tree. Scanning stays off the main thread and bounded.
- Media3 background playback with audio focus, notification, lock screen, headset, and trusted controllers. Controllers can play, pause, seek, and skip. They cannot replace items, change repeat or shuffle, or release the player.
- Queue, playlist, review, assignment, resume, missing item, and offline subset behavior.
- Suspend the WebView while audio advances. On return, the UI shows the current queue and position, with no replayed effects and no second decoder.
- A hidden browser source resumes paused after its host lease expires. Only explicit Play restarts it.
- During slow loads or a blocked document provider, pause, seek, stop, change items, switch vaults, change Focus phase, and destroy the service.
  - The newest intent wins, and old callbacks are ignored.
  - A stopped decoder never reloads.
  - Resolver work stays bounded.
- After service loss, the track and position stay, and Play resumes the same track.
- Another app calling `stopService` on the playback service leaves playback running. Removing the task while paused stops the service; while playing, playback stays in the foreground.
- A vault replacement waits for playback to stop or reports a timeout. The old vault's canceled playback never resumes.
- Soundscapes play with the screen off and the app in the background. Their notification pauses, resumes, and stops them.
  - Another app that takes audio pauses the soundscape.
  - A call silences it until the call ends.
  - Unplugging headphones pauses it.
  - Starting Music never pauses it.
  - With `Pause if music is paused`, pausing Music from its notification pauses the soundscape, and resuming Music resumes it.
  - The media volume buttons change the soundscape volume too.
- A picked local loop survives a restart. A deleted copy shows as missing, and picking the file again repairs it. A file over 256 MiB is refused.
- Desktop audio, path reveal, and loopback media capabilities are absent.

## Distraction blocker

- Separate Usage Access and Accessibility disclosures.
- Grant, deny, revoke, and recover each access on its own.
- Filtering of selected launchable apps, and refusal of protected packages.
- Home redirection for a fresh phase and an exhausted limit.
- Paused phase, stale projection, vault switch, and rule removal stop enforcement.
- Activity removal, Guardian process recreation, reboot, package replacement, and low-memory recovery.
- Daily and weekly rollover across local midnight and timezone changes.
- Journal import accepts only current-vault rows and does not duplicate acknowledgements.
- Notification deep links open the relevant settings.
- The store-policy declaration matches observed behavior.

Runtime cases without the WebView are in [Distraction blocker runtime acceptance](distractions.md).

## Device pairing

- Grant and deny camera access from the QR pairing scanner.
- The camera stops after a code is decoded, the scanner is canceled, or the pairing surface closes.
- Malformed, expired, replayed, and wrong-vault invitations cannot enroll the phone.
- Pairing and later reconnects work on a private LAN without internet.
- Run the complete [device sync acceptance](device-sync.md).

## Background sync

- A phone change reaches the coordinator after the app leaves the foreground. Check on Android 12 or newer and on Android 10.
- With the app swiped away, the periodic pass runs within about 15 minutes on Wi-Fi and never on cellular alone.
- Joining a Wi-Fi network or changing addresses while the process runs starts a pass. After a reboot, the periodic pass resumes without opening the app.
- When the coordinator moved address while the phone was closed, a background pass finds it through discovery.
- Turn airplane mode off with changes waiting and the app closed. A pass runs once the network returns.
- Open the app during a background pass. No second database pool or error appears, and status is fresh after the pass.
- Leaving sync cancels both background jobs. Force-stop stops them until the app opens again.
- Background restriction and the restricted standby bucket show as degraded connectivity.
- The merged manifest declares no WorkManager foreground service, and sync never shows a foreground service notification.

## Security and artifact checks

- No broad storage, package visibility, overlay, capture, contact, microphone, or location permission. Camera is only for user-initiated QR pairing. Package installation is only for the direct APK channel's user-confirmed self-update.
- Native components have the intended exported state. Internal broadcasts require signature authority.
- The production content policy and WebView bridge reject unapproved remote or generic commands.
- Minification keeps required command serialization without widening capabilities.
- The Android artifact excludes desktop provider processes, PTYs, Git, Rodio, tray, benchmarks, native messaging, and desktop blocker code.
- Backup and device transfer exclude the unencrypted live vault.
- In-app APK update from the previous signed release:
  - The prompt above the bottom bar, and closing it.
  - A tap on the system notification while the app is closed, in the background, and open.
  - The install-unknown-apps prompt and the return from it.
  - Download progress.
  - The system confirmation, and cancelling it.
  - On a phone that refuses install sessions, such as one with MIUI, the install screen of Android, and cancelling it.
  - A successful upgrade that keeps vault data.
  - A tampered or wrongly signed APK, refused before installation.

## Release acceptance

Run the complete matrix on the signed minified candidate. Record these values:

- Artifact identity, package version, and signing certificate identity.
- Target and device or emulator image.
- WebView version where relevant.
- Result and known exceptions.

A debug success or source compile does not satisfy release acceptance.
