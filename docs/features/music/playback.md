# Music playback

This document covers the native Music session, transport and queue, resume, each platform backend, YouTube and Spotify, and error recovery.

## Native session owner

One Rust-owned Music session per device owns the active source, queue, eligibility, listening records, and playback boundaries. The Music panel, title bar, tray, media keys, and Calendar and Focus automation all send commands to it. Local video in the webview and the browser tabs only report what they observe and run the session's effects. They never choose the next track.

Playback is native because it must survive closed panels, suspended WebView JavaScript, detached windows, and vault replacement, and automation must not race a second frontend decision.

Status: implemented in source. Physical desktop controls and Android background, Activity destruction, and lock-screen behavior still need acceptance before release readiness is claimed.

Key rules:

- Closing a visible panel does not stop playback. Explicit stop, end of queue, an automation decision, application exit, or a platform lifecycle boundary can.
- A retried command never runs twice.
- Snooze and preference changes ask the session to update the queue. Surfaces never send their own Next or Pause from stale state.
- Automatic soundtrack selection (Calendar and Focus) is native. See [Music automation](automation.md) for precedence and ownership.
- Startup never replays an automatic selection from saved state. Only a freshly started phase or an explicit manual action can start it.
- Obsolete work, such as a source for an ended phase, never becomes audible.

## Vault lifecycle

A vault change stops new playback at once. The session then pauses, stops its backend, and releases the vault within a bounded time. Reactivating a vault rereads it without resuming playback. Focus and Music share these lifecycle rules.

## Transport and queue

The player supports play, pause, previous, next, seek where the backend supports it, volume, mute, one playback-order control, and playlist repeat. The main player has no speed control. Playlist membership rate overrides still apply.

On desktop, the Music volume is an app volume apart from the system volume. On Android, the phone's media volume is the Music volume, so the hardware buttons set it. Mute stays an app control. Devices where apps cannot change the volume keep the app volume. Soundscapes play relative to the Music volume (see [Soundscapes](soundscapes.md)).

Playback order has three exclusive modes:

- **In order** follows stored playlist membership order.
- **Shuffle** plays a randomized pass through eligible tracks without repeats, then repeats. Each pass starts with the half of the tracks that the user has not heard for longest, on any device. Without this rule, a queue that starts over at each Focus phase would repeat some tracks and miss others. Shuffle ignores Mix frequency and never changes stored order.
- **Mix** is ongoing weighted selection with replacement. Frequency weights are 0.5, 0.75, 1 (Normal), 1.5, and 2. The last five distinct selections get a soft penalty, so an immediate repeat is possible but uncommon. Mix never learns from skips or silently changes preferences. Playlist repeat does not apply in Mix.

The queue skips snoozed, disabled, missing, or unavailable items with an explainable reason. Selecting an inactive queue item starts it from its membership start. A skipped part that reaches the end of the track finishes it, so the next track starts.

A skipped part cannot be reached. Seek bars mark it. A seek into it goes to the nearest position that plays: the start of the next kept part, or one second before the end of the previous one. A relative seek, such as 10 seconds forward, counts only the time that plays. The same rules apply to media keys and to the lock screen.

### Track preferences

Track preferences hold Mix frequency and Snooze with one shared scope: the playing playlist when the track belongs to it, otherwise Everywhere.

- Everywhere Snooze applies across playlists. Everywhere frequency updates every current membership of the track.
- Frequency is disabled when the track has no memberships.
- A frequency change applies at once and does not interrupt the current track.
- Snooze offers 1 day, 1 week, and 1 month. Selecting the active duration again removes the snooze.
- Snoozing the playing track skips it when the scope applies to the current queue, and pauses if nothing else can play.

The current-track playlist button edits the track's memberships as a draft that Save applies together, and can open Review on that track. [Playlists and review](playlists-and-review.md) owns membership settings.

## Resume and projections

Playback position, queue context, and status persist so that a late save from an older source cannot overwrite newer state. Source changes commit at once, and position is saved periodically.

Saved playback state belongs to one device. It holds only portable item and membership identifiers, never file paths or Android content URIs. A copied vault may carry another device's state, but it never becomes this device's live session. Each device restores its own state paused.

- After an app launch, the queue continues on the next track from its start, in the saved playback order. A finished queue starts over. Previous returns to the track that was playing.
- Reopening a vault during the same run, such as after a vault switch, keeps the saved track and position.
- Ad hoc path or URL sources are transient and are not saved. A Review preview is not saved either: the saved state keeps the queue that played before Review.
- Resume respects membership start and end boundaries. Changed or unsupported media is reported as recoverable.

Windows show the native session state and cannot replay old queue intent. A vault change clears the state they show.

Only the primary window plays local video. Detached windows show the session and send commands without creating another player. When the primary window is not available, native audio, YouTube, and Spotify continue, but local video pauses and says why. It stays paused when the window returns.

## Desktop local audio

Desktop local audio uses a Rust audio backend for MP3, FLAC, AAC or ALAC in MP4/M4A, OGG Vorbis, and WAV/PCM. Unsupported formats fail explicitly. Tray and operating-system controls reach the native session directly.

Decode errors and invalid sources may advance the queue. Device, seek, and uncertain failures keep the selected item and position as an interruption. Play then reloads that selection.

## Local video

