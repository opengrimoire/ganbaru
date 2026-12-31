package org.opengrimoire.ganbaru.mobile.notifications

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import org.json.JSONArray
import org.json.JSONObject

internal const val POMODORO_CHANNEL_ID = "pomodoro-active-v1"
internal const val POMODORO_ALERTS_CHANNEL_ID = "pomodoro-alerts-v1"
internal const val POMODORO_NOTIFICATION_ID = 1_500_000_001
internal const val POMODORO_ALERT_NOTIFICATION_ID = 1_500_000_002
internal const val POMODORO_RETURN_NOTIFICATION_ID = 1_500_000_005
private const val POMODORO_NOTIFICATION_STORE = "GANBARU_POMODORO_NOTIFICATION_STORE"
private const val POMODORO_NOTIFICATION_KEY = "acceptedPhaseV5"
private const val POMODORO_COPY_KEY = "notificationCopyV4"
private const val POMODORO_COMPLETION_KEY = "lastCompletedPhaseV1"
private const val POMODORO_ALARM_REQUEST_CODE = 1_500_000_003
private const val EXTRA_RUN_ID = "ganbaruPomodoroRunId"
private const val EXTRA_PHASE_ID = "ganbaruPomodoroPhaseId"
private const val EXTRA_BOUNDARY_EPOCH_MS = "ganbaruPomodoroBoundaryEpochMs"
private const val MAX_PHASES = 2
private const val ACTION_SYNCHRONIZE =
  "org.opengrimoire.ganbaru.mobile.notifications.action.SYNCHRONIZE_POMODORO"
private const val ACTION_DELIVER_BOUNDARY =
  "org.opengrimoire.ganbaru.mobile.notifications.action.DELIVER_POMODORO_BOUNDARY"

internal data class PomodoroNotificationPhase(
  val id: String,
  val phase: String,
  val rhythmPosition: Int,
  val startsAtEpochMs: Long,
  val endsAtEpochMs: Long,
)

internal data class PomodoroNotificationCopy(
  val channelName: String,
  val channelDescription: String,
  val alertsChannelName: String,
  val alertsChannelDescription: String,
  val focusTitle: String,
  val shortBreakTitle: String,
  val longBreakTitle: String,
  val pausedText: String,
  val resumeLabel: String,
  val returnLabel: String,
  val focusCompleteTitle: String,
  val breakCompleteTitle: String,
  val sessionCompleteText: String,
  val pausedReminderTitle: String,
  val pausedReminderBody: String,
  val dismissPromptsLabel: String,
)

internal data class PomodoroNotificationProjection(
  val runId: String,
  val eventId: String,
  val eventTitle: String?,
  val eventDate: String,
  val eventEndsAtEpochMs: Long,
  val generatedAtEpochMs: Long,
  val isRunning: Boolean,
  /** Whether the paused notification may offer Resume: only a manual pause, which Resume ends. */
  val isResumable: Boolean,
  /** Whether the pause repeats a reminder: the device that ran the phase quit and left it paused. */
  val remindsPaused: Boolean,
  /**
   * Whether the distraction blocker's pause setting lifts phase blocking now. Rust computes it from the
   * shared rule, so Android applies it without knowing which pauses qualify.
   */
  val pauseLiftsBlocking: Boolean,
  val remainingSeconds: Int,
  val totalSeconds: Int,
  /** The rhythm of the run, or null for a run that another device executes. */
  val configJson: String?,
  val phases: List<PomodoroNotificationPhase>,
  val copy: PomodoroNotificationCopy,
)

/**
 * Return the phase that the projection shows at `now`: the accepted current phase, or the break
 * that Rust announced after a running focus phase once that phase ended.
 */
internal fun acceptedPomodoroPhase(
  projection: PomodoroNotificationProjection,
  now: Long,
): PomodoroNotificationPhase? {
  if (projection.remainingSeconds <= 0) return null
  val phase = projection.phases.firstOrNull() ?: return null
  if (projection.generatedAtEpochMs > now || phase.startsAtEpochMs > now) return null
  if (now >= projection.eventEndsAtEpochMs) return null
  if (!projection.isRunning || now < phase.endsAtEpochMs) return phase
  return projection.phases.getOrNull(1)?.takeIf { now < it.endsAtEpochMs }
}

