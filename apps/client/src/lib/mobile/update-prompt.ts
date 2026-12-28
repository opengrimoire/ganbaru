import type { MobileUpdateInstallState } from "$lib/stores/mobile-update-install-flow";

/** What the floating update prompt shows: the offer of a new version, or an install that runs or failed. */
export type MobileUpdatePromptContent = "offer" | "install";

/** What decides whether the floating update prompt shows. */
export interface MobileUpdatePromptContext {
  /** The version to offer, or null when there is none or the person closed its offer. */
  readonly promptVersion: string | null;
  readonly installPhase: MobileUpdateInstallState["phase"];
  /** Whether the screen has room for an offer nobody asked for: no page above the section and no text entry at the bottom. */
  readonly offerFits: boolean;
  /** Whether the view on screen already shows the install. */
  readonly installShownElsewhere: boolean;
}

/**
 * Picks what the floating update prompt shows, or null for nothing. An offer waits until it covers nothing, while an
 * install the person started shows everywhere, so its failure is seen wherever they went meanwhile.
 */
export function mobileUpdatePromptContent(context: MobileUpdatePromptContext): MobileUpdatePromptContent | null {
  if (context.installPhase !== "idle") return context.installShownElsewhere ? null : "install";
  return context.promptVersion !== null && context.offerFits ? "offer" : null;
}
