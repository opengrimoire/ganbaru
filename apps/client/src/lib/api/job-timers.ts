import { invoke } from "@tauri-apps/api/core";

/** Starts the native timers of background jobs once the mobile shell shows its content. */
export async function startJobTimers(): Promise<void> {
  await invoke("start_job_timers");
}