/**
 * The phase whose rules the blocker keeps after the shown phases of `projection` ended: the last
 * one that started, until the event ends. A run that waits for the user thus stays blocked.
 */
internal fun heldPhase(
  projection: PomodoroNotificationProjection,
  now: Long,
): Pair<PomodoroNotificationProjection, String>? {
  if (now >= projection.eventEndsAtEpochMs) return null
  val phase = projection.phases.lastOrNull { it.startsAtEpochMs <= now } ?: return null
  return projection to phase.phase
}

internal object PomodoroNotificationScheduler {
  fun configureCopy(context: Context, copy: PomodoroNotificationCopy) {
    validateCopy(copy)
    check(store(context).edit().putString(POMODORO_COPY_KEY, encodeCopy(copy).toString()).commit()) {
      "Focus notification language could not be persisted"
    }
  }

  fun copy(context: Context): PomodoroNotificationCopy? {
    val encoded = store(context).getString(POMODORO_COPY_KEY, null)
      ?: return current(context)?.copy
    return decodeCopy(JSONObject(encoded))
  }

  internal fun encodeCopy(copy: PomodoroNotificationCopy): JSONObject = JSONObject()
    .put("channelName", copy.channelName)
    .put("channelDescription", copy.channelDescription)
    .put("alertsChannelName", copy.alertsChannelName)
    .put("alertsChannelDescription", copy.alertsChannelDescription)
    .put("focusTitle", copy.focusTitle)
    .put("shortBreakTitle", copy.shortBreakTitle)
    .put("longBreakTitle", copy.longBreakTitle)
    .put("pausedText", copy.pausedText)
    .put("resumeLabel", copy.resumeLabel)
    .put("returnLabel", copy.returnLabel)
    .put("focusCompleteTitle", copy.focusCompleteTitle)
    .put("breakCompleteTitle", copy.breakCompleteTitle)
    .put("sessionCompleteText", copy.sessionCompleteText)
    .put("pausedReminderTitle", copy.pausedReminderTitle)
    .put("pausedReminderBody", copy.pausedReminderBody)
    .put("dismissPromptsLabel", copy.dismissPromptsLabel)

  internal fun decodeCopy(copy: JSONObject): PomodoroNotificationCopy = PomodoroNotificationCopy(
    channelName = copy.getString("channelName"),
    channelDescription = copy.getString("channelDescription"),
    alertsChannelName = copy.getString("alertsChannelName"),
    alertsChannelDescription = copy.getString("alertsChannelDescription"),
    focusTitle = copy.getString("focusTitle"),
    shortBreakTitle = copy.getString("shortBreakTitle"),
    longBreakTitle = copy.getString("longBreakTitle"),
    pausedText = copy.getString("pausedText"),
    resumeLabel = copy.getString("resumeLabel"),
    returnLabel = copy.getString("returnLabel"),
    focusCompleteTitle = copy.getString("focusCompleteTitle"),
    breakCompleteTitle = copy.getString("breakCompleteTitle"),
    sessionCompleteText = copy.getString("sessionCompleteText"),
    pausedReminderTitle = copy.getString("pausedReminderTitle"),
    pausedReminderBody = copy.getString("pausedReminderBody"),
    dismissPromptsLabel = copy.getString("dismissPromptsLabel"),
  ).also(::validateCopy)

  fun update(context: Context, projection: PomodoroNotificationProjection) {
    validate(projection)
    save(context, projection)
    // A phase that runs or pauses again ends the wait that the return alert describes.
    if (acceptedPomodoroPhase(projection, System.currentTimeMillis()) != null) {
      notificationManager(context).cancel(POMODORO_RETURN_NOTIFICATION_ID)
    }
    DistractionsPhaseBridge.publish(context, projection)
    PomodoroNotificationService.synchronize(context)
  }

