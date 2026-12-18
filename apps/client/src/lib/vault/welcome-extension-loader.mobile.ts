import type { Component } from "svelte";

/** Rejects on mobile, where browsers take no extension, so the desktop extension setup stays outside mobile bundles. */
export function loadWelcomeExtensionStep(): Promise<Component> {
  return Promise.reject(new Error("The browser extension welcome screen is unavailable on mobile"));
}
