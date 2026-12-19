package org.opengrimoire.ganbaru.mobile.media

import android.app.PendingIntent
import android.content.Intent
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackParameters
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import app.tauri.plugin.JSObject
import org.json.JSONObject

/** Notification channel for the Music media notification and lock-screen controls. */
private const val NOTIFICATION_CHANNEL_ID = "ganbaru_music_playback"

/**
 * Where the current source stands between a load and a prepared decoder. Only a resolving source has a
 * deadline, and only a failed one carries an error.
 */
private sealed interface SourcePhase {
  /** No source is waiting: none was loaded, it was stopped, or the decoder holds it. */
  data object Idle : SourcePhase

  /** The source URI is being resolved and must arrive before [deadlineMs] in elapsed realtime. */
  data class Resolving(val deadlineMs: Long) : SourcePhase

  /** Loading or applying the source failed with [message]. */
  data class Failed(val message: String) : SourcePhase
}

class MusicPlaybackService : MediaSessionService() {
  private var mediaSession: MediaSession? = null
  private lateinit var decoder: ExoPlayer
  private val main = Handler(Looper.getMainLooper())
  private val sourceResolutionTimeoutMs = 30_000L
  private var sessionId: String? = null
  private var sourceIdentity: String? = null
  private var generation = 0L
  private var sequence = 0L
  private var intendedVolume = 0.8f
  private var muted = false
  private var applying = false
  private var destroyed = false
  private var desiredAutoplay = false
  private var loadPositionMs = 0L
  private var loadEpoch = 0L
  private var sourcePhase: SourcePhase = SourcePhase.Idle
  private val observer = object : Runnable {
    override fun run() {
      if (destroyed) return
      expireResolution()
      reportObservation()
      main.postDelayed(this, 250)
    }
  }

