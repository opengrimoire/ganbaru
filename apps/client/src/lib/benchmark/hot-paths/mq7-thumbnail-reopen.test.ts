/**
 * MQ7 (M3, `interaction.md`): thumbnails survive a panel close.
 *
 * Drives the real `createQuickNoteImageCache` with its product release delay (no `releaseDelayMs` override) and
 * counting `read` and `thumbnail` dependencies, the two costs the plan names: an original read over IPC and a
 * main-thread decode and re-encode. A panel open subscribes 24 visible card images (12 larger than
 * `QUICK_NOTE_THUMBNAIL_EDGE`, so they get thumbnails); a close unsubscribes them all; the bench then advances fake
 * time by 60 s and opens the panel again.
 *
 * Counted units on the reopen:
 * - `originalReads`: `read` calls. Every entry is dropped 30 s after its last subscriber leaves, so the reopen reads
 *   all 24 originals again at the pin.
 * - `thumbnailEncodes`: `thumbnail` calls, 12 at the pin.
 * "Done when" (reopening after 60 s reads zero originals) expects `originalReads` 0 and, with thumbnail blobs kept
 * in the byte-bounded cache, `thumbnailEncodes` 0. If the fix keeps the blobs outside this factory, the bench must
 * drive that holder instead.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createQuickNoteImageCache, quickNoteImageNeedsThumbnail, type QuickNoteImageCache } from "$lib/quick-notes/image-cache";
import type { QuickNoteImage } from "$lib/quick-notes/types";

const VISIBLE_IMAGES = 24;
const REOPEN_AFTER_MS = 60_000;

/** Visible card images: every other one is a phone photo that needs a thumbnail, the rest are small screenshots. */
function visibleImages(): QuickNoteImage[] {
  return Array.from({ length: VISIBLE_IMAGES }, (_, index) => {
    const large = index % 2 === 0;
    return {
      sha256: index.toString(16).padStart(64, "0"),
      contentType: large ? "image/jpeg" : "image/png",
      byteSize: large ? 3_000_000 : 200_000,
      width: large ? 4_032 : 800,
      height: large ? 3_024 : 600,
    };
  });
}

interface CountingCache {
  cache: QuickNoteImageCache;
  counts: { originalReads: number; thumbnailEncodes: number };
}

function countingCache(): CountingCache {
  const counts = { originalReads: 0, thumbnailEncodes: 0 };
  let urls = 0;
  const cache = createQuickNoteImageCache({
    read: async () => {
      counts.originalReads += 1;
      return new Uint8Array([1, 2, 3]).buffer;
    },
    thumbnail: async () => {
      counts.thumbnailEncodes += 1;
      return new Blob([new Uint8Array([9])], { type: "image/webp" });
    },
    createUrl: () => `blob:bench-${++urls}`,
    revokeUrl: () => undefined,
    setTimeout: (callback, delayMs) => setTimeout(callback, delayMs),
    clearTimeout: (handle) => clearTimeout(handle),
  });
  return { cache, counts };
}

/** Subscribes every visible image as mounted cards do and resolves once all are ready or failed. */
async function openPanel(cache: QuickNoteImageCache, images: readonly QuickNoteImage[]): Promise<(() => void)[]> {
  const settled = new Set<string>();
  const unsubscribes = images.map((image) => cache.subscribe(image, "thumbnail", (state) => {
    if (state.status !== "loading") settled.add(image.sha256);
  }));
  for (let turn = 0; turn < 1_000 && settled.size < images.length; turn += 1) await Promise.resolve();
  if (settled.size < images.length) throw new Error("The bench images did not finish loading.");
  return unsubscribes;
}

describe("MQ7: Quick note thumbnails across a panel close", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("reads every original again when the panel reopens after 60 seconds", async () => {
    // Only the release timers are faked, so the timing still reads real wall time.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const images = visibleImages();
    const largeImages = images.filter(quickNoteImageNeedsThumbnail).length;
    expect(largeImages).toBe(VISIBLE_IMAGES / 2);

    async function openCloseReopen(): Promise<CountingCache["counts"]> {
      const { cache, counts } = countingCache();
      for (const unsubscribe of await openPanel(cache, images)) unsubscribe();
      vi.advanceTimersByTime(REOPEN_AFTER_MS);
      counts.originalReads = 0;
      counts.thumbnailEncodes = 0;
      const reopened = await openPanel(cache, images);
      const reopen = { ...counts };
      for (const unsubscribe of reopened) unsubscribe();
      return reopen;
    }

    const reopen = await openCloseReopen();
    const timing = await medianTime("MQ7 open, close, and reopen after 60 s", async () => {
      await openCloseReopen();
    }, { runs: 9, warmup: 2 });
    reportTiming(timing, { images: VISIBLE_IMAGES });
    reportCount("MQ7 work on reopen", reopen);

    expect(reopen).toEqual({ originalReads: VISIBLE_IMAGES, thumbnailEncodes: largeImages });
  });
});
