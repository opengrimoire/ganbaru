package org.opengrimoire.ganbaru.mobile.media

import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder
import android.util.Log

/** Notification channel for the soundscape notification. */
private const val NOTIFICATION_CHANNEL_ID = "ganbaru_soundscape_playback"
/** Notification id, distinct from the Music media notification's. */
private const val NOTIFICATION_ID = 4807
private const val ACTION_SHOW = "org.opengrimoire.ganbaru.mobile.media.soundscape.SHOW"
private const val ACTION_CONTROL = "org.opengrimoire.ganbaru.mobile.media.soundscape.CONTROL"
private const val EXTRA_CONTROL = "control"

/**
 * Keeps the app process running while a soundscape plays with the screen off, and shows the
 * soundscape notification with pause, resume, and stop controls.
 *
 * The service holds no wake lock: Android keeps the device awake while the engine's audio output
 * is active, and a paused soundscape needs no CPU. Playing runs the service in the foreground,
 * paused keeps a dismissible notification, and idle stops the service.
 */
class SoundscapePlaybackService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      ACTION_CONTROL -> intent.getStringExtra(EXTRA_CONTROL)?.let(SoundscapePlayback::control)
      ACTION_SHOW -> {
        // A foreground start must reach the foreground even when the engine moved on meanwhile.
        apply(SoundscapeServiceStatus.Playing)
        val current = SoundscapePlayback.currentStatus()
        if (current != SoundscapeServiceStatus.Playing) apply(current)
      }
    }
    if (!running) stopSelf(startId)
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    running = false
    if (instance === this) instance = null
    super.onDestroy()
  }

  override fun onCreate() {
    super.onCreate()
    instance = this
  }

  private var running = false

  private fun apply(status: SoundscapeServiceStatus) {
    when (status) {
      SoundscapeServiceStatus.Playing -> {
        val notification = notification(status)
        try {
          startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
          running = true
        } catch (error: Exception) {
          logStartRefused(error)
        }
      }
      SoundscapeServiceStatus.Paused -> {
        if (!running) return
        stopForeground(STOP_FOREGROUND_DETACH)
        getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION_ID, notification(status))
      }
      SoundscapeServiceStatus.Idle -> {
        running = false
        stopForeground(STOP_FOREGROUND_REMOVE)
        getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
        stopSelf()
      }
    }
  }

  private fun notification(status: SoundscapeServiceStatus): Notification {
    ensureChannel()
    val playing = status == SoundscapeServiceStatus.Playing
    val toggle = if (playing) {
      action(android.R.drawable.ic_media_pause, R.string.ganbaru_soundscape_pause, "pause", 1)
    } else {
      action(android.R.drawable.ic_media_play, R.string.ganbaru_soundscape_resume, "resume", 2)
    }
    val stop = action(android.R.drawable.ic_menu_close_clear_cancel, R.string.ganbaru_soundscape_stop, "stop", 3)
    return Notification.Builder(this, NOTIFICATION_CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_notification_music)
      .setContentTitle(getString(if (playing) R.string.ganbaru_soundscape_playing else R.string.ganbaru_soundscape_paused))
      .setOngoing(playing)
      .setShowWhen(false)
      .setOnlyAlertOnce(true)
      .setCategory(Notification.CATEGORY_TRANSPORT)
      .setVisibility(Notification.VISIBILITY_PUBLIC)
      .setContentIntent(launchIntent())
      .addAction(toggle)
      .addAction(stop)
      .setStyle(Notification.MediaStyle().setShowActionsInCompactView(0, 1))
      .build()
  }

  private fun action(icon: Int, title: Int, control: String, requestCode: Int): Notification.Action {
    val intent = Intent(this, SoundscapePlaybackService::class.java)
      .setAction(ACTION_CONTROL)
      .putExtra(EXTRA_CONTROL, control)
    val pending = PendingIntent.getService(
      this,
      requestCode,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    return Notification.Action.Builder(Icon.createWithResource(this, icon), getString(title), pending).build()
  }

  private fun launchIntent(): PendingIntent? {
    val launch = packageManager.getLaunchIntentForPackage(packageName) ?: return null
    launch.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
    return PendingIntent.getActivity(this, 0, launch, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private fun ensureChannel() {
    val manager = getSystemService(NotificationManager::class.java) ?: return
    if (manager.getNotificationChannel(NOTIFICATION_CHANNEL_ID) != null) return
    val channel = NotificationChannel(
      NOTIFICATION_CHANNEL_ID,
      getString(R.string.ganbaru_soundscape_notification_channel),
      NotificationManager.IMPORTANCE_LOW,
    ).apply { setShowBadge(false) }
    manager.createNotificationChannel(channel)
  }

  companion object {
    @Volatile private var instance: SoundscapePlaybackService? = null

    /**
     * Shows [status] through the running service, starting it in the foreground for playback.
     * A paused or idle status starts nothing when the service is not running. Call on the main
     * thread.
     */
    internal fun show(context: Context, status: SoundscapeServiceStatus) {
      val running = instance
      if (running != null) {
        running.apply(status)
        return
      }
      if (status != SoundscapeServiceStatus.Playing) return
      val intent = Intent(context, SoundscapePlaybackService::class.java).setAction(ACTION_SHOW)
      try {
        context.startForegroundService(intent)
      } catch (error: Exception) {
        logStartRefused(error)
      }
    }

    /**
     * Logs a refused foreground start. Android 12 and later refuse one while the app is in the
     * background; the soundscape then plays only while the process lives.
     */
    private fun logStartRefused(error: Exception) {
      val refused = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && error is ForegroundServiceStartNotAllowedException
      Log.w("GanbaruSoundscape", if (refused) "Android refused the soundscape service in the background" else "Start soundscape service: ${error.message}")
    }
  }
}
