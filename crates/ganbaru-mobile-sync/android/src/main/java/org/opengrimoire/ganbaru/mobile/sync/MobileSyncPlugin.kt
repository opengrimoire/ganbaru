package org.opengrimoire.ganbaru.mobile.sync

import android.app.Activity
import android.app.ActivityManager
import android.app.usage.UsageStatsManager
import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.os.Build
import android.util.Log
import android.view.WindowManager
import android.webkit.WebView
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.workDataOf
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.concurrent.TimeUnit

@InvokeArg
internal class ConfigureArgs {
  var enrolled: Boolean = false
  var pending: Boolean = false
  var relay: Boolean = false
  lateinit var configDir: String
}

@InvokeArg
internal class SecureWindowArgs {
  var secure: Boolean = false
}

/**
 * Schedules background sync through WorkManager: a periodic pass while enrolled, a one-time pass
 * when the default network changes or the app leaves the foreground with changes waiting, and
 * the same periodic and one-time relay passes on any connected network while the sync space uses
 * a relay. Work is never run as a foreground service.
 */
@TauriPlugin
class MobileSyncPlugin(private val activity: Activity) : Plugin(activity) {
  private val context: Context = activity.applicationContext
  private val preferences = SyncPreferences(context)
  private val observations = NetworkObservations()

  @Volatile
  private var enrolled = preferences.read().enrolled

  @Volatile
  private var relay = preferences.read().let { RelayScheduling.shouldRun(it.relay, it.configDir) }

  @Volatile
  private var pending = false

  private var networkCallback: ConnectivityManager.NetworkCallback? = null

  init {
    // Rust reads sealed key files soon after startup, so the Keystore bridge registers first.
    SyncNative.ensureLoaded()
  }