  fun current(context: Context): PomodoroNotificationProjection? {
    val encoded = store(context).getString(POMODORO_NOTIFICATION_KEY, null) ?: return null
    return decode(encoded)
  }

  /**
   * Removes the shown phase. [held] names a phase that ended while its run waits for the user: the
   * blocker keeps its rules instead of opening the blocked apps.
   */
  fun cancel(
    context: Context,
    keepBoundaryAlert: Boolean = false,
    held: Pair<PomodoroNotificationProjection, String>? = null,
  ) {
    // Without configured copy, persist the stored projection's language before removing it.
    if (!store(context).contains(POMODORO_COPY_KEY)) {
      current(context)?.copy?.let { copy -> configureCopy(context, copy) }
    }
    alarmManager(context).cancel(boundaryIntent(context, null, null))
    PausedFocusReminderScheduler.hide(context)
    check(store(context).edit().remove(POMODORO_NOTIFICATION_KEY).commit()) {
      "Pomodoro notification state could not be cleared"
    }
    context.stopService(Intent(context, PomodoroNotificationService::class.java))
    notificationManager(context).cancel(POMODORO_NOTIFICATION_ID)
    if (!keepBoundaryAlert) {
      notificationManager(context).cancel(POMODORO_ALERT_NOTIFICATION_ID)
      notificationManager(context).cancel(POMODORO_RETURN_NOTIFICATION_ID)
    }
    if (held == null) {
      DistractionsPhaseBridge.clear(context)
    } else {
      DistractionsPhaseBridge.hold(context, held.first, held.second)
    }
  }

  /**
   * The run waits for the user after a finished phase, so the boundary alerts stay. A phase that
   * still counts down here has ended on the device that executes the run, so its alert is due now.
   */
  fun awaitReturn(context: Context) {
    // Nothing is shown, so the phase that a completion already holds for the blocker stays.
    val stored = current(context) ?: return
    val now = System.currentTimeMillis()
    val projection = stored.takeIf { it.isRunning }
    val phase = projection?.let { acceptedPomodoroPhase(it, now) }
    cancel(context, keepBoundaryAlert = true, held = heldPhase(stored, now))
    if (projection != null && phase != null) postBoundaryAlert(context, projection, phase, null)
  }

  /** A committed closed phase supplies its own reminder input, independently of alarm delivery. */
  fun complete(context: Context, projection: PomodoroNotificationProjection) {
    validate(projection)
    val phase = projection.phases.first()
    require(!projection.isRunning && projection.remainingSeconds == 0) {
      "Focus completion must describe a committed closed phase"
    }
    require(phase.endsAtEpochMs <= System.currentTimeMillis()) {
      "Focus completion cannot describe a future boundary"
    }
    val receipt = completionReceipt(projection.runId, phase.id)
    val previous = current(context)
    // The run may wait for the user now. A phase that follows replaces what the blocker holds.
    val held = heldPhase(projection, System.currentTimeMillis())
    if (store(context).getString(POMODORO_COMPLETION_KEY, null) == receipt) {
      if (previous != null && previous.runId == projection.runId && previous.phases.first().id == phase.id) {
        cancel(context, keepBoundaryAlert = true, held = held)
      }
      return
    }
    // A displayed projection whose phases all ended holds nothing that this completion could replace.
    val supersedes = previous == null || (
      previous.runId == projection.runId && (
        previous.phases.first().id == phase.id
          || acceptedPomodoroPhase(previous, System.currentTimeMillis()) == null
        )
      )
    require(supersedes) { "Focus completion belongs to a superseded notification phase" }
    cancel(context, keepBoundaryAlert = true, held = held)
    postBoundaryAlert(context, projection, phase, null)
  }

  internal fun completionReceipt(runId: String, phaseId: String): String =
    "${runId.length}:$runId${phaseId.length}:$phaseId"

  fun restore(context: Context) {
    val projection = current(context) ?: return
    if (projection.eventEndsAtEpochMs <= System.currentTimeMillis()) return
    PomodoroNotificationService.synchronize(context)
  }

