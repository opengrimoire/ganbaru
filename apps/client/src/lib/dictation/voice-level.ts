/** Loudness at which the wave starts to move, in decibels below full scale. The noise of a quiet room stays under it. */
const QUIET_DB = -48;
/** Loudness of a clear voice near the microphone, which fills the wave. */
const LOUD_DB = -22;
/** How much of the last height stays when the voice gets quieter, so the wave eases down. */
const HEIGHT_DECAY = 0.5;

/** The heights of the voice over the last moments, between 0 and 1, the newest one first. */
export type VoiceWave = readonly number[];

/** The wave before anybody speaks. */
export const RESTING_VOICE_WAVE: VoiceWave = [0, 0, 0, 0];

/** Hearing is logarithmic and speech sits far below full scale, so an even scale would leave most voices flat. */
function heightOf(loudness: number): number {
  if (loudness <= 0) return 0;
  return Math.min(1, Math.max(0, (20 * Math.log10(loudness) - QUIET_DB) / (LOUD_DB - QUIET_DB)));
}

/**
 * The wave after the next audio. Its older heights move on by one place and the oldest one leaves.
 *
 * @param wave The wave now.
 * @param loudness The loudness of the latest audio, between 0 and 1.
 */
export function nextVoiceWave(wave: VoiceWave, loudness: number): VoiceWave {
  return [Math.max(heightOf(loudness), (wave[0] ?? 0) * HEIGHT_DECAY), ...wave.slice(0, -1)];
}
