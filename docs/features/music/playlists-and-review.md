# Music playlists and review

Playlists group library items, and a membership holds the per-playlist behavior of one item. Review sorts new items into playlists, and the Sources explorer browses the library by origin.

## Playlist identity

A playlist has a stable identity, a name, an icon or emoji, a playback order mode, a repeat mode, and ordered memberships.

A new vault starts with ordinary playlists for the start of the day, focus, breaks, meditation, exercise, hygiene, chores, cooking, and commute. They are created once and named in the app language at vault creation. Renaming or deleting them sticks, and a later language change does not rename them. Vaults restored or copied from another device never get them. Every playlist can be renamed, given another icon, reordered, and deleted, including the last one. Deleting a playlist never deletes library items or media files.

Playlists and memberships merge across devices without a visible conflict:

- The same track added to one playlist on two devices becomes one membership.
- A removed membership can be added again anywhere.
- Concurrent moves settle on one order.
- A playlist deleted on one device while another edits it is deleted everywhere. Sync recovery offers the edits, and restoring brings the playlist back as a new playlist with those memberships.
- Listening counts are kept per device and summed in the library.

## Membership settings

A membership connects one canonical media item to one playlist and can define:

- Enabled state and stored order.
- Mix frequency (ignored by In order and Shuffle).
- Start and end positions.
- Skipped parts, such as a long ending or a section in the middle. They belong to the track, so every playlist with that track skips them, on every source, YouTube and Spotify included.
- Volume and playback rate overrides.
- Snooze, scoped to one playlist or everywhere.

These settings belong to the membership, not to Calendar assignments. The same item can therefore behave differently in different playlists without a duplicate identity. Stored order and the selected view sort are distinct: sorting a list never rewrites membership order.

## Snooze

