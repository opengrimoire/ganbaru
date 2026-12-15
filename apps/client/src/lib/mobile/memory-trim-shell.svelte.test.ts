// @vitest-environment jsdom
/**
 * MO10: an Android memory trim reaches the real `MobileApp.svelte` shell as a window event. Levels sent while the app
 * runs in the foreground keep everything; from `uiHidden` up the hidden kept places and the tab images go, the shown
 * place stays, and once the page shows again and is idle the places mount again and the images load back.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createProjectsFixture } from "$lib/benchmark/bench-kit/fixtures/projects";
import { settle } from "$lib/benchmark/bench-kit/ipc";
import { mountMobileShell, waitForQuietIpc, type MobileShell } from "$lib/benchmark/bench-kit/mobile-shell";
import { ANDROID_TRIM_MEMORY_EVENT, ANDROID_TRIM_MEMORY_LEVELS } from "./memory-trim.svelte";
import { getMobileTabPreviews } from "./tab-previews.svelte";

vi.hoisted(() => {
  // Builds run with the Android platform injected, so the shell takes its Android paths.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
});

let visibility: DocumentVisibilityState = "visible";

function place(name: string): Element | null {
  return document.querySelector(`main [data-mobile-place="${name}"]`);
}

async function switchTo(shell: MobileShell, name: "calendar" | "projects"): Promise<void> {
  const button = document.querySelector<HTMLButtonElement>(`[data-mobile-bar-item="${name}"]`);
  if (!button) throw new Error(`no bottom bar button for ${name}`);
  button.click();
  flushSync();
  await waitForQuietIpc(shell.ipc);
}

function deliverTrim(level: number): void {
  window.dispatchEvent(new CustomEvent(ANDROID_TRIM_MEMORY_EVENT, { detail: level }));
  flushSync();
}

/** Shows the page again and lets the idle rebuild run. */
async function resume(shell: MobileShell): Promise<void> {
  visibility = "visible";
  document.dispatchEvent(new Event("visibilitychange"));
  await settle();
  flushSync();
  await waitForQuietIpc(shell.ipc);
}

describe("Android memory trims in the mobile shell", () => {
  let shell: MobileShell | null = null;

  beforeEach(() => {
    visibility = "visible";
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => visibility });
  });

  afterEach(async () => {
    await shell?.dispose();
    shell = null;
    Reflect.deleteProperty(document, "visibilityState");
    vi.restoreAllMocks();
  });

  it("releases exactly the hidden places and tab images at each level from uiHidden up", async () => {
    const projects = createProjectsFixture({ projectCount: 3, tasksPerProject: 20, dense: false });
    shell = await mountMobileShell(projects.handlers());
    const previews = getMobileTabPreviews();
    const release = vi.spyOn(previews, "release");
    const restore = vi.spyOn(previews, "restore");

    await switchTo(shell, "calendar");
    await switchTo(shell, "projects");
    const shownProjects = place("projects");
    expect(shownProjects?.classList.contains("hidden")).toBe(false);
    expect(place("calendar")?.classList.contains("hidden")).toBe(true);

    for (const [name, level] of Object.entries(ANDROID_TRIM_MEMORY_LEVELS)) {
      const keptCalendar = place("calendar");
      expect(keptCalendar, name).not.toBeNull();
      release.mockClear();
      restore.mockClear();
      visibility = level >= ANDROID_TRIM_MEMORY_LEVELS.uiHidden ? "hidden" : "visible";
      deliverTrim(level);
      await settle();
      flushSync();

      expect(place("projects"), name).toBe(shownProjects);
      if (level < ANDROID_TRIM_MEMORY_LEVELS.uiHidden) {
        expect(place("calendar"), name).toBe(keptCalendar);
        expect(release, name).not.toHaveBeenCalled();
        continue;
      }
      expect(place("calendar"), name).toBeNull();
      expect(release, name).toHaveBeenCalledTimes(1);
      expect(restore, name).not.toHaveBeenCalled();

      await resume(shell);
      const rebuilt = place("calendar");
      expect(rebuilt, name).not.toBeNull();
      expect(rebuilt, name).not.toBe(keptCalendar);
      expect(rebuilt?.classList.contains("hidden"), name).toBe(true);
      expect(place("projects"), name).toBe(shownProjects);
      expect(restore, name).toHaveBeenCalledTimes(1);
    }
  }, 60_000);
});
