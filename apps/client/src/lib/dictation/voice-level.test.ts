import { describe, expect, it } from "vitest";
import { easedVoiceLevel } from "./voice-level";

describe("easedVoiceLevel", () => {
  it("rises at once and stays within the bars", () => {
    expect(easedVoiceLevel(0, 0.1)).toBeCloseTo(0.6);
    expect(easedVoiceLevel(0.5, 0.9)).toBe(1);
  });

  it("eases down to silence", () => {
    const once = easedVoiceLevel(1, 0);
    expect(once).toBeCloseTo(0.7);
    expect(easedVoiceLevel(once, 0)).toBeCloseTo(0.49);
  });
});
