# Android native services and data

This document covers the Android vault, backup and restore, enrolled copies, and the native services that outlive the WebView. Native services own Pomodoro deadlines, Calendar and Quick note notifications, Music playback, and selected-app enforcement. Canonical data stays in the vault SQLite database.

## Application-private vault

Android creates the active vault in application-private storage. The user cannot choose another live vault path, because Android document providers offer no safe writable folder with desktop semantics. The displayed data location is informational. Reveal in file manager and live folder switching are absent.

First use offers `Start from zero`, import of a complete Ganbaru folder, or restore of an encrypted backup with its recovery kit. Continuing past the add-device screen without adding the phone asks the user to acknowledge two facts: the data lives only on the phone, and uninstalling removes it. No separate warning screen exists.

The app declares fragile user data, so the uninstall dialog of the Android package installer offers to keep app data. A reinstall signed with the same key picks that data up. Vendor launcher dialogs, such as MIUI's, and store uninstalls skip that choice, so the acknowledgement is the warning every user sees.

## Folder import

Import uses the system directory-tree picker and streams the selected folder into private staging. It validates the vault marker, paths, depth, entry count, expanded size, and database before atomic activation. The external folder never becomes the live vault and is never edited in place.

## Portable backup and restore

Backup writes an [encrypted backup](../../data/sync/replication.md#bootstrap-assets-backup-and-compaction) of a consistent SQLite snapshot to Downloads. File bytes never pass through JavaScript. Live WAL and SHM files are excluded.

- Automatic backups go through MediaStore to a Documents folder named after the vault, or to a document tree the user picks.
- The app checks the persisted write permission of a picked tree before each backup. A revoked grant shows the folder as unavailable.
- The vault needs a recovery kit first, which Settings > Sync creates.
- Android shows the kit code under a secure window that screenshots and recordings cannot capture. The user copies it by hand or saves it as a text file through the system document picker. Android offers no printable page.

Restore uses the system document picker without a file type filter, because providers report backup files under arbitrary types. It relies on the format magic and authentication instead. The kit opens a backup on a fresh install. Restore does these steps:

1. Decrypt into private staging with path and size limits.
2. Validate the vault, its schema catalog, and SQLite integrity.
3. Close active database access.
4. Activate the restored folder atomically, with rollback on failure.

Restore replaces the active vault and keeps the replaced database in `.database-rollbacks/`. A phone enrolled with other devices refuses and asks the user to restore on a computer or leave sync first.

The encrypted backup is the recovery path after reinstall. Android system backup and device transfer exclude the live vault.

## Enrolled desktop copies

[Sync](../../data/sync.md) owns enrollment and snapshot bootstrap. On Android, device identity, the pinned coordinator fingerprint, the pending copy, and staging live in application-private platform state. They are never part of the transferred vault. Incoming vaults use the same archive validator and atomic activation path as portable restore.

Before a first enrollment replaces an independent vault, Android writes that vault as a portable backup into application-private replaced-vault storage.

- Android keeps the two newest replaced-vault backups.
- If the backup fails, the enrollment is refused with a storage message, and the vault in use stays.
- Settings > Sync lists the backups with Restore, Export to Downloads, and Delete.
- Export seals the copy to the recovery kit of the vault in use as an encrypted backup, which restores as an independent copy. Export is refused while the vault in use has no kit.
- Restore reads the copy only from that private storage, by its identifier. It places the copy like a restored backup and keeps the active vault as a rollback copy.
- Restore is refused while the phone is enrolled with other devices. Devices that the sync log enrolled earlier and then removed do not count, so a phone that left sync can restore. Restoring a rollback copy of another vault is refused the same way.
- Replaced-vault backups are local only, so uninstalling the app removes them unless the user exported them.

Settings > Sync lists the whole vault folders kept after a lost database in the same way, and uninstalling also removes them. The [vault architecture](../../data/architecture.md) owns those folders.

After activation, startup reconciles Calendar notifications and anti-distraction projections. The incoming vault does not replace device-local alarms, native enforcement, Media3 state, permissions, or document-tree grants.

## Lifecycle and process death

Visibility and page lifecycle hooks flush configuration, Notes, and Quick notes as a best effort. Canonical writes stay responsible for correctness, because Android can kill the process without a final callback.

Startup validates the active vault and reconciles domain state. Malformed, duplicated, expired, or unsupported persisted state closes with a typed reason instead of becoming active silently.

Activity removal does not end Pomodoro, stop Media3 playback, or disable selected-app enforcement. Their native services own those lifecycles explicitly.

Every Ganbaru notification uses the app logo as its status bar icon, so the source is recognizable at a glance. The notification text and channel name the feature.

## Calendar notifications

Calendar keeps a bounded rolling native projection derived from SQLite events, reminders, recurrence, exclusions, and overrides. The projection is rebuildable device state, not a second event database.

- Startup, event changes, Activity resume, reboot, package replacement, and clock or timezone changes reconcile it.
- It schedules the earliest 256 deliveries of its window. Its read sends only the occurrences that can hold one of them, so a long reminder history does not slow a reconcile.
- Each delivery uses a stable domain identifier and the Calendar notification channel.
- The app validates a tap before it opens Calendar.

When permission, channel settings, or exact-alarm access block delivery, the event panel explains the problem and opens the matching system setting. The app never bypasses silent mode, Do Not Disturb, or channel controls with media playback.

## Quick note reminders

[Quick note reminders](../../features/quick-notes.md#reminders) follow the same pattern with their own notification channel. The projection holds upcoming reminders of notes outside the Trash.

- Startup, Quick notes changes from any device, Activity resume, and language change reconcile it.
- Reboot, package replacement, and clock or timezone changes restore it.
- Alarms use exact delivery when allowed and the inexact fallback otherwise.
- Notification identifiers come from a range separate from Calendar's.
- The app validates a tap before it opens the note.

## Pomodoro service and alarms

[Pomodoro](../../features/pomodoro/README.md) and [Focus authority](../../algorithms/pomodoro/focus-authority.md) own the execution model. Android-specific rules:

- A running session owns a special-use foreground service with a silent ongoing progress notification.
- Native state describes only the currently accepted phase. Its alarm delivers a boundary reminder and ends the projection. It never advances to later phases while the WebView is absent.
- The Rust Focus owner publishes and revokes phase projections. The WebView cannot publish or cancel them. It supplies only localized copy, which is never recovery evidence.
- Opening the app runs `ganbaru-pomodoro` recovery against committed SQLite state. Notification projections cannot create a run or phases.
- A device-local delivery receipt suppresses repeated alerts. It is presentation state, never execution evidence.
- Calendar commitment reminders are separate. A due event while the Activity is absent creates no run, focus minutes, or phase-dependent blocking. The run starts on its own when the app comes to the foreground.

Manufacturer task cleaners can still override standard behavior. The app offers truthful autostart and battery setting guidance and never claims it can grant those controls.

## Music service

Local audio uses a Media3 session service and ExoPlayer. They own background playback, audio focus, the media notification, and lock-screen, headset, and system controls.

- Sources use a retained document-tree permission and stable tree-relative identities.
- Scanning and metadata work stay off the main thread and within explicit bounds.
- Library, playlist, assignment, and playback state stay canonical in SQLite.

Soundscapes play through the shared Rust audio engine over AAudio, in a separate media playback foreground service. That service holds audio focus and owns the soundscape notification. Rust decides what plays; the service only reports focus, headphone, and notification actions back to Rust. Local loops are bounded copies in app-private storage.

## Anti-distraction guardian

Selected-app rules run in a private `:guardian` process. It holds alarm handling, ongoing notification coordination, Usage Access reads, the opt-in Accessibility Service, validated rule projections, and a bounded native journal. Only the guardian opens its private preferences and journal database. Non-exported providers validate rule projections and journal imports.

The app imports journaled usage and block history into canonical SQLite, where they replicate as [sync](../../data/sync.md) describes. Until the import, they stay in the private journal. Rules are replicated vault data in SQLite, and Android reads the assembled rules natively.

- One serialized Rust publisher synchronizes the journal and derives budgets from persisted configuration.
- The guardian captures its counter baseline and pending journal under one lock, so usage is never counted twice.
- The frontend supplies only localized copy and reads cached budgets. It has no accounting or enforcement authority.
- Configuration, vault, snapshot bootstrap, and failed publication boundaries revoke obsolete rules.
- If the application process exits, the guardian keeps enforcing its last accepted local policy.

## Managed files

Profile images, project images, custom emoji, Notes icons, covers, attachments, Chat images, and CSV input use system document selection and bounded managed-asset writes. Before the app stores a canonical reference, it validates the declared and sniffed MIME type, size, dimensions where relevant, digest, and destination. Remote Notes images do not render directly under the current content policy. A future ingestion flow can download and validate them into managed storage.

## Deferrable work

WorkManager owns background sync and suits other deferrable maintenance. Sync work never runs as a foreground service; see [sync](../../data/sync.md#settings-and-android-delivery). WorkManager must not own Pomodoro deadlines, Calendar reminders, active Music playback, or real-time selected-app enforcement.

- A background pass reads its arguments on the calling JNI thread. It then runs on a dedicated native thread with a 2 MiB stack, the same as a desktop Tokio worker, and joins it before it returns. A WorkManager thread does not guarantee that much stack, and an overflow there aborts the process.
- The member sync listener belongs to the visible app only, and a WorkManager pass never accepts connections. [Sync](../../data/sync/exchange.md) owns the listener rules.
- While the sync space uses a relay, a separate periodic relay worker runs on any connected network. It tells Rust whether the network is metered, and an unknown network counts as metered. A metered pass moves asset files only up to 1 MiB and leaves larger ones for an unmetered pass.
- Collaboration and contact changes reach the visible app as sync notices, not through a timer, so nothing reads collaboration state while nothing changes. The app reads it again each time it becomes visible.
- A pass that read the vault returns new Chat mentions, direct messages, and Notes person mentions. The worker posts them as system notifications in the text the app last stored for its language; see [notifications](../../features/notifications.md).
