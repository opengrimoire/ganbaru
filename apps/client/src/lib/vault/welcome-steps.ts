import { BUILD_PLATFORM_PROFILE, platformHasCapability, type PlatformProfile } from "$lib/platform";

/** The welcome screens before a vault exists, in order: the language, then the choice of where data lives. */
export const WELCOME_SETUP_STEPS = ["language", "data"] as const;

/**
 * Every welcome screen a tour can show once the vault is open, in order: one per feature, the coding agents this device can
 * run right after Chat, the person's own profile and projects, the websites and the apps to block, the daily time for each
 * category, the browser extension that blocks the websites, the YouTube music that the same extension plays, then the app's own credentials.
 * {@link welcomeTourSteps} drops the screens a platform does not offer.
 */
const ALL_WELCOME_TOUR_STEPS = ["calendar", "blocking", "limits", "music", "projects", "tasks", "notes", "quickNotes", "chat", "agents", "profile", "ownProjects", "websites", "apps", "ownLimits", "extension", "musicTabs", "about"] as const;

/** One welcome screen before the vault exists. */
export type WelcomeSetupStep = (typeof WELCOME_SETUP_STEPS)[number];

/** One welcome screen of the feature tour. */
export type WelcomeTourStep = (typeof ALL_WELCOME_TOUR_STEPS)[number];

/** One welcome screen. */
export type WelcomeStep = WelcomeSetupStep | WelcomeTourStep;

/** The two runs of welcome screens: `setup` before the vault exists and `tour` once it is open. */
export type WelcomeStage = "setup" | "tour";

/**
 * The tour screens `profile` shows, in order. The websites and extension screens need a device whose browsers take the
 * extension, the browser music screen also needs one that plays music in them, and the agents screen needs a device that runs
 * coding agents itself, since it checks which ones are installed and signed in there. The apps screen is always on a phone,
 * and on a computer only with `phoneApps`, once a phone in sync shared its apps.
 */
export function welcomeTourSteps(profile: PlatformProfile, phoneApps = false): readonly WelcomeTourStep[] {
  const runsAgents = platformHasCapability(profile, "chat.local-execution");
  const takesExtension = platformHasCapability(profile, "distractions.browser-extension");
  const playsMusicTabs = takesExtension && platformHasCapability(profile, "music.youtube");
  return ALL_WELCOME_TOUR_STEPS.filter((step) => {
    switch (step) {
      case "agents": return runsAgents;
      case "websites":
      case "extension": return takesExtension;
      case "apps": return profile.shell === "mobile" || phoneApps;
      case "musicTabs": return playsMusicTabs;
      default: return true;
    }
  });
}

/** The tour screens of this build without a phone in sync, in order. */
export const WELCOME_TOUR_STEPS = welcomeTourSteps(BUILD_PLATFORM_PROFILE);

/** The position of the data screen among the setup screens, where a vault that failed to open lands. */
export const WELCOME_DATA_STEP = WELCOME_SETUP_STEPS.indexOf("data");

/** The welcome screens of `stage`, in order, as `profile` shows them, with `phoneApps` as in {@link welcomeTourSteps}. */
export function welcomeStageSteps(
  stage: WelcomeStage,
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
  phoneApps = false,
): readonly WelcomeStep[] {
  return stage === "setup" ? WELCOME_SETUP_STEPS : welcomeTourSteps(profile, phoneApps);
}

/** The position `index` clamped to the screens of `stage`, with fractions dropped and non-numbers at the start. */
export function clampWelcomeStep(
  stage: WelcomeStage,
  index: number,
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
  phoneApps = false,
): number {
  const last = welcomeStageSteps(stage, profile, phoneApps).length - 1;
  return Number.isFinite(index) ? Math.min(last, Math.max(0, Math.trunc(index))) : 0;
}

/** The screen of `stage` at `index`, clamped to its first and last screen. */
export function welcomeStepAt(stage: WelcomeStage, index: number, profile: PlatformProfile = BUILD_PLATFORM_PROFILE): WelcomeStep {
  return welcomeStageSteps(stage, profile)[clampWelcomeStep(stage, index, profile)];
}

/** The position of the add device screen among the first-use screens: right after the setup screens, before the tour. */
const ADD_DEVICE_SCREEN_POSITION = WELCOME_SETUP_STEPS.length;

/**
 * Where the screen of `stage` at `index` sits among every first-use screen, for the progress dots: the setup screens,
 * then the add device screen, which is a single screen, then the tour.
 */
export function welcomeProgress(
  stage: WelcomeStage | "addDevice",
  index = 0,
  profile: PlatformProfile = BUILD_PLATFORM_PROFILE,
  phoneApps = false,
): { index: number; count: number } {
  const position = stage === "setup"
    ? clampWelcomeStep(stage, index, profile)
    : stage === "addDevice"
      ? ADD_DEVICE_SCREEN_POSITION
      : ADD_DEVICE_SCREEN_POSITION + 1 + clampWelcomeStep(stage, index, profile, phoneApps);
  return { index: position, count: WELCOME_SETUP_STEPS.length + 1 + welcomeTourSteps(profile, phoneApps).length };
}
