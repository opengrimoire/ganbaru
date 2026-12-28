package org.opengrimoire.ganbaru.mobile.updates

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import app.tauri.annotation.InvokeArg

@InvokeArg
internal class UpdateNoticeArgs {
  lateinit var version: String
  lateinit var title: String
  lateinit var body: String
  lateinit var channelName: String
  lateinit var channelDescription: String
}

/**
 * The one system notification that offers a newer version. A newer version takes the place of an
 * older one, and each version is posted once, so a dismissed notification stays dismissed.
 */
internal object UpdateNotice {
  private const val CHANNEL_ID = "ganbaru_app_updates"
  private const val TAG = "ganbaru-app-update"
  private const val NOTIFICATION_ID = 1
  private const val STORE = "ganbaru_update_notice"
  private const val POSTED_VERSION = "postedVersion"
  /** The build that posted it: under any other build, the notification may offer what is already installed. */
  private const val POSTED_BY_BUILD = "postedByBuild"
  /** The last version whose tap was followed. It outlives the notification. */
  private const val TAPPED_VERSION = "tappedVersion"
  private const val EXTRA_VERSION = "org.opengrimoire.ganbaru.mobile.updates.NOTICE_VERSION"

  /** Posts the notification, silently, unless this version already had one or notifications are off. */
  fun post(context: Context, notice: UpdateNoticeArgs) {
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    val store = store(context)
    if (store.getString(POSTED_VERSION, null) == notice.version || !manager.areNotificationsEnabled()) return
    val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
    launch.flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
    launch.putExtra(EXTRA_VERSION, notice.version)
    val open = PendingIntent.getActivity(
      context,
      TAG.hashCode(),
      launch,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
    manager.createNotificationChannel(
      NotificationChannel(CHANNEL_ID, notice.channelName, NotificationManager.IMPORTANCE_LOW).apply {
        description = notice.channelDescription
      },
    )
    val notification = Notification.Builder(context, CHANNEL_ID)
      .setSmallIcon(appNotificationIcon(context))
      .setContentTitle(notice.title)
      .setContentText(notice.body)
      .setCategory(Notification.CATEGORY_RECOMMENDATION)
      .setAutoCancel(true)
      .setContentIntent(open)
      .build()
    manager.notify(TAG, NOTIFICATION_ID, notification)
    store.edit()
      .putString(POSTED_VERSION, notice.version)
      .putLong(POSTED_BY_BUILD, installedBuild(context))
      .apply()
  }

  /** Removes the notification while its version still counts as posted. */
  fun hide(context: Context) {
    context.getSystemService(NotificationManager::class.java)?.cancel(TAG, NOTIFICATION_ID)
  }

  /** Removes the notification and forgets its version, since nothing newer than this build is out. */
  fun clear(context: Context) {
    hide(context)
    store(context).edit().remove(POSTED_VERSION).remove(POSTED_BY_BUILD).apply()
  }

  /** Removes a notification that an earlier build of the app posted. */
  fun clearFromEarlierBuild(context: Context) {
    val store = store(context)
    if (store.contains(POSTED_BY_BUILD) && store.getLong(POSTED_BY_BUILD, 0) != installedBuild(context)) clear(context)
  }

  /**
   * Whether a tap on the notification started or resumed the app with `intent`. Each version counts
   * once, because Android starts the app again with the same intent after it ends the process.
   */
  fun takeTap(context: Context, intent: Intent?): Boolean {
    val version = intent?.getStringExtra(EXTRA_VERSION) ?: return false
    intent.removeExtra(EXTRA_VERSION)
    val store = store(context)
    if (store.getString(TAPPED_VERSION, null) == version) return false
    store.edit().putString(TAPPED_VERSION, version).apply()
    return (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0
  }

  private fun store(context: Context) = context.getSharedPreferences(STORE, Activity.MODE_PRIVATE)

  private fun installedBuild(context: Context): Long =
    context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode

  private fun appNotificationIcon(context: Context): Int = context.resources.getIdentifier(
    "ic_notification_app",
    "drawable",
    context.packageName,
  ).takeIf { it != 0 } ?: context.applicationInfo.icon
}
