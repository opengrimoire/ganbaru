import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicSkipRange } from "$lib/music/library/contracts";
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
    editor.mark(60_000);
    expect(editor.add(60_000, 90_000, DURATION_MS)).toBe(0);
    expect(editor.markedMs).toBeNull();
    editor.move(0, "end", 91_000, DURATION_MS);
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
    editor.move(0, "end", 91_000, DURATION_MS);
    const flushed = editor.flush();
    editor.remove(0);
    release();
    await expect(flushed).resolves.toBe(true);
    expect(saved).toEqual([[{ startMs: 60_000, endMs: 91_000 }], []]);
  });

  it("keeps the mark when a part would leave nothing to play", () => {
    const editor = createEditor(async () => undefined);
    editor.mark(0);
    expect(editor.add(0, DURATION_MS, DURATION_MS)).toBeNull();
    expect(editor.leftNothing).toBe(true);
    expect(editor.markedMs).toBe(0);
    expect(editor.changed).toBe(false);
  });

  it("stays open once after a failed save, and closes when it fails again", async () => {
    const editor = createEditor(() => Promise.reject(new Error("offline")), [middle]);
    editor.remove(0);
    await expect(editor.finish()).resolves.toBe(false);
    expect(editor.saveError).toContain("offline");
    await expect(editor.finish()).resolves.toBe(true);
  });

  it("reports a failed save of an editor that is gone", async () => {
    const report = vi.fn();
    const editor = createEditor(() => Promise.reject(new Error("offline")), [middle]);
    editor.remove(0);
    await editor.saveDetached(report);
    expect(report).toHaveBeenCalledWith("Error: offline");
  });

  it("saves nothing when nothing changed", async () => {
    const save = vi.fn(async () => undefined);
    await expect(createEditor(save, [middle]).finish()).resolves.toBe(true);
    expect(save).not.toHaveBeenCalled();
  });
});
