/**
 * The phone Calendar's corner buttons, the Pomodoro square stacked above the create button, which the welcome tour's
 * phone Calendar draws at the same measures.
 */

/** Each square's side in pixels, as `size-14` draws it. */
export const MOBILE_CALENDAR_CORNER_BUTTON_PX = 56;
/** The stack's distance from the Calendar's bottom and right edges in pixels, as `bottom-4 right-4` place it. */
export const MOBILE_CALENDAR_CORNER_INSET_PX = 16;
/** The space between the Pomodoro square and the create button in pixels, as `gap-3` sets it. */
export const MOBILE_CALENDAR_CORNER_GAP_PX = 12;

/** The Pomodoro square's look: a secondary surface beside the primary create button, lit while its menu is open. */
export const MOBILE_POMODORO_SQUARE_CLASS =
  "flex size-14 items-center justify-center rounded-2xl bg-secondary text-secondary-foreground shadow-floating transition-colors active:bg-accent";
/** The ring's size in pixels, near the create button's icon so the two squares read as a pair. */
export const MOBILE_POMODORO_RING_SIZE = 24;
export const MOBILE_POMODORO_RING_TRACK_CLASS = "stroke-muted-foreground/35";
export const MOBILE_POMODORO_RING_PROGRESS_CLASS = "text-foreground/76 stroke-foreground/76";
