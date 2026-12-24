import type WelcomeOwnProjectsStep from "$lib/components/vault/welcome/WelcomeOwnProjectsStep.svelte";

let stepPromise: Promise<typeof WelcomeOwnProjectsStep> | null = null;

/**
 * Loads the welcome screen that adds the person's projects once, so the screen before it can start the load. It comes
 * in its own module because it needs the Projects store, which the screens before a vault exists do without.
 */
export function loadWelcomeOwnProjectsStep(): Promise<typeof WelcomeOwnProjectsStep> {
  stepPromise ??= import("$lib/components/vault/welcome/WelcomeOwnProjectsStep.svelte")
    .then((module) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}
