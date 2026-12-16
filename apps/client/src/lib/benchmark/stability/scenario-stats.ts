/** Summaries of what a window scenario timed. */

/** What the steps of one scenario took, in milliseconds. */
export interface ScenarioTimes {
  steps: number;
  medianMs: number;
  slowestMs: number;
  /** Longest gap between two animation frames while the scenario ran. */
  longestFrameMs: number;
}

function rounded(value: number): number {
  return Math.round(value * 10) / 10;
}

/**
 * Summarizes the durations of a scenario's steps.
 *
 * @param durations Milliseconds from each step's input to the frame that shows its result.
 * @param frameTimes Timestamps of the frames drawn while the scenario ran, in order.
 * @throws Error when the scenario timed no step.
 */
export function summarizeScenario(durations: readonly number[], frameTimes: readonly number[]): ScenarioTimes {
  if (durations.length === 0) throw new Error("the scenario timed no step");
  const sorted = durations.toSorted((left, right) => left - right);
  const middle = Math.floor(sorted.length / 2);
  const median = sorted.length % 2 === 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
  const gaps = frameTimes.slice(1).map((time, index) => time - frameTimes[index]);
  return {
    steps: durations.length,
    medianMs: rounded(median),
    slowestMs: rounded(sorted[sorted.length - 1]),
    longestFrameMs: rounded(Math.max(0, ...gaps)),
  };
}
