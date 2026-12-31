# Music library and sources

The Music library records media from local folders and from YouTube and Spotify links. Media files stay where the user keeps them. The library, sources, and playlists sync, and a playlist can also [sync its local files](#synced-files). Folder bindings and availability stay on each device.

## Canonical model

SQLite owns canonical media items, source collections, local roots and locations, playlist memberships, skip ranges, review state, snoozes, listening statistics, and playback state. A media item is stable content identity. Locations and source collections say where it can be found now. Playlist membership says how it behaves in one playlist. This separation lets a file move or a source go offline without losing authored choices.

## Local sources on desktop

The user selects a folder, and the app scans supported audio and video files without moving them.

- Scans read folders in bounded batches, are deterministic and cancellable, and skip symbolic links inside the folder.
- A scan or relink scan stops with an error past two million files and folders, so a whole disk picked by mistake cannot run unbounded. A stopped scan does not mark unseen media missing.
- A newer scan safely supersedes an older one.
- A cancelled, superseded, or interrupted scan never marks media missing or replaces the last snapshot. A scan running when the app closed ends as cancelled the next time the vault opens.

The library stores a stable root plus a relative location and file metadata, to detect moved, missing, changed, or ambiguous media. Refresh keeps user-authored title, artist, album, artwork, review, snooze, and playlist choices when it can still establish identity.

- Refresh is incremental on desktop and Android. A file whose stored size and modification time both match is only marked as seen. Only new or changed files are inspected and rewritten.
- On desktop, a refresh also reads the duration of an unchanged file that has none stored.
- On desktop, a refresh looks again for a cover for unchanged files without an embedded one, because nearby images can change.
- A file that moves or gets a new name inside its folder keeps its track, playlists, and history when a refresh recognizes it.
- Missing files stay visible with a repair path. Relinking previews its effect, can be cancelled, and never silently binds ambiguous matches.

The folder chosen for a root is device-local state, not vault data. A root without a folder on this device, or whose folder is gone, shows a choose-folder action instead of an empty list, and Refresh offers the same action. A root never linked here is bound directly and scanned. A moved folder goes through relink, which also binds the replacement folder. Folders, replacement files, and layer audio files come from the native picker on this device.

### Across devices

- Every device records which roots it has a folder linked for, and that record replicates.
- Sources lists local music in one group per desktop and phone of the vault, even one that links no folder yet. Each group uses the device name from Settings > Sync ("Local (Laptop)", with "(this device)" on this one) and cannot be renamed. Only this device's group adds folders.
- A root linked on several devices shows under each of them. A root that no device links stays under this device. Tracks whose folder the library no longer has list under Unlinked files.
- A root linked only on another device shows as Not on this device with a Choose folder action. Its tracks are listed but do not play here.
- When synced changes bring new or changed locations for a root bound on this desktop, the app refreshes that root shortly after. On Android, availability catches up at the next refresh of that source.

### Synced files

A playlist with local tracks can sync their files, so the tracks play on devices that link no folder for them. The choice is off by default. The dialog that edits a playlist holds it.

- Turning it on first shows the number of tracks and the current size on each device, and says that the size grows with the playlist. It also shows how much already syncs with other playlists, and what does not sync.
- Turning it off removes the received copies from the other devices, unless another playlist still syncs the track. The user's own files are never touched.
- The choice belongs to the playlist, so it applies to every device of the vault. A duplicated playlist starts with the choice off.
- Each track has one copy per device, however many playlists contain it.
- A desktop shares the user's file in place and stores no second copy. Android shares a copy in the vault, because the system gives access to documents, not to files.
- Only audio files of at most 64 MiB sync. Videos and larger files stay on their device.
- Copies travel between the user's devices on the local network, after all other files. They never pass through a relay, and backups leave them out. Reason: they are large, and the original stays with the user.
- A device stops receiving copies when less than 1 GiB of free space would remain.
- When the shared file changes, the device that shared it publishes the new version. A second device with a different file for the same track never replaces it.

The file of a linked folder plays first. A received copy plays when this device has no file of its own for the track.

## Local sources on Android

Android uses the system directory-tree picker and keeps the granted read permission. It stores the tree identity plus relative document identities, and never creates desktop-style absolute paths. Scans are bounded by item count and depth and run off the main thread. The user repairs a lost permission by selecting the folder again. Android currently supports audio only, not local video.

## YouTube sources

On desktop, users can add YouTube video and playlist links. Playlist links resolve into canonical video items, so Ganbaru owns queue order without a YouTube Data API key.

One native reader decides what a typed link and an M3U8 line lead to. It does not use the network. A link without `https://` works too.

- A single video resolves through the keyless oEmbed metadata of YouTube.
- A playlist resolves in the browser. The [extension](../distractions/browser.md#music-tabs) opens the playlist in a short-lived tab, reads the list that the page shows, and closes the tab. Reading a playlist therefore needs a connected browser.
- One read returns at most 200 videos. A list with fewer entries than its total adds and updates items but never removes one.
- A video is resolving, ready, or unavailable. Missing metadata keeps a stable fallback label.
- A video whose owner blocks embedding is a normal playable video. The keyless metadata omits its name, so the video gets its name when it first plays.

Ganbaru never extracts streams, proxies media, impersonates clients, or uses download tools. The recovery action opens the video on YouTube.

## Spotify sources

On desktop, users can add Spotify song and playlist links. Every Spotify name comes from the page in the user's browser, so adding a link needs the extension with its Spotify access.

- A short `spotify.link` address does not say what it leads to. Ganbaru asks Spotify for the real address once, without the browser, and then reads that page like any other link. When Spotify names no address, the dialog asks the user to open the link and paste the address it leads to.
- The extension reads a page only when the user adds or refreshes that link. It never reads on a schedule, and it reads one page at a time.
- Spotify draws the rows of a playlist only in a visible tab. The playlist therefore comes to the front while the extension reads it, and then the user's tab returns.
- The add dialog explains this when a Spotify link is typed, and shows how many songs are read during a read. Closing the dialog stops the read and closes the tab.
- A read waits while its page is out of view. When a read stops before the last song, the preview says why and offers to read again. Refreshing a saved playlist shows the same progress, reason, and retry in Sources.
- The user can scroll the page during a read. If the user searches in the playlist or sorts it, the read continues only when the first list is back, and otherwise ends as incomplete.
- One read returns at most 5,000 songs. An incomplete read adds and updates songs but never removes one.
- A playlist cannot be read while Spotify plays, because a second page would stop the music. A single song is then added without its name, and gets it when it first plays.
- Podcast episodes are not songs, so a playlist read leaves them out.

## Online sources on Android

Android keeps synced YouTube and Spotify items and their playlist memberships, but does not play, add, or refresh them. The queue skips them and says that they play on the computer.

## Artwork and metadata

Artwork comes from a cover the user chose, then the picture embedded in the file, then an image near the file. Missing or invalid artwork never prevents playback.

- Embedded pictures are read from ID3v2, FLAC, MP4, Ogg, APEv2, WAV, and AIFF tags, front cover first. WMA tags and MKV attachments are not read.
- On desktop, the nearby search covers the file's folder, artwork subfolders such as `Scans` or `Booklet`, and parent folders up to the source root. An image named after the track, or with a common cover name, wins. An image named after another media file is left to that file.
- When no image exists, a copy of the same track in a format folder such as `FLAC` can lend its embedded picture.
- The search follows symbolic links and reads each resolved folder once, with a cap. A sidecar counts only when its contents start with a supported image signature. Stored sidecar paths that are absolute, rooted, or contain `..` are refused.

An artwork override is a copy of the picked image under `assets/music/artwork/`, named by its content digest. The item stores only that managed reference, never a device path, so the override syncs with the library. Only PNG, JPEG, WebP, and GIF files up to 10 MiB and within the shared image dimension limits are accepted. Sidecars stay with the music.

Stored title, artist, and album text is capped at 500 characters, and longer tag or import text is truncated. A crafted file or transfer therefore never blocks a scan or bloats the library.

A Spotify playlist shows its own cover in the link preview and in Sources. The app learns the cover when it reads the playlist, so a refresh adds or updates it. A YouTube playlist, and a Spotify playlist without a cover of its own, shows the picture of its first item.

YouTube thumbnails and Spotify covers stay in a size-bounded, device-local cache outside the vault that expires within 30 days. They are excluded from vault backups and transfers. YouTube's rules forbid altering a thumbnail, so the app shows it whole and never crops it. The app uses the 16:9 pictures that YouTube publishes, because the 4:3 ones carry black bands.

## Source health

Sources report refresh state, availability, missing permission, missing files, ambiguous matches, unsupported media, and unavailable videos. Refresh and relink belong to source management and do not repeat on every playlist. Repair never removes playlist membership or authored metadata because a source is temporarily offline.

Needs attention is one dialog that lists the tracks that cannot play on this device. The app cannot know if the user deleted a file, moved it, or disconnected its drive, so the user decides for one track, several tracks, or all of them:

- Use the new location, when a refresh found the same file in another place.
- Find the file, or relink the folder, when the app did not find it.
- Remove the tracks from the library. The app asks for confirmation, names the playlists that lose the tracks, and applies the removal on every device.

## Search

Search is a rebuildable index over titles, artists, albums, source collections, relative locations, and playlist metadata. Indexed text is never authoritative.

## Import and export

Ganbaru exports and imports playlists as versioned JSON and as M3U8. Transfers carry source identity, playlists, membership configuration, and user-authored metadata, never media bytes.

- JSON keeps logical roots and source identities, never device-local absolute paths or Android content URIs. Imports require the current format, including every current playlist field. Unsupported membership kinds are skipped with diagnostics. Malformed supported records fail validation.
- M3U8 knowingly loses weights, snoozes, assignments, listening signals, and focus guidance. Relative M3U paths can map to a selected Android root. Android exports omit content URIs because they are not portable paths. M3U paths match library locations literally, with either path separator, and case-insensitively on Windows roots.
- Parsing, matching, preview, and export assembly run natively. Previews return counts, mapping requirements, and bounded diagnostics instead of loading the whole library into the WebView. Unsafe relative paths cannot escape their logical root.
- An import commits against the reviewed library revision. Relevant changes since review require another review. The import and its action receipt commit together, so a retry of an uncertain result never duplicates playlists.
- Exports read one consistent SQLite snapshot.
- Transfers are bounded: currently 8 MiB, 500 playlists or roots, and 10,000 memberships, plus a shared read allowance. Exceeding a limit fails explicitly. A library is never silently truncated.

Android uses the bounded system document picker and Downloads adapter.

## Privacy

Local file names, paths, listening history, and playlist choices stay local. YouTube receives metadata and thumbnail requests from the app, and Spotify receives cover requests. Both also receive what a normal visit sends when a song plays or a page is read in the browser. The browser uses its own sessions, so songs can appear in the history of the signed-in account. Ganbaru adds no analytics around them.
