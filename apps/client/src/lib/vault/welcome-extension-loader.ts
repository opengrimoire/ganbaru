import type { Component } from "svelte";

let stepPromise: Promise<Component> | null = null;

/**
 * Loads the browser extension welcome screen once, so the screen before it can start the load. Mobile builds resolve
 * this module to one that rejects, which keeps the desktop extension setup out of their bundles.
 */
export function loadWelcomeExtensionStep(): Promise<Component> {
  stepPromise ??= import("$lib/components/vault/welcome/WelcomeExtensionStep.svelte")
    .then((module) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}
