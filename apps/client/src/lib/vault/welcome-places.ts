import type { EventColor } from "$lib/calendar/types";
import { PROJECTS_COLOR } from "./welcome-projects-scene";

/** The palette slots behind the initials of the groups and projects the welcome scenes draw. */
export const WELCOME_PLACE_COLORS = {
  university: 22,
  health: 12,
  personal: 8,
  thesis: 7,
  assignments: 9,
  novel: PROJECTS_COLOR,
} as const satisfies Record<string, EventColor>;
