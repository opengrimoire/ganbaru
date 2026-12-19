package org.opengrimoire.ganbaru.mobile.notifications

import android.content.Context

/** The app logo status bar icon from the application module, or the launcher icon when a build lacks it. */
internal fun appNotificationIcon(context: Context): Int = context.resources.getIdentifier(
  "ic_notification_app",
  "drawable",
  context.packageName,
).takeIf { it != 0 } ?: context.applicationInfo.icon
