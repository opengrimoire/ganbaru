package org.opengrimoire.ganbaru.mobile.notifications

import android.app.Activity
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import org.json.JSONObject

internal const val QUICK_NOTE_REMINDER_CHANNEL_ID = "quick-note-reminders"
private const val QUICK_NOTE_REMINDER_STORE = "GANBARU_QUICK_NOTE_REMINDER_STORE"
private const val QUICK_NOTE_REMINDER_ACTION_STORE = "GANBARU_QUICK_NOTE_REMINDER_ACTION_STORE"
private const val PENDING_ACTION_NOTE_ID = "noteId"
private const val EXTRA_ID = "ganbaruQuickNoteReminderId"
private const val EXTRA_TITLE = "ganbaruQuickNoteReminderTitle"
private const val EXTRA_BODY = "ganbaruQuickNoteReminderBody"
private const val EXTRA_NOTE_ID = "ganbaruQuickNoteReminderNoteId"
private const val MAX_NOTE_ID_LENGTH = 128

/** One Quick note reminder that Android delivers at its time while the app is closed. */
internal data class QuickNoteReminderDelivery(
  val id: Int,
  val title: String,
  val body: String,
  val noteId: String,
  val scheduledAtEpochMs: Long,
)

/**
 * Schedules Quick note reminders as exact alarms, keeps them across reboots and clock changes, and
 * records which note a tapped reminder opens.
 */
internal object QuickNoteReminderScheduler {
  fun schedule(context: Context, delivery: QuickNoteReminderDelivery) {
    require(delivery.id > 0) { "Quick note reminder ID must be positive" }
    require(delivery.title.isNotBlank() && delivery.title.length <= 160) {
      "Quick note reminder title must contain 1 to 160 characters"
    }
    require(delivery.body.length <= 1_000) {
      "Quick note reminder body must not exceed 1000 characters"
    }
    require(isNoteId(delivery.noteId)) {
      "Quick note ID must contain 1 to $MAX_NOTE_ID_LENGTH characters"
    }
    require(delivery.scheduledAtEpochMs > System.currentTimeMillis()) {
      "Quick note reminder must be scheduled in the future"
    }

    scheduleAlarm(context, delivery)
    store(context).edit().putString(delivery.id.toString(), encode(delivery)).apply()
  }

  fun pending(context: Context): List<QuickNoteReminderDelivery> =
    store(context).all.values.mapNotNull { encoded ->
      val value = encoded as? String ?: return@mapNotNull null
      decode(value)
    }

  fun cancel(context: Context, ids: List<Int>) {
    val editor = store(context).edit()
    val notifications = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    for (id in ids) {
      if (id <= 0) continue
      alarmManager(context).cancel(pendingIntent(context, id, null))
      editor.remove(id.toString())
      notifications.cancel(id)
    }
    editor.apply()
  }

  fun restore(context: Context) {
    val now = System.currentTimeMillis()
    val editor = store(context).edit()
    for (delivery in pending(context)) {
      if (delivery.scheduledAtEpochMs <= now) {
        editor.remove(delivery.id.toString())
      } else {
        scheduleAlarm(context, delivery)
      }
    }
    editor.apply()
  }

