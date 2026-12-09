import { describe, expect, it } from "vitest";
import {
  SWATCH_GRID_POINTER,
  fitSwatchGridColumns,
  swatchGridFillMaxWidthRem,
  swatchGridMaxColumns,
  swatchGridSizeRem,
  swatchGridWidthRem,
} from "./swatch-grid";

describe("swatchGridMaxColumns", () => {
  it("lays the palette out in four rows", () => {
    expect(swatchGridMaxColumns(32)).toBe(8);
    expect(swatchGridMaxColumns(30)).toBe(8);
    expect(swatchGridMaxColumns(4)).toBe(1);
  });

  it("keeps at least one column for empty or invalid counts", () => {
    expect(swatchGridMaxColumns(0)).toBe(1);
    expect(swatchGridMaxColumns(-3)).toBe(1);
  });
});

describe("swatchGridWidthRem", () => {
  it("adds the gaps between columns only", () => {
    expect(swatchGridWidthRem(8, SWATCH_GRID_POINTER)).toBeCloseTo(8 * 1.375 + 7 * 0.375);
    expect(swatchGridWidthRem(1, SWATCH_GRID_POINTER)).toBeCloseTo(1.375);
  });
});

describe("fitSwatchGridColumns", () => {
  const base = { count: 32, maxColumns: 8, minSwatchPx: 18, gapPx: 6 };

  it("keeps every column when the width holds the minimum swatches", () => {
    expect(fitSwatchGridColumns({ ...base, availablePx: 8 * 18 + 7 * 6 })).toBe(8);
  });

  it("drops to the largest even divisor that fits a narrow panel", () => {
    expect(fitSwatchGridColumns({ ...base, availablePx: 180 })).toBe(4);
    expect(fitSwatchGridColumns({ ...base, availablePx: 60 })).toBe(2);
  });

  it("keeps the widest fit when no even divisor is close to it", () => {
    expect(fitSwatchGridColumns({ count: 7, maxColumns: 7, minSwatchPx: 18, gapPx: 6, availablePx: 80 })).toBe(3);
  });

  it("keeps the preferred columns before the width is measured", () => {
    expect(fitSwatchGridColumns({ ...base, availablePx: 0 })).toBe(8);
    expect(fitSwatchGridColumns({ ...base, availablePx: Number.NaN })).toBe(8);
  });

  it("never returns more columns than swatches or fewer than one", () => {
    expect(fitSwatchGridColumns({ count: 3, maxColumns: 8, minSwatchPx: 18, gapPx: 6, availablePx: 1000 })).toBe(3);
    expect(fitSwatchGridColumns({ ...base, availablePx: 5 })).toBe(1);
  });
});

describe("swatchGridSizeRem", () => {
  it("measures the palette as a wide block of four rows", () => {
    expect(swatchGridSizeRem(32, SWATCH_GRID_POINTER)).toEqual({ width: 13.625, height: 6.625 });
  });

  it("keeps a partial last row in the height", () => {
    expect(swatchGridSizeRem(30, SWATCH_GRID_POINTER).height).toBe(6.625);
    expect(swatchGridSizeRem(3, SWATCH_GRID_POINTER)).toEqual({ width: 1.375, height: 4.875 });
  });
});

describe("swatchGridFillMaxWidthRem", () => {
  it("caps a filling grid at every column of the largest touch swatch with the touch gap", () => {
    expect(swatchGridFillMaxWidthRem(8)).toBeCloseTo(8 * 3 + 7 * 0.375);
    expect(swatchGridFillMaxWidthRem(1)).toBeCloseTo(3);
  });
});
