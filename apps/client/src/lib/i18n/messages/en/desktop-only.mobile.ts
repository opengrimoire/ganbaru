import type { desktopOnly as desktopTexts } from "./desktop-only";

/**
 * A mobile build holds no surface that reads these texts, so it leaves them out of its startup. The bundle contract
 * rejects those surfaces.
 */
export const desktopOnly = {} as typeof desktopTexts;
