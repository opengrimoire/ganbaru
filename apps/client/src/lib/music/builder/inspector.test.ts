import { describe, expect, it } from "vitest";
import type { MusicInspectorDetail } from "$lib/music/library/contracts";
import { MusicBuilderInspectorController } from "./inspector.svelte";

function detail(id: string): MusicInspectorDetail {
  return {
    item: {
      id, identityKey: `local:${id}`, sourceKind: "local-file", mediaKind: "audio",
      youtubeVideoId: null, spotifyTrackId: null, spotifyImageId: null, originalTitle: id, originalArtist: "", originalAlbum: "",
      originalTrackNumber: null, originalArtworkIdentity: null, youtubeResolutionState: null,
      titleOverride: null, artistOverride: null, albumOverride: null, artworkOverride: null,
      durationMs: null, availability: "available", reviewState: "unreviewed",
      reviewChangedAtMs: null, reviewDeferredUntilMs: null, discoveredAtMs: 1, updatedAtMs: 1, version: 1,
    },
    locations: [], memberships: [], skipRanges: [], snoozes: [], signals: [], statistics: null,
    sourceCollectionIds: [],
  };
}

describe("music builder inspector controller", () => {
  it("rejects stale details after selection changes", async () => {
    let resolveOld!: (detail: MusicInspectorDetail) => void;
    const old = new Promise<MusicInspectorDetail>((resolve) => { resolveOld = resolve; });
    const controller = new MusicBuilderInspectorController({
      detail: (id) => id === "old" ? old : Promise.resolve(detail(id)),
    });
    const oldSelection = controller.select("old");
    expect(await controller.select("new")).toBe(true);
    resolveOld(detail("old"));
    expect(await oldSelection).toBe(false);
    expect(controller.detail?.item.id).toBe("new");
  });

  it("reuses a prefetched detail for the next selection", async () => {
    const requestedIds: string[] = [];
    const controller = new MusicBuilderInspectorController({
      detail: async (id) => {
        requestedIds.push(id);
        return detail(id);
      },
    });

    await controller.prefetch(["next"]);
    expect(await controller.select("next")).toBe(true);

    expect(controller.detail?.item.id).toBe("next");
    expect(controller.busy).toBe(false);
    expect(requestedIds).toEqual(["next"]);
  });

  it("switches synchronously to a prefetched detail", async () => {
    const controller = new MusicBuilderInspectorController({
      detail: async (id) => detail(id),
    });
    await controller.prefetch(["next"]);

    expect(controller.selectCached("next")).toBe(true);
    expect(controller.itemId).toBe("next");
    expect(controller.detail?.item.id).toBe("next");
    expect(controller.busy).toBe(false);
  });

  it("shares an in-flight detail request between prefetch and selection", async () => {
    let resolveDetail!: (value: MusicInspectorDetail) => void;
    const pendingDetail = new Promise<MusicInspectorDetail>((resolve) => { resolveDetail = resolve; });
    let requestCount = 0;
    const controller = new MusicBuilderInspectorController({
      detail: () => {
        requestCount += 1;
        return pendingDetail;
      },
    });

    const prefetch = controller.prefetch(["next"]);
    const selection = controller.select("next");
    resolveDetail(detail("next"));

    await prefetch;
    expect(await selection).toBe(true);
    expect(requestCount).toBe(1);
  });

  it("keeps saved skip parts in the shown detail and for a later selection", async () => {
    const controller = new MusicBuilderInspectorController({ detail: async (id) => detail(id) });
    const skipRanges = [{ startMs: 1_000, endMs: 2_000 }];
    await controller.select("song");
    controller.setSkipRanges("song", skipRanges);
    expect(controller.detail?.skipRanges).toEqual(skipRanges);
    await controller.select("next");
    expect(controller.detail?.skipRanges).toEqual([]);
    expect(controller.selectCached("song")).toBe(true);
    expect(controller.detail?.skipRanges).toEqual(skipRanges);
  });

  it("preserves section expansion while inspector presentation changes", () => {
    const controller = new MusicBuilderInspectorController();
    controller.toggleSection("provenance");
    expect(controller.expandedSections.has("provenance")).toBe(true);
    controller.toggleSection("provenance");
    expect(controller.expandedSections.has("provenance")).toBe(false);
  });

  it("reads the selected track again and forgets prefetched ones", async () => {
    const requestedIds: string[] = [];
    const controller = new MusicBuilderInspectorController({
      detail: async (id) => {
        requestedIds.push(id);
        return detail(id);
      },
    });
    await controller.prefetch(["next"]);
    await controller.select("open");
    const refresh = controller.refresh();
    expect(controller.detail?.item.id).toBe("open");
    expect(controller.busy).toBe(false);
    expect(await refresh).toBe(true);
    expect(controller.selectCached("next")).toBe(false);
    expect(requestedIds).toEqual(["next", "open", "open"]);
  });
});
