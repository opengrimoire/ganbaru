# Music playlists and review

## Playlist identity

A playlist has a stable identity, a name, an icon or emoji, a playback order mode, a repeat mode, and ordered memberships.

A new vault starts with playlists for the start of the day, focus, breaks, meditation, exercise, hygiene, chores, cooking, and commute. They are ordinary playlists, created once and named in the language the app shows while the vault is created, so renaming or deleting them sticks and changing the language later does not rename them. Vaults that are restored or copied from another device never get them. Every playlist can be renamed, given another icon, reordered, and deleted, including the last one. Deleting a playlist never deletes library items or media files.

Across your devices, playlists and memberships merge without a visible conflict: the same track added to one playlist on two devices becomes one membership, a removed membership can be added again anywhere, and concurrent moves settle on one order. A playlist deleted on one device while another edits it is deleted everywhere, and the edits are offered in sync recovery, where restoring brings the playlist back as a new playlist with those memberships. Listening counts are kept per device and summed in the library.

## Membership settings

A membership connects one canonical media item to one playlist and can define:

- Enabled state and stored order.
- Mix frequency (ignored by In order and Shuffle).
- Start and end positions.
- Skip ranges.
- Volume and playback rate overrides.
- Snooze, scoped to one playlist or everywhere.

These settings belong to the membership, not to Calendar assignments, so the same item can behave differently in different playlists without duplicating its identity. Stored order and the selected view sort are distinct: sorting a list never rewrites membership order.

## Snooze

Snooze temporarily excludes an item from one playlist or all playlists until a boundary (1 day, 1 week, or 1 month). It is reversible, shows its scope and end, and does not change review state or source availability. Snoozed rows show a clock that removes the snooze without playing the row; a playlist marks only snoozes effective in that playlist. Player-side controls are described in [Playback](playback.md#track-preferences).

## Review workflow

Newly discovered items enter review, which shows source hierarchy, metadata, artwork, availability, playlist choices, and repair actions. The user never has to finish the queue before using Music, and a playlist stays usable while review is incomplete.

Review state is unreviewed, reviewed, deferred, or ignored. Deferring or ignoring never deletes the item or its source. Ignored items are hidden by default, can be revealed, and can be returned to unreviewed individually or in bulk. The Review badge counts unique unreviewed canonical items, not per-source totals, because one item can belong to several collections.

The builder shows a complete projection rather than a progressively filling list, and keeps its workspace, active item, and drafts while the app shell is alive.

Searching the review tree matches folder names, titles, artists, albums, and paths. Spaces the user types are kept, so " OP" needs a space before "OP". Folders show matching and total track counts, and selecting a folder during a search selects only its matches.

Opening the builder does not interrupt current playback unless Review autoplay is on. Review playback temporarily suspends the prior player source, queue, position, and play state, and returning to the player restores it. Explicit playback of another playlist, or Calendar or Focus automation, supersedes the suspended state instead of restoring it. YouTube durations learned during playback are stored and used immediately.

## Playlist management

Built-in and custom playlists share one stored order. Reordering starts from an explicit handle and works with pointer, touch, and keyboard; a failed save restores the prior order and reports the error. Unavailable built-in actions stay visible with an explanation. The Playlists view is the management list itself: each playlist opens from its own button beside edit and delete, and an open playlist leads back through a breadcrumb.

## Sources explorer

Sources is a library explorer, not a configuration dashboard. Its top level lists a local music group for each device of the vault (see [library and sources](library-and-sources.md)), marked when the device links no folder yet, then YouTube. This device's group ends with a row to add a folder, and on desktop each of its folders shows where it lives on disk. Selecting a root, collection, or folder shows its children and tracks, and its full path, with back and forward buttons beside it, leads anywhere up the hierarchy.

- Local music mirrors each connected folder's structure without copying or changing files. A fresh vault tries to connect the operating system Music folder; when none is found, the player offers to choose one, and the Builder opens only after a folder is chosen. More folders are added inside Local music.
- YouTube has one link entry point for videos and playlists. Playlists keep their own collection; single videos go to Saved videos. Link previews are playable, and names resolve through YouTube's keyless metadata surface when possible. One failed video never blocks a playlist, and refreshes keep metadata already resolved and any terminal resolution state; only playback asks to resolve a video again.

Activating a track starts a normal player queue for that source branch. Refresh is contextual to the selected root or collection, and each source row has a menu to remove the source and, when its folder is missing or has issues on this device, to repair it. A local source takes its name from its folder and cannot be renamed. Removal names its scope and consequence explicitly, and disconnecting one device path is distinct from removing a source or unused tracks. Source health appears as an attention marker, with detailed repair in its own workflow.

## Accessibility

Review, playlist navigation, membership selection, reordering, filters, item menus, and playback are keyboard reachable. Drag operations have keyboard equivalents with live announcements. Responsive layouts keep destination labels instead of unlabeled icons. Blocking builder workflows (setup, edit, delete, repair, relink, refresh, import, export) use the shared app-level dialog with focus trapping, focus restoration, and Escape dismissal when safe.
