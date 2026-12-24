package org.opengrimoire.ganbaru.mobile.sync

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import org.json.JSONException
import org.json.JSONObject

/** One system notification for a row of the notifications list, as Rust built it. */
internal data class PhoneNotice(val tag: String, val title: String, val body: String, val subText: String?)

/**
 * What one background pass asks the phone to show: new notifications to post, and the tags of
 * every row still unread, so notifications for rows read elsewhere are removed.
 */
internal data class PhoneNotices(
  val channelName: String,
  val channelDescription: String,
  val items: List<PhoneNotice>,
  val currentTags: Set<String>,
) {
  companion object {
    /** Reads the `phoneNotices` object of a pass result, or `null` when it is missing or unreadable. */
    fun fromJson(value: JSONObject?): PhoneNotices? {
      if (value == null) return null
      return try {
        val items = value.getJSONArray("items")
        val tags = value.getJSONArray("currentTags")
        PhoneNotices(
          value.getString("channelName"),
          value.getString("channelDescription"),
          (0 until items.length()).map { index ->
            val item = items.getJSONObject(index)
            PhoneNotice(
              item.getString("tag"),
              item.getString("title"),
              item.getString("body"),
              if (item.isNull("subText")) null else item.optString("subText").takeIf { it.isNotBlank() },
            )
          },
          (0 until tags.length()).map { tags.getString(it) }.toSet(),
        )
      } catch (error: JSONException) {
        Log.e("GanbaruSync", "Phone notifications are unreadable", error)
        null
      }
    }
  }
}

/** Posts and removes the notifications for rows of the notifications list. */
internal object PhoneNoticePoster {
  /** Every tag Rust gives these notifications starts with it. */
  private const val TAG_PREFIX = "ganbaru-notice:"
  private const val CHANNEL_ID = "ganbaru_messages_mentions"
  private const val NOTIFICATION_ID = 1
  private const val STORE = "ganbaru_phone_notices"
  private const val OPENED = "opened"

  /**
   * Removes posted notifications whose row is no longer unread, then posts the new ones. Nothing is
   * posted while the person turned notifications off for the app.
   */
  fun post(context: Context, notices: PhoneNotices?) {
    if (notices == null) return
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    for (posted in manager.activeNotifications) {
      val tag = posted.tag ?: continue
      if (tag.startsWith(TAG_PREFIX) && tag !in notices.currentTags) manager.cancel(tag, posted.id)
    }
    if (notices.items.isEmpty() || notices.channelName.isBlank() || !manager.areNotificationsEnabled()) return
    val channel = NotificationChannel(CHANNEL_ID, notices.channelName, NotificationManager.IMPORTANCE_HIGH).apply {
      description = notices.channelDescription
    }
    manager.createNotificationChannel(channel)
    for (item in notices.items) {
      if (!item.tag.startsWith(TAG_PREFIX)) continue
      val open = PendingIntent.getActivity(
        context,
        item.tag.hashCode(),
        Intent(context, PhoneNoticeRouteActivity::class.java),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      val notification = Notification.Builder(context, CHANNEL_ID)
        .setSmallIcon(appNotificationIcon(context))
        .setContentTitle(item.title)
        .setContentText(item.body)
        .setStyle(Notification.BigTextStyle().bigText(item.body))
        .apply { item.subText?.let { setSubText(it) } }
        .setCategory(Notification.CATEGORY_MESSAGE)
        .setVisibility(Notification.VISIBILITY_PRIVATE)
        .setShowWhen(true)
        .setAutoCancel(true)
        .setContentIntent(open)
        .build()
      manager.notify(item.tag, NOTIFICATION_ID, notification)
    }
  }

  /** Records that a notification opened the app, so the app shows the notifications list. */
  fun markOpened(context: Context) {
    context.getSharedPreferences(STORE, Context.MODE_PRIVATE).edit().putBoolean(OPENED, true).apply()
  }

  /**
   * Removes every posted notification for rows of the list, since the person now sees the app, and
   * returns whether one of them opened it, clearing that record.
   */
  fun take(context: Context): Boolean {
    context.getSystemService(NotificationManager::class.java)?.let { manager ->
      for (posted in manager.activeNotifications) {
        val tag = posted.tag ?: continue
        if (tag.startsWith(TAG_PREFIX)) manager.cancel(tag, posted.id)
      }
    }
    val store = context.getSharedPreferences(STORE, Context.MODE_PRIVATE)
    val opened = store.getBoolean(OPENED, false)
    if (opened) store.edit().remove(OPENED).apply()
    return opened
  }
}

/**
 * Non-exported target of notification taps for rows of the notifications list. Only the app's own
 * immutable PendingIntents can start it; it records the tap and opens the app.
 */
class PhoneNoticeRouteActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    if (savedInstanceState == null) {
      PhoneNoticePoster.markOpened(this)
      packageManager.getLaunchIntentForPackage(packageName)?.let { launch ->
        launch.flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        startActivity(launch)
      }
    }
    finish()
  }
}

/** The app logo status bar icon from the application module, or the launcher icon when a build lacks it. */
private fun appNotificationIcon(context: Context): Int = context.resources.getIdentifier(
  "ic_notification_app",
  "drawable",
  context.packageName,
).takeIf { it != 0 } ?: context.applicationInfo.icon
