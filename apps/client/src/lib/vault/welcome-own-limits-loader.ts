import type { Component } from "svelte";

let stepPromise: Promise<Component> | null = null;

/**
 * Loads the welcome screen that sets the daily limits once, so the screen before it can start the load. It comes
 * in its own module because it needs the distraction rules store, which reads the open vault.
 */
export function loadWelcomeOwnLimitsStep(): Promise<Component> {
  stepPromise ??= import("$lib/components/vault/welcome/WelcomeOwnLimitsStep.svelte")
    .then((module) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}
