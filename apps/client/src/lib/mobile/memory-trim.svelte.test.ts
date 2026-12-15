import { describe, expect, it } from "vitest";
import { ANDROID_TRIM_MEMORY_LEVELS, MemoryTrim, releasesHiddenViews, trimLevelOf } from "./memory-trim.svelte";

/** A trim with hooks that record what ran and an idle queue the test drains by hand. */
function trimWithHooks() {
  const calls: string[] = [];
  const idle: (() => void)[] = [];
  const trim = new MemoryTrim({
    release: () => calls.push("release"),
    restore: () => calls.push("restore"),
    atIdle: (work) => idle.push(work),
  });
  const drainIdle = (): void => {
    for (const work of idle.splice(0)) work();
  };
  return { trim, calls, idle, drainIdle };
}

describe("MemoryTrim", () => {
  const levels = Object.entries(ANDROID_TRIM_MEMORY_LEVELS);

  it.each(levels)("on %s (%i) releases exactly what the level allows", (_name, level) => {
    const { trim, calls } = trimWithHooks();
    const releases = level >= ANDROID_TRIM_MEMORY_LEVELS.uiHidden;
    expect(trim.trim(level)).toBe(releases);
    expect(trim.released).toBe(releases);
    expect(calls).toEqual(releases ? ["release"] : []);
  });

  it("keeps everything for the levels sent while the app runs in the foreground", () => {
    expect(releasesHiddenViews(ANDROID_TRIM_MEMORY_LEVELS.runningModerate)).toBe(false);
    expect(releasesHiddenViews(ANDROID_TRIM_MEMORY_LEVELS.runningLow)).toBe(false);
    expect(releasesHiddenViews(ANDROID_TRIM_MEMORY_LEVELS.runningCritical)).toBe(false);
    expect(releasesHiddenViews(ANDROID_TRIM_MEMORY_LEVELS.uiHidden)).toBe(true);
  });

  it("releases once for repeated trims and keeps places again as soon as the page shows, restoring at idle", () => {
    const { trim, calls, idle, drainIdle } = trimWithHooks();
    trim.trim(ANDROID_TRIM_MEMORY_LEVELS.uiHidden);
    trim.trim(ANDROID_TRIM_MEMORY_LEVELS.background);
    expect(calls).toEqual(["release"]);
    trim.resume();
    expect(trim.released).toBe(false);
    expect(calls).toEqual(["release"]);
    expect(idle).toHaveLength(1);
    drainIdle();
    expect(trim.released).toBe(false);
    expect(calls).toEqual(["release", "restore"]);
  });

  it("does not restore when another trim arrives before idle", () => {
    const { trim, calls, drainIdle } = trimWithHooks();
    trim.trim(ANDROID_TRIM_MEMORY_LEVELS.uiHidden);
    trim.resume();
    trim.trim(ANDROID_TRIM_MEMORY_LEVELS.complete);
    drainIdle();
    expect(trim.released).toBe(true);
    expect(calls).toEqual(["release", "release"]);
  });

  it("does nothing on resume without a trim", () => {
    const { trim, calls, idle } = trimWithHooks();
    trim.resume();
    expect(idle).toHaveLength(0);
    expect(calls).toEqual([]);
  });
});

describe("trimLevelOf", () => {
  it("reads an integer level and ignores anything else", () => {
    expect(trimLevelOf(new CustomEvent("trim", { detail: 20 }))).toBe(20);
    expect(trimLevelOf(new CustomEvent("trim", { detail: "20" }))).toBeNull();
    expect(trimLevelOf(new CustomEvent("trim", { detail: 2.5 }))).toBeNull();
    expect(trimLevelOf(new Event("trim"))).toBeNull();
  });
});
