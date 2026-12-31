import { describe, expect, it } from "vitest";
import { nextVoiceWave, RESTING_VOICE_WAVE } from "./voice-level";

/** The newest height after audio of `loudness` in silence. */
function heightOf(loudness: number): number {
  return nextVoiceWave(RESTING_VOICE_WAVE, loudness)[0] ?? Number.NaN;
}

describe("nextVoiceWave", () => {
  it("shows an ordinary voice clearly and keeps room noise flat", () => {
    expect(heightOf(0)).toBe(0);
    expect(heightOf(0.003)).toBe(0);
    expect(heightOf(0.02)).toBeGreaterThan(0.45);
    expect(heightOf(0.05)).toBeGreaterThan(heightOf(0.02));
    expect(heightOf(0.9)).toBe(1);
  });

  it("moves older heights on and keeps its length", () => {
    const spoken = nextVoiceWave(RESTING_VOICE_WAVE, 1);
    expect(spoken).toEqual([1, 0, 0, 0]);
    expect(nextVoiceWave(spoken, 1)).toEqual([1, 1, 0, 0]);
  });

  it("eases down to silence", () => {
    let wave = nextVoiceWave(RESTING_VOICE_WAVE, 1);
    wave = nextVoiceWave(wave, 0);
    expect(wave).toEqual([0.5, 1, 0, 0]);
    for (let step = 0; step < 12; step += 1) wave = nextVoiceWave(wave, 0);
    expect(Math.max(...wave)).toBeLessThan(0.01);
  });
});
