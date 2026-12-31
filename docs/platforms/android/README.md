# Android

Android is Ganbaru's current mobile target. It reuses shared domain contracts while replacing desktop filesystem, process, media, notification, and background-work assumptions with narrow Android adapters.

## Delivery status

Android status has three independent axes:

1. **Implemented in source:** the shared and native code exists and passes its focused build or contract checks.
2. **Validated on reference devices:** the behavior has passed the documented physical or emulator cases.
3. **Release-ready:** signed, minified release artifacts pass the complete device, policy, permission, upgrade, and distribution matrix.

Most of the source is implemented, but the Android product is not yet release-ready.

## Capability summary

| Capability | Current Android state |
| --- | --- |
| App-private vault, first use, import, encrypted backup, and restore | Implemented in source |
| Calendar, Projects, Notes, Quick notes, Settings, Themes, and localization | Implemented through shared responsive surfaces |
| Explicit Pomodoro starts, commitment reminders, accepted-phase service and recovery | Implemented in source |
| Music library and selected-tree local audio through Media3 | Implemented in source |
| Provider-free Chat channels, messages, replies, search, drafts, and scheduling | Implemented through the shared responsive workspace |
| Local coding-agent processes, PTYs, Git, terminals, and working folders | Intentionally unavailable |
| Selected-app distraction usage limits and Home redirection | Implemented in source; policy and physical acceptance remain |
| Adding devices on the local network, snapshot bootstrap, and concurrent sync | Implemented in source; physical multi-device acceptance remains |
| Browser filtering on Android | Planned |
| Concurrent sync of replicated domains, with WorkManager background passes, coordinator discovery through NSD, and a member listener while the app is in the foreground | Implemented in source; Android build and physical multi-device acceptance remain |
| Chat agent work started from the phone, which runs on an enrolled desktop, with a read-only live view on the LAN | Implemented in source; physical multi-device acceptance remains |
| Notes text merging in sync, diary, and sleep alarm | Planned |

## Product boundary

The first useful offline release includes the app-private vault, Calendar, Projects, Notes, provider-free Chat communication, Quick notes, Pomodoro, Music, Settings, localization, themes, import/export, and native deadline delivery. Sync and remote agent execution are not prerequisites for a useful local mobile app.

Android 10, API level 29, is the minimum supported version. The app uses one Activity and one WebView shell. Native services do the work that must survive the Activity or the process.

## Non-negotiable rules

- Canonical user data stays in the active vault.
- The default Android vault is application-private and can be removed by uninstall.
- Portable backup and restore are explicit user workflows.
- The app does not request broad storage, broad package visibility, overlay, screen capture, contacts, or location authority.
- The app requests camera access only from the desktop pairing and server setup QR scanners that the user opens.
- The app requests microphone access only when the user starts a Quick note voice recording or a dictation.
- Desktop processes and capabilities are excluded at build time, not merely hidden in the UI.
- JavaScript timers do not own background deadlines.
- Permission denial leaves truthful recovery and useful unaffected features.
- Android Back unwinds consumable frontend state before yielding to the operating system.

## Documentation map

- [Architecture and capabilities](architecture-and-capabilities.md)
- [Mobile experience](experience.md)
- [Native services and data](native-services-and-data.md)
- [Permissions and security](permissions-and-security.md)
- [Validation and release](validation-and-release.md)
- [Android testing](../../testing/android.md)
