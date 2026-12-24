package org.opengrimoire.ganbaru.mobile.media

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.view.PixelCopy
import android.view.WindowManager
import android.webkit.WebView
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt

private const val SNAPSHOT_QUALITY = 82
private const val MAX_SNAPSHOT_WIDTH = 1_080

/** Copying at twice the wanted width and halving that averages pixels, which keeps small text readable. */
private const val OVERSAMPLING = 2

/** A part of the app's page in page units, with the page width that maps those units to window pixels. */
internal data class ViewSnapshotRegion(
  val x: Double,
  val y: Double,
  val width: Double,
  val height: Double,
  val pageWidth: Double,
)

/** Where a WebView sits in its window, in pixels. */
internal data class ViewFrame(val left: Int, val top: Int, val width: Int, val height: Int)

/** The window pixels to copy, and the size of the image they become. */
internal data class SnapshotArea(
  val left: Int,
  val top: Int,
  val right: Int,
  val bottom: Int,
  val imageWidth: Int,
  val imageHeight: Int,
)

/** Maps a page region to window pixels cut to the WebView, or returns null when none of it is on screen. */
internal fun snapshotArea(region: ViewSnapshotRegion, frame: ViewFrame, imageWidth: Int): SnapshotArea? {
  val values = listOf(region.x, region.y, region.width, region.height, region.pageWidth)
  if (values.any { !it.isFinite() } || region.pageWidth <= 0 || imageWidth !in 1..MAX_SNAPSHOT_WIDTH) return null
  val scale = frame.width / region.pageWidth
  val left = (region.x * scale).roundToInt().coerceIn(0, frame.width)
  val top = (region.y * scale).roundToInt().coerceIn(0, frame.height)
  val right = ((region.x + region.width) * scale).roundToInt().coerceIn(0, frame.width)
  val bottom = ((region.y + region.height) * scale).roundToInt().coerceIn(0, frame.height)
  if (right <= left || bottom <= top) return null
  val outputWidth = imageWidth.coerceAtMost(right - left)
  val outputHeight = (outputWidth.toDouble() * (bottom - top) / (right - left)).roundToInt()
  // A sliver far taller than it is wide would ask for an unbounded image, and shows nothing useful.
  if (outputHeight !in 1..outputWidth * 4) return null
  return SnapshotArea(frame.left + left, frame.top + top, frame.left + right, frame.top + bottom, outputWidth, outputHeight)
}

/** Copies what the app's WebView shows on screen into small images. */
internal class ViewSnapshot(private val activity: Activity) {
  /**
   * Copies a region to a JPEG data URL. `onResult` gets null when the window is kept out of screenshots or the region
   * is off screen. Call on the main thread.
   */
  fun capture(
    webView: WebView,
    region: ViewSnapshotRegion,
    imageWidth: Int,
    onResult: (Result<String?>) -> Unit,
  ) {
    val window = activity.window
    if (window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0) {
      onResult(Result.success(null))
      return
    }
    val origin = IntArray(2)
    webView.getLocationInWindow(origin)
    val area = snapshotArea(region, ViewFrame(origin[0], origin[1], webView.width, webView.height), imageWidth)
    if (area == null) {
      onResult(Result.success(null))
      return
    }
    val copy = Bitmap.createBitmap(
      area.imageWidth * OVERSAMPLING,
      area.imageHeight * OVERSAMPLING,
      Bitmap.Config.ARGB_8888,
    )
    PixelCopy.request(
      window,
      Rect(area.left, area.top, area.right, area.bottom),
      copy,
      { status ->
        if (status == PixelCopy.SUCCESS) {
          Thread { onResult(runCatching { encode(copy, area) }) }.start()
        } else {
          copy.recycle()
          onResult(Result.failure(IllegalStateException("The window copy failed with status $status")))
        }
      },
      Handler(Looper.getMainLooper()),
    )
  }

  private fun encode(copy: Bitmap, area: SnapshotArea): String {
    val image = Bitmap.createScaledBitmap(copy, area.imageWidth, area.imageHeight, true)
    try {
      val bytes = ByteArrayOutputStream()
      check(image.compress(Bitmap.CompressFormat.JPEG, SNAPSHOT_QUALITY, bytes)) { "The snapshot could not be encoded" }
      return "data:image/jpeg;base64,${Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP)}"
    } finally {
      image.recycle()
      copy.recycle()
    }
  }
}
