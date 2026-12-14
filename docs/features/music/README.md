# Music

Music provides persistent local and YouTube playback, playlist organization, review, soundscapes, and phase-based soundtrack automation. It supports focus without classifying a listener's music as productive or distracting.

## Current scope

| Capability | Status |
| --- | --- |
| Native app-level player with queue, order modes, repeat, volume, and resume | Implemented; physical platform acceptance pending |
| Canonical local and YouTube library, refresh, repair, artwork, search, and JSON/M3U8 transfer | Implemented |
| Playlist membership settings, review, snooze, and playlist management | Implemented |
| Desktop local audio, local video, YouTube, soundscapes, tray, title-bar, and hardware controls | Implemented with platform codec limits |
| Android selected-folder local audio through Media3 | Implemented in source; release validation pending |
| Android soundscapes with background playback and copied local loops | Implemented in source; physical acceptance pending |
| Project and Calendar event phase soundtrack assignments | Implemented |
| Work-environment and sleep-alarm automation | Planned |
| YouTube player presentation that complies with embedding policy | Redesign required |

## Sources

Ganbaru plays local media selected by the user and YouTube through an embedded player. Music files stay in the user's own library; the vault stores library identity, playlists, settings, and playback state, never copies of the media.

Spotify is unsupported because its integration model does not fit a local open-source product. This is a product boundary, not a statement about current quotas.

## Player model

Playback belongs to one native session per device, not to the visible Music panel. Closing the panel keeps the queue, source, position, and appropriate background playback alive; reopening reconnects to the same state. The player can open above any tab or, on desktop, in a [workspace tab](../workspace-tabs.md#quick-notes-and-music) of its own, and the playlist builder opens as a modal over the player, which stays open behind it; one header holds the back-to-player button and a tab per view, and only Review keeps a side panel with its folder tree. Phones show the builder full screen with the same header; there, and in narrow windows, Review puts the folder tree in the playlist list's place and opens playlists from an Add to playlist bottom sheet. Phones show the player as a page above the bottom bar, with large artwork or video, transport within thumb reach, the queue in place of the player, and every option as a bottom sheet; it has no volume control, because the phone's buttons set the Music volume, and shows a chip to unmute while muted.

## User control

Ganbaru does not infer whether a track is distracting. The user chooses playlists, membership settings, snoozes, and phase behavior. Listening statistics support recency and frequency behavior without becoming a productivity score.

## Documentation map

- [Library and sources](library-and-sources.md)
- [Playback](playback.md)
- [Soundscapes](soundscapes.md)
- [Playlists and review](playlists-and-review.md)
- [Automation](automation.md)
- [Android native services](../../platforms/android/native-services-and-data.md)
- [Desktop tray](../../platforms/desktop/tray.md)
