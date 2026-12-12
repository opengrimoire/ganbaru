import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

/**
 * The smallest width, in logical pixels, of the welcome scenes drawn as the app's window. A phone's is a large phone's
 * width rather than a small one's: the drawing shares the screen with the tour's text and buttons, and its own top bar
 * and bottom bar always show, so the app is drawn a little smaller to leave its content the height it needs.
 */
export const WELCOME_MIN_CANVAS_W = BUILD_PLATFORM_PROFILE.shell === "mobile" ? 424 : 360;
