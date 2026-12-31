package org.opengrimoire.ganbaru.mobile.updates

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.HttpsURLConnection
import kotlin.concurrent.thread

/** Cache subfolder that holds one update attempt's downloads. */
private const val UPDATE_DIRECTORY = "apk-update"
private const val CONNECT_TIMEOUT_MS = 20_000
private const val READ_TIMEOUT_MS = 60_000
private const val COPY_BUFFER_BYTES = 64 * 1024
private const val PROGRESS_STEP_BYTES = 512L * 1024
private const val PROGRESS_INTERVAL_MS = 250L
/** Free space kept beyond a download so the update never fills the device. */
private const val SPACE_MARGIN_BYTES = 64L * 1024 * 1024
private const val INSTALL_STATUS_ACTION = "org.opengrimoire.ganbaru.mobile.updates.INSTALL_STATUS"
private const val EXTRA_TOKEN = "org.opengrimoire.ganbaru.mobile.updates.TOKEN"
/** The authority suffix of [UpdateFileProvider], after the application id. */
private const val FILE_PROVIDER_SUFFIX = ".updates.fileprovider"
private const val APK_MIME_TYPE = "application/vnd.android.package-archive"
/** Delay after the confirmation closes before an unanswered, vanished session counts as cancelled. */
private const val CANCEL_CHECK_DELAY_MS = 1_500L
/** Tells the page that a tap on the update notification waits to be taken. */
private const val NOTICE_TAPPED_EVENT = "ganbaru:update-notice-tapped"
private val REDIRECT_STATUSES = setOf(301, 302, 303, 307, 308)

/** Rejection codes; the Rust bridge maps them to update error codes. */
private object Codes {
  const val UNAVAILABLE = "unavailable"
  const val BUSY = "busy"
  const val NETWORK = "network"
  const val STORAGE = "storage"
  const val VERIFICATION = "verification"
  const val PACKAGE_MISMATCH = "packageMismatch"
  const val INSTALL_FAILED = "installFailed"
}

/** A failure with the rejection code the bridge reports. */
private class UpdateFailure(val code: String, message: String) : Exception(message)

@InvokeArg
internal class FetchArgs {
  lateinit var url: String
  lateinit var destinationPath: String
  var maxBytes: Long = 0
  var channel: Channel? = null
}

@InvokeArg
internal class InstallArgs {
  lateinit var path: String
  lateinit var sha256: String
  lateinit var versionName: String
  var maxBytes: Long = 0
}

/** One install session waiting for its status broadcast. */
private class PendingInstall(
  val invoke: Invoke,
  val apk: File,
  val sessionId: Int,
  val token: String,
  val receiver: BroadcastReceiver,
) {
  val settled = AtomicBoolean(false)
  @Volatile var confirmationShown = false
}

/**
 * Downloads, checks, and installs release APKs of this app.
 *
 * Rust chooses every URL and verifies the signed checksums; this plugin performs single HTTPS
 * requests without following redirects, checks the archive's package and signer against the
 * installed app, and installs through a `PackageInstaller` session. Some phones, such as MIUI ones,
 * refuse sessions of apps that are not a store; there the same file opens in Android's own install
 * screen, where the person confirms the update.
 */
@TauriPlugin
class MobileUpdatesPlugin(private val activity: Activity) : Plugin(activity) {
  private val mainHandler = Handler(Looper.getMainLooper())
  private val installRunning = AtomicBoolean(false)
  @Volatile private var pendingInstall: PendingInstall? = null
  private var webView: WebView? = null
  private val noticeTapped = AtomicBoolean(false)

  private fun updateDirectory(): File = File(activity.cacheDir, UPDATE_DIRECTORY)

  override fun load(webView: WebView) {
    super.load(webView)
    this.webView = webView
    noticeTapped.set(UpdateNotice.takeTap(activity, activity.intent))
    UpdateNotice.clearFromEarlierBuild(activity)
    // A successful update replaces the process before Rust can clean up, so leftovers go here.
    thread(name = "ganbaru-apk-update-cleanup") { updateDirectory().deleteRecursively() }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    if (!UpdateNotice.takeTap(activity, intent)) return
    noticeTapped.set(true)
    // The page may still be starting; it also asks for a waiting tap when it is ready.
    webView?.evaluateJavascript("window.dispatchEvent(new Event('$NOTICE_TAPPED_EVENT'))", null)
  }