  override fun load(webView: WebView) {
    val connectivity = context.getSystemService(ConnectivityManager::class.java) ?: return
    val callback = object : ConnectivityManager.NetworkCallback() {
      override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
        val addresses = linkProperties.linkAddresses.map { it.toString() }.toSet()
        if (observations.observe(network.networkHandle, addresses)) {
          if (enrolled) enqueueOneTime(expedited = false)
          if (relay) enqueueRelayNow(expedited = false)
        }
      }

      override fun onLost(network: Network) {
        observations.lost()
      }
    }
    try {
      connectivity.registerDefaultNetworkCallback(callback)
      networkCallback = callback
    } catch (error: RuntimeException) {
      Log.w(TAG, "Network changes will not trigger background sync", error)
    }
  }

  override fun onStop() {
    if (enrolled && pending) enqueueOneTime(expedited = true)
    if (relay && pending) enqueueRelayNow(expedited = true)
  }

  override fun onDestroy() {
    val callback = networkCallback ?: return
    networkCallback = null
    try {
      context.getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(callback)
    } catch (error: IllegalArgumentException) {
      Log.w(TAG, "The network callback was not registered", error)
    }
  }

  @Command
  fun configure(invoke: Invoke) {
    val args = invoke.parseArgs(ConfigureArgs::class.java)
    if (args.configDir.isEmpty()) {
      invoke.reject("The app config directory is required")
      return
    }
    preferences.write(SyncSettings(args.enrolled, args.relay, args.configDir))
    enrolled = args.enrolled
    pending = args.pending
    relay = RelayScheduling.shouldRun(args.relay, args.configDir)
    val work = WorkManager.getInstance(context)
    if (relay) {
      val request = PeriodicWorkRequestBuilder<RelayWorker>(
        RelayScheduling.PERIODIC_INTERVAL_MINUTES,
        TimeUnit.MINUTES,
      ).setConstraints(relayConstraints()).build()
      work.enqueueUniquePeriodicWork(RelayScheduling.PERIODIC_WORK, ExistingPeriodicWorkPolicy.UPDATE, request)
    } else {
      work.cancelUniqueWork(RelayScheduling.PERIODIC_WORK)
      work.cancelUniqueWork(RelayScheduling.ONE_TIME_WORK)
    }
    if (args.enrolled) {
      val request = PeriodicWorkRequestBuilder<SyncWorker>(
        SyncScheduling.PERIODIC_INTERVAL_MINUTES,
        TimeUnit.MINUTES,
      ).setConstraints(connected()).build()
      work.enqueueUniquePeriodicWork(SyncScheduling.PERIODIC_WORK, ExistingPeriodicWorkPolicy.UPDATE, request)
    } else {
      work.cancelUniqueWork(SyncScheduling.PERIODIC_WORK)
      work.cancelUniqueWork(SyncScheduling.ONE_TIME_WORK)
    }
    invoke.resolve()
  }

  /**
   * Removes the notifications posted for rows of the notifications list, since the app is in the
   * foreground, and reports whether one of them opened it.
   */
  @Command
  fun takePhoneNotices(invoke: Invoke) {
    invoke.resolve(JSObject().apply { put("opened", PhoneNoticePoster.take(context)) })
  }

  @Command
  fun connectivityStatus(invoke: Invoke) {
    val activities = context.getSystemService(ActivityManager::class.java)
    val usage = context.getSystemService(UsageStatsManager::class.java)
    val standbyRestricted = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
      usage?.appStandbyBucket == UsageStatsManager.STANDBY_BUCKET_RESTRICTED
    invoke.resolve(JSObject().apply {
      put("backgroundRestricted", activities?.isBackgroundRestricted == true)
      put("standbyRestricted", standbyRestricted)
    })
  }

  /**
   * Keeps the window out of screenshots, recents previews, and screen capture while a secret
   * shows, through `FLAG_SECURE`. Accessibility services still read the window.
   */
  @Command
  fun setSecureWindow(invoke: Invoke) {
    val args = invoke.parseArgs(SecureWindowArgs::class.java)
    activity.runOnUiThread {
      try {
        if (args.secure) {
          activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
          activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        invoke.resolve()
      } catch (error: Exception) {
        invoke.reject(error.message ?: "Failed to set the secure window")
      }
    }
  }

  private fun connected(): Constraints = Constraints.Builder()
    .setRequiredNetworkType(NetworkType.CONNECTED)
    .build()

  private fun relayConstraints(): Constraints = Constraints.Builder()
    .setRequiredNetworkType(
      when (RelayScheduling.requiredNetwork) {
        RelayNetwork.CONNECTED -> NetworkType.CONNECTED
      },
    )
    .build()

  private fun enqueueOneTime(expedited: Boolean) {
    val builder = OneTimeWorkRequestBuilder<SyncWorker>()
      .setConstraints(connected())
      .setBackoffCriteria(BackoffPolicy.LINEAR, SyncScheduling.RETRY_BACKOFF_SECONDS, TimeUnit.SECONDS)
      .setInputData(workDataOf(SyncWorker.KEY_ONE_TIME to true))
    if (expedited && SyncScheduling.oneTimeRequest(Build.VERSION.SDK_INT) == OneTimeRequest.EXPEDITED) {
      builder.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
    }
    WorkManager.getInstance(context)
      .enqueueUniqueWork(SyncScheduling.ONE_TIME_WORK, ExistingWorkPolicy.KEEP, builder.build())
  }

  private fun enqueueRelayNow(expedited: Boolean) {
    val builder = OneTimeWorkRequestBuilder<RelayWorker>().setConstraints(relayConstraints())
    if (expedited && SyncScheduling.oneTimeRequest(Build.VERSION.SDK_INT) == OneTimeRequest.EXPEDITED) {
      builder.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
    }
    WorkManager.getInstance(context)
      .enqueueUniqueWork(RelayScheduling.ONE_TIME_WORK, ExistingWorkPolicy.KEEP, builder.build())
  }

  private companion object {
    const val TAG = "GanbaruSync"
  }
}
