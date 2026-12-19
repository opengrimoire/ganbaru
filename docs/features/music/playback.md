# Music playback

This document covers the native Music session, transport and queue, resume, each platform backend, YouTube, and error recovery.

## Native session owner

One Rust-owned Music session per device owns the active source, queue, source generation, eligibility, listening records, and playback boundaries. The Music panel, playlist builder, title bar, tray, media keys, and Calendar and Focus automation all send commands to it. Browser media (YouTube and local video) are frontend adapters that report observations and run generation-tagged effects. They never choose the next track.

Playback is native because it must survive closed panels, suspended WebView JavaScript, detached windows, and vault replacement, and automation must not race a second frontend decision.

Status: implemented in source. Physical desktop controls and Android background, Activity destruction, and lock-screen behavior still need acceptance before release readiness is claimed.

Key rules:

- Closing a visible panel does not stop playback. Explicit stop, end of queue, an automation decision, application exit, or a platform lifecycle boundary can.
- Commands serialize through one bounded owner. Checkpoints, listening outcomes, and action receipts commit together before decoder effects are published. A retried command with the same action identity never runs twice.
- Snooze and preference changes ask the owner to reconcile the queue. Surfaces never send their own Next or Pause from a stale snapshot.
- Automatic soundtrack selection (Calendar and Focus) is native. See [Music automation](automation.md) for precedence and ownership.
- The owner records automatic soundscape intent apart from manual intent. Startup shows the actual native output and never replays an automatic selection from a saved flag. Only a freshly accepted phase or an explicit manual action can start it.
- Before audible output, source preparation rechecks phase, state version, vault lifecycle revision, and expiry, so obsolete work cannot become audible.

## Vault lifecycle

A vault change revokes new playback admission at once. The owner then has a bounded time to pause, stop its backend, and release its database context. A snapshot bootstrap waits for acknowledged shutdown of music and soundscapes, or reports a timeout. A newer resume always wins over an older queued freeze. Reactivation rereads the authorized vault without resuming playback. Focus and Music share these lifecycle revision rules.

## Transport and queue

The player supports play, pause, previous, next, seek where the backend supports it, volume, mute, one playback-order control, and playlist repeat. Queue identity stays stable across source transitions, so controls never briefly target the previous item. The main player has no speed control. Playlist membership rate overrides still apply.

On desktop, the Music volume is an app volume apart from the system volume. On Android, the phone's media volume is the Music volume, so the hardware buttons and system controls set it, and Music plays at full app volume beneath it. Mute stays an app control. Devices where apps cannot change the volume keep the app volume. Soundscapes play relative to the Music volume (see [Soundscapes](soundscapes.md)).

Playback order has three exclusive modes:

- **In order** follows stored playlist membership order.
- **Shuffle** plays a randomized pass through eligible tracks without repeats, then repeats. It ignores Mix frequency and never changes stored order.
- **Mix** is ongoing weighted selection with replacement. Frequency weights are 0.5, 0.75, 1 (Normal), 1.5, and 2. The last five distinct selections receive a soft penalty, so an immediate repeat is possible but uncommon. Mix never learns from skips or silently changes preferences. Playlist repeat does not apply in Mix. Source queues use the same recent-repeat guard with equal weights.

The queue skips snoozed, disabled, missing, or unavailable items with an explainable reason. Selecting an inactive queue item starts it from its membership start. Selecting the active item toggles play and pause where the surface shows that.

### Track preferences

Track preferences hold Mix frequency and Snooze with one shared scope: the playing playlist when the track belongs to it, otherwise Everywhere.

- Everywhere Snooze applies across playlists. Everywhere frequency updates every current membership of the track.
- Frequency is disabled when the track has no memberships. Preferences can be set while another order mode is active.
- A frequency change applies at once, reverts on failure, and does not interrupt the current track.
- Snooze offers 1 day, 1 week, and 1 month. Selecting the active duration again removes the snooze.
- Snoozing the playing track skips it when the scope applies to the current queue, and pauses if nothing else can play.

The current-track playlist button edits the track's memberships as a draft that Save applies together, and can open Review on that track. [Playlists and review](playlists-and-review.md) owns membership settings and the snoozed-row clock.

## Resume and projections

Playback position, duration, status, queue context, and source generation persist with monotonic ordering, so a late save from an older source cannot overwrite newer state. Source transitions and listening outcomes commit at once. Position is checkpointed periodically.

Checkpoints are keyed by local device identity. They hold only portable item and membership identifiers, bounded navigation history, selection, and playback settings, never resolved file paths, Android content URIs, or decoder handles. A copied vault may carry another device's checkpoint, but it never becomes this device's live session. Each device restores its own checkpoint paused.

- After an app launch, the queue continues on the next track from its start, in the saved playback order. A finished queue or shuffle pass starts over. Previous returns to the track that was playing.
- Reopening a vault during the same run, such as after a snapshot bootstrap or a vault switch, keeps the saved track and position.
- A restart is not an interruption. The first Play reloads the restored selection, including browser sources restored before their host was available.
- Ad hoc path or URL sources are transient and create no portable checkpoint.
- Resume respects membership start and end boundaries and never resumes an ended item as paused. Changed or unsupported media is reported as recoverable, not seeked blindly.

