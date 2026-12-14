package org.opengrimoire.ganbaru.mobile.distractions

/** Delayed callbacks on one thread. The accessibility service provides its main-thread handler. */
internal interface CheckpointTimer {
  fun postDelayed(task: Runnable, delayMs: Long)
  fun cancel(task: Runnable)
}

/**
 * Repeats [checkpoint] every [CHECKPOINT_INTERVAL_MS] from [start] until [stop], whether or not the
 * screen is on. A stopped schedule does not start again.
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
    timer.cancel(task)
    timer.postDelayed(task, CHECKPOINT_INTERVAL_MS)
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
