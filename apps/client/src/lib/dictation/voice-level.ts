/** Loudness at which the wave starts to rise, in decibels below full scale. The noise of a quiet room stays under it. */
const QUIET_DB = -48;
/** Loudness of a clear voice near the microphone, which gives the highest wave. */
const LOUD_DB = -22;
/** How much of the last level stays when the voice gets quieter, so the wave sinks slowly between syllables. */
const LEVEL_DECAY = 0.7;

/** Hearing is logarithmic and speech sits far below full scale, so an even scale would leave most voices flat. */
function levelOf(loudness: number): number {
  if (loudness <= 0) return 0;
  return Math.min(1, Math.max(0, (20 * Math.log10(loudness) - QUIET_DB) / (LOUD_DB - QUIET_DB)));
}

/**
 * The next level of the voice, between 0 and 1. It rises at once and eases down.
 *
 * @param level The level now.
 * @param loudness The loudness of the latest audio, between 0 and 1.
 */
export function easedVoiceLevel(level: number, loudness: number): number {
  const target = levelOf(loudness);
  return target >= level ? target : level * LEVEL_DECAY + target * (1 - LEVEL_DECAY);
}