  internal fun clearCurrent(context: Context) {
    check(store(context).edit().remove(POMODORO_NOTIFICATION_KEY).commit()) {
      "Pomodoro notification state could not be cleared"
    }
  }

  fun deliverBoundary(
    service: PomodoroNotificationService,
    intent: Intent,
  ): Boolean {
    val context: Context = service
    val projection = current(context) ?: return false
    val runId = intent.getStringExtra(EXTRA_RUN_ID) ?: return false
    val phaseId = intent.getStringExtra(EXTRA_PHASE_ID) ?: return false
    val boundary = intent.getLongExtra(EXTRA_BOUNDARY_EPOCH_MS, 0L)
    val matchingPhase = projection.phases.firstOrNull {
      it.id == phaseId && it.endsAtEpochMs == boundary
    } ?: return false
    if (projection.runId != runId || boundary <= 0L) return false
    val now = System.currentTimeMillis()
    if (now < matchingPhase.endsAtEpochMs) {
      synchronize(service, projection, alertBoundary = false)
      return true
    }
    // A late alarm reports the last phase that ended, so a finished announced break is not skipped.
    val completedPhase = projection.phases
      .lastOrNull { projection.isRunning && it.endsAtEpochMs <= now } ?: matchingPhase
    synchronize(service, projection, alertBoundary = true, completedPhase = completedPhase)
    return true
  }

  fun synchronize(
    service: PomodoroNotificationService,
    projection: PomodoroNotificationProjection,
    alertBoundary: Boolean,
    completedPhase: PomodoroNotificationPhase? = null,
  ) {
    val context: Context = service
    val now = System.currentTimeMillis()
    if (projection.eventEndsAtEpochMs <= now) {
      alarmManager(context).cancel(boundaryIntent(context, null, null))
      PausedFocusReminderScheduler.hide(context)
      if (alertBoundary) postBoundaryAlert(context, projection, completedPhase, null)
      clearCurrent(context)
      DistractionsPhaseBridge.clear(context)
      service.finishSession()
      return
    }

    val activePhase = acceptedPomodoroPhase(projection, now)
    if (alertBoundary) postBoundaryAlert(context, projection, completedPhase, activePhase)
    if (activePhase == null) {
      alarmManager(context).cancel(boundaryIntent(context, null, null))
      PausedFocusReminderScheduler.hide(context)
      clearCurrent(context)
      // The shown phases ended before the event did, so the run waits for the user.
      val held = heldPhase(projection, now)
      if (held == null) {
        DistractionsPhaseBridge.clear(context)
      } else {
        DistractionsPhaseBridge.hold(context, held.first, held.second)
      }
      service.finishSession()
      return
    }
    DistractionsPhaseBridge.publish(context, projection, activePhase)
    postOngoing(service, projection, activePhase, now)
    scheduleBoundary(context, projection, activePhase)
    PausedFocusReminderScheduler.synchronize(context, projection)
  }