  @Command
  fun postNotice(invoke: Invoke) {
    UpdateNotice.post(activity, invoke.parseArgs(UpdateNoticeArgs::class.java))
    invoke.resolve()
  }

  @Command
  fun clearNotice(invoke: Invoke) {
    UpdateNotice.clear(activity)
    invoke.resolve()
  }

  @Command
  fun takeNoticeTap(invoke: Invoke) {
    invoke.resolve(JSObject().apply { put("tapped", noticeTapped.getAndSet(false)) })
  }

  @Command
  fun status(invoke: Invoke) {
    val debuggable = (activity.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
    invoke.resolve(
      JSObject().apply {
        put("debuggable", debuggable)
        put("canRequestPackageInstalls", activity.packageManager.canRequestPackageInstalls())
      },
    )
  }

  @Command
  fun openInstallPermissionSettings(invoke: Invoke) {
    val intent = Intent(
      Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
      Uri.parse("package:${activity.packageName}"),
    )
    try {
      startActivityForResult(invoke, intent, "installPermissionResult")
    } catch (error: Exception) {
      invoke.reject(error.message ?: "The install permission settings could not open", Codes.UNAVAILABLE)
    }
  }

  @ActivityCallback
  fun installPermissionResult(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) {
    // The settings screen returns no result; the permission state is the answer.
    invoke.resolve(
      JSObject().apply { put("granted", activity.packageManager.canRequestPackageInstalls()) },
    )
  }

  @Command
  fun prepareDownloads(invoke: Invoke) {
    thread(name = "ganbaru-apk-update-prepare") {
      val directory = updateDirectory()
      directory.deleteRecursively()
      if (!directory.mkdirs()) {
        invoke.reject("The update download folder could not be created", Codes.STORAGE)
        return@thread
      }
      invoke.resolve(JSObject().apply { put("directory", directory.absolutePath) })
    }
  }

  @Command
  fun fetch(invoke: Invoke) {
    val args = invoke.parseArgs(FetchArgs::class.java)
    thread(name = "ganbaru-apk-update-fetch") {
      try {
        invoke.resolve(fetchOnce(args))
      } catch (failure: UpdateFailure) {
        invoke.reject(failure.message, failure.code)
      } catch (error: IOException) {
        invoke.reject(error.message ?: "The download failed", Codes.NETWORK)
      } catch (error: Exception) {
        invoke.reject(error.message ?: "The download failed", Codes.NETWORK)
      }
    }
  }

  /** Perform one request: report a redirect target, or stream the body to the destination. */
  private fun fetchOnce(args: FetchArgs): JSObject {
    val url = URL(args.url)
    if (url.protocol != "https") throw UpdateFailure(Codes.NETWORK, "Only HTTPS downloads are allowed")
    if (args.maxBytes <= 0) throw UpdateFailure(Codes.STORAGE, "The download size limit is invalid")
    val destination = fileInsideUpdateDirectory(args.destinationPath)
    val connection = url.openConnection() as? HttpsURLConnection
      ?: throw UpdateFailure(Codes.NETWORK, "Only HTTPS downloads are allowed")
    try {
      connection.instanceFollowRedirects = false
      connection.connectTimeout = CONNECT_TIMEOUT_MS
      connection.readTimeout = READ_TIMEOUT_MS
      connection.useCaches = false
      connection.setRequestProperty("Accept", "application/octet-stream")
      // Keeps the received byte count equal to the declared length and the signed digest's input.
      connection.setRequestProperty("Accept-Encoding", "identity")
      val status = connection.responseCode
      if (status in REDIRECT_STATUSES) {
        val location = connection.getHeaderField("Location")
          ?: throw UpdateFailure(Codes.NETWORK, "The download redirect has no target")
        return JSObject().apply { put("redirect", location) }
      }
      if (status != HttpURLConnection.HTTP_OK) {
        throw UpdateFailure(Codes.NETWORK, "The download failed with HTTP status $status")
      }
      val declared = connection.contentLengthLong.takeIf { it >= 0 }
      if (declared != null && declared > args.maxBytes) {
        throw UpdateFailure(Codes.NETWORK, "The download is larger than allowed")
      }
      val needed = (declared ?: 0) + SPACE_MARGIN_BYTES
      val parent = destination.parentFile ?: throw UpdateFailure(Codes.STORAGE, "The download path is invalid")
      if (parent.usableSpace < needed) {
        throw UpdateFailure(Codes.STORAGE, "There is not enough free space for the update")
      }
      val received = connection.inputStream.use { input ->
        FileOutputStream(destination).use { output ->
          copyBounded(input, output, args.maxBytes, declared, args.channel)
        }
      }
      return JSObject().apply { put("bytes", received) }
    } finally {
      connection.disconnect()
    }
  }

  private fun copyBounded(
    input: java.io.InputStream,
    output: FileOutputStream,
    maxBytes: Long,
    total: Long?,
    channel: Channel?,
  ): Long {
    val buffer = ByteArray(COPY_BUFFER_BYTES)
    var received = 0L
    var reportedBytes = 0L
    var reportedAt = 0L
    while (true) {
      val count = input.read(buffer)
      if (count < 0) break
      received += count
      if (received > maxBytes) throw UpdateFailure(Codes.NETWORK, "The download is larger than allowed")
      try {
        output.write(buffer, 0, count)
      } catch (error: IOException) {
        throw UpdateFailure(Codes.STORAGE, error.message ?: "The download could not be saved")
      }
      val now = System.currentTimeMillis()
      if (channel != null && received - reportedBytes >= PROGRESS_STEP_BYTES && now - reportedAt >= PROGRESS_INTERVAL_MS) {
        sendProgress(channel, received, total)
        reportedBytes = received
        reportedAt = now
      }
    }
    if (total != null && received != total) {
      throw UpdateFailure(Codes.NETWORK, "The download ended early")
    }
    try {
      output.fd.sync()
    } catch (error: IOException) {
      throw UpdateFailure(Codes.STORAGE, error.message ?: "The download could not be saved")
    }
    channel?.let { sendProgress(it, received, total) }
    return received
  }

  private fun sendProgress(channel: Channel, received: Long, total: Long?) {
    channel.send(
      JSObject().apply {
        put("received", received)
        if (total != null) put("total", total)
      },
    )
  }

  /** Resolve `path` to a direct child of the update folder, refusing anything else. */
  private fun fileInsideUpdateDirectory(path: String): File {
    val directory = updateDirectory().canonicalFile
    val file = File(path).canonicalFile
    if (file.parentFile != directory) {
      throw UpdateFailure(Codes.STORAGE, "The download path is outside the update folder")
    }
    return file
  }

  @Command
  fun install(invoke: Invoke) {
    val args = invoke.parseArgs(InstallArgs::class.java)
    if (!installRunning.compareAndSet(false, true)) {
      invoke.reject("An install is already running", Codes.BUSY)
      return
    }
    UpdateNotice.hide(activity)
    thread(name = "ganbaru-apk-update-install") {
      try {
        val apk = fileInsideUpdateDirectory(args.path)
        if (!apk.isFile || apk.length() <= 0 || apk.length() > args.maxBytes) {
          throw UpdateFailure(Codes.VERIFICATION, "The update file is missing or has an invalid size")
        }
        checkArchiveMatchesInstalledApp(apk, args.versionName)
        startInstallSession(invoke, apk, args.sha256.lowercase())
      } catch (failure: UpdateFailure) {
        installRunning.set(false)
        invoke.reject(failure.message, failure.code)
      } catch (error: Exception) {
        installRunning.set(false)
        invoke.reject(error.message ?: "The update could not be installed", Codes.INSTALL_FAILED)
      }
    }
  }

  /** Require the archive to be a newer build of this app, signed by the installed app's signer. */
  private fun checkArchiveMatchesInstalledApp(apk: File, expectedVersion: String) {
    val packageManager = activity.packageManager
    val archive = archiveInfo(packageManager, apk)
      ?: throw UpdateFailure(Codes.PACKAGE_MISMATCH, "The update file is not a readable app package")
    if (archive.packageName != activity.packageName) {
      throw UpdateFailure(Codes.PACKAGE_MISMATCH, "The update file belongs to another app")
    }
    if (archive.versionName != expectedVersion) {
      throw UpdateFailure(Codes.PACKAGE_MISMATCH, "The update file has an unexpected version")
    }
    val installed = installedInfo(packageManager)
    if (archive.longVersionCode <= installed.longVersionCode) {
      throw UpdateFailure(Codes.PACKAGE_MISMATCH, "The update file is not newer than this app")
    }
    if (!signedBySameSigner(archive, installed)) {
      throw UpdateFailure(Codes.PACKAGE_MISMATCH, "The update file has a different signing certificate")
    }
  }

  @Suppress("DEPRECATION")
  private fun archiveInfo(packageManager: PackageManager, apk: File): PackageInfo? {
    val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
    return packageManager.getPackageArchiveInfo(apk.absolutePath, flags)
  }

  @Suppress("DEPRECATION")
  private fun installedInfo(packageManager: PackageManager): PackageInfo {
    val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
    return packageManager.getPackageInfo(activity.packageName, flags)
  }

  /** The current signers of a package, from signing info when present, else the legacy list. */
  @Suppress("DEPRECATION")
  private fun currentSigners(info: PackageInfo): Set<String>? {
    val signers = info.signingInfo?.apkContentsSigners ?: info.signatures
    return signers?.map { it.toCharsString() }?.toSet()?.takeIf { it.isNotEmpty() }
  }

  /**
   * Whether the archive is signed by the installed app's signer, directly or through a key
   * rotation the archive's signing lineage proves.
   */
  private fun signedBySameSigner(archive: PackageInfo, installed: PackageInfo): Boolean {
    val installedSigners = currentSigners(installed) ?: return false
    val archiveSigners = currentSigners(archive) ?: return false
    if (archiveSigners == installedSigners) return true
    val signing = archive.signingInfo ?: return false
    if (signing.hasMultipleSigners() || installedSigners.size != 1) return false
    val lineage = signing.signingCertificateHistory?.map { it.toCharsString() }?.toSet() ?: return false
    return lineage.containsAll(installedSigners)
  }

  /** Write the APK into an install session while re-hashing it, then commit the session. */
  private fun startInstallSession(invoke: Invoke, apk: File, expectedSha256: String) {
    val installer = activity.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
      setAppPackageName(activity.packageName)
      setSize(apk.length())
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
      }
    }
    val sessionId = installer.createSession(params)
    val session = try {
      installer.openSession(sessionId)
    } catch (error: Exception) {
      installer.abandonSession(sessionId)
      throw UpdateFailure(Codes.INSTALL_FAILED, error.message ?: "The install session could not open")
    }
    try {
      val digest = MessageDigest.getInstance("SHA-256")
      FileInputStream(apk).use { input ->
        session.openWrite("base.apk", 0, apk.length()).use { output ->
          val buffer = ByteArray(COPY_BUFFER_BYTES)
          while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            digest.update(buffer, 0, count)
            output.write(buffer, 0, count)
          }
          session.fsync(output)
        }
      }
      if (hex(digest.digest()) != expectedSha256) {
        throw UpdateFailure(Codes.VERIFICATION, "The update file changed after verification")
      }
      val pending = registerStatusReceiver(invoke, apk, sessionId)
      session.commit(statusIntent(pending.token, sessionId).intentSender)
    } catch (error: Exception) {
      session.abandon()
      pendingInstall?.let { if (it.sessionId == sessionId) clearPending(it) }
      throw error
    } finally {
      session.close()
    }
  }

  private fun registerStatusReceiver(invoke: Invoke, apk: File, sessionId: Int): PendingInstall {
    val token = randomToken()
    val receiver = object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        onInstallStatus(intent)
      }
    }
    val pending = PendingInstall(invoke, apk, sessionId, token, receiver)
    pendingInstall = pending
    // Not exported: on older Android versions the compat call guards it with a signature permission.
    ContextCompat.registerReceiver(
      activity,
      receiver,
      IntentFilter(INSTALL_STATUS_ACTION),
      ContextCompat.RECEIVER_NOT_EXPORTED,
    )
    return pending
  }

  private fun statusIntent(token: String, sessionId: Int): PendingIntent {
    val intent = Intent(INSTALL_STATUS_ACTION)
      .setPackage(activity.packageName)
      .putExtra(EXTRA_TOKEN, token)
    // The installer fills in status extras, which needs a mutable intent on Android 12 and later.
    val mutability = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
    return PendingIntent.getBroadcast(
      activity,
      sessionId,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or mutability,
    )
  }

  private fun onInstallStatus(intent: Intent) {
    val pending = pendingInstall ?: return
    if (intent.getStringExtra(EXTRA_TOKEN) != pending.token) return
    if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != pending.sessionId) return
    when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
      PackageInstaller.STATUS_PENDING_USER_ACTION -> {
        val confirmation = confirmationIntent(intent)
        if (confirmation == null) {
          settle(pending) { it.reject("The install confirmation is missing", Codes.INSTALL_FAILED) }
          return
        }
        try {
          pending.confirmationShown = true
          activity.startActivity(confirmation)
        } catch (error: Exception) {
          activity.packageManager.packageInstaller.abandonSession(pending.sessionId)
          settle(pending) { it.reject(error.message ?: "The install confirmation could not open", Codes.INSTALL_FAILED) }
        }
      }
      PackageInstaller.STATUS_SUCCESS -> settle(pending) { it.resolve(outcome("installed")) }
      PackageInstaller.STATUS_FAILURE_ABORTED -> settle(pending) { it.resolve(outcome("cancelled")) }
      else -> {
        if (sessionRefused(pending, status)) {
          openInstallScreen(pending)
          return
        }
        val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        settle(pending) {
          it.reject(message ?: "The update could not be installed (status $status)", Codes.INSTALL_FAILED)
        }
      }
    }
  }

  /**
   * Whether the phone refused the session itself, before asking the person. Statuses that name a
   * problem with the APK or the storage would fail the same way in the install screen.
   */
  private fun sessionRefused(pending: PendingInstall, status: Int): Boolean =
    !pending.confirmationShown &&
      (status == PackageInstaller.STATUS_FAILURE || status == PackageInstaller.STATUS_FAILURE_BLOCKED)

  /** Open the verified APK in Android's install screen, whose result settles the same install. */
  @Suppress("DEPRECATION")
  private fun openInstallScreen(pending: PendingInstall) {
    if (!pending.settled.compareAndSet(false, true)) return
    // The install stays running, and the file in place, until the install screen returns.
    releaseReceiver(pending)
    try {
      val uri = FileProvider.getUriForFile(activity, activity.packageName + FILE_PROVIDER_SUFFIX, pending.apk)
      val intent = Intent(Intent.ACTION_INSTALL_PACKAGE)
        .setDataAndType(uri, APK_MIME_TYPE)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        .putExtra(Intent.EXTRA_RETURN_RESULT, true)
      startActivityForResult(pending.invoke, intent, "installScreenResult")
    } catch (error: Exception) {
      installRunning.set(false)
      pending.invoke.reject(error.message ?: "Android's install screen could not open", Codes.INSTALL_FAILED)
    }
  }

  @ActivityCallback
  fun installScreenResult(invoke: Invoke, result: ActivityResult) {
    installRunning.set(false)
    when (result.resultCode) {
      Activity.RESULT_OK -> invoke.resolve(outcome("installed"))
      Activity.RESULT_CANCELED -> invoke.resolve(outcome("cancelled"))
      else -> invoke.reject("Android's install screen reported a failure", Codes.INSTALL_FAILED)
    }
  }

  @Suppress("DEPRECATION")
  private fun confirmationIntent(intent: Intent): Intent? =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
    } else {
      intent.getParcelableExtra(Intent.EXTRA_INTENT)
    }

  override fun onResume() {
    super.onResume()
    val pending = pendingInstall ?: return
    if (!pending.confirmationShown) return
    // Some Android versions close the confirmation without a status when it is dismissed.
    mainHandler.postDelayed({
      if (pendingInstall === pending && !pending.settled.get() &&
        activity.packageManager.packageInstaller.getSessionInfo(pending.sessionId) == null
      ) {
        settle(pending) { it.resolve(outcome("cancelled")) }
      }
    }, CANCEL_CHECK_DELAY_MS)
  }

  override fun onDestroy() {
    pendingInstall?.let { clearPending(it) }
    super.onDestroy()
  }

  private fun settle(pending: PendingInstall, answer: (Invoke) -> Unit) {
    if (!pending.settled.compareAndSet(false, true)) return
    clearPending(pending)
    answer(pending.invoke)
  }

  private fun clearPending(pending: PendingInstall) {
    releaseReceiver(pending)
    installRunning.set(false)
  }

  private fun releaseReceiver(pending: PendingInstall) {
    if (pendingInstall === pending) pendingInstall = null
    try {
      activity.unregisterReceiver(pending.receiver)
    } catch (_: IllegalArgumentException) {
      // The receiver was never registered or is already gone.
    }
  }

  private fun outcome(value: String) = JSObject().apply { put("outcome", value) }

  private fun randomToken(): String {
    val bytes = ByteArray(16)
    SecureRandom().nextBytes(bytes)
    return hex(bytes)
  }

  private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