  override fun onCreate() {
    super.onCreate()
    val audioAttributes = AudioAttributes.Builder()
      .setUsage(C.USAGE_MEDIA)
      .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
      .build()
    val player = ExoPlayer.Builder(this)
      .setAudioAttributes(audioAttributes, true)
      .setHandleAudioBecomingNoisy(true)
      .setWakeMode(C.WAKE_MODE_LOCAL)
      .build()
    decoder = player
    player.repeatMode = Player.REPEAT_MODE_OFF
    player.addListener(object : Player.Listener {
      override fun onEvents(player: Player, events: Player.Events) { reportObservation() }

      // The soundscape plays beside Music without its own focus while Music plays, so Music's
      // focus changes are passed on to it.
      override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
        SoundscapePlayback.musicPlayingChanged(playWhenReady)
        if (!playWhenReady && reason == Player.PLAY_WHEN_READY_CHANGE_REASON_AUDIO_FOCUS_LOSS) {
          SoundscapePlayback.musicFocusChanged(AudioManager.AUDIOFOCUS_LOSS)
        }
      }

      override fun onPlaybackSuppressionReasonChanged(reason: Int) {
        val transientLoss = reason == Player.PLAYBACK_SUPPRESSION_REASON_TRANSIENT_AUDIO_FOCUS_LOSS
        SoundscapePlayback.musicFocusChanged(
          if (transientLoss) AudioManager.AUDIOFOCUS_LOSS_TRANSIENT else AudioManager.AUDIOFOCUS_GAIN,
        )
      }
    })
    val sessionBuilder = MediaSession.Builder(this, SessionControls(player))
    packageManager.getLaunchIntentForPackage(packageName)?.let { launchIntent ->
      launchIntent.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
      sessionBuilder.setSessionActivity(
        PendingIntent.getActivity(
          this,
          0,
          launchIntent,
          PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        ),
      )
    }
    val session = sessionBuilder.build()
    mediaSession = session
    setMediaNotificationProvider(
      DefaultMediaNotificationProvider.Builder(this)
        .setChannelId(NOTIFICATION_CHANNEL_ID)
        .setChannelName(R.string.ganbaru_music_notification_channel)
        .build()
        .apply { setSmallIcon(appNotificationIcon(this@MusicPlaybackService)) },
    )
    // The app starts this service directly rather than binding a controller, so the session is added here for
    // Media3 to post its media notification and run the service in the foreground during playback.
    addSession(session)
    NativeMusicSession.created(this)
    main.post(observer)
  }

  /** Executes one generation-tagged native effect; no selection policy lives here. */
  fun applyNativeEffect(effect: JSONObject) {
    check(!destroyed) { "Android Music service was destroyed" }
    val kind = effect.getString("kind")
    val incomingGeneration = effect.getLong("generation")
    check(kind == "load" || kind == "stop" || incomingGeneration == generation) { "Android Music effect generation changed" }
    check((kind != "load" && kind != "stop") || incomingGeneration >= generation) { "Android Music effect is older than the decoder" }
    applying = true
    try {
      when (kind) {
        "load" -> {
          loadEpoch++
          generation = incomingGeneration
          sequence = 0
          sessionId = effect.getString("sessionId")
          val source = effect.getJSONObject("source")
          sourceIdentity = source.getString("identity")
          sourcePhase = SourcePhase.Resolving(SystemClock.elapsedRealtime() + sourceResolutionTimeoutMs)
          desiredAutoplay = effect.getBoolean("autoplay")
          loadPositionMs = effect.getLong("positionMs")
          decoder.stop()
          decoder.clearMediaItems()
          intendedVolume = effect.getDouble("volume").toFloat()
          muted = effect.getBoolean("muted")
          decoder.volume = if (muted) 0f else intendedVolume
          decoder.setPlaybackSpeed(effect.getDouble("rate").toFloat())
          val capturedGeneration = generation
          val capturedLoadEpoch = loadEpoch
          val deliveryId = effect.getLong("deliveryId")
          NativeMusicSession.resolveSource {
            try {
              NativeMusicAuthority.requireCurrent(deliveryId)
              val uri = NativeMusicSession.resolveUri(applicationContext, source.getString("path"))
              main.post {
                if (destroyed || capturedGeneration != generation || capturedLoadEpoch != loadEpoch) return@post
                if (expireResolution()) return@post
                if (!NativeMusicAuthority.isDeliveryCurrent(deliveryId)) {
                  sourcePhase = SourcePhase.Idle
                  desiredAutoplay = false
                  sessionId?.let { NativeMusicSession.reportUnavailable(it, generation, NativeMusicInterruption.SourceAuthorityChanged) }
                  return@post
                }
                applying = true
                try {
                  val item = MediaItem.Builder().setUri(uri).setMediaId(source.getString("identity"))
                    .setMediaMetadata(sourceMetadata(source)).build()
                  decoder.playWhenReady = desiredAutoplay
                  decoder.setMediaItem(item, loadPositionMs)
                  decoder.prepare()
                  sourcePhase = SourcePhase.Idle
                } catch (error: Exception) { sourcePhase = SourcePhase.Failed(error.message ?: "Android media load failed") }
                finally { applying = false; reportObservation() }
              }
            } catch (error: Exception) {
              main.post {
                if (!destroyed && capturedGeneration == generation && capturedLoadEpoch == loadEpoch) {
                  if (expireResolution()) return@post
                  sourcePhase = SourcePhase.Idle
                  if (!NativeMusicAuthority.isDeliveryCurrent(deliveryId)) {
                    desiredAutoplay = false
                    sessionId?.let { NativeMusicSession.reportUnavailable(it, generation, NativeMusicInterruption.SourceAuthorityChanged) }
                  } else { sourcePhase = SourcePhase.Failed(error.message ?: "Android media access failed"); reportObservation() }
                }
              }
            }
          }
        }
        "play" -> { desiredAutoplay = true; decoder.play() }
        "pause" -> { desiredAutoplay = false; decoder.pause() }
        "stop" -> { generation = maxOf(generation, incomingGeneration); loadEpoch++; sourcePhase = SourcePhase.Idle; desiredAutoplay = false; decoder.stop(); decoder.clearMediaItems(); sessionId = null; sourceIdentity = null }
        "seek" -> { loadPositionMs = effect.getLong("positionMs"); if (sourcePhase !is SourcePhase.Resolving) decoder.seekTo(loadPositionMs) }
        "settings" -> {
          intendedVolume = effect.getDouble("volume").toFloat()
          muted = effect.getBoolean("muted")
          decoder.volume = if (muted) 0f else intendedVolume
          decoder.setPlaybackSpeed(effect.getDouble("rate").toFloat())
        }
        else -> throw IllegalArgumentException("Android Music effect kind is invalid")
      }
    } catch (error: Exception) { sourcePhase = SourcePhase.Failed(error.message ?: "Android media effect failed"); throw error }
    finally { applying = false; reportObservation() }
  }

  /**
   * Library metadata for the media notification and lock screen. Fields left unset fall back to the
   * file's own tags, including embedded artwork, because ExoPlayer merges them beneath these values.
   */
  private fun sourceMetadata(source: JSONObject): MediaMetadata {
    fun text(key: String): String? = if (source.isNull(key)) null else source.getString(key).takeIf { it.isNotBlank() }
    return MediaMetadata.Builder()
      .setTitle(source.getString("title"))
      .apply { text("artist")?.let { setArtist(it) } }
      .apply { text("album")?.let { setAlbumTitle(it) } }
      .build()
  }

  /** Elapsed realtime includes sleep; a late callback cannot outrun the observer. */
  private fun expireResolution(): Boolean {
    val resolving = sourcePhase as? SourcePhase.Resolving ?: return false
    if (SystemClock.elapsedRealtime() < resolving.deadlineMs) return false
    sourcePhase = SourcePhase.Idle
    loadEpoch++
    desiredAutoplay = false
    sessionId?.let { NativeMusicSession.reportUnavailable(it, generation, NativeMusicInterruption.SourceResolutionTimeout) }
    return true
  }

  private fun reportObservation() {
    if (destroyed || applying || !::decoder.isInitialized) return
    val session = sessionId ?: return
    val identity = sourceIdentity ?: return
    val error = (sourcePhase as? SourcePhase.Failed)?.message ?: decoder.playerError?.message
    val loading = sourcePhase is SourcePhase.Resolving
    val status = when {
      error != null -> "error"
      loading || decoder.playbackState == Player.STATE_BUFFERING -> "loading"
      decoder.playbackState == Player.STATE_ENDED -> "ended"
      decoder.isPlaying -> "playing"
      decoder.playbackState == Player.STATE_READY && !decoder.playWhenReady -> "paused"
      decoder.playbackState == Player.STATE_READY -> "ready"
      else -> "idle"
    }
    val duration = decoder.duration.takeIf { !loading && it != C.TIME_UNSET && it >= 0 }
    NativeMusicSession.reportObservation(JSObject().apply {
      put("sessionId", session); put("generation", generation); put("sequence", ++sequence)
      put("sourceIdentity", identity); put("status", status)
      put("positionMs", if (loading) loadPositionMs else decoder.currentPosition.coerceAtLeast(0))
      put("durationMs", duration ?: JSONObject.NULL); put("error", error ?: JSONObject.NULL)
    })
  }

  /** Trusted MediaSession controls are semantic intent, never a second queue owner. */
  private inner class SessionControls(player: Player) : ForwardingPlayer(player) {
    private fun intent(kind: String, field: String? = null, value: Any? = null) {
      if (destroyed) return
      NativeMusicSession.reportControl(JSObject().apply { put("kind", kind); if (field != null) put(field, value) })
    }
    override fun getAvailableCommands(): Player.Commands = NativeMusicCommands.available()
    override fun isCommandAvailable(command: Int): Boolean = NativeMusicCommands.allows(command)
    override fun play() = intent("play")
    override fun pause() = intent("pause")
    override fun setPlayWhenReady(playWhenReady: Boolean) = intent(if (playWhenReady) "play" else "pause")
    override fun stop() = intent("stop")
    override fun seekTo(positionMs: Long) = intent("seek", "positionMs", positionMs.coerceAtLeast(0))
    override fun seekTo(mediaItemIndex: Int, positionMs: Long) = seekTo(positionMs)
    override fun seekToNext() = intent("next")
    override fun seekToNextMediaItem() = intent("next")
    override fun seekToPrevious() = intent("previous")
    override fun seekToPreviousMediaItem() = intent("previous")
    override fun seekBack() = intent("seek-by", "deltaMs", -seekBackIncrement)
    override fun seekForward() = intent("seek-by", "deltaMs", seekForwardIncrement)
    override fun setVolume(volume: Float) = intent("volume", "volume", volume)
    override fun setPlaybackParameters(playbackParameters: PlaybackParameters) = intent("rate", "rate", playbackParameters.speed)
    override fun setPlaybackSpeed(speed: Float) = intent("rate", "rate", speed)
  }

  override fun onGetSession(
    controllerInfo: MediaSession.ControllerInfo,
  ): MediaSession? {
    val session = mediaSession ?: return null
    return if (controllerInfo.packageName == packageName || controllerInfo.isTrusted) session else null
  }

  override fun onTaskRemoved(rootIntent: Intent?) {
    // Media3 stops the service here unless it is in the foreground and playing. The keep-alive
    // binding would otherwise hold a stopped service, so it is released for that case first.
    if (!isPlaybackOngoing() || mediaSession?.player?.isPlaying != true) NativeMusicSession.releaseBinding()
    super.onTaskRemoved(rootIntent)
  }

  override fun onDestroy() {
    main.removeCallbacks(observer)
    SoundscapePlayback.musicPlayingChanged(false)
    destroyed = true
    desiredAutoplay = false
    sourcePhase = SourcePhase.Idle
    mediaSession?.run {
      player.release()
      release()
    }
    mediaSession = null
    // Absence must mean the decoder has finished releasing, not only that
    // destruction started, because native vault quiescence observes isActive.
    NativeMusicSession.destroyed(this)
    sessionId?.let { NativeMusicSession.reportUnavailable(it, generation) }
    super.onDestroy()
  }
}
