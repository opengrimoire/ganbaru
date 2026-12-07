package org.opengrimoire.ganbaru.mobile.media

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import app.tauri.plugin.Channel
import app.tauri.plugin.JSObject

/** How long a permanent focus loss waits to learn whether Ganbaru's own Music took the focus. */
private const val FOCUS_LOSS_SETTLE_MS = 250L

/** What the Rust soundscape engine is doing, as the playback service shows it. */
internal enum class SoundscapeServiceStatus(val wireValue: String) {
  Playing("playing"),
  Paused("paused"),
  Idle("idle");

  companion object {
    /** Parses a status sent by Rust, refusing an unknown one. */
    fun parse(value: String): SoundscapeServiceStatus =
      entries.firstOrNull { it.wireValue == value } ?: throw IllegalArgumentException("Unknown soundscape status")
  }
}

/**
 * Process-owned bridge between the Rust soundscape engine and Android.
 *
 * The engine plays through its own audio output, so this object holds what Android expects of a
 * media player: audio focus while the soundscape plays without Music, the becoming-noisy signal,
 * and the playback service with its notification. Focus and notification events go back to Rust
 * through the attached channel; playback decisions stay in Rust. While Music plays, its player
 * holds focus for both, and Music focus changes reach the soundscape through [musicFocusChanged].
 * All state is touched on the main thread.
 */
object SoundscapePlayback {
  private val main = Handler(Looper.getMainLooper())
  @Volatile private var channel: Channel? = null
  private var status = SoundscapeServiceStatus.Idle
  private var musicPlaying = false
  private var holdsFocus = false
  private var suspended = false
  private var noisyRegistered = false
  private var appContext: Context? = null

  private val focusRequest by lazy {
    AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_MEDIA)
          .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
          .build(),
      )
      .setOnAudioFocusChangeListener({ change -> focusChanged(change) }, main)
      .build()
  }

  private val noisyReceiver = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) send("pause")
    }
  }

  /** Attaches the channel that carries notification controls and focus changes to Rust. */
  fun attach(callback: Channel) {
    channel = callback
  }

  /** Moves the playback service, focus, and noisy receiver to the engine's [next] status. */
  internal fun update(context: Context, next: SoundscapeServiceStatus) {
    val application = context.applicationContext
    main.post {
      appContext = application
      status = next
      if (next != SoundscapeServiceStatus.Playing) suspended = false
      syncFocus(application)
      syncNoisyReceiver(application)
      SoundscapePlaybackService.show(application, next)
    }
  }

  /** The engine status shown last. Read on the main thread. */
  internal fun currentStatus(): SoundscapeServiceStatus = status

  /** Records whether Music wants to play; Music's player then holds focus for both. */
  fun musicPlayingChanged(playing: Boolean) {
    main.post {
      if (musicPlaying == playing) return@post
      musicPlaying = playing
      appContext?.let(::syncFocus)
    }
  }

  /**
   * Follows a Music focus change: a permanent loss pauses the soundscape as another app's sound
   * would, a transient loss suspends it, and the end of a transient loss resumes it.
   */
  fun musicFocusChanged(change: Int) {
    main.post {
      when (change) {
        AudioManager.AUDIOFOCUS_LOSS -> send("pause")
        AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> suspend()
        AudioManager.AUDIOFOCUS_GAIN -> unsuspend()
      }
    }
  }

  /** Sends a notification control to Rust. */
  internal fun control(action: String) {
    main.post { send(action) }
  }

  private fun syncFocus(context: Context) {
    val manager = context.getSystemService(AudioManager::class.java) ?: return
    val wantsFocus = status == SoundscapeServiceStatus.Playing && !musicPlaying
    if (wantsFocus && !holdsFocus) {
      holdsFocus = manager.requestAudioFocus(focusRequest) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
      if (!holdsFocus) Log.w("GanbaruSoundscape", "Android refused audio focus to the soundscape")
    } else if (status != SoundscapeServiceStatus.Playing && holdsFocus && !suspended) {
      manager.abandonAudioFocusRequest(focusRequest)
      holdsFocus = false
    }
  }

  private fun focusChanged(change: Int) {
    when (change) {
      AudioManager.AUDIOFOCUS_LOSS -> {
        holdsFocus = false
        // Music taking focus within the app must not pause the soundscape it plays alongside.
        main.postDelayed({ if (!musicPlaying) send("pause") }, FOCUS_LOSS_SETTLE_MS)
      }
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> suspend()
      AudioManager.AUDIOFOCUS_GAIN -> {
        holdsFocus = true
        unsuspend()
      }
      // Android lowers the engine's media-usage output itself while another app ducks it.
      else -> Unit
    }
  }

  private fun suspend() {
    if (status != SoundscapeServiceStatus.Playing || suspended) return
    suspended = true
    send("suspend")
  }

  private fun unsuspend() {
    if (!suspended) return
    suspended = false
    send("unsuspend")
  }

  private fun syncNoisyReceiver(context: Context) {
    val wantsReceiver = status == SoundscapeServiceStatus.Playing
    if (wantsReceiver == noisyRegistered) return
    try {
      if (wantsReceiver) {
        context.registerReceiver(noisyReceiver, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
      } else {
        context.unregisterReceiver(noisyReceiver)
      }
      noisyRegistered = wantsReceiver
    } catch (error: Exception) {
      Log.w("GanbaruSoundscape", "Soundscape headphone receiver: ${error.message}")
    }
  }

  private fun send(type: String) {
    val target = channel
    if (target == null) {
      Log.w("GanbaruSoundscape", "Soundscape event $type arrived before Rust attached")
      return
    }
    target.send(JSObject().apply { put("type", type) })
  }
}
