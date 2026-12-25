import type { Component } from "svelte";

/** Rejects on mobile, where no browser plays YouTube for Ganbaru, so its setup stays outside mobile bundles. */
export function loadWelcomeYouTubeStep(): Promise<Component> {
  return Promise.reject(new Error("The YouTube music welcome screen is unavailable on mobile"));
}
