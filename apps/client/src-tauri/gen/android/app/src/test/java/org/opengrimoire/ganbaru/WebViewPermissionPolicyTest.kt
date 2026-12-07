package org.opengrimoire.ganbaru

import org.junit.Assert.*
import org.junit.Test

class WebViewPermissionPolicyTest {
  private val video = "android.webkit.resource.VIDEO_CAPTURE"
  private val audio = "android.webkit.resource.AUDIO_CAPTURE"

  @Test
  fun onlyCameraOrMicrophoneCaptureFromTheAppOriginIsAllowed() {
    assertTrue(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", arrayOf(video), null))
    assertTrue(WebViewPermissionPolicy.allowsMediaCapture("https://tauri.localhost", arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("https://evil.example/", arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost.evil.example/", arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost:8080/", arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", arrayOf(video, audio), null))
    assertTrue(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", arrayOf(audio), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("https://evil.example/", arrayOf(audio), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", arrayOf(audio, video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", arrayOf("android.webkit.resource.PROTECTED_MEDIA_ID"), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://tauri.localhost/", emptyArray(), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture(null, arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("file:///sdcard/a.html", arrayOf(video), null))
  }

  @Test
  fun developmentOriginIsAcceptedOnlyWhenSupplied() {
    val dev = "http://192.168.1.20:1420/index.html"
    assertTrue(WebViewPermissionPolicy.allowsMediaCapture("http://192.168.1.20:1420/", arrayOf(video), dev))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://192.168.1.20:1420/", arrayOf(video), null))
    assertFalse(WebViewPermissionPolicy.allowsMediaCapture("http://192.168.1.20:1421/", arrayOf(video), dev))
  }

  @Test
  fun originsAreNormalized() {
    assertEquals("http://tauri.localhost", WebViewPermissionPolicy.origin("HTTP://Tauri.Localhost:80/x?y"))
    assertEquals("https://a.example:8443", WebViewPermissionPolicy.origin("https://a.example:8443/"))
    assertNull(WebViewPermissionPolicy.origin("tauri://localhost/"))
    assertNull(WebViewPermissionPolicy.origin("not a url"))
  }
}
