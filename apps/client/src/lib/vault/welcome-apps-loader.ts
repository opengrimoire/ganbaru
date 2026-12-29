import type { Component } from "svelte";

let stepPromise: Promise<Component> | null = null;

/**
 * Loads the welcome screen that picks the apps to block once, so the screen before it can start the load. It comes
 * in its own module because it needs the distraction rules store, which reads the open vault.
 */
export function loadWelcomeAppsStep(): Promise<Component> {
  stepPromise ??= import("$lib/components/vault/welcome/WelcomeAppsStep.svelte")
    .then((module) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}
