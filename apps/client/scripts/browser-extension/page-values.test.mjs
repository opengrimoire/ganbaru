import { describe, expect, it } from "vitest";

import { pageCoverId, pageMilliseconds, pageText } from "../../../../extensions/chromium/page-values.js";

describe("values read from a page", () => {
  it("bounds text and drops everything that is not text", () => {
    expect(pageText("  Song ")).toBe("Song");
    expect(pageText("x".repeat(600))).toHaveLength(500);
    expect(pageText("   ")).toBeNull();
    expect(pageText(12)).toBeNull();
  });

  it("accepts only whole, positive times", () => {
    expect(pageMilliseconds(0)).toBe(0);
    for (const value of [-1, 1.5, Number.NaN, "12", null]) expect(pageMilliseconds(value)).toBeNull();
  });

  it("accepts only cover IDs, never addresses", () => {
    const id = `ab67616d00001e02${"a".repeat(24)}`;
    expect(pageCoverId(id)).toBe(id);
    for (const value of [`https://i.scdn.co/image/${id}`, id.toUpperCase(), id.slice(1), null]) {
      expect(pageCoverId(value)).toBeNull();
    }
  });
});