Snooze temporarily excludes an item from one playlist or all playlists until a boundary (1 day, 1 week, or 1 month). It is reversible, shows its scope and end, and does not change review state or source availability. Snoozed rows show a clock that removes the snooze without playing the row. A playlist marks only snoozes effective in that playlist. [Playback](playback.md#track-preferences) describes the player-side controls.

## Review workflow

Newly discovered items enter review. Review shows source hierarchy, metadata, artwork, availability, playlist choices, and repair actions. The user never has to finish the queue before using Music, and a playlist stays usable while review is incomplete.

- Review state is unreviewed, reviewed, deferred, or ignored. Deferring or ignoring never deletes the item or its source.
- Ignored items are hidden by default, can be revealed, and can return to unreviewed one at a time or in bulk.
- The Review badge counts unique unreviewed canonical items, not per-source totals, because one item can belong to several collections.
- The builder shows a complete projection, not a progressively filling list. It keeps its workspace, active item, and drafts while the app shell is alive.
- The review tree groups tracks by where they come from. Each device has a heading with its local folders, this device first. The heading of this device omits the device name, and the others show theirs. The Online heading holds YouTube and Spotify. Each service shows its added playlists as folders, and tracks added alone stand beside them. A heading only groups, so it cannot be selected and the search skips its name.
- The top level of the review tree always stays in view and opens one group at a time, so no group needs a long scroll. A search lists the matches of every group together.
- A folder linked on several devices shows once, under this device when it is linked here, so a local track has one place.
- An online track shows in every added playlist that holds it, because a playlist must look complete. All rows of the track share one review state, and counts include the track once. Review goes on in the playlist where the user opened the track.
- On desktop, YouTube and Spotify always show. One button on the online heading adds a link of either service. Android shows a service only when it has tracks.
- Review tree search matches folder names, titles, artists, albums, and paths. It keeps the spaces that the user types. Folders show matching and total track counts. Selecting a folder during a search selects only its matches.

The player of Review shows the thumbnail of a video. A local video without artwork shows one of its frames. On Linux, a short-lived helper process reads that frame, because the webview copies only noise when a graphics card decodes the video, and because decoders keep memory in the process that used them. A local video then plays in the same place, in its own shape from a square to a wide rectangle. A YouTube video keeps its thumbnail, because it plays in the browser tab. On desktop, the lists of playlists and Sources show a small frame in the same case.

A person finds a skipped part by ear, because nobody knows the exact times of a cut. The editor is therefore a dialog with its own player. A button in Review and the track menus of a playlist and of Sources open it. Review goes on with the track when the dialog closes.

- The person chooses the parts to keep, at most three, and playback skips the rest. The track stores only what it skips.
- One button beside play starts a kept part at the exact moment of the player, and one ends it there.
- A cut applies at once, in the editor and in Review. The player cannot reach a skipped part, as [playback](playback.md) describes. After a new end, the player goes back one second, so the person hears the cut.
- To skip a middle part, the person ends a part, adds another one with the plus button, and starts it at a later moment.
- The person can drag the edges on the timeline. An edge that is dragged over a skipped part plays it again, and two parts that meet become one.
- Changes save on their own. A failed save shows its error in the editor.
- The option is hidden for a track that the device cannot play, such as a YouTube track on Android.

Opening the builder does not interrupt current playback unless Review autoplay is on. Review playback suspends the prior player source, queue, position, and play state, and returning to the player restores them. Explicit playback of another playlist, or Calendar or Focus automation, replaces the suspended state instead. YouTube and Spotify durations learned during playback are stored and used at once.

## Playlist management

Built-in and custom playlists share one stored order. Reordering works with pointer, touch, and keyboard. A failed save restores the prior order and reports the error. Unavailable built-in actions stay visible with an explanation.

An open playlist has the same header as Sources, with the search at the right. Back and forward move through the playlists that the user opened. Refresh reads again the sources that hold the tracks of the playlist, and asks first when a source is online.

## Sources explorer

Sources is a library explorer, not a configuration dashboard.

- The top level lists a local music group for each device of the vault (see [library and sources](library-and-sources.md)), then YouTube, then Spotify. On Android, an online service shows only when the library has items of it.
- A group is marked when its device links no folder yet.
- Only this device's group can add a folder. On desktop, each of its folders shows where it lives on disk.
- Selecting a root, collection, or folder shows its children and tracks.

- Local music mirrors each connected folder's structure without copying or changing files. A fresh vault tries to connect the operating system Music folder. When none is found, the player offers to choose one, and the builder opens only after a folder is chosen.
- On desktop, one dialog takes the links of both services. It keeps one size while its content changes. Before a link it shows how online music plays in the browser, and a Spotify link shows how the browser reads the songs.
- YouTube takes videos and playlists, also from YouTube Music links. A video link that names an automatic radio or mix adds only the video, because that list has no page to read. Playlists keep their own collection, and single videos go to Saved videos. A link preview shows the thumbnail and the list before the user adds it. The name of a single video comes from YouTube's keyless metadata, and the names of a playlist and its videos come from the browser.
- Spotify takes songs and playlists, also from the short `spotify.link` addresses that phones can copy. Single songs go to Saved songs, and all names come from the browser.
- One failed video never blocks a playlist. Refreshes keep metadata already resolved and any terminal resolution state. Only playback asks to resolve a video again.

Activating a track starts a normal player queue for that source branch. Refresh applies to the selected root or collection. Each source row can remove the source and, when its folder is missing or has issues on this device, repair it. A local source takes its name from its folder and cannot be renamed.

Removal names its scope and consequence explicitly. Disconnecting one device path is distinct from removing a source or unused tracks. Source health shows as an attention marker, with detailed repair in the Needs attention dialog.

## Accessibility

Review, playlist navigation, membership selection, reordering, filters, item menus, and playback are keyboard reachable. Drag operations have keyboard equivalents with live announcements. Responsive layouts keep destination labels instead of unlabeled icons. Blocking builder workflows (setup, edit, delete, repair, relink, refresh, import, export) use the shared app-level dialog, which traps and restores focus and closes with Escape when safe.
