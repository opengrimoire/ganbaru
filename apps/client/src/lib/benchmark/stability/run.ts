/**
 * What every stability probe build does once its shell is up: it claims the run through the app
 * run's native gates, opens every surface once, and reports what each one drew after its first
 * frame. It holds no product behavior and no app build contains it.
 */
import { invoke } from "@tauri-apps/api/core";
import { PROBED_FRAMES } from "./frames";
import { loadProbeConfig } from "./config";
import { launchMeasurement } from "./launch";
import { probeSurface, waitForStillness, type ProbeMeasurement } from "./sampler";

/** One surface the probe opens. */
export interface ProbedSurface {
  id: string;
  /** Selector of the element the surface draws in. */
  scope: string;
  /** Opens the surface the way an input does. */
  open: () => void;
  /** Puts the window back, for surfaces drawn over a view. */
  close?: () => void;
}

type ProbedResult =
  | { id: string; stillBefore: boolean; measurement: ProbeMeasurement }
  | { id: string; stillBefore: boolean; error: string };

async function report(phase: "probing" | "probed" | "failed", detail: Record<string, unknown>): Promise<void> {
  await invoke("benchmark_app_run_report", {
    report: JSON.stringify({ phases: [{ phase, atMs: Math.round(performance.now()), detail }] }),
  });
}

async function attempt(id: string, stillBefore: boolean, probe: () => Promise<ProbeMeasurement>): Promise<ProbedResult> {
  try {
    return { id, stillBefore, measurement: await probe() };
  } catch (error) {
    return { id, stillBefore, error: error instanceof Error ? error.message : String(error) };
  }
}

/** What identifies the window and build a report comes from. */
function environment(): Record<string, unknown> {
  return {
    width: innerWidth,
    height: innerHeight,
    devicePixelRatio,
    probedFrames: PROBED_FRAMES,
    buildRef: __GANBARU_BUILD_REF__,
  };
}

async function probeAll(
  launchId: string,
  listSurfaces: () => ProbedSurface[],
  notes: () => Record<string, unknown>,
): Promise<void> {
  const { surfaces: wanted, task } = await loadProbeConfig();
  if (task === "scenarios") {
    const { runScenarios } = await import("./scenarios");
    await launchMeasurement();
    await report("probed", { environment: environment(), scenarios: await runScenarios() });
    return;
  }
  const selected = (id: string): boolean => wanted === null || wanted.includes(id);
  const results: ProbedResult[] = [];
  const launched = await attempt(launchId, true, launchMeasurement);
  if (selected(launchId)) results.push(launched);

  const surfaces = listSurfaces();
  const known = [launchId, ...surfaces.map(({ id }) => id)];
  const unknown = wanted?.filter((id) => !known.includes(id)) ?? [];
  if (unknown.length > 0) throw new Error(`unknown surfaces ${unknown.join(", ")}; known: ${known.join(", ")}`);

  const last = surfaces.findLastIndex(({ id }) => selected(id));
  for (const surface of surfaces.slice(0, last + 1)) {
    await report("probing", { surface: surface.id });
    const stillBefore = await waitForStillness("body");
    if (selected(surface.id)) {
      results.push(await attempt(surface.id, stillBefore, () => probeSurface(surface.scope, surface.open)));
    } else {
      surface.open();
    }
    if (surface.close) {
      await waitForStillness("body");
      surface.close();
    }
  }
  await report("probed", {
    environment: environment(),
    knownSurfaces: known,
    surfaces: results,
    ...notes(),
  });
}

/**
 * Claims and runs the probe.
 *
 * @param launchId Id of the launch, which the probe's entry samples before the shell is mounted.
 * @param listSurfaces The surfaces after launch, in the order they are opened.
 * @param notes What else the report holds, read when the probe ends.
 */
export async function runStabilityProbe(
  launchId: string,
  listSurfaces: () => ProbedSurface[],
  notes: () => Record<string, unknown> = () => ({}),
): Promise<void> {
  try {
    await invoke("benchmark_app_run_claim");
  } catch (error) {
    console.error("the stability probe was refused:", error);
    return;
  }
  try {
    await probeAll(launchId, listSurfaces, notes);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.error("the stability probe failed:", error);
    await report("failed", { message }).catch((reportError: unknown) => {
      console.error("the stability probe could not report its failure:", reportError);
    });
  }
}
