import type { Component } from "svelte";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

let stepPromise: Promise<Component> | null = null;

/**
 * Loads the browser music welcome screen once, with the extension's status it shows, so the screen before it can start
 * the load. Mobile builds resolve this module to one that rejects, which keeps the browser setup out of their bundles.
 */
export function loadWelcomeMusicTabStep(): Promise<Component> {
  stepPromise ??= Promise.all([
    import("$lib/components/vault/welcome/WelcomeMusicTabStep.svelte"),
    getDistractionsExtensionConnection().refresh(),
  ])
    .then(([module]) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}
