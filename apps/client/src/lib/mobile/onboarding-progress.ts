import { WELCOME_SETUP_STEPS, WELCOME_TOUR_STEPS } from "$lib/vault/welcome-steps";

/** The stages of the Android first-run onboarding, in the order they appear. */
export const MOBILE_ONBOARDING_STAGES = ["setup", "addDevice", "tour", "permissions"] as const;

/** One stage of the Android first-run onboarding. */
export type MobileOnboardingStage = (typeof MOBILE_ONBOARDING_STAGES)[number];

/**
 * How many screens each stage shows: the language and vault screens, the add device screen, the feature tour, and the
 * permissions this phone still has to give, so a permission that is already on leaves no gap to jump over.
 */
function stageScreens(stage: MobileOnboardingStage, permissions: number): number {
  switch (stage) {
    case "setup": return WELCOME_SETUP_STEPS.length;
    case "addDevice": return 1;
    case "tour": return WELCOME_TOUR_STEPS.length;
    case "permissions": return permissions;
  }
}

/** Every screen of the onboarding, one progress segment each, with `permissions` permission screens. */
export function onboardingScreenCount(permissions: number): number {
  return MOBILE_ONBOARDING_STAGES.reduce((total, stage) => total + stageScreens(stage, permissions), 0);
}

/**
 * The zero-based position across the whole onboarding of `stage`'s screen at `screen`, which is clamped to the stage's
 * screens. A stage without screens sits on the screen before it.
 */
export function onboardingScreenPosition(stage: MobileOnboardingStage, screen: number, permissions: number): number {
  const stageIndex = MOBILE_ONBOARDING_STAGES.indexOf(stage);
  const offset = MOBILE_ONBOARDING_STAGES.slice(0, stageIndex).reduce((total, earlier) => total + stageScreens(earlier, permissions), 0);
  const within = Number.isFinite(screen) ? Math.max(0, Math.trunc(screen)) : 0;
  return offset + Math.min(stageScreens(stage, permissions) - 1, within);
}

/** Which progress segments are filled: every screen up to and including the current one. */
export function onboardingSegmentFills(stage: MobileOnboardingStage, screen: number, permissions: number): boolean[] {
  const position = onboardingScreenPosition(stage, screen, permissions);
  return Array.from({ length: onboardingScreenCount(permissions) }, (_, index) => index <= position);
}
