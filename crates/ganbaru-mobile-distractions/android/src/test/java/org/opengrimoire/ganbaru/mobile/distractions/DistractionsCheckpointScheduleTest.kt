package org.opengrimoire.ganbaru.mobile.distractions

import org.junit.Assert.assertEquals
import org.junit.Test

class DistractionsCheckpointScheduleTest {
  /** Timer whose clock only moves through [advanceBy], which runs the tasks due on the way. */
  private class TestTimer : CheckpointTimer {
    private data class Pending(val task: Runnable, val atMs: Long)

    private val pending = mutableListOf<Pending>()
    private var nowMs = 0L

    override fun postDelayed(task: Runnable, delayMs: Long) {
      pending += Pending(task, nowMs + delayMs)
    }

    override fun cancel(task: Runnable) {
      pending.removeAll { it.task === task }
    }

    fun advanceBy(durationMs: Long) {
      val endMs = nowMs + durationMs
      while (true) {
        val due = pending.filter { it.atMs <= endMs }.minByOrNull { it.atMs } ?: break
        pending.remove(due)
        nowMs = due.atMs
        due.task.run()
      }
      nowMs = endMs
    }
  }

  /** The service pauses the schedule when the screen goes off, after its own screen-off checkpoint. */
  @Test
  fun screenOffHourRunsNoCheckpoints() {
    val timer = TestTimer()
    var checkpoints = 0
    val schedule = DistractionsCheckpointSchedule(timer) { checkpoints += 1 }
    schedule.start()
    schedule.pause()

    timer.advanceBy(HOUR_MS)

    assertEquals(0, checkpoints)
  }

  @Test
  fun screenOnRunsOneCheckpointAtOnceAndResumesTheInterval() {
    val timer = TestTimer()
    var checkpoints = 0
    val schedule = DistractionsCheckpointSchedule(timer) { checkpoints += 1 }
    schedule.start()
    schedule.pause()
    timer.advanceBy(HOUR_MS)

    schedule.resume()
    assertEquals(1, checkpoints)
    timer.advanceBy(DistractionsCheckpointSchedule.CHECKPOINT_INTERVAL_MS - 1)
    assertEquals(1, checkpoints)
    timer.advanceBy(1)
    assertEquals(2, checkpoints)
  }

  @Test
  fun stoppedScheduleDoesNotResume() {
    val timer = TestTimer()
    var checkpoints = 0
    val schedule = DistractionsCheckpointSchedule(timer) { checkpoints += 1 }
    schedule.start()
    schedule.stop()

    schedule.resume()
    timer.advanceBy(HOUR_MS)

    assertEquals(0, checkpoints)
  }

  @Test
  fun startingAgainReplacesThePendingCheckpoint() {
    val timer = TestTimer()
    var checkpoints = 0
    val schedule = DistractionsCheckpointSchedule(timer) { checkpoints += 1 }
    schedule.start()
    timer.advanceBy(DistractionsCheckpointSchedule.CHECKPOINT_INTERVAL_MS - 1)
    schedule.start()

    timer.advanceBy(DistractionsCheckpointSchedule.CHECKPOINT_INTERVAL_MS - 1)
    assertEquals(0, checkpoints)
    timer.advanceBy(1)
    assertEquals(1, checkpoints)
  }

  @Test
  fun stoppedScheduleRunsNoMoreCheckpoints() {
    val timer = TestTimer()
    var checkpoints = 0
    val schedule = DistractionsCheckpointSchedule(timer) { checkpoints += 1 }
    schedule.start()
    timer.advanceBy(DistractionsCheckpointSchedule.CHECKPOINT_INTERVAL_MS)
    schedule.stop()

    timer.advanceBy(HOUR_MS)

    assertEquals(1, checkpoints)
  }

  private companion object {
    const val HOUR_MS = 60L * 60L * 1_000L
  }
}
