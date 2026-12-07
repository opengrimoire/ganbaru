/**
 * Temporary entry to replay the onboarding tour during development: whether the top bar's Help button has the feature
 * scenes showing over the app. Replaying never touches the stored onboarding progress, permissions, or vault data.
 */
class OnboardingReplay {
  isOpen = $state(false);

  /** Shows the feature scenes over the app from their first screen. */
  open(): void {
    this.isOpen = true;
  }

  /** Returns to the app. */
  close(): void {
    this.isOpen = false;
  }
}

const onboardingReplay = new OnboardingReplay();

/** The shared tour replay state of this window. */
export function getOnboardingReplay(): OnboardingReplay {
  return onboardingReplay;
}
