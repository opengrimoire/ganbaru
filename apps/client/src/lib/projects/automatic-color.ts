import type { EventColor } from "$lib/calendar/types";

/** Palette slots given to new projects and groups, ordered so neighbors are easy to tell apart. */
const AUTOMATIC_COLORS: readonly EventColor[] = [18, 12, 6, 22, 14, 1, 8, 19, 3, 11, 16, 23];

/**
 * The color a new project or group starts with: the one the fewest of `used` have, so colors repeat only once every
 * one of them is taken.
 */
export function nextAutomaticColor(used: readonly (EventColor | null | undefined)[]): EventColor {
  const uses = (color: EventColor) => used.filter((candidate) => candidate === color).length;
  return AUTOMATIC_COLORS.reduce((best, color) => uses(color) < uses(best) ? color : best);
}
