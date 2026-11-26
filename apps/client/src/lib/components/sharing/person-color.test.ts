import { describe, expect, it } from "vitest";
import { PALETTE_SIZE } from "$lib/calendar/types";
import { keyHue, personColor } from "./person-color";

describe("personColor", () => {
  it("uses the contact color when the person is a contact", () => {
    expect(personColor(7, 300)).toBe(7);
    expect(personColor(0, 300)).toBe(0);
  });

  it("maps a hue onto the palette, wrapping a full turn", () => {
    expect(personColor(null, 0)).toBe(0);
    expect(personColor(null, 359)).toBe(PALETTE_SIZE - 1);
    expect(personColor(null, 180)).toBe(PALETTE_SIZE / 2);
    expect(personColor(null, 360)).toBe(0);
    expect(personColor(null, -1)).toBe(PALETTE_SIZE - 1);
  });
});

describe("keyHue", () => {
  it("gives the same key the same hue and stays within a turn", () => {
    expect(keyHue("abc")).toBe(keyHue("abc"));
    for (const key of ["", "a", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz", "ed25519:Qm9v"]) {
      expect(keyHue(key)).toBeGreaterThanOrEqual(0);
      expect(keyHue(key)).toBeLessThan(360);
    }
    expect(keyHue("ana")).not.toBe(keyHue("bob"));
  });
});
