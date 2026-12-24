import { describe, expect, it } from "vitest";
import { shouldRecoverSoundscapeOutput } from "./lifecycle";

describe("soundscape output lifecycle", () => {
  it("recovers desired playback after errors or likely suspend", () => {
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "error", hiddenForMs: 0, outputSurvivesHidden: false })).toBe(true);
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "playing", hiddenForMs: 30_000, outputSurvivesHidden: false })).toBe(true);
  });

  it("does no output work while stopped or briefly backgrounded", () => {
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: false, status: "error", hiddenForMs: 60_000, outputSurvivesHidden: false })).toBe(false);
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "playing", hiddenForMs: 2_000, outputSurvivesHidden: false })).toBe(false);
  });

  it("leaves an output that plays on while hidden alone unless it failed", () => {
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "playing", hiddenForMs: 600_000, outputSurvivesHidden: true })).toBe(false);
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "paused", hiddenForMs: 600_000, outputSurvivesHidden: true })).toBe(false);
    expect(shouldRecoverSoundscapeOutput({ desiredPlaying: true, status: "error", hiddenForMs: 600_000, outputSurvivesHidden: true })).toBe(true);
  });
});
