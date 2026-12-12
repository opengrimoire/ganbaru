import { describe, expect, it } from "vitest";
import { nextAutomaticColor } from "./automatic-color";

describe("nextAutomaticColor", () => {
  it("gives every new project a color no other one has until they run out", () => {
    const used: number[] = [];
    for (let index = 0; index < 12; index += 1) used.push(nextAutomaticColor(used));
    expect(new Set(used).size).toBe(12);
    expect(nextAutomaticColor(used)).toBe(used[0]);
  });

  it("ignores missing colors and ones outside the automatic set", () => {
    expect(nextAutomaticColor([null, undefined, 30])).toBe(nextAutomaticColor([]));
  });

  it("reuses the least used color", () => {
    const all = Array.from({ length: 12 }).reduce<number[]>((used) => [...used, nextAutomaticColor(used)], []);
    const [first = 0, second = 0] = all;
    expect(nextAutomaticColor([...all, first])).toBe(second);
  });
});
