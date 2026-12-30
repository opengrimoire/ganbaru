/** The lines of the live RAM chart: their values over time and the colors that tie them to the rows above it. */
import { memoryByCategory, type MemoryDisplayLabel } from "./memory-report";
import type { MemorySample } from "./memory-samples";

export interface MemorySeriesPoint {
  /** Milliseconds since the first sample of the session. */
  t: number;
  mb: Record<MemoryDisplayLabel, number>;
}

/** The lines from back to front, so the total stays readable where lines cross. */
export const MEMORY_SERIES: readonly MemoryDisplayLabel[] = ["Network", "Frontend", "Backend", "Total"];

/**
 * Text color of each line and its key. The hues stay apart for readers with a color vision deficiency on light and dark
 * surfaces, and are fixed because theme colors promise no such separation.
 */
export const MEMORY_SERIES_COLOR_CLASS: Record<MemoryDisplayLabel, string> = {
  Backend: "text-[#257de0] dark:text-[#338ced]",
  Frontend: "text-[#f47230] dark:text-[#e76624]",
  Network: "text-[#00b894] dark:text-[#00a888]",
  Total: "text-foreground",
};

/** Splits every sample into the values that the chart draws. */
export function memorySeriesPoints(samples: readonly MemorySample[]): MemorySeriesPoint[] {
  return samples.map(({ t, totalMb, processes }) => ({ t, mb: { ...memoryByCategory(processes), Total: totalMb } }));
}
