import { FALLBACK_COLOR_INDEX, type EventColor } from "$lib/calendar/types";
import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";

const COLOR_GRID_COLUMNS = 4;

/** Column order that keeps neighboring sources far apart in hue. */
const COLOR_COLUMN_ORDER = [0, 3, 1, 2] as const;

/** Event colors in the order that sources of a limit take them. */
export const DISTRACTIONS_SOURCE_COLOR_ORDER: readonly EventColor[] = createSourceColorOrder();

function createSourceColorOrder(): readonly EventColor[] {
  const rows = Math.ceil(EVENT_COLOR_OPTIONS.length / COLOR_GRID_COLUMNS);
  const colors: EventColor[] = [];
  for (const column of COLOR_COLUMN_ORDER) {
    for (let row = 0; row < rows; row += 1) {
      const color = EVENT_COLOR_OPTIONS[(row * COLOR_GRID_COLUMNS) + column];
      if (typeof color === "number") colors.push(color);
    }
  }
  return colors;
}

/**
 * The color of the source at a position, which repeats after every color is used.
 *
 * @param index - Zero-based position of the source.
 * @returns An event color.
 */
export function distractionsSourceColor(index: number): EventColor {
  return DISTRACTIONS_SOURCE_COLOR_ORDER[index % DISTRACTIONS_SOURCE_COLOR_ORDER.length] ?? FALLBACK_COLOR_INDEX;
}
