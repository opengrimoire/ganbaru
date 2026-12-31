import { describe, expect, it } from "vitest";
import { easedVoiceLevel } from "./voice-level";

describe("easedVoiceLevel", () => {
  it("shows an ordinary voice clearly and keeps room noise flat", () => {
    expect(easedVoiceLevel(0, 0)).toBe(0);
    expect(easedVoiceLevel(0, 0.003)).toBe(0);
    expect(easedVoiceLevel(0, 0.02)).toBeGreaterThan(0.45);
    expect(easedVoiceLevel(0, 0.05)).toBeGreaterThan(easedVoiceLevel(0, 0.02));
    expect(easedVoiceLevel(0, 0.9)).toBe(1);
  });

  it("rises at once and eases down to silence", () => {
    expect(easedVoiceLevel(0.5, 0.9)).toBe(1);
    const once = easedVoiceLevel(1, 0);
    expect(once).toBeCloseTo(0.7);
    expect(easedVoiceLevel(once, 0)).toBeCloseTo(0.49);
  });
});
