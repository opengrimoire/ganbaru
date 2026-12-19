# Platform documentation

Platform documents describe operating-system composition, capability differences, lifecycle, permissions, native services, and release validation. [Feature documentation](../features/README.md) owns feature behavior.

## Android

[Android](android/README.md) is the current mobile target. Its source implementation includes the local offline shell, application-private vault, Calendar, Projects, Notes, provider-free Chat, Quick notes, Pomodoro, Music, Themes, localization, backup and restore, native notifications, and selected-app distraction blocking. Release readiness still requires the documented signed-artifact and device validation.

## Desktop

[Linux and Windows](desktop/README.md) are the current desktop targets. The desktop documents cover first use, adding devices, file drops, and the tray. [Architecture](../architecture/README.md) owns desktop composition and native services.

## Server

The [self-hosted server](server/README.md) guide sets up the optional relay and the always-on anchor.

## Future Apple platforms

macOS and iOS are planned. They can reuse shared contracts, but permissions, background execution, storage, media, notifications, credentials, and distribution need platform-native designs. Do not copy Android or desktop behavior into Apple documentation as if the platform capabilities were identical.
