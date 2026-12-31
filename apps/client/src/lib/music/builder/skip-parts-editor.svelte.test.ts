import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicSkipRange } from "$lib/music/library/contracts";
import { MUSIC_SKIP_TO_END_MS } from "./skip-parts";
import { MusicSkipPartsEditor } from "./skip-parts-editor.svelte";

const DURATION_MS = 200_000;
const middle = { startMs: 60_000, endMs: 90_000 };

describe("MusicSkipPartsEditor", () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  function createEditor(save: (itemId: string, parts: readonly MusicSkipRange[]) => Promise<void>, parts: MusicSkipRange[] = []) {
    return new MusicSkipPartsEditor({ itemId: "song", parts, save, errorMessage: String });
  }

  it("saves a run of changes once", async () => {
    const save = vi.fn(async () => undefined);
    const editor = createEditor(save);
    editor.endAt(60_000, DURATION_MS);
    expect(editor.addAfter(59_000, DURATION_MS)).toEqual({ startMs: 60_500, endMs: MUSIC_SKIP_TO_END_MS });
    editor.beginAt(90_000, DURATION_MS);
    editor.move(1, "start", 91_000, DURATION_MS);
    await vi.runAllTimersAsync();
    expect(save.mock.calls).toEqual([["song", [{ startMs: 60_000, endMs: 91_000 }]]]);
  });

  it("saves the change made during a save after it", async () => {
    const saved: (readonly MusicSkipRange[])[] = [];
    let release: () => void = () => undefined;
    const save = vi.fn((_: string, parts: readonly MusicSkipRange[]) => {
      saved.push(parts);
      return saved.length === 1 ? new Promise<void>((resolve) => { release = resolve; }) : Promise.resolve();
    });
    const editor = createEditor(save, [middle]);
    editor.beginAt(91_000, DURATION_MS);
    const flushed = editor.flush();
    editor.remove(1, DURATION_MS);
    release();
    await expect(flushed).resolves.toBe(true);
    expect(saved).toEqual([[{ startMs: 60_000, endMs: 91_000 }], [{ startMs: 60_000, endMs: MUSIC_SKIP_TO_END_MS }]]);
  });

  it("plays the whole track again after the last kept part is removed", () => {
    const editor = createEditor(async () => undefined, [middle]);
    editor.remove(0, DURATION_MS);
    editor.remove(0, DURATION_MS);
    expect(editor.parts).toEqual([]);
  });

  it("says that the track is full until the next change", () => {
    const editor = createEditor(async () => undefined, [
      { startMs: 20_000, endMs: 40_000 }, middle, { startMs: 120_000, endMs: MUSIC_SKIP_TO_END_MS },
    ]);
    expect(editor.addAfter(100_000, DURATION_MS)).toBeNull();
    expect(editor.full).toBe(true);
    expect(editor.changed).toBe(false);
    editor.endAt(110_000, DURATION_MS);
    expect(editor.full).toBe(false);
    expect(editor.changed).toBe(true);
  });

  it("plays a skipped part again when an edge is moved over it", () => {
    const editor = createEditor(async () => undefined, [middle]);
    editor.move(0, "end", 120_000, DURATION_MS);
    expect(editor.parts).toEqual([]);
  });

  it("stays open once after a failed save, and closes when it fails again", async () => {
    const editor = createEditor(() => Promise.reject(new Error("offline")), [middle]);
    editor.remove(0, DURATION_MS);
    await expect(editor.finish()).resolves.toBe(false);
    expect(editor.saveError).toContain("offline");
    await expect(editor.finish()).resolves.toBe(true);
  });

  it("reports a failed save of an editor that is gone", async () => {
    const report = vi.fn();
    const editor = createEditor(() => Promise.reject(new Error("offline")), [middle]);
    editor.remove(0, DURATION_MS);
    await editor.saveDetached(report);
    expect(report).toHaveBeenCalledWith("Error: offline");
  });

  it("saves nothing when nothing changed", async () => {
    const save = vi.fn(async () => undefined);
    await expect(createEditor(save, [middle]).finish()).resolves.toBe(true);
    expect(save).not.toHaveBeenCalled();
  });
});
