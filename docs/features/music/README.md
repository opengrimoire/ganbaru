# Music

Music plays local media, YouTube, and Spotify, organizes playlists, reviews new tracks, plays soundscapes, and selects a soundtrack for each Focus phase. It supports focus without classifying a listener's music as productive or distracting.

## Current scope

| Capability | Status |
| --- | --- |
| Native app-level player with queue, order modes, repeat, volume, and resume | Implemented; physical platform acceptance pending |
| Canonical local, YouTube, and Spotify library, refresh, repair, artwork, search, and JSON/M3U8 transfer | Implemented |
| Playlist membership settings, review, snooze, and playlist management | Implemented |
| Desktop local audio, local video, soundscapes, tray, title-bar, and hardware controls | Implemented with platform codec limits |
| Desktop YouTube and Spotify in browser tabs that the Chromium extension controls | Implemented in source; physical acceptance pending |
| YouTube and Spotify on Android | Deferred |
| Android selected-folder local audio through Media3 | Implemented in source; release validation pending |
| Android soundscapes with background playback and copied local loops | Implemented in source; physical acceptance pending |
| Project and Calendar event phase soundtrack assignments | Implemented |
| Work-environment and sleep-alarm automation | Planned |

## Sources

Ganbaru plays local media that the user selects. On desktop, it also plays [YouTube and Spotify in browser tabs](playback.md#online-playback). Music files stay in the user's own library. The vault stores library identity, playlists, settings, and playback state, never copies of the media.

Ganbaru does not use the Spotify Web API, because its access rules do not fit a local open-source product. Spotify plays on its own website instead, with the account of the user.

## Player model

Playback belongs to one native session per device, not to the visible Music panel. Closing the panel keeps the queue, source, position, and appropriate background playback alive, and reopening it reconnects to the same state. The player can open above any tab, and the playlist builder opens as a modal over it.

- Phones show the builder full screen and the player as a page above the bottom bar, with options in bottom sheets.
- On phones and in narrow windows, Review shows its folder tree in place of the playlist list and opens playlists from an Add to playlist bottom sheet.
- The phone player has no volume control, because the phone's buttons set the Music volume. It shows a chip to unmute while muted.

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
