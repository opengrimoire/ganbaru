# Android native services and data

## Application-private vault

Android creates the active vault in application-private storage. The user cannot choose another live-vault path because Android document providers do not offer a safe writable folder with desktop semantics. The displayed data location is informational; reveal-in-file-manager and live-folder switching are absent.

First use offers `Start from zero`, import of a complete Ganbaru folder, or restore of an encrypted backup with its recovery kit. Continuing past the add-device screen without adding the phone first asks the user to acknowledge that the data lives only on the phone and that uninstalling removes it, rather than adding a separate warning screen. The app declares fragile user data, so the Android package installer's uninstall dialog offers to keep app data, which a reinstall signed with the same key picks up. Vendor launcher dialogs (MIUI's, for example) and store uninstalls skip that choice, so the acknowledgement is the warning every user sees.

## Folder import

Import uses the system directory-tree picker and streams the selected folder into private staging. It validates the vault marker, paths, depth, entry count, expanded size, and database before atomic activation. The external folder never becomes the live vault and is never edited in place.

## Portable backup and restore

Backup writes an encrypted backup (see [backups](../../data/sync.md#bootstrap-assets-backup-and-compaction)) of a consistent SQLite snapshot to Downloads without passing file bytes through JavaScript. Automatic backups go to a Documents folder named after the vault through MediaStore, or to a document tree the user picks, whose persisted write permission is checked before each backup; a revoked grant shows the folder as unavailable. Live WAL and SHM files are excluded. The vault needs a recovery kit first, which Settings > Sync creates; Android shows its code under a secure window that screenshots and recordings cannot capture, to copy by hand or save as a text file through the system document picker, and offers no printable page.

Restore uses the system document picker without a file type filter, because providers report backup files under arbitrary types, and relies on the format's magic and authentication instead. The kit opens a backup on a fresh install. Restore decrypts into private staging with path and size limits, validates the vault, its schema catalog, and SQLite integrity, closes active database access, and atomically activates the restored folder with rollback on failure. It replaces the active vault, keeping the replaced database in `.database-rollbacks/`; a phone enrolled with other devices refuses and asks the user to restore on a computer or leave sync first.

The encrypted backup is the recovery path after reinstall. Android system backup and device transfer exclude the live vault.

## Enrolled desktop copies

Enrollment and snapshot bootstrap are owned by [sync](../../data/sync.md). On Android, device identity, the pinned coordinator fingerprint, the pending copy, and staging live in application-private platform state and are never part of the transferred vault. Incoming vaults use the same archive validator and atomic activation path as portable restore. Before a first enrollment replaces an independent vault, Android writes it as a portable backup into application-private replaced-vault storage, keeping the two newest; Settings > Sync lists them with Restore, Export to Downloads, and Delete. Export seals the copy to the recovery kit of the vault in use as an encrypted backup, which restores as an independent copy; it is refused while the vault in use has no kit. Restore reads the copy only from that private storage by its identifier, places it like a restored backup with the active vault kept as a rollback copy, and is refused while the phone is enrolled with other devices; devices its sync log enrolled earlier and removed do not count. Restoring a rollback copy of another vault is refused the same way. Backup failure refuses the enrollment with a storage message and leaves the vault in use. Replaced-vault backups are local only, so uninstalling the app removes them unless they were exported. Whole vault folders kept after a lost database, which the [vault architecture](../../data/architecture.md) owns, are listed in Settings > Sync the same way and are also removed with the app.

After activation, startup reconciles Calendar notifications and anti-distraction projections. Device-local alarms, native enforcement, Media3 state, permissions, and document-tree grants are not replaced by the incoming vault.

## Lifecycle and process death

Visibility and page lifecycle hooks flush configuration, Notes, and Quick notes as a best effort. Canonical writes remain responsible for correctness because Android can kill the process without a final callback.

Startup validates the active vault and reconciles domain state. Malformed, duplicated, expired, or unsupported persisted state closes with a typed reason instead of becoming active silently.

Activity removal does not end Pomodoro, stop Media3 playback, or disable selected-app enforcement. Their native services own those lifecycles explicitly.

Every Ganbaru notification, from Calendar, Focus, Music, soundscapes, and the distraction blocker, uses the app logo as its status bar icon, so the source is recognizable at a glance; the notification text and channel say which feature it belongs to.

## Calendar notifications

Calendar keeps a bounded rolling native projection derived from SQLite events, reminders, recurrence, exclusions, and overrides. Startup, event mutation, Activity resume, reboot, package replacement, and clock or timezone changes reconcile it. The projection is rebuildable device state, not a second event database. It schedules the earliest 256 deliveries of its window, and the read that feeds it sends only the occurrences that can hold one of them, so a long reminder history never costs a reconcile more. Each delivery uses a stable domain identifier and the Calendar notification channel, and taps are validated before opening Calendar.

When permission, channel settings, or exact-alarm access block delivery, the event panel explains the problem and opens the matching system setting. The app never bypasses silent mode, Do Not Disturb, or channel controls with media playback.

## Quick note reminders

[Quick note reminders](../../features/quick-notes.md#reminders) follow the same pattern with their own notification channel: a bounded native projection of upcoming reminders of notes outside the Trash, reconciled at startup, on Quick notes changes from this or another device, on Activity resume and language change, and restored after reboot, package replacement, and clock or timezone changes. Alarms use exact delivery when allowed and the inexact fallback otherwise, their notification identifiers come from a range separate from Calendar's, and a tap is validated before opening the note.

## Pomodoro service and alarms

The execution model is owned by [Pomodoro](../../features/pomodoro/README.md) and [Focus authority](../../algorithms/pomodoro/focus-authority.md). Android-specific rules:

- A running session owns a special-use foreground service with a silent ongoing progress notification.
- Native state describes only the currently accepted phase. Its alarm delivers a boundary reminder and ends the projection; it never advances to later phases while the WebView is absent.
- The Rust Focus owner publishes and revokes phase projections. The WebView cannot publish or cancel them and supplies only localized copy, which is never recovery evidence.
- Opening the app runs `ganbaru-pomodoro` recovery against committed SQLite state. Notification projections cannot create a run or phases.
- A device-local delivery receipt suppresses repeated alerts. It is presentation state, never execution evidence.
- Calendar commitment reminders are separate. A due event while the Activity is absent creates no run, focus minutes, or phase-dependent blocking; the run starts on its own when the app comes to the foreground.

Manufacturer task cleaners can still override standard behavior. The app offers truthful autostart and battery-setting guidance without claiming it can grant those controls.

## Music service

Local audio uses a Media3 session service and ExoPlayer, which own background playback, audio focus, the media notification, and lock-screen, headset, and system controls. Sources use a retained document-tree permission and stable tree-relative identities. Scanning and metadata work stay off the main thread and within explicit bounds. Library, playlist, assignment, and playback state remain canonical in SQLite. Soundscapes play through the shared Rust audio engine over AAudio in a separate media playback foreground service, which holds audio focus and owns the soundscape notification; Rust stays the owner of what plays, and the service only reports focus, headphone, and notification actions back to it. Local loops are bounded copies in app-private storage.

## Anti-distraction guardian

Selected-app rules run in a private `:guardian` process that holds alarm handling, ongoing notification coordination, Usage Access reads, the opt-in Accessibility Service, validated rule projections, and a bounded native journal. Only the guardian opens its private preferences and journal database, and non-exported providers validate rule projections and journal imports.

The app imports its journaled usage and block history into canonical SQLite, where they replicate as described in [sync](../../data/sync.md); until then they stay in the private journal. Rules are replicated vault data in SQLite; Android reads the assembled rules natively.

One serialized Rust publisher synchronizes the journal and derives budgets from persisted configuration. The guardian captures its counter baseline and pending journal under one lock so usage is never counted twice. The frontend supplies only localized copy and reads cached budgets; it has no accounting or enforcement authority. Configuration, vault, snapshot bootstrap, and failed-publication boundaries revoke obsolete rules. If the application process exits, the guardian keeps enforcing its last accepted local policy.

## Managed files

Profile images, project images, custom emoji, Notes icons, covers, attachments, Chat images, and CSV input use system document selection and bounded managed-asset writes. Declared and sniffed MIME type, size, dimensions where relevant, digest, and destination are validated before canonical references are stored. Remote Notes images are not rendered directly under the current content policy; a future ingestion flow can download and validate them into managed storage.

## Deferrable work

WorkManager owns background sync and is appropriate for other deferrable maintenance. Sync work never runs as a foreground service; see [sync](../../data/sync.md#settings-and-android-delivery). The member sync listener belongs to the visible app only: the WebView reports visibility changes to Rust, which starts the listener on the next app pass and stops it when the app is hidden, so a WorkManager pass never accepts connections. While the sync space uses a relay, a separate periodic relay worker runs on any connected network rather than only the local one; it tells Rust whether the network is metered (unknown counts as metered), and a metered pass moves asset files only up to 1 MiB, leaving larger ones for an unmetered pass. Collaboration and contact changes reach the visible app as sync notices rather than through a timer, so nothing reads collaboration state while nothing changes; the app reads it again each time it becomes visible. A pass that read the vault also returns the new Chat mentions and direct messages and Notes person mentions to post as system notifications, in the text the app last stored for its language, and the worker posts them; see [notifications](../../features/notifications.md). WorkManager must not own Pomodoro deadlines, Calendar reminders, active Music playback, or real-time selected-app enforcement.
