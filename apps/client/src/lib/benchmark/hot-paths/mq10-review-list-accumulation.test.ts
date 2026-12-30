/**
 * MQ10 (M3, `interaction.md`): the Music Review list accumulates linearly.
 *
 * Drives the real `MusicLibraryController` through `refresh()` on the Review destination, which loads every page of
 * the Review list through `completeReviewWindow` before it is shown. The controller's own API seam answers item
 * windows from a deterministic in-memory library of `totalCount` items, paged by the request's offset and limit
 * (200, the Review default); no IPC is involved.
 *
 * Counted unit: `idReads`, the reads of `item.id` over every item the API returned. Each appended page rebuilds the
 * known ID set from every item already loaded and copies them into a new array, so the reads stand for the entries
 * visited per page. At the pin the reads are quadratic: 254,800 for 10,000 items and 2,800 for 1,000 items, a ratio
 * of 91 for ten times the items. The first page arrives through `refresh` without a filter; each of the next pages
 * reads every loaded item once to build the set and each of its 200 new items once to filter them, so 10,000 items
 * cost 200 * (1 + ... + 49) + 49 * 200 = 254,800. "Done when" (loading 10,000 items is linear) expects the ratio to fall to 10, that
 * is, a constant number of reads per item; flip the ratio assertion to `toBe(10)` and the exact counts to two reads
 * per item or fewer.
 */
import { describe, expect, it } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { countReads, createWorkCounter, type WorkCounter } from "$lib/benchmark/bench-kit/work";
import type { MusicItemListEntry, MusicItemWindow, MusicItemWindowRequest } from "$lib/music/library/contracts";
import { createMusicLibraryController, type MusicLibraryControllerApi } from "$lib/music/library/controller.svelte";

const LARGE_LIBRARY = 10_000;
const SMALL_LIBRARY = 1_000;
/** The Review destination's default page size in the controller. */
const REVIEW_PAGE = 200;

function reviewItem(index: number): MusicItemListEntry {
  const id = `music-item-${String(index).padStart(6, "0")}`;
  return {
    id,
    identityKey: `local:${id}`,
    sourceKind: "local-file",
    mediaKind: "audio",
    title: `Track ${index}`,
    artist: `Artist ${index % 40}`,
    album: `Album ${index % 120}`,
    localRootId: "root-1",
    relativePath: `music/${id}.flac`,
    sourceCollectionIds: ["source-1"],
    originalArtworkIdentity: null,
    artworkOverride: null,
    youtubeResolutionState: null, spotifyImageId: null,
    durationMs: 180_000 + (index % 60) * 1_000,
    availability: "available",
    reviewState: "unreviewed",
    discoveredAtMs: 1_700_000_000_000 + index,
    updatedAtMs: 1_700_000_000_000 + index,
    version: 1,
    playlistCount: 0,
    activeSnoozeCount: 0,
    lastPlayedAtMs: null,
    playCount: 0,
    membershipId: null,
    membershipOrderKey: null,
    membershipWeight: null,
    membershipEnabled: null,
    membershipVersion: null,
    fileReceived: false, membershipSkipCount: 0,
  };
}

/** An API whose Review window pages over `totalCount` items, with every returned item counting its reads. */
function reviewApi(totalCount: number, counter: WorkCounter): MusicLibraryControllerApi {
  const items = Array.from({ length: totalCount }, (_, index) => reviewItem(index));
  return {
    itemWindow: async (request: MusicItemWindowRequest): Promise<MusicItemWindow> => ({
      items: items
        .slice(request.offset, request.offset + request.limit)
        .map((item) => countReads(item, "item", counter)),
      groups: [],
      totalCount,
      offset: request.offset,
      limit: request.limit,
    }),
    playlistSummaries: async () => [],
    sourceSummaries: async () => [],
    issues: async () => [],
  };
}

interface ReviewLoadWork {
  pages: number;
  idReads: number;
}

async function loadReview(totalCount: number): Promise<ReviewLoadWork> {
  const counter = createWorkCounter();
  let pages = 0;
  const api = reviewApi(totalCount, counter);
  const counted: MusicLibraryControllerApi = {
    ...api,
    itemWindow: (request) => {
      pages += 1;
      return api.itemWindow(request);
    },
  };
  const controller = createMusicLibraryController(counted, () => 1_700_000_000_000);
  controller.setVault("vault-bench");
  expect(controller.currentState.limit).toBe(REVIEW_PAGE);
  expect(await controller.refresh()).toBe(true);
  expect(controller.currentWindow.items).toHaveLength(totalCount);
  return { pages, idReads: counter.get("item") };
}

describe("MQ10: Music Review list accumulation", () => {
  it("visits every loaded item again for each page appended", async () => {
    const large = await loadReview(LARGE_LIBRARY);
    const small = await loadReview(SMALL_LIBRARY);
    const ratio = large.idReads / small.idReads;

    for (const [label, size] of [["10000", LARGE_LIBRARY], ["1000", SMALL_LIBRARY]] as const) {
      const timing = await medianTime(`MQ10 Review load, ${label} items`, () => loadReview(size), { runs: 5, warmup: 1 });
      reportTiming(timing, { items: size });
    }
    reportCount("MQ10 Review load", {
      largePages: large.pages,
      largeIdReads: large.idReads,
      smallPages: small.pages,
      smallIdReads: small.idReads,
      ratio: ratio.toFixed(2),
    });

    // Page k rebuilds the ID set over the k * 200 items already loaded, then reads each new item once.
    expect(large).toEqual({ pages: 50, idReads: 254_800 });
    expect(small).toEqual({ pages: 5, idReads: 2_800 });
    expect(ratio).toBe(91);
  });
});
