package org.opengrimoire.ganbaru.mobile.notifications

import android.content.Intent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileNotificationsPluginTest {
  @Test
  fun exactAlarmAccessIsRequiredFromAndroidTwelve() {
    assertFalse(ExactAlarmCapability.isRequired(30))
    assertTrue(ExactAlarmCapability.isRequired(31))
    assertTrue(ExactAlarmCapability.isRequired(36))
  }

  @Test
  fun backgroundAutostartRegistryCoversMainstreamManufacturerFamilies() {
    val identifiers = listOf(
      "Xiaomi" to "Redmi",
      "Huawei" to "Huawei",
      "Honor" to "HONOR",
      "OPPO" to "OPPO",
      "realme" to "realme",
      "OnePlus" to "OnePlus",
      "vivo" to "iQOO",
      "asus" to "ROG",
      "TECNO" to "TECNO",
      "ZTE" to "nubia",
    )

    identifiers.forEach { (manufacturer, brand) ->
      assertTrue(
        "$manufacturer should have an autostart destination",
        BackgroundExecutionSettingsRegistry.candidates(
          BackgroundSettingsDestination.AUTOSTART,
          manufacturer,
          brand,
        ).isNotEmpty(),
      )
    }
  }

  @Test
  fun samsungUsesItsDocumentedNeverSleepingRouteOnlyForBatteryReview() {
    assertTrue(
      BackgroundExecutionSettingsRegistry.candidates(
        BackgroundSettingsDestination.AUTOSTART,
        " samsung ",
        "SAMSUNG",
      ).isEmpty(),
    )

    val batteryCandidates = BackgroundExecutionSettingsRegistry.candidates(
      BackgroundSettingsDestination.BATTERY,
      "Samsung",
      "Samsung",
    )
    val documentedRoute = batteryCandidates.first() as BackgroundSettingsIntentSpec.Action
    assertEquals(
      "com.samsung.android.sm.ACTION_OPEN_CHECKABLE_LISTACTIVITY",
      documentedRoute.action,
    )
    assertEquals("com.samsung.android.lool", documentedRoute.packageName)
    assertEquals(2, documentedRoute.integerExtras["activity_type"])
  }

  @Test
  fun stockAndroidDoesNotAdvertiseAFalseAutostartControl() {
    assertTrue(
      BackgroundExecutionSettingsRegistry.candidates(
        BackgroundSettingsDestination.AUTOSTART,
        "Google",
        "google",
      ).isEmpty(),
    )
    assertTrue(
      BackgroundExecutionSettingsRegistry.candidates(
        BackgroundSettingsDestination.AUTOSTART,
        "motorola",
        "motorola",
      ).isEmpty(),
    )
  }

  @Test
  fun restoreReceiversAcceptOnlyTheirDeclaredSystemActions() {
    assertTrue(isNotificationRestoreAction(Intent.ACTION_BOOT_COMPLETED))
    assertTrue(isNotificationRestoreAction(Intent.ACTION_MY_PACKAGE_REPLACED))
    assertTrue(isNotificationRestoreAction(Intent.ACTION_TIME_CHANGED))
    assertTrue(isNotificationRestoreAction(Intent.ACTION_TIMEZONE_CHANGED))
    assertFalse(isNotificationRestoreAction(null))
    assertFalse(isNotificationRestoreAction("org.opengrimoire.ganbaru.UNTRUSTED_RESTORE"))
  }

  @Test
  fun remindersAreDueOnlyWithinTheirWindowAndDoNotRepeatAfterDelivery() {
    val reminder = PomodoroReminder(
      "reminder-a", "event-a", 1_000, 5_000, "Focus due", "Open the app to start", "Focus", "Reminders",
    )
    reminder.validate()
    assertFalse(reminder.isDue(999, emptySet()))
    assertTrue(reminder.isDue(1_000, emptySet()))
    assertTrue(reminder.isDue(4_999, emptySet()))
    assertFalse(reminder.isDue(5_000, emptySet()))
    assertFalse(reminder.isDue(2_000, setOf(reminder.id)))
  }

  @Test
  fun completionReceiptsPreserveBothIdentitiesWithoutDelimiterCollisions() {
    assertEquals(
      PomodoroNotificationScheduler.completionReceipt("run", "phase"),
      PomodoroNotificationScheduler.completionReceipt("run", "phase"),
    )
    assertFalse(
      PomodoroNotificationScheduler.completionReceipt("a", "b:c") ==
        PomodoroNotificationScheduler.completionReceipt("a:b", "c"),
    )
    assertFalse(
      PomodoroNotificationScheduler.completionReceipt("run", "phase-1") ==
        PomodoroNotificationScheduler.completionReceipt("run", "phase-2"),
    )
  }

  @Test
  fun acceptedPhaseAdvancesOnlyToTheBreakAnnouncedAfterARunningPhase() {
    val current = projection()
    assertEquals("phase-a", acceptedPomodoroPhase(current, 2_000)?.id)
    assertEquals(null, acceptedPomodoroPhase(current, 500))
    assertEquals(null, acceptedPomodoroPhase(current, 5_000))
    val future = current.phases.single().copy(id = "future", startsAtEpochMs = 5_000, endsAtEpochMs = 8_000)
    val announced = current.copy(
      phases = current.phases + PomodoroNotificationPhase("phase-a:next", "short_break", 1, 5_000, 8_000),
    )
    assertEquals("phase-a", acceptedPomodoroPhase(announced, 4_999)?.id)
    assertEquals("phase-a:next", acceptedPomodoroPhase(announced, 5_000)?.id)
    assertEquals("phase-a:next", acceptedPomodoroPhase(announced, 7_999)?.id)
    assertEquals(null, acceptedPomodoroPhase(announced, 8_000))
    assertEquals(null, acceptedPomodoroPhase(announced.copy(eventEndsAtEpochMs = 6_000), 6_000))
    assertEquals("phase-a", acceptedPomodoroPhase(announced.copy(isRunning = false), 6_000)?.id)
    assertEquals(null, acceptedPomodoroPhase(current.copy(phases = listOf(future)), 2_000))
    assertEquals(null, acceptedPomodoroPhase(current.copy(generatedAtEpochMs = 3_000), 2_000))
    assertEquals("phase-a", acceptedPomodoroPhase(current.copy(isRunning = false), 6_000)?.id)
    assertEquals(null, acceptedPomodoroPhase(current.copy(isRunning = false), 10_000))
    assertEquals(null, acceptedPomodoroPhase(current.copy(isRunning = false, remainingSeconds = 0), 6_000))
    assertEquals(null, acceptedPomodoroPhase(current.copy(isRunning = false, generatedAtEpochMs = 7_000), 6_000))
  }

  @Test
  fun aRunThatWaitsForTheUserHoldsItsLastStartedPhaseUntilTheEventEnds() {
    val current = projection()
    val announced = current.copy(
      phases = current.phases + PomodoroNotificationPhase("phase-a:next", "short_break", 1, 5_000, 8_000),
    )
    assertEquals("focus", heldPhase(current, 6_000)?.second)
    assertEquals("focus", heldPhase(announced, 4_999)?.second)
    assertEquals("short_break", heldPhase(announced, 8_500)?.second)
    assertEquals(announced, heldPhase(announced, 8_500)?.first)
    assertEquals(null, heldPhase(announced, 10_000))
    assertEquals(null, heldPhase(current, 500))
  }

  @Test
  fun focusNotificationActionsAcceptOnlyKnownCommandsForBoundedPhaseIdentity() {
    assertTrue(FocusNotificationAction("resume", "run-a", "phase-a").isValid())
    assertTrue(FocusNotificationAction("return", "run-a", "phase-a:next").isValid())
    assertFalse(FocusNotificationAction("stop", "run-a", "phase-a").isValid())
    assertFalse(FocusNotificationAction("resume", "", "phase-a").isValid())
    assertFalse(FocusNotificationAction("resume", "run-a", " ").isValid())
    assertFalse(FocusNotificationAction("resume", "r".repeat(129), "phase-a").isValid())
  }

  @Test
  fun aPausedRunThatItsDeviceLeftKeepsOneReminderScheduleUntilItsEventEnds() {
    val paused = projection().copy(
      eventEndsAtEpochMs = 500_000, isRunning = false, isResumable = true, remindsPaused = true,
    )
    val first = pausedReminderFor(paused, null, 2_000)
    assertEquals(PausedReminder("run-a", 62_000, dismissed = false), first)
    assertEquals(first, pausedReminderFor(paused, first, 30_000))
    assertEquals(122_001L, pausedReminderFor(paused, first, 62_001)?.nextAtEpochMs)
    assertEquals(null, pausedReminderFor(paused, first, 500_000))
    assertEquals(null, pausedReminderFor(paused.copy(remindsPaused = false), first, 30_000))
  }

  @Test
  fun aDismissedReminderStaysQuietForItsRunOnly() {
    val paused = projection().copy(
      eventEndsAtEpochMs = 500_000, isRunning = false, isResumable = true, remindsPaused = true,
    )
    val dismissed = PausedReminder("run-a", 62_000, dismissed = true)
    assertEquals(dismissed, pausedReminderFor(paused, dismissed, 90_000))
    assertEquals(
      PausedReminder("run-b", 150_000, dismissed = false),
      pausedReminderFor(paused.copy(runId = "run-b"), dismissed, 90_000),
    )
  }

  private fun projection(): PomodoroNotificationProjection = PomodoroNotificationProjection(
    runId = "run-a", eventId = "event-a", eventTitle = "Focus", eventDate = "2026-09-06",
    eventEndsAtEpochMs = 10_000, generatedAtEpochMs = 1_000, isRunning = true, isResumable = false,
    remindsPaused = false,
    pauseLiftsBlocking = false, remainingSeconds = 4, totalSeconds = 4, configJson = "{}",
    phases = listOf(PomodoroNotificationPhase("phase-a", "focus", 1, 1_000, 5_000)),
    copy = PomodoroNotificationCopy(
      "Focus", "Focus", "Alerts", "Alerts", "Focus", "Short break", "Long break", "Paused", "Resume focus",
      "Return to focus",
      "Focus interval ended", "Ready to return", "Open the app to continue",
      "Focus session is paused", "Still paused", "Stop asking",
    ),
  )
}
