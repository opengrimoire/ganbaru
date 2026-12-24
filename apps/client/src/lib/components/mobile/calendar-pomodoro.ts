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

/** Both squares' look: the primary color, dimmed while pressed. */
export const MOBILE_CALENDAR_CORNER_BUTTON_CLASS =
  "flex size-14 items-center justify-center rounded-2xl bg-primary text-primary-foreground shadow-floating transition-opacity active:opacity-85";
/** The Pomodoro square stays dimmed while its menu is open, as it looks pressed. */
export const MOBILE_POMODORO_SQUARE_OPEN_CLASS = "opacity-85";
/** The ring's size in pixels, near the create button's icon so the two squares read as a pair. */
export const MOBILE_POMODORO_RING_SIZE = 24;
export const MOBILE_POMODORO_RING_TRACK_CLASS = "stroke-primary-foreground/35";
export const MOBILE_POMODORO_RING_PROGRESS_CLASS = "text-primary-foreground stroke-primary-foreground";
