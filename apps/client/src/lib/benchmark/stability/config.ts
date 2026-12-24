/**
 * What the probe script asks of the page, served beside the probe build so no native request
 * shape has to change for it.
 */

/** Path the probe script serves the configuration at. */
export const PROBE_CONFIG_PATH = "/__stability_probe.json";

/** Path the probe script takes the reason of an entry that could not start. */
export const PROBE_FAILURE_PATH = "/__stability_probe_failure";

/** What one launch does: sample surfaces for late changes, or time the window scenarios. */
export type ProbeTask = "surfaces" | "scenarios";

export interface ProbeConfig {
  task: ProbeTask;
  /** Local date and time the page's clock starts at. */
  startAt: string;
  /** Ids of the surfaces to sample, or null for all of them. */
  surfaces: readonly string[] | null;
}

/**
 * Checks a configuration read from the script.
 *
 * @throws Error naming the field that is wrong.
 */
export function parseProbeConfig(value: unknown): ProbeConfig {
  if (typeof value !== "object" || value === null) throw new Error("the probe configuration is not an object");
  const { startAt, surfaces, task } = value as Record<string, unknown>;
  if (task !== "surfaces" && task !== "scenarios") throw new Error("the probe configuration has no task");
  if (typeof startAt !== "string" || Number.isNaN(new Date(startAt).getTime())) {
    throw new Error("the probe configuration has no startAt");
  }
  if (surfaces !== null && !(Array.isArray(surfaces) && surfaces.every((id) => typeof id === "string"))) {
    throw new Error("the probe configuration has no surface list");
  }
  return { startAt, surfaces, task };
}

/**
 * Runs a probe entry. One that fails never reaches the driver, so it tells the script directly
 * instead of leaving it waiting.
 */
export async function startEntry<T>(entry: () => Promise<T>): Promise<T> {
  try {
    return await entry();
  } catch (error) {
    const message = error instanceof Error ? error.stack ?? error.message : String(error);
    await fetch(PROBE_FAILURE_PATH, { method: "POST", body: message });
    throw error;
  }
}

/** Reads the configuration from the probe script's server. */
export async function loadProbeConfig(): Promise<ProbeConfig> {
  const response = await fetch(PROBE_CONFIG_PATH, { cache: "no-store" });
  if (!response.ok) throw new Error(`the probe configuration answered ${response.status}`);
  return parseProbeConfig(await response.json());
}