  fun deliver(context: Context, intent: Intent) {
    val delivery = deliveryFromIntent(intent) ?: return
    val routeIntent = Intent(context, QuickNoteReminderRouteActivity::class.java).apply {
      putExtra(EXTRA_NOTE_ID, delivery.noteId)
    }
    val contentIntent = PendingIntent.getActivity(
      context,
      delivery.id,
      routeIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    val notification = Notification.Builder(context, QUICK_NOTE_REMINDER_CHANNEL_ID)
      .setSmallIcon(appNotificationIcon(context))
      .setContentTitle(delivery.title)
      .setContentText(delivery.body)
      .setCategory(Notification.CATEGORY_REMINDER)
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setAutoCancel(true)
      .setContentIntent(contentIntent)
      .build()
    (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
      .notify(delivery.id, notification)
    store(context).edit().remove(delivery.id.toString()).apply()
  }

  fun captureAction(context: Context, intent: Intent?) {
    val noteId = intent?.getStringExtra(EXTRA_NOTE_ID)?.takeIf(::isNoteId) ?: return
    context.getSharedPreferences(QUICK_NOTE_REMINDER_ACTION_STORE, Context.MODE_PRIVATE)
      .edit()
      .putString(PENDING_ACTION_NOTE_ID, noteId)
      .apply()
    intent.removeExtra(EXTRA_NOTE_ID)
  }

  fun takeAction(context: Context): String? {
    val preferences = context.getSharedPreferences(
      QUICK_NOTE_REMINDER_ACTION_STORE,
      Context.MODE_PRIVATE,
    )
    val noteId = preferences.getString(PENDING_ACTION_NOTE_ID, null)
    preferences.edit().remove(PENDING_ACTION_NOTE_ID).apply()
    return noteId?.takeIf(::isNoteId)
  }

  private fun isNoteId(value: String): Boolean =
    value.isNotBlank() && value.length <= MAX_NOTE_ID_LENGTH

  private fun scheduleAlarm(context: Context, delivery: QuickNoteReminderDelivery) {
    alarmManager(context).scheduleRtcWakeupAllowingIdle(
      delivery.scheduledAtEpochMs,
      pendingIntent(context, delivery.id, delivery),
    )
  }

  private fun pendingIntent(
    context: Context,
    id: Int,
    delivery: QuickNoteReminderDelivery?,
  ): PendingIntent {
    val intent = Intent(context, QuickNoteReminderReceiver::class.java).apply {
      if (delivery != null) {
        putExtra(EXTRA_ID, delivery.id)
        putExtra(EXTRA_TITLE, delivery.title)
        putExtra(EXTRA_BODY, delivery.body)
        putExtra(EXTRA_NOTE_ID, delivery.noteId)
      }
    }
    return PendingIntent.getBroadcast(
      context,
      id,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
  }

  private fun deliveryFromIntent(intent: Intent): QuickNoteReminderDelivery? {
    val id = intent.getIntExtra(EXTRA_ID, 0)
    val title = intent.getStringExtra(EXTRA_TITLE) ?: return null
    val body = intent.getStringExtra(EXTRA_BODY) ?: return null
    val noteId = intent.getStringExtra(EXTRA_NOTE_ID) ?: return null
    if (id <= 0 || title.isBlank() || !isNoteId(noteId)) return null
    return QuickNoteReminderDelivery(id, title, body, noteId, 0)
  }

  private fun encode(delivery: QuickNoteReminderDelivery): String = JSONObject()
    .put("id", delivery.id)
    .put("title", delivery.title)
    .put("body", delivery.body)
    .put("noteId", delivery.noteId)
    .put("scheduledAtEpochMs", delivery.scheduledAtEpochMs)
    .toString()

  private fun decode(encoded: String): QuickNoteReminderDelivery? = try {
    val value = JSONObject(encoded)
    QuickNoteReminderDelivery(
      id = value.getInt("id"),
      title = value.getString("title"),
      body = value.getString("body"),
      noteId = value.getString("noteId"),
      scheduledAtEpochMs = value.getLong("scheduledAtEpochMs"),
    )
  } catch (_: Exception) {
    null
  }

  private fun store(context: Context) = context.getSharedPreferences(
    QUICK_NOTE_REMINDER_STORE,
    Context.MODE_PRIVATE,
  )

  private fun alarmManager(context: Context) =
    context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
}

class QuickNoteReminderReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    QuickNoteReminderScheduler.deliver(context, intent)
  }
}

/**
 * Non-exported target of Quick note reminder taps. Only the app's own immutable PendingIntents can
 * start it, so the note it records cannot come from another app.
 */
class QuickNoteReminderRouteActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    if (savedInstanceState == null) {
      QuickNoteReminderScheduler.captureAction(this, intent)
      packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
        launch.flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        startActivity(launch)
      }
    }
    finish()
  }
}
