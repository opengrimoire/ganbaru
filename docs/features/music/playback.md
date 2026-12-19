# Music playback

This document covers the native Music session, transport and queue, resume, each platform backend, YouTube, and error recovery.

## Native session owner

One Rust-owned Music session per device owns the active source, queue, eligibility, listening records, and playback boundaries. The Music panel, title bar, tray, media keys, and Calendar and Focus automation all send commands to it. Browser media (YouTube and local video) only report what they observe and run the session's effects. They never choose the next track.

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
- **Shuffle** plays a randomized pass through eligible tracks without repeats, then repeats. It ignores Mix frequency and never changes stored order.
- **Mix** is ongoing weighted selection with replacement. Frequency weights are 0.5, 0.75, 1 (Normal), 1.5, and 2. The last five distinct selections get a soft penalty, so an immediate repeat is possible but uncommon. Mix never learns from skips or silently changes preferences. Playlist repeat does not apply in Mix.

The queue skips snoozed, disabled, missing, or unavailable items with an explainable reason. Selecting an inactive queue item starts it from its membership start.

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
- Ad hoc path or URL sources are transient and are not saved.
- Resume respects membership start and end boundaries. Changed or unsupported media is reported as recoverable.

Windows show the native session state and cannot replay old queue intent. A vault change clears the state they show.

Only the primary window plays browser media. Detached windows show the session and send commands without creating another player. When the primary window is not available, native audio continues, but browser playback pauses and says why. It stays paused when the window returns.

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

## YouTube playback and redesign gap

YouTube plays through an embedded IFrame player on a host page that supplies the required embedding context. Desktop uses a token-gated loopback host, and Android uses a separate native WebView. Embedding failures and owner restrictions are shown explicitly.

- A YouTube item is eligible unless it is known to be embedding-blocked or unavailable.
- Resolution state replicates with the library, so a video resolved on one device plays on another with no refresh.
- Playlist counts and review issues use the same rule.
- If the queue reaches a YouTube item while its host window is unavailable, playback pauses on it. The session does not skip it or promise background YouTube playback.

The current presentation disables pointer input on the embedded frame and places a transparent Ganbaru hit target over it. [YouTube Required Minimum Functionality](https://developers.google.com/youtube/terms/required-minimum-functionality) forbids overlays over the embedded player, so this is an unresolved redesign gap and must not be described as compliant. A redesign must keep usable Ganbaru controls without covering required player interaction, and be reviewed against the current policy. The gap never justifies scraping, proxying, downloading, or bypassing embedding restrictions.

## Errors and recovery

Errors tell apart missing permission, missing file, unsupported format, decode failure, network failure, embedding restriction, and unavailable source. Retry never duplicates queue items or revives a stale source.

When part of a playlist is unavailable, the player continues with the playable tracks and quietly marks the others. A non-empty playlist with no playable tracks links to its review workspace. Selecting an empty playlist does not interrupt current playback.

## Accessibility

Transport controls have stable accessible names and keyboard operation. Text and state convey media status, not motion alone. Fullscreen and compact surfaces keep an exit path and do not trap focus.

## Acceptance

Manual desktop checks live in [Music desktop acceptance](../../testing/music.md). Android checks live in the [Android acceptance matrix](../../testing/android.md#music).
