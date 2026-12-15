/** The Android shell's places the stability probe opens, in the order it opens them. */
import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
import { getNavigation } from "$lib/stores/navigation.svelte";
import type { View } from "$lib/navigation";
import type { ProbedSurface } from "./run";

/** Where a section draws, between the top and the bottom bar. */
const SECTION_SCOPE = "main";

/** Pages and panels lie over the section. */
const SHELL_SCOPE = "body";

function press(selector: string): void {
  const button = document.querySelector<HTMLElement>(selector);
  if (!button) throw new Error(`the shell has no ${selector}`);
  button.click();
}

function pressBar(destination: string): void {
  press(`[data-mobile-bar-item="${destination}"]`);
}

/** Closes what is on top, as Android's Back does. */
function goBack(): void {
  if (!getMobileBackStack(() => true).consume()) throw new Error("nothing is open to go back from");
}

function showInTab(view: View): void {
  if (!getNavigation().navigate(view)) throw new Error(`view ${view} did not open`);
}

/**
 * Every place after launch, which shows Calendar. The Sync panel is left out because its state
 * depends on the LAN listener, which measurement runs keep off.
 */
export function mobileSurfaces(): ProbedSurface[] {
  const pages = ["quickNotes", "music", "settings"].map((name): ProbedSurface => ({
    id: `mobile:page:${name}`,
    scope: SHELL_SCOPE,
    open: () => pressBar(name),
    close: goBack,
  }));
  return [
    { id: "mobile:projects:first", scope: SECTION_SCOPE, open: () => pressBar("projects") },
    { id: "mobile:notes:first", scope: SECTION_SCOPE, open: () => showInTab("notes") },
    { id: "mobile:chat:first", scope: SECTION_SCOPE, open: () => showInTab("chat") },
    { id: "mobile:projects:return", scope: SECTION_SCOPE, open: () => showInTab("projects") },
    { id: "mobile:notes:return", scope: SECTION_SCOPE, open: () => showInTab("notes") },
    { id: "mobile:chat:return", scope: SECTION_SCOPE, open: () => showInTab("chat") },
    { id: "mobile:tab-switcher", scope: SHELL_SCOPE, open: () => press("[data-mobile-tabs-button]"), close: goBack },
    { id: "mobile:calendar:return", scope: SECTION_SCOPE, open: () => pressBar("calendar") },
    { id: "mobile:focus-menu", scope: SHELL_SCOPE, open: () => press("[data-mobile-pomodoro-trigger]"), close: goBack },
    { id: "mobile:notifications", scope: SHELL_SCOPE, open: () => press("[data-mobile-notifications-trigger]"), close: goBack },
    ...pages,
  ];
}
