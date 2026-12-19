import { describe, expect, it, vi } from "vitest";
import { encodeDrawingPng, pngCrc32 } from "./drawing";
import { createQuickNoteDrawingProbe } from "./drawing-probe";
import type { QuickNoteImage } from "./types";

function chunk(type: string, data: Uint8Array): Uint8Array {
  const typeBytes = new TextEncoder().encode(type);
  const bytes = new Uint8Array(12 + data.length);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, data.length);
  bytes.set(typeBytes, 4);
  bytes.set(data, 8);
  view.setUint32(8 + data.length, pngCrc32(typeBytes, data));
  return bytes;
}

const PLAIN_PNG = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
  ...chunk("IHDR", new Uint8Array([0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0])),
  ...chunk("IEND", new Uint8Array()),
]);

function image(sha256: string, contentType: QuickNoteImage["contentType"] = "image/png"): QuickNoteImage {
  return { sha256, contentType, byteSize: 10, width: 1, height: 1 };
}

describe("createQuickNoteDrawingProbe", () => {
  it("returns the drawing a PNG carries", async () => {
    const drawing = { height: 600, strokes: [{ id: "a", brush: "pen" as const, color: "#202124", size: 4, points: [{ x: 1, y: 2 }] }] };
    const probe = createQuickNoteDrawingProbe(async () => new Blob([encodeDrawingPng(PLAIN_PNG, drawing)]));
    const found = await probe.read(image("drawing"));
    expect(found?.height).toBe(600);
    expect(found?.strokes[0]?.points).toEqual([{ x: 1, y: 2 }]);
  });

  it("remembers plain images so they are not read again", async () => {
    const readBlob = vi.fn(async () => new Blob([PLAIN_PNG]));
    const probe = createQuickNoteDrawingProbe(readBlob);
    expect(await probe.read(image("plain"))).toBeNull();
    expect(await probe.read(image("plain"))).toBeNull();
    expect(readBlob).toHaveBeenCalledTimes(1);
  });

  it("skips images that are not PNG without reading them", async () => {
    const readBlob = vi.fn(async () => new Blob([PLAIN_PNG]));
    const probe = createQuickNoteDrawingProbe(readBlob);
    expect(await probe.read(image("photo", "image/jpeg"))).toBeNull();
    expect(readBlob).not.toHaveBeenCalled();
  });

  it("does not remember read failures, since the bytes may arrive later", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const readBlob = vi.fn()
      .mockRejectedValueOnce(new Error("unavailable"))
      .mockResolvedValueOnce(new Blob([PLAIN_PNG]));
    const probe = createQuickNoteDrawingProbe(readBlob);
    expect(await probe.read(image("late"))).toBeNull();
    expect(await probe.read(image("late"))).toBeNull();
    expect(readBlob).toHaveBeenCalledTimes(2);
    warn.mockRestore();
  });
});