  @SuppressLint("InlinedApi")
  private fun postOngoing(
    service: PomodoroNotificationService,
    projection: PomodoroNotificationProjection,
    phase: PomodoroNotificationPhase,
    now: Long,
  ) {
    val context: Context = service
    val isPublishedPhase = phase.id == projection.phases.first().id
    val phaseDurationSeconds = if (isPublishedPhase) {
      projection.totalSeconds
    } else {
      ((phase.endsAtEpochMs - phase.startsAtEpochMs) / 1_000L)
        .coerceIn(1L, Int.MAX_VALUE.toLong()).toInt()
    }
    val elapsedSeconds = if (isPublishedPhase) {
      projection.totalSeconds - projection.remainingSeconds
    } else {
      ((now - phase.startsAtEpochMs) / 1_000L)
        .coerceIn(0L, phaseDurationSeconds.toLong()).toInt()
    }
    val title = projection.eventTitle ?: phaseTitle(projection.copy, phase.phase)
    val builder = Notification.Builder(context, POMODORO_CHANNEL_ID)
      .setSmallIcon(appNotificationIcon(context))
      .setContentTitle(title)
      .setCategory(Notification.CATEGORY_STOPWATCH)
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setContentIntent(launchIntent(context))
      .setOnlyAlertOnce(true)
      .setOngoing(true)
      .setAutoCancel(false)
      .setProgress(phaseDurationSeconds, elapsedSeconds, false)
      .setShowWhen(projection.isRunning)
    if (!projection.isRunning) {
      builder.setContentText(projection.copy.pausedText)
      if (projection.isResumable && isPublishedPhase) {
        builder.addAction(
          focusResumeAction(
            context,
            projection.copy.resumeLabel,
            appNotificationIcon(context),
            projection.runId,
            phase.id,
          ),
        )
      }
    }
    if (projection.isRunning) {
      builder
        .setWhen(phase.endsAtEpochMs)
        .setUsesChronometer(true)
        .setChronometerCountDown(true)
    }
    val notification = builder.build().apply {
      flags = flags or Notification.FLAG_NO_CLEAR or Notification.FLAG_ONGOING_EVENT
    }
    service.publish(notification)
  }

  private fun postBoundaryAlert(
    context: Context,
    projection: PomodoroNotificationProjection,
    completedPhase: PomodoroNotificationPhase?,
    nextPhase: PomodoroNotificationPhase?,
  ) {
    val phase = completedPhase ?: projection.phases.first()
    val receipt = completionReceipt(projection.runId, phase.id)
    if (store(context).getString(POMODORO_COMPLETION_KEY, null) == receipt) return
    val title = if (completedPhase?.phase == "focus") {
      projection.copy.focusCompleteTitle
    } else {
      projection.copy.breakCompleteTitle
    }
    val body = nextPhase?.let { phaseTitle(projection.copy, it.phase) }
      ?: projection.copy.sessionCompleteText
    val builder = Notification.Builder(context, POMODORO_ALERTS_CHANNEL_ID)
      .setSmallIcon(appNotificationIcon(context))
      .setContentTitle(title)
      .setContentText(body)
      .setCategory(Notification.CATEGORY_ALARM)
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setContentIntent(launchIntent(context))
      .setOnlyAlertOnce(true)
      .setAutoCancel(true)
    // A finished break with event time left waits for the user, who can return from the alert.
    val returnWindowMs = projection.eventEndsAtEpochMs - System.currentTimeMillis()
    val offersReturn = nextPhase == null && phase.phase != "focus"
      && phase.endsAtEpochMs < projection.eventEndsAtEpochMs && returnWindowMs > 0L
    if (offersReturn) {
      builder
        .setTimeoutAfter(returnWindowMs)
        .addAction(
          focusReturnAction(
            context,
            projection.copy.returnLabel,
            appNotificationIcon(context),
            projection.runId,
            phase.id,
          ),
        )
    }
    val manager = notificationManager(context)
    manager.cancel(if (offersReturn) POMODORO_ALERT_NOTIFICATION_ID else POMODORO_RETURN_NOTIFICATION_ID)
    manager.notify(
      if (offersReturn) POMODORO_RETURN_NOTIFICATION_ID else POMODORO_ALERT_NOTIFICATION_ID,
      builder.build(),
    )
    check(store(context).edit().putString(POMODORO_COMPLETION_KEY, receipt).commit()) {
      "Focus completion receipt could not be persisted"
    }
  }

  private fun scheduleBoundary(
    context: Context,
    projection: PomodoroNotificationProjection,
    phase: PomodoroNotificationPhase,
  ) {
    val deadline = if (projection.isRunning) phase.endsAtEpochMs else projection.eventEndsAtEpochMs
    val intent = boundaryIntent(context, projection, phase, deadline)
    val manager = alarmManager(context)
    manager.scheduleRtcWakeupAllowingIdle(deadline, intent)
  }

