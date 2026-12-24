import type { Component } from "svelte";

/** Rejects on mobile, whose tour does not pick websites to block, so the screen stays outside mobile bundles. */
export function loadWelcomeWebsitesStep(): Promise<Component> {
  return Promise.reject(new Error("The blocked websites welcome screen is unavailable on mobile"));
}
