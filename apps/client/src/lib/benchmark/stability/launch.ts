/** The launch probe, started by the probe's entry before the app and read by its driver. */
import { probeSurface, type ProbeMeasurement } from "./sampler";

let measurement: Promise<ProbeMeasurement> | null = null;

/**
 * Starts sampling before the shell is mounted.
 *
 * @param scope Selector of the shell's root.
 */
export function startLaunchProbe(scope: string): void {
  measurement = probeSurface(scope, () => {}, { readBeforeNow: true });
  measurement.catch(() => undefined);
}

/**
 * What the launch did.
 *
 * @throws Error when the entry did not start the probe or the shell never showed.
 */
export function launchMeasurement(): Promise<ProbeMeasurement> {
  return measurement ?? Promise.reject(new Error("the launch probe was not started"));
}
