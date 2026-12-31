/** Speech sits far below full scale, so the bars answer to quiet voices too. */
const LEVEL_GAIN = 6;
/** How much of the last loudness stays when the voice gets quieter, so the bars ease down. */
const LEVEL_DECAY = 0.7;

/**
 * The next height of the voice bars. They rise at once and ease down.
 *
 * @param level The height now, between 0 and 1.
 * @param loudness The loudness of the latest audio, between 0 and 1.
 */
export function easedVoiceLevel(level: number, loudness: number): number {
  const target = Math.min(1, loudness * LEVEL_GAIN);
  return target >= level ? target : level * LEVEL_DECAY + target * (1 - LEVEL_DECAY);
}