WebViews receive small notices, then read retained, ordered frames through typed commands. Each window has at most one unacknowledged frame.

- Reading or acknowledging a frame again after a lost response cannot replay queue intent.
- An expired frame cannot start browser playback.
- Vault replacement or a changed native context revokes retained frames and sends a terminal invalidation.
- After an invalidation, the frontend drops pending browser work and old presentation before it subscribes to the new context.

Only the configured primary window hosts browser decoders. Detached windows show snapshots and send native commands without creating another player. Losing the primary host does not stop native audio. Browser-owned playback pauses with an explicit unavailable-host state, and stays paused when the host returns.

## Desktop local audio

Desktop local audio uses a Rust audio backend for MP3, FLAC, AAC or ALAC in MP4/M4A, OGG Vorbis, and WAV/PCM. Unsupported formats fail explicitly. The native session observes decoder position and completion apart from the WebView. Tray and operating-system controls reach the same owner directly.

Decoder operations run one at a time with a bounded wait. A timed-out operation blocks new ones until it finishes, and they fail explicitly meanwhile, so slow I/O cannot pile up work. A late cancelled result stops its prepared decoder.

Decoder and invalid-source errors may advance the queue. Worker, device, seek, expired-authority, and uncertain-delivery failures keep the selected item and position as an interruption. Explicit Play then reloads that selection instead of trusting an unknown decoder.

## Local video

Desktop local video uses the platform WebView media stack, so codec support follows the installed WebView. An app-owned, token-gated loopback source serves only registered files and supports byte ranges. Registrations are bounded and released when no longer needed. Ganbaru ships no separate native video framework without measured evidence that the WebView path is inadequate. A video that decodes no frame within about 20 seconds fails with a visible error and is skipped like any unplayable source.

## Android playback

Android local audio uses ExoPlayer inside a Media3 session service. The service owns background playback, audio focus, the media notification, headset disconnection, lock-screen controls, and trusted system controllers.

- Rust still owns queue selection and membership boundaries. Kotlin keeps no competing queue, and trusted controllers can send only transport intent.
- The media notification shows the library title, artist, and album, including user edits. The file's tags and embedded artwork fill anything the library leaves empty. It offers play and pause, previous, next, and seeking.
- The desktop audio backend and loopback media host are not compiled on Android.

Native effects reach the service through a bounded queue that the main thread drains. Every effect carries its vault revision and, for Focus-owned playback, its phase lease. The service rechecks both before it runs the effect and after document resolution, so stale work cannot start after a freeze, phase change, or service restart.

- Success means the SDK effect actually ran. A Load acknowledgement means the decoder was reset and resolution scheduled. Stop means the decoder is stopped and cleared.
- Document resolution has a 30-second elapsed-realtime deadline. Expiry is an interruption, not a failed-track skip.
- Service termination is also an interruption that keeps the selection.
- Canonical Pause wins over late Playing reports.

See the [Media3 background playback contract](https://developer.android.com/media/media3/session/background-playback) and [Android native services](../../platforms/android/native-services-and-data.md).

## YouTube playback and redesign gap

YouTube plays through an embedded IFrame player on a host page that supplies the required HTTP embedding context. Desktop uses a token-gated loopback host, and Android uses a separate native WebView. Embedding failures and owner restrictions are shown explicitly.

- A YouTube item is eligible unless its resolution state is embedding-blocked or unavailable. A video still resolving or timed out is attempted.
- Resolution state replicates with the library, so a video resolved on one device plays on another with no refresh.
- Playlist eligible and unavailable counts and review issues use the same rule. A timed-out video also appears as a review issue.
- If the queue reaches a browser-owned source while its host is unavailable, the item stays selected and playback pauses. The session does not skip it or promise background YouTube playback.

The current presentation disables pointer input on the embedded frame and places a transparent Ganbaru hit target over it. [YouTube Required Minimum Functionality](https://developers.google.com/youtube/terms/required-minimum-functionality) forbids overlays over the embedded player, so this is an unresolved redesign gap and must not be described as compliant. A redesign must keep usable Ganbaru controls without covering required player interaction, and be reviewed against the current policy. The gap never justifies scraping, proxying, downloading, or bypassing embedding restrictions.

## Errors and recovery

Errors distinguish invalid input, missing permission, missing or ambiguous file, unsupported format, decode failure, network failure, embedding restriction, and unavailable source. Retry never duplicates queue items or revives a stale source generation.

When part of a playlist is unavailable, the player continues with the eligible subset and quietly identifies omissions. A non-empty playlist with no playable tracks links to its review workspace. Selecting an empty playlist does not interrupt current playback.

## Accessibility

Transport controls have stable accessible names and keyboard operation. Text and state convey media status, not motion alone. Fullscreen and compact surfaces keep an exit path and do not trap focus.

## Acceptance

Manual desktop checks live in [Music desktop acceptance](../../testing/music.md). Android checks live in the [Android acceptance matrix](../../testing/android.md#music).
