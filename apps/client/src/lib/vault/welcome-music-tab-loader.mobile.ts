import type { Component } from "svelte";

/** Rejects on mobile, where no browser plays music for Ganbaru, so its setup stays outside mobile bundles. */
export function loadWelcomeMusicTabStep(): Promise<Component> {
  return Promise.reject(new Error("The browser music welcome screen is unavailable on mobile"));
}