Desktop local video uses the platform WebView media stack, so codec support follows the installed WebView. An app-owned, token-gated loopback source serves only registered files. Ganbaru ships no separate native video framework without measured evidence that the WebView path is inadequate. A video that decodes no frame within about 20 seconds fails with a visible error and is skipped.

## Android playback

Android local audio uses ExoPlayer inside a Media3 session service. The service owns background playback, audio focus, the media notification, headset disconnection, lock-screen controls, and trusted system controllers.

- Rust still owns queue selection and membership boundaries. Kotlin keeps no competing queue, and trusted controllers can send only transport commands.
- The media notification shows the library title, artist, and album, including user edits. The file's tags and artwork fill anything the library leaves empty. It offers play and pause, previous, next, and seeking.
- The service rechecks the vault and the Focus phase before it runs an effect, so stale work cannot start after a vault change, phase change, or service restart.
- A slow file open or a service restart is an interruption that keeps the selection, not a failed-track skip.
- A pause holds even when the player reports playing late.

See the [Media3 background playback contract](https://developer.android.com/media/media3/session/background-playback) and [Android native services](../../platforms/android/native-services-and-data.md).

## Online playback

On desktop, YouTube and Spotify play on their own websites, in one pinned tab of the user's browser for each service. The [Chromium extension](../distractions/browser.md#music-tabs) controls these tabs for the native session. The app shows the picture, the title, and its own controls, and never a page of the service. Only one of the tabs plays at a time. Android does not play YouTube or Spotify.

This design replaces an embedded player. YouTube's rules for embedded players forbid covering or disabling their controls, and an embed cannot play videos whose owner blocks embedding. A normal tab keeps the whole page, with its ads and controls, as YouTube made it.

### Limits that protect the user

- Ganbaru never skips, blocks, mutes, or speeds up an ad. The player shows that an ad plays, and a new position waits until the ad ends. The volume that the user sets applies to the whole tab, ads included.
- Ganbaru never downloads, proxies, or extracts a stream, and never calls private endpoints of a service.
- The extension uses only the media element of a YouTube page and the visible controls of a Spotify page. It does not imitate a person and does not hide itself from the page.
- When YouTube asks if the user still watches, its pause stays a pause.

A service can change its page or its rules, so this playback is best effort. No design can promise that a service accepts it.

### Spotify songs

- The Spotify tab stays open from song to song. The extension opens the next song inside the page, without a reload.
- The extension changes the song about two seconds before the end, because Spotify then starts a song of its own.
- Song time comes only from the position that the page shows, so another playback speed in the browser keeps it correct.
- Spotify has no speed control, so the speed setting does not apply to its songs.

### When the tab cannot play

An online entry needs a supported browser with the extension and an internet connection. Problems with that connection are never saved as a problem of the video or song. Each service has its own state, so a problem of one never stops the other.

- When the player becomes unavailable during an online entry, the session continues with the next track that can play. It stops with an explanation when the queue has none.
- The queue skips every entry of that service until its player is available again.
- When playback is paused, the session stays on the entry and shows the problem.
- When the user selects an online entry while its player is unavailable, current playback continues and the player says what is missing.
- When a video or song itself is unavailable, the session advances and marks it.
- When YouTube wants a sign-in for one video, the session advances and does not mark the video.
- When the browser is signed out of Spotify, the entry waits and the player offers **Show Spotify tab**, where the user can sign in.
- When an entry makes no progress for about 25 seconds, the session treats it as a player problem and waits a minute before it tries that service again. Ads do not count.

### Turning on a service

The user turns on YouTube music and Spotify music with separate switches in the popup of the extension. The browser then asks for access to that service. The app cannot do this itself, because the browser accepts only a click in the extension. The app shows the way instead, and never opens a page in the browser for it.

- The welcome tour has a step for it, right after the extension step. When no extension has ever connected, the step says to do it after the installation.
- The add dialog shows the same guide below its link field while the service of the link has no access, or while no service has it and there is no link. A single YouTube video needs no access to be added. YouTube playlists and all Spotify links need it.
- When an online entry needs the access, the player offers **Turn on**, which opens the guide. The entry starts by itself after the access is on.

### The tabs

- The browser loads no media in a hidden tab that never played any. The tab therefore comes to the front when it opens and stays there until its first video or song plays. Then the user's tab returns.
- Some browser profiles want one click on the page before they allow sound, and a minimized browser loads no video. The player then offers **Show YouTube tab** or **Show Spotify tab**, which also restores the window.
- Play, pause, and seek in the tab also change the session. Closing the tab is a pause.
- A tab closes after 10 minutes without playback, because a video page uses about 300 MB of memory. The next play opens it again at the same position.
- The tabs close when the app exits, and pause when the connection breaks.

## Errors and recovery

Errors tell apart missing permission, missing file, unsupported format, decode failure, network failure, unavailable browser player, and unavailable source. Retry never duplicates queue items or revives a stale source.

When part of a playlist is unavailable, the player continues with the playable tracks and quietly marks the others. A non-empty playlist with no playable tracks links to its review workspace. Selecting an empty playlist does not interrupt current playback.

## Accessibility

Transport controls have stable accessible names and keyboard operation. Text and state convey media status, not motion alone. Fullscreen and compact surfaces keep an exit path and do not trap focus.

## Acceptance

Manual desktop checks live in [Music desktop acceptance](../../testing/music.md). Android checks live in the [Android acceptance matrix](../../testing/android.md#music).
