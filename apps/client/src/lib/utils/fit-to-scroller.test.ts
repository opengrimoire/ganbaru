import { describe, expect, it } from "vitest";
import { fittedWidth } from "./fit-to-scroller";

const bounds = { min: 160, max: 384 };

describe("fittedWidth", () => {
  it("shrinks the block by the height its content overflows", () => {
    expect(fittedWidth(384, 900, 1000, bounds)).toBe(284);
  });

  it("grows the block into spare room up to its largest width", () => {
    expect(fittedWidth(200, 900, 800, bounds)).toBe(300);
    expect(fittedWidth(300, 900, 600, bounds)).toBe(384);
  });

  it("keeps the smallest width and lets the area scroll when even that does not fit", () => {
    expect(fittedWidth(200, 400, 900, bounds)).toBe(160);
  });

  it("keeps a block that already fits exactly", () => {
    expect(fittedWidth(320, 900, 900, bounds)).toBe(320);
  });
});
