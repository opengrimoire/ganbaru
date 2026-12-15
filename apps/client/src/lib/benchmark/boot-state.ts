import { invoke } from "@tauri-apps/api/core";

let bootRead: Promise<string | null> | null = null;

/**
 * Reads the persisted benchmark state as it was when this window started, once per window. The bootstrap, the
 * database selection, and the shell's benchmark resume all decide from this one read, which the benchmark runner
 * cannot have changed yet because it starts only after them. A failed read is retried on the next call. Code that
 * follows the runner's later changes reads the state itself.
 */
export function readBootBenchmarkState(): Promise<string | null> {
  bootRead ??= invoke<string | null>("read_benchmark_state").catch((error: unknown) => {
    bootRead = null;
    throw error;
  });
  return bootRead;
}