  private fun boundaryIntent(
    context: Context,
    projection: PomodoroNotificationProjection?,
    phase: PomodoroNotificationPhase?,
    deadline: Long = 0L,
  ): PendingIntent {
    val intent = Intent(context, PomodoroNotificationReceiver::class.java).apply {
      if (projection != null && phase != null) {
        putExtra(EXTRA_RUN_ID, projection.runId)
        putExtra(EXTRA_PHASE_ID, phase.id)
        putExtra(EXTRA_BOUNDARY_EPOCH_MS, deadline)
      }
    }
    return PendingIntent.getBroadcast(
      context,
      POMODORO_ALARM_REQUEST_CODE,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
  }

  internal fun validate(projection: PomodoroNotificationProjection) {
    require(!projection.isResumable || !projection.isRunning) {
      "Only a paused Pomodoro phase can offer Resume"
    }
    require(!projection.remindsPaused || projection.isResumable) {
      "Only a Pomodoro phase that offers Resume can remind the user"
    }
    require(!projection.pauseLiftsBlocking || !projection.isRunning) {
      "Only a paused Pomodoro phase can lift distraction blocking"
    }
    require(projection.runId.isNotBlank() && projection.runId.length <= 128) {
      "Pomodoro run ID must contain 1 to 128 characters"
    }
    require(projection.eventId.isNotBlank() && projection.eventId.length <= 256) {
      "Pomodoro event ID must contain 1 to 256 characters"
    }
    require(
      projection.eventTitle == null
        || (projection.eventTitle.isNotBlank() && projection.eventTitle.length <= 160),
    ) {
      "Pomodoro event title must contain 1 to 160 characters when present"
    }
    require(projection.eventDate.length == 10) { "Pomodoro event date is invalid" }
    require(projection.eventEndsAtEpochMs > projection.generatedAtEpochMs) {
      "Pomodoro event deadline must be in the future"
    }
    require(projection.remainingSeconds in 0..projection.totalSeconds && projection.totalSeconds > 0) {
      "Pomodoro remaining and total seconds are invalid"
    }
    projection.configJson?.let(::validateConfig)
    require(projection.phases.isNotEmpty() && projection.phases.size <= MAX_PHASES) {
      "Pomodoro phase projection must contain 1 to $MAX_PHASES phases"
    }
    val ids = mutableSetOf<String>()
    val current = projection.phases.first()
    for (phase in projection.phases) {
      require(phase.id.isNotBlank() && phase.id.length <= 128 && ids.add(phase.id)) {
        "Pomodoro phase IDs must be bounded and unique"
      }
      require(phase.phase in setOf("focus", "short_break", "long_break")) {
        "Pomodoro phase kind is invalid"
      }
      require(phase.rhythmPosition > 0) { "Pomodoro rhythm position must be positive" }
      require(phase.startsAtEpochMs < phase.endsAtEpochMs) {
        "Pomodoro phase timestamps are invalid"
      }
      require(phase.endsAtEpochMs <= projection.eventEndsAtEpochMs) {
        "Pomodoro phase exceeds the event deadline"
      }
      if (phase === current) {
        require(phase.startsAtEpochMs <= projection.generatedAtEpochMs) {
          "Pomodoro phase must have been accepted before publication"
        }
      } else {
        require(
          projection.isRunning && current.phase == "focus" && phase.phase != "focus"
            && phase.startsAtEpochMs == current.endsAtEpochMs,
        ) {
          "Only a running focus phase can announce the break that starts at its end"
        }
      }
    }
    validateCopy(projection.copy)
  }

  private fun validateCopy(copy: PomodoroNotificationCopy) {
    val values = listOf(
      copy.channelName,
      copy.channelDescription,
      copy.alertsChannelName,
      copy.alertsChannelDescription,
      copy.focusTitle,
      copy.shortBreakTitle,
      copy.longBreakTitle,
      copy.pausedText,
      copy.resumeLabel,
      copy.returnLabel,
      copy.focusCompleteTitle,
      copy.breakCompleteTitle,
      copy.sessionCompleteText,
      copy.pausedReminderTitle,
      copy.pausedReminderBody,
      copy.dismissPromptsLabel,
    )
    require(values.all { it.isNotBlank() && it.length <= 160 }) {
      "Pomodoro notification text must contain 1 to 160 characters"
    }
  }

  private fun validateConfig(encoded: String) {
    require(encoded.length in 2..4_096) { "Pomodoro config must be bounded" }
    val config = JSONObject(encoded)
    val source = config.getString("rhythmSource")
    require(source == "preset" || source == "custom") { "Pomodoro rhythm source is invalid" }
    val idle = config.opt("idleTimeoutMinutes")
    require(idle == null || idle == JSONObject.NULL || (idle is Number && idle.toInt() > 0)) {
      "Pomodoro idle timeout is invalid"
    }
    val rhythm = config.getJSONObject("rhythm")
    when (rhythm.getString("kind")) {
      "count" -> {
        require(rhythm.getInt("focusDurationMinutes") in 1..120)
        require(rhythm.getInt("shortBreakMinutes") in 1..30)
        require(rhythm.getInt("longBreakMinutes") in 1..60)
        require(rhythm.getInt("longBreakAfterFocusCount") in 1..12)
      }
      "sequence" -> {
        val steps = rhythm.getJSONArray("steps")
        require(steps.length() in 1..12)
        for (index in 0 until steps.length()) {
          val step = steps.getJSONObject(index)
          require(step.getInt("focusDurationMinutes") in 1..120)
          require(step.getString("breakPhase") in setOf("short_break", "long_break"))
          require(step.getInt("breakDurationMinutes") in 1..60)
        }
      }
      else -> error("Pomodoro rhythm kind is invalid")
    }
  }

  private fun phaseTitle(copy: PomodoroNotificationCopy, phase: String): String = when (phase) {
    "focus" -> copy.focusTitle
    "short_break" -> copy.shortBreakTitle
    else -> copy.longBreakTitle
  }

  internal fun save(context: Context, projection: PomodoroNotificationProjection) {
    check(store(context).edit()
      .putString(POMODORO_NOTIFICATION_KEY, encode(projection))
      .commit()) { "Pomodoro notification state could not be persisted" }
  }

  internal fun encode(projection: PomodoroNotificationProjection): String = JSONObject()
    .put("runId", projection.runId)
    .put("eventId", projection.eventId)
    .put("eventTitle", projection.eventTitle ?: JSONObject.NULL)
    .put("eventDate", projection.eventDate)
    .put("eventEndsAtEpochMs", projection.eventEndsAtEpochMs)
    .put("generatedAtEpochMs", projection.generatedAtEpochMs)
    .put("isRunning", projection.isRunning)
    .put("isResumable", projection.isResumable)
    .put("remindsPaused", projection.remindsPaused)
    .put("pauseLiftsBlocking", projection.pauseLiftsBlocking)
    .put("remainingSeconds", projection.remainingSeconds)
    .put("totalSeconds", projection.totalSeconds)
    .put("configJson", projection.configJson ?: JSONObject.NULL)
    .put("phases", JSONArray().apply {
      projection.phases.forEach { phase ->
        put(JSONObject()
          .put("id", phase.id)
          .put("phase", phase.phase)
          .put("rhythmPosition", phase.rhythmPosition)
          .put("startsAtEpochMs", phase.startsAtEpochMs)
          .put("endsAtEpochMs", phase.endsAtEpochMs))
      }
    })
    .put("copy", encodeCopy(projection.copy))
    .toString()

  internal fun decode(encoded: String): PomodoroNotificationProjection? = try {
    val value = JSONObject(encoded)
    val phasesJson = value.getJSONArray("phases")
    val phases = (0 until phasesJson.length()).map { index ->
      val phase = phasesJson.getJSONObject(index)
      PomodoroNotificationPhase(
        id = phase.getString("id"),
        phase = phase.getString("phase"),
        rhythmPosition = phase.getInt("rhythmPosition"),
        startsAtEpochMs = phase.getLong("startsAtEpochMs"),
        endsAtEpochMs = phase.getLong("endsAtEpochMs"),
      )
    }
    val copy = value.getJSONObject("copy")
    PomodoroNotificationProjection(
      runId = value.getString("runId"),
      eventId = value.getString("eventId"),
      eventTitle = if (value.get("eventTitle") == JSONObject.NULL) {
        null
      } else {
        value.getString("eventTitle").trim().takeIf(String::isNotEmpty)
      },
      eventDate = value.getString("eventDate"),
      eventEndsAtEpochMs = value.getLong("eventEndsAtEpochMs"),
      generatedAtEpochMs = value.getLong("generatedAtEpochMs"),
      isRunning = value.getBoolean("isRunning"),
      isResumable = value.getBoolean("isResumable"),
      remindsPaused = value.getBoolean("remindsPaused"),
      pauseLiftsBlocking = value.getBoolean("pauseLiftsBlocking"),
      remainingSeconds = value.getInt("remainingSeconds"),
      totalSeconds = value.getInt("totalSeconds"),
      configJson = if (value.isNull("configJson")) null else value.getString("configJson"),
      phases = phases,
      copy = decodeCopy(copy),
    ).also(::validate)
  } catch (_: Exception) {
    null
  }

  internal fun launchIntent(context: Context): PendingIntent? =
    context.packageManager.getLaunchIntentForPackage(context.packageName)?.let { intent ->
      intent.flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
      PendingIntent.getActivity(
        context,
        POMODORO_NOTIFICATION_ID,
        intent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
    }

  private fun store(context: Context) = context.getSharedPreferences(
    POMODORO_NOTIFICATION_STORE,
    Context.MODE_PRIVATE,
  )

  private fun notificationManager(context: Context) =
    context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  private fun alarmManager(context: Context) =
    context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
}

class PomodoroNotificationReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    PomodoroNotificationService.deliverBoundary(context, intent)
  }
}

class PomodoroNotificationRestoreReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (!isNotificationRestoreAction(intent.action)) return
    synchronized(POMODORO_GUARDIAN_LOCK) {
      PomodoroReminderScheduler.restore(context)
      PomodoroNotificationScheduler.restore(context)
    }
  }
}

class PomodoroNotificationService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int =
    synchronized(POMODORO_GUARDIAN_LOCK) {
      val projection = PomodoroNotificationScheduler.current(this)
      if (projection == null || projection.eventEndsAtEpochMs <= System.currentTimeMillis()) {
        finishSession()
        return@synchronized START_NOT_STICKY
      }
      if (intent?.action == ACTION_DELIVER_BOUNDARY) {
        if (!PomodoroNotificationScheduler.deliverBoundary(this, intent)) {
          PomodoroNotificationScheduler.synchronize(this, projection, alertBoundary = false)
        }
      } else {
        PomodoroNotificationScheduler.synchronize(this, projection, alertBoundary = false)
      }
      START_STICKY
    }

  internal fun publish(notification: Notification) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      startForeground(
        POMODORO_NOTIFICATION_ID,
        notification,
        ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
      )
    } else {
      startForeground(POMODORO_NOTIFICATION_ID, notification)
    }
  }

  internal fun finishSession() {
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  companion object {
    fun synchronize(context: Context) {
      start(context, Intent(context, PomodoroNotificationService::class.java).apply {
        action = ACTION_SYNCHRONIZE
      })
    }

    fun deliverBoundary(context: Context, boundaryIntent: Intent) {
      start(context, Intent(context, PomodoroNotificationService::class.java).apply {
        action = ACTION_DELIVER_BOUNDARY
        putExtra(EXTRA_RUN_ID, boundaryIntent.getStringExtra(EXTRA_RUN_ID))
        putExtra(EXTRA_PHASE_ID, boundaryIntent.getStringExtra(EXTRA_PHASE_ID))
        putExtra(
          EXTRA_BOUNDARY_EPOCH_MS,
          boundaryIntent.getLongExtra(EXTRA_BOUNDARY_EPOCH_MS, 0L),
        )
      })
    }

    private fun start(context: Context, intent: Intent) {
      context.startForegroundService(intent)
    }
  }
}
