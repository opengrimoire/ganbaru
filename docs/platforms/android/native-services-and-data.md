# Android native services and data

This document covers the Android vault, backup and restore, enrolled copies, and the native services that outlive the WebView. Native services own Pomodoro deadlines, Calendar and Quick note notifications, Music playback, and selected-app enforcement. Canonical data stays in the vault SQLite database.

## Application-private vault

Android creates the active vault in application-private storage. The user cannot choose another live vault path, because Android document providers offer no safe writable folder with desktop semantics. Reveal in file manager and live folder switching are absent.

First use offers `Start from zero`, import of a complete Ganbaru folder, or restore of an encrypted backup with its recovery kit. Continuing past the add-device screen without adding the phone asks the user to acknowledge two facts: the data lives only on the phone, and uninstalling removes it.

The app declares fragile user data, so the Android package installer offers to keep app data on uninstall. Vendor launcher dialogs and store uninstalls skip that choice, so the acknowledgement is the warning every user sees.

## Folder import

Import uses the system directory-tree picker and copies the selected folder into private staging. It validates the folder and its database before atomic activation. The external folder never becomes the live vault and is never edited in place.

## Portable backup and restore

Backup writes an [encrypted backup](../../data/sync/replication.md#bootstrap-assets-backup-and-compaction) of a consistent SQLite snapshot to Downloads. File bytes never pass through JavaScript.

- Automatic backups go through MediaStore to a Documents folder named after the vault, or to a document tree the user picks. A revoked tree grant shows the folder as unavailable.
- The vault needs a recovery kit first, which Settings > Sync creates. [Secrets](permissions-and-security.md#secrets) describes how Android shows the kit.

Restore uses the system document picker without a file type filter, because providers report backup files under arbitrary types. The format and its authentication decide instead. The kit opens a backup on a fresh install. Restore decrypts and validates the backup, including SQLite integrity, in private staging, then activates it atomically, with rollback on failure.

Restore replaces the active vault and keeps the replaced database in `.database-rollbacks/`. A phone enrolled with other devices refuses and asks the user to restore on a computer or leave sync first.

The encrypted backup is the recovery path after reinstall. Android system backup and device transfer exclude the live vault.

## Enrolled desktop copies

[Sync](../../data/sync.md) owns enrollment and snapshot bootstrap. On Android, device identity, the pinned coordinator fingerprint, and the pending copy live in application-private platform state, never in the transferred vault. Incoming vaults use the same validation and atomic activation as portable restore.

Before a first enrollment replaces an independent vault, Android writes that vault as a backup into application-private storage.

- Android keeps the two newest replaced-vault backups.
- If the backup fails, the enrollment is refused, and the vault in use stays.
- Settings > Sync lists the backups with Restore, Export to Downloads, and Delete.
- Export seals the copy to the recovery kit of the vault in use, and it restores as an independent copy. Export is refused while the vault in use has no kit.
- Restore reads the copy only from that private storage, by its identifier, and keeps the active vault as a rollback copy.
- Restore of these backups, or of a rollback copy of another vault, is refused while the phone is enrolled with other devices. A phone that left sync can restore.
- Replaced-vault backups are local only, so uninstalling the app removes them unless the user exported them.

Settings > Sync lists the whole vault folders kept after a lost database in the same way, and uninstalling also removes them. The [vault architecture](../../data/architecture.md) owns those folders.

After activation, startup reconciles Calendar notifications and anti-distraction projections. The incoming vault does not replace device-local alarms, native enforcement, Media3 state, permissions, or document-tree grants.

## Lifecycle and process death

Lifecycle hooks flush configuration, Notes, and Quick notes as a best effort. Canonical writes stay responsible for correctness, because Android can kill the process without a final callback.

Startup validates the active vault and reconciles domain state. Invalid persisted state closes with a typed reason instead of becoming active silently.

Activity removal does not end Pomodoro, stop Media3 playback, or disable selected-app enforcement. Their native services own those lifecycles.

Every Ganbaru notification uses the app logo as its status bar icon. The notification text and channel name the feature.

## Calendar notifications

Calendar keeps a bounded rolling native projection derived from SQLite events. The projection is rebuildable device state, not a second event database.

- Startup, event changes, Activity resume, reboot, package replacement, and clock or timezone changes reconcile it.
- It schedules the earliest 256 deliveries of its window.
- The app validates a tap before it opens Calendar.

When permission, channel settings, or exact-alarm access block delivery, the event panel explains the problem and opens the matching system setting. The app never bypasses silent mode, Do Not Disturb, or channel controls with media playback.

## Quick note reminders

[Quick note reminders](../../features/quick-notes.md#reminders) follow the same pattern with their own notification channel. The projection holds upcoming reminders of notes outside the Trash.

- Startup, Quick notes changes from any device, Activity resume, language change, reboot, package replacement, and clock or timezone changes reconcile it.
- Alarms use exact delivery when allowed and the inexact fallback otherwise.
- The app validates a tap before it opens the note.

## Pomodoro service and alarms

[Pomodoro](../../features/pomodoro/README.md) and [Focus authority](../../algorithms/pomodoro/focus-authority.md) own the execution model. Android-specific rules:

- A running session owns a special-use foreground service with a silent ongoing progress notification.
- Native state describes the currently accepted phase. During running focus it also holds the one break that Rust announced after it.
- The alarm at a focus end delivers a boundary reminder and shows the announced break. The alarm at a break end delivers the alert that offers the return, and ends the projection. Native state never starts a focus phase.
- Only the Rust Focus owner publishes and revokes phase projections. The WebView supplies only localized copy, which is never recovery evidence.
- Opening the app runs recovery against committed SQLite state. Notification projections cannot create a run or phases. A device-local delivery receipt keeps an alert from repeating and is never execution evidence.
- Calendar commitment reminders are separate. A due event while the Activity is absent creates no run, focus minutes, or phase-dependent blocking. The run starts when the app comes to the foreground.

Manufacturer task cleaners can still override standard behavior. The app offers truthful autostart and battery setting guidance and never claims it can grant those controls.

## Music service

Local audio uses a Media3 session service and ExoPlayer. They own background playback, audio focus, the media notification, and lock-screen, headset, and system controls.

- Sources use a retained document-tree permission and stable tree-relative identities.
- Copies of [synced playlist files](../../features/music/library-and-sources.md#synced-files) play from the vault without a tree permission.
- Library, playlist, assignment, and playback state stay canonical in SQLite.

Soundscapes play through the shared Rust audio engine in a separate media playback foreground service with its own notification. Rust decides what plays.

## Anti-distraction guardian

Selected-app rules run in a private `:guardian` process. It holds alarm handling, the ongoing notification, Usage Access reads, the opt-in Accessibility Service, validated rule projections, and a bounded native journal. Only the guardian opens its private preferences and journal, and non-exported providers validate what crosses to and from it.

Rules are replicated vault data in SQLite, and Android reads the assembled rules natively. The app imports journaled usage and block history into SQLite, where they replicate as [sync](../../data/sync.md) describes. Until the import, they stay in the private journal.

- Rust alone derives budgets from persisted configuration, and usage is never counted twice.
- The frontend supplies only localized copy and reads cached budgets. It has no accounting or enforcement authority.
- Configuration, vault, snapshot bootstrap, and failed publication boundaries revoke obsolete rules.
- If the application process exits, the guardian keeps enforcing its last accepted local policy.

## Managed files

Images, attachments, custom emoji, and CSV input use system document selection and bounded managed-asset writes. Before the app stores a reference, it validates the type, size, dimensions where relevant, digest, and destination. Remote Notes images do not render directly under the current content policy.

## Deferrable work

WorkManager owns background sync and suits other deferrable maintenance. [Sync](../../data/sync.md#settings-and-android-delivery) owns the background sync rules. WorkManager must not own Pomodoro deadlines, Calendar reminders, active Music playback, or real-time selected-app enforcement.

- Only the relay worker pass on an unmetered network moves asset files over 1 MiB. Every other pass, and an unknown network, counts as metered.
- Collaboration and contact changes reach the visible app as sync notices, and the app reads them again each time it becomes visible.
- A background pass posts new Chat mentions, direct messages, and Notes person mentions as system notifications, in the language the app last stored; see [notifications](../../features/notifications.md).
