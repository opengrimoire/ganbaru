package org.opengrimoire.ganbaru.mobile.notifications

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.util.Log

internal const val PAUSED_REMINDER_NOTIFICATION_ID = 1_500_000_007
private const val PAUSED_REMINDER_ALARM_REQUEST_CODE = 1_500_000_008
private const val PAUSED_REMINDER_DISMISS_REQUEST_CODE = 1_500_000_009
private const val PAUSED_REMINDER_STORE = "GANBARU_PAUSED_FOCUS_REMINDER_STORE_V1"
private const val REMINDER_RUN_ID = "runId"
private const val REMINDER_NEXT_AT = "nextAtEpochMs"
private const val REMINDER_DISMISSED = "dismissed"
private const val EXTRA_REMINDER_RUN_ID = "ganbaruPausedFocusRunId"
private const val ACTION_REMIND = "org.opengrimoire.ganbaru.mobile.notifications.action.REMIND_PAUSED_FOCUS"
private const val ACTION_DISMISS = "org.opengrimoire.ganbaru.mobile.notifications.action.DISMISS_PAUSED_FOCUS"

/** The time between two reminders, equal to the interval of the desktop reminder. */
internal const val PAUSED_REMINDER_INTERVAL_MS = 60_000L

/** When the reminder of one paused run is due next, or that the user asked it to stop. */
internal data class PausedReminder(
  val runId: String,
  val nextAtEpochMs: Long,
  val dismissed: Boolean,
)

/**
 * The reminder that `projection` needs at `now`, or null when it needs none. A repeated publication
 * of the same run keeps its due time and its dismissal, so neither restarts with each publication.
 */
internal fun pausedReminderFor(
  projection: PomodoroNotificationProjection,
  stored: PausedReminder?,
  now: Long,
): PausedReminder? {
  if (!projection.remindsPaused || now >= projection.eventEndsAtEpochMs) return null
  val known = stored?.takeIf { it.runId == projection.runId }
  if (known != null && (known.dismissed || known.nextAtEpochMs in now..now + PAUSED_REMINDER_INTERVAL_MS)) {
    return known
  }
  return PausedReminder(projection.runId, now + PAUSED_REMINDER_INTERVAL_MS, dismissed = false)
}

/**
 * Repeats a reminder for a paused run that its device left, until the user resumes it, stops it, or
 * asks the reminder to stop, or until the event ends. Every entry point runs in the guardian process.
 */
internal object PausedFocusReminderScheduler {
  /** Arms the reminder of `projection`, or ends the current one when `projection` needs none. */
  fun synchronize(context: Context, projection: PomodoroNotificationProjection) {
    val reminder = pausedReminderFor(projection, stored(context), System.currentTimeMillis())
    if (reminder == null) {
      hide(context)
      check(store(context).edit().clear().commit()) { "Paused focus reminder could not be cleared" }
      return
    }
    save(context, reminder)
    if (reminder.dismissed) hide(context) else arm(context, projection, reminder)
  }

  /** Removes the reminder and its alarm. A dismissal stays, because the same run can be shown again. */
  fun hide(context: Context) {
    alarmManager(context).cancel(remindIntent(context, null))
    notificationManager(context).cancel(PAUSED_REMINDER_NOTIFICATION_ID)
  }

  /** Shows the reminder when the run that armed it still needs it, and arms the next one. */
  fun deliver(context: Context, runId: String?) {
    val projection = PomodoroNotificationScheduler.current(context) ?: return hide(context)
    val now = System.currentTimeMillis()
    val reminder = stored(context)?.takeIf { it.runId == runId && !it.dismissed } ?: return
    if (projection.runId != reminder.runId) return
    if (!projection.remindsPaused || now >= projection.eventEndsAtEpochMs) return hide(context)
    val next = reminder.copy(nextAtEpochMs = now + PAUSED_REMINDER_INTERVAL_MS)
    save(context, next)
    arm(context, projection, next)
    post(context, projection, now)
  }

  /** Stops the reminder of `runId` for as long as that run stays paused. */
  fun dismiss(context: Context, runId: String?) {
    val reminder = stored(context)?.takeIf { it.runId == runId } ?: return
    save(context, reminder.copy(dismissed = true))
    hide(context)
  }

