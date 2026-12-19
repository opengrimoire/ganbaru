/** Rows a palette of round swatches prefers, so a wide panel shows it as a short horizontal block. */
export const SWATCH_GRID_ROWS = 4;

/** Swatch metrics in rem: the size a swatch prefers, the smallest it may shrink to before the grid drops columns, and the gap. */
export interface SwatchGridMetrics {
  swatchRem: number;
  minSwatchRem: number;
  gapRem: number;
}

/** Pointer layout: swatches the size of a compact icon button. */
export const SWATCH_GRID_POINTER: SwatchGridMetrics = { swatchRem: 1.375, minSwatchRem: 1.125, gapRem: 0.375 };

/** Touch layout: swatches large enough to tap without hitting a neighbor. */
export const SWATCH_GRID_TOUCH: SwatchGridMetrics = { swatchRem: 2.25, minSwatchRem: 1.75, gapRem: 0.375 };

/**
 * The column count a palette prefers: enough columns to fit it in {@link SWATCH_GRID_ROWS} rows.
 *
 * @param count Number of swatches.
 * @returns At least one column.
 */
export function swatchGridMaxColumns(count: number): number {
  return Math.max(1, Math.ceil(Math.max(0, Math.trunc(count)) / SWATCH_GRID_ROWS));
}

/**
 * The width in rem of a grid that shows every column at the preferred swatch size.
 *
 * @param columns Column count.
 * @param metrics Swatch size and gap.
 * @returns Width in rem.
 */
export function swatchGridWidthRem(columns: number, metrics: SwatchGridMetrics): number {
  const safeColumns = Math.max(1, Math.trunc(columns));
  return safeColumns * metrics.swatchRem + (safeColumns - 1) * metrics.gapRem;
}

/** Inputs for {@link fitSwatchGridColumns}, all lengths in pixels. */
export interface SwatchGridFitInput {
  count: number;
  maxColumns: number;
  availablePx: number;
  minSwatchPx: number;
  gapPx: number;
}

/**
 * The most columns that fit the available width with swatches no smaller than the minimum. Within half of that count a
 * column count that divides the palette evenly wins, so a narrow panel wraps into full rows instead of a partial last row.
 *
 * @param input Swatch count, preferred column count, and measured lengths.
 * @returns A column count between one and the preferred count.
 */
export function fitSwatchGridColumns(input: SwatchGridFitInput): number {
  const count = Math.max(0, Math.trunc(input.count));
  const maxColumns = Math.max(1, Math.min(Math.trunc(input.maxColumns), Math.max(1, count)));
  if (!Number.isFinite(input.availablePx) || input.availablePx <= 0) return maxColumns;
  const fits = (columns: number) =>
    columns * input.minSwatchPx + (columns - 1) * input.gapPx <= input.availablePx + 0.5;
  let widest = 1;
  for (let columns = maxColumns; columns >= 1; columns -= 1) {
    if (fits(columns)) {
      widest = columns;
      break;
    }
  }
  for (let columns = widest; columns >= Math.ceil(widest / 2); columns -= 1) {
    if (count % columns === 0) return columns;
  }
  return widest;
}

/**
 * The size in rem of a palette laid out at its preferred column count and swatch size.
 *
 * @param count Number of swatches.
 * @param metrics Swatch size and gap.
 * @returns Width and height in rem.
 */
export function swatchGridSizeRem(count: number, metrics: SwatchGridMetrics): { width: number; height: number } {
  const columns = swatchGridMaxColumns(count);
  const rows = Math.max(1, Math.ceil(Math.max(0, Math.trunc(count)) / columns));
  return {
    width: swatchGridWidthRem(columns, metrics),
    height: rows * metrics.swatchRem + (rows - 1) * metrics.gapRem,
  };
}

/** Largest touch swatch a grid that fills its host grows to, so a wide sheet does not show oversized swatches. */
export const SWATCH_GRID_TOUCH_FILL_MAX_REM = 3;

/**
 * The widest a touch grid that fills its host grows to: every column at {@link SWATCH_GRID_TOUCH_FILL_MAX_REM}.
 *
 * @param columns Column count.
 * @returns Width in rem.
 */
export function swatchGridFillMaxWidthRem(columns: number): number {
  return swatchGridWidthRem(columns, { ...SWATCH_GRID_TOUCH, swatchRem: SWATCH_GRID_TOUCH_FILL_MAX_REM });
}
