import { BUILD_PLATFORM_PROFILE, platformHasCapability, type PlatformProfile } from "$lib/platform";

/** The welcome screens before a vault exists, in order: the language, then the choice of where data lives. */
export const WELCOME_SETUP_STEPS = ["language", "data"] as const;

/**
 * Every welcome screen a tour can show once the vault is open, in order: one per feature, the browser extension that blocks
 * websites right after the blocking and limits scenes, the coding agents this device can
 * run right after Chat, the person's own profile and projects, then the app's own credentials.
 * {@link welcomeTourSteps} drops the screens a platform does not offer.
 */
const ALL_WELCOME_TOUR_STEPS = ["calendar", "blocking", "limits", "extension", "music", "projects", "tasks", "notes", "quickNotes", "chat", "agents", "profile", "ownProjects", "about"] as const;

/** One welcome screen before the vault exists. */
export type WelcomeSetupStep = (typeof WELCOME_SETUP_STEPS)[number];

/** One welcome screen of the feature tour. */
export type WelcomeTourStep = (typeof ALL_WELCOME_TOUR_STEPS)[number];

/** One welcome screen. */
export type WelcomeStep = WelcomeSetupStep | WelcomeTourStep;

/** The two runs of welcome screens: `setup` before the vault exists and `tour` once it is open. */
export type WelcomeStage = "setup" | "tour";

/**
 * The tour screens `profile` shows, in order. The extension screen needs a device whose browsers take the extension, and
 * the agents screen needs a device that runs coding agents itself, since
 * it checks which ones are installed and signed in there.
 */
export function welcomeTourSteps(profile: PlatformProfile): readonly WelcomeTourStep[] {
  const runsAgents = platformHasCapability(profile, "chat.local-execution");
  const takesExtension = platformHasCapability(profile, "distractions.browser-extension");
  return ALL_WELCOME_TOUR_STEPS.filter((step) => (step !== "agents" || runsAgents) && (step !== "extension" || takesExtension));
}

/** The tour screens of this build, in order. */
export const WELCOME_TOUR_STEPS = welcomeTourSteps(BUILD_PLATFORM_PROFILE);

/** The position of the data screen among the setup screens, where a vault that failed to open lands. */
export const WELCOME_DATA_STEP = WELCOME_SETUP_STEPS.indexOf("data");

/** The welcome screens of `stage`, in order, as `profile` shows them. */
export function welcomeStageSteps(stage: WelcomeStage, profile: PlatformProfile = BUILD_PLATFORM_PROFILE): readonly WelcomeStep[] {
  return stage === "setup" ? WELCOME_SETUP_STEPS : welcomeTourSteps(profile);
}

/** The position `index` clamped to the screens of `stage`, with fractions dropped and non-numbers at the start. */
export function clampWelcomeStep(stage: WelcomeStage, index: number, profile: PlatformProfile = BUILD_PLATFORM_PROFILE): number {
  const last = welcomeStageSteps(stage, profile).length - 1;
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
): { index: number; count: number } {
  const position = stage === "setup"
    ? clampWelcomeStep(stage, index, profile)
    : stage === "addDevice"
      ? ADD_DEVICE_SCREEN_POSITION
      : ADD_DEVICE_SCREEN_POSITION + 1 + clampWelcomeStep(stage, index, profile);
  return { index: position, count: WELCOME_SETUP_STEPS.length + 1 + welcomeTourSteps(profile).length };
}

/**
 * The tour screens a replay from the top bar shows, in order: every one of `profile` but the coding agents screen,
 * which detects and signs in agents on this device. The profile screen stays in even when a profile is already filled in,
 * with its saved values. Temporary entry to replay the onboarding tour during development.
 */
export function welcomeReplaySteps(profile: PlatformProfile = BUILD_PLATFORM_PROFILE): readonly WelcomeTourStep[] {
  return welcomeTourSteps(profile).filter((step) => step !== "agents");
}
