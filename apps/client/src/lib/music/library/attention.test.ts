import { describe, expect, it, vi } from "vitest";
import {
  groupMusicAttentionTracks,
  MusicAttentionController,
  musicAttentionPlaylistNames,
  type MusicAttentionApi,
} from "./attention.svelte";
import type { MusicAttentionTrack } from "./contracts";

function track(itemId: string, overrides: Partial<MusicAttentionTrack> = {}): MusicAttentionTrack {
  return {
    itemId,
    title: `Track ${itemId}`,
    artist: "",
    sourceKind: "local-file",
    availability: "missing",
    collectionId: "folder",
    collectionName: "Music",
    rootId: "root",
    relativePath: `${itemId}.flac`,
    playlistNames: [],
    foundSourceName: null,
    foundPath: null,
    ...overrides,
  };
}

function setup(tracks: MusicAttentionTrack[]) {
  const api = {
    tracks: vi.fn<MusicAttentionApi["tracks"]>(async (offset, limit) => tracks.slice(offset, offset + limit)),
    remove: vi.fn<MusicAttentionApi["remove"]>(async (request) => ({ changedCount: request.itemIds.length })),
    useFoundFiles: vi.fn<MusicAttentionApi["useFoundFiles"]>(async (request) => ({ changedCount: request.itemIds.length })),
  };
  return { api, controller: new MusicAttentionController(api, () => 5) };
}

describe("attention groups", () => {
  it("puts found files first and the rest under their source", () => {
    const groups = groupMusicAttentionTracks([
      track("a"),
      track("b", { foundPath: "new/b.flac" }),
      track("c", { sourceKind: "youtube-video", collectionId: null, collectionName: null, relativePath: null }),
      track("d"),
      track("e", { collectionId: null, collectionName: null }),
    ]);
    expect(groups.map((group) => [group.kind, group.name, group.tracks.map((entry) => entry.itemId)])).toEqual([
      ["found", null, ["b"]],
      ["local", "Music", ["a", "d"]],
      ["online", null, ["c"]],
      ["local", null, ["e"]],
    ]);
  });

  it("names each playlist once and only those of the given tracks", () => {
    const tracks = [
      track("a", { playlistNames: ["Focus", "Chill"] }),
      track("b", { playlistNames: ["Chill"] }),
      track("c", { playlistNames: ["Gym"] }),
    ];
    expect(musicAttentionPlaylistNames(tracks, ["a", "b"])).toEqual(["Focus", "Chill"]);
  });
});

describe("attention controller", () => {
  it("reads every page", async () => {
    const { api, controller } = setup(Array.from({ length: 1_000 }, (_, index) => track(String(index))));
    expect(await controller.refresh()).toBe(true);
    expect(controller.tracks).toHaveLength(1_000);
    expect(api.tracks.mock.calls).toEqual([[0, 500], [500, 500], [1_000, 500]]);
  });

  it("keeps a selection made before the first read and drops tracks that are gone", async () => {
    const { controller } = setup([track("a")]);
    controller.select(["a", "gone"]);
    await controller.refresh();
    expect([...controller.selectedIds]).toEqual(["a"]);
  });

  it("drops a read that ends after a reset", async () => {
    const { api, controller } = setup([]);
    let finish: (tracks: MusicAttentionTrack[]) => void = () => undefined;
    api.tracks.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    const read = controller.refresh();
    controller.reset();
    finish([track("a")]);
    expect(await read).toBe(false);
    expect(controller.tracks).toBeNull();
    expect(controller.load.phase).toBe("idle");
  });

  it("keeps the tracks on screen when a later read fails", async () => {
    const { api, controller } = setup([track("a")]);
    await controller.refresh();
    api.tracks.mockRejectedValueOnce(new Error("busy"));
    expect(await controller.refresh()).toBe(false);
    expect(controller.load.phase).toBe("failed");
    expect(controller.tracks).toHaveLength(1);
  });

  it("removes tracks only after the user confirms", async () => {
    const { api, controller } = setup([track("a"), track("b")]);
    await controller.refresh();
    controller.select(["a"]);
    expect(await controller.confirmRemoval()).toBe(false);
    controller.askRemoval(controller.selectedIds);
    expect(api.remove).not.toHaveBeenCalled();
    expect(await controller.confirmRemoval()).toBe(true);
    expect(api.remove).toHaveBeenCalledWith({ itemIds: ["a"], requestedAtMs: 5 });
    expect(controller.tracks?.map((entry) => entry.itemId)).toEqual(["b"]);
    expect(controller.selectedIds.size).toBe(0);
  });

  it("withdraws the question when the selection changes", async () => {
    const { controller } = setup([track("a"), track("b")]);
    await controller.refresh();
    controller.askRemoval(["a"]);
    controller.setSelected(["b"], true);
    expect(controller.action.phase).toBe("idle");
  });

  it("uses found files only for tracks that have one", async () => {
    const { api, controller } = setup([track("a"), track("b", { foundPath: "new/b.flac" })]);
    await controller.refresh();
    expect(await controller.useFoundFiles(["a"])).toBe(false);
    expect(await controller.useFoundFiles(["a", "b"])).toBe(true);
    expect(api.useFoundFiles).toHaveBeenCalledExactlyOnceWith({ itemIds: ["b"], requestedAtMs: 5 });
  });

  it("splits a large removal into requests that the library accepts", async () => {
    const { api, controller } = setup([]);
    controller.askRemoval(Array.from({ length: 5_001 }, (_, index) => String(index)));
    await controller.confirmRemoval();
    expect(api.remove.mock.calls.map(([request]) => request.itemIds.length)).toEqual([5_000, 1]);
  });

  it("keeps the selection when a change fails", async () => {
    const { api, controller } = setup([track("a")]);
    await controller.refresh();
    controller.select(["a"]);
    api.remove.mockRejectedValueOnce(new Error("busy"));
    controller.askRemoval(["a"]);
    expect(await controller.confirmRemoval()).toBe(false);
    expect(controller.action.phase).toBe("failed");
    expect(controller.selectedIds.has("a")).toBe(true);
    expect(controller.tracks).toHaveLength(1);
  });
});
