/**
 * Temporary entry to replay the onboarding tour during development: whether the Help button has the tour showing over the
 * app. Replaying never touches the stored onboarding progress or permissions; its profile screen edits the saved profile.
 */
class OnboardingReplay {
  isOpen = $state(false);

  /** Shows the tour over the app from its first screen. */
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
