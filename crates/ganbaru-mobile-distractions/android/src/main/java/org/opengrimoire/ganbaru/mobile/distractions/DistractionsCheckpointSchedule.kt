package org.opengrimoire.ganbaru.mobile.distractions

/** Delayed callbacks on one thread. The accessibility service provides its main-thread handler. */
internal interface CheckpointTimer {
  fun postDelayed(task: Runnable, delayMs: Long)
  fun cancel(task: Runnable)
}

/**
 * Repeats [checkpoint] every [CHECKPOINT_INTERVAL_MS] from [start] while the screen is on. The
 * service [pause]s it when the screen goes off and [resume]s it when the screen comes back, so a
 * device with its screen off runs no checkpoints. A stopped schedule does not start again.
 */
internal class DistractionsCheckpointSchedule(
  private val timer: CheckpointTimer,
  private val checkpoint: () -> Unit,
) {
  private var stopped = false
  private val task = object : Runnable {
    override fun run() {
      if (stopped) return
      checkpoint()
      timer.postDelayed(this, CHECKPOINT_INTERVAL_MS)
    }
  }

  /** Starts a full interval from now, replacing the pending checkpoint if there is one. */
  fun start() {
    if (stopped) return
    timer.cancel(task)
    timer.postDelayed(task, CHECKPOINT_INTERVAL_MS)
  }

  /** Cancels the pending checkpoint until [resume] or [start]. */
  fun pause() {
    timer.cancel(task)
  }

  /** Runs a checkpoint now, for the screen that just came on, and starts a full interval from it. */
  fun resume() {
    if (stopped) return
    checkpoint()
    start()
  }

  /** Cancels the pending checkpoint for good. */
  fun stop() {
    stopped = true
    timer.cancel(task)
  }

  companion object {
    const val CHECKPOINT_INTERVAL_MS = 30_000L
  }
}
