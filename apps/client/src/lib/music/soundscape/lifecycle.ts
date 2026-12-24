import type { MusicSoundscapeStatus } from "./contracts";

export interface SoundscapeResumeObservation {
  desiredPlaying: boolean;
  status: MusicSoundscapeStatus;
  hiddenForMs: number;
  /**
   * Whether the engine keeps its output while the window is hidden. Android plays on with the
   * screen off and reopens a lost output itself, so a long hidden spell says nothing about it.
   */
  outputSurvivesHidden: boolean;
}

/** Chooses output recovery only after a real interruption or a likely system suspend. */
export function shouldRecoverSoundscapeOutput(observation: SoundscapeResumeObservation): boolean {
  if (!observation.desiredPlaying) return false;
  if (observation.status === "error") return true;
  return !observation.outputSurvivesHidden && observation.hiddenForMs >= 30_000;
}
