import type { Component } from "svelte";
import { getBrowserExtensionInstall } from "$lib/stores/browser-extension-install.svelte";
import { getDistractionsExtensionConnection } from "$lib/stores/distractions-extension-status.svelte";

let stepPromise: Promise<Component> | null = null;

/**
 * Loads the browser extension welcome screen once, so the screen before it can start the load. It waits for what the
 * screen shows too, the connection status and the install steps, so the screen opens complete instead of moving its
 * scene as each one arrives. The screen itself shows a failure of either. Mobile builds resolve this module to one that
 * rejects, which keeps the desktop extension setup out of their bundles.
 */
export function loadWelcomeExtensionStep(): Promise<Component> {
  stepPromise ??= Promise.all([import("$lib/components/vault/welcome/WelcomeExtensionStep.svelte"), prepareContent()])
    .then(([module]) => module.default)
    .catch((error: unknown) => {
      stepPromise = null;
      throw error;
    });
  return stepPromise;
}

/** Reads the connection status and, unless the extension is already connected, prepares its install steps. */
async function prepareContent(): Promise<void> {
  const connection = getDistractionsExtensionConnection();
  await connection.refresh();
  if (connection.status?.connected !== true) await getBrowserExtensionInstall().prepare();
}