  private fun post(context: Context, projection: PomodoroNotificationProjection, now: Long) {
    val copy = projection.copy
    val icon = appNotificationIcon(context)
    val notification = Notification.Builder(context, POMODORO_ALERTS_CHANNEL_ID)
      .setSmallIcon(icon)
      .setContentTitle(copy.pausedReminderTitle)
      .setContentText(copy.pausedReminderBody)
      .setCategory(Notification.CATEGORY_REMINDER)
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setContentIntent(PomodoroNotificationScheduler.launchIntent(context))
      .setTimeoutAfter(projection.eventEndsAtEpochMs - now)
      .addAction(
        focusResumeAction(context, copy.resumeLabel, icon, projection.runId, projection.phases.first().id),
      )
      .addAction(
        Notification.Action.Builder(
          Icon.createWithResource(context, icon),
          copy.dismissPromptsLabel,
          dismissIntent(context, projection.runId),
        ).build(),
      )
      .build()
    notificationManager(context).notify(PAUSED_REMINDER_NOTIFICATION_ID, notification)
  }

  private fun arm(
    context: Context,
    projection: PomodoroNotificationProjection,
    reminder: PausedReminder,
  ) {
    val intent = remindIntent(context, reminder.runId)
    if (reminder.nextAtEpochMs < projection.eventEndsAtEpochMs) {
      alarmManager(context).scheduleRtcWakeupAllowingIdle(reminder.nextAtEpochMs, intent)
    } else {
      alarmManager(context).cancel(intent)
    }
  }

  private fun remindIntent(context: Context, runId: String?): PendingIntent =
    broadcast(context, ACTION_REMIND, PAUSED_REMINDER_ALARM_REQUEST_CODE, runId)

  private fun dismissIntent(context: Context, runId: String): PendingIntent =
    broadcast(context, ACTION_DISMISS, PAUSED_REMINDER_DISMISS_REQUEST_CODE, runId)

  private fun broadcast(context: Context, action: String, requestCode: Int, runId: String?): PendingIntent =
    PendingIntent.getBroadcast(
      context,
      requestCode,
      Intent(context, PausedFocusReminderReceiver::class.java).apply {
        this.action = action
        if (runId != null) putExtra(EXTRA_REMINDER_RUN_ID, runId)
      },
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

  private fun stored(context: Context): PausedReminder? {
    val preferences = store(context)
    val runId = preferences.getString(REMINDER_RUN_ID, null) ?: return null
    return PausedReminder(
      runId = runId,
      nextAtEpochMs = preferences.getLong(REMINDER_NEXT_AT, 0L),
      dismissed = preferences.getBoolean(REMINDER_DISMISSED, false),
    )
  }

  private fun save(context: Context, reminder: PausedReminder) {
    val saved = store(context).edit()
      .putString(REMINDER_RUN_ID, reminder.runId)
      .putLong(REMINDER_NEXT_AT, reminder.nextAtEpochMs)
      .putBoolean(REMINDER_DISMISSED, reminder.dismissed)
      .commit()
    check(saved) { "Paused focus reminder could not be persisted" }
  }

  private fun store(context: Context) =
    context.getSharedPreferences(PAUSED_REMINDER_STORE, Context.MODE_PRIVATE)

  private fun notificationManager(context: Context) =
    context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  private fun alarmManager(context: Context) =
    context.getSystemService(Context.ALARM_SERVICE) as AlarmManager

  /** Routes a broadcast of the app's own pending intents. */
  fun receive(context: Context, intent: Intent) {
    val runId = intent.getStringExtra(EXTRA_REMINDER_RUN_ID)
    when (intent.action) {
      ACTION_REMIND -> deliver(context, runId)
      ACTION_DISMISS -> dismiss(context, runId)
    }
  }
}

/** Non-exported target of the reminder alarm and of its button that stops the reminder. */
class PausedFocusReminderReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    synchronized(POMODORO_GUARDIAN_LOCK) {
      try {
        PausedFocusReminderScheduler.receive(context, intent)
      } catch (error: Exception) {
        Log.e("GanbaruFocus", "Paused focus reminder failed", error)
      }
    }
  }
}
