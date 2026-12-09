import { describe, expect, it } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import {
  buildMusicReviewTree,
  collapseMusicReviewTreeRows,
  firstMusicReviewTreeItemId,
  flattenMusicReviewTree,
  musicReviewTreeAncestorFolderIds,
  musicReviewTreeItemIds,
  musicReviewTreeFolderIds,
  musicReviewTreeRevealScrollTop,
  musicUnreviewedItemCount,
  nextPendingMusicReviewSelectionItemId,
  nextPendingMusicReviewTreeItemId,
  musicReviewTreeQueryKey,
  musicReviewTreeTextMatches,
  parseMusicReviewTreeQuery,
  searchMusicReviewTree,
  summarizeMusicReviewSelection,
  toggleMusicReviewTreeSelection,
} from "./tree";

function item(id: string, relativePath: string | null, sourceKind: "local-file" | "youtube-video" = "local-file"): MusicItemListEntry {
  return {
    id, identityKey: id, sourceKind, mediaKind: "audio", title: id, artist: "", album: "",
    localRootId: sourceKind === "local-file" ? "root-1" : null, relativePath, sourceCollectionIds: [], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, durationMs: null, availability: "available", reviewState: "unreviewed",
    discoveredAtMs: 1, updatedAtMs: 1, version: 1, playlistCount: 0, activeSnoozeCount: 0,
    lastPlayedAtMs: null, playCount: 0, membershipId: null, membershipOrderKey: null,
    membershipWeight: null, membershipEnabled: null, membershipVersion: null,
  };
}

describe("music review tree", () => {
  it("counts canonical unreviewed items without relying on source summaries", () => {
    const pending = item("pending", "pending.flac");
    const reviewed = { ...item("reviewed", "reviewed.flac"), reviewState: "reviewed" as const };

    expect(musicUnreviewedItemCount([pending, pending, reviewed])).toBe(1);
  });

  it("preserves nested folders and keeps online items visible", () => {
    const tree = buildMusicReviewTree([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("ending", "Games/Nier/ending.flac"),
      item("root", "loose.mp3"),
      item("video", null, "youtube-video"),
    ]);

    expect(tree.map((node) => node.name)).toEqual(["Music", "Online"]);
    expect(tree[0]?.itemIds).toEqual(["root", "ending", "theme"]);
    expect(tree[0]?.children[0]?.children[0]?.children[0]?.path).toBe("Games/Nier/Disc 1");
    expect(tree[1]?.itemIds).toEqual(["video"]);
  });

  it("chooses the first pending item in visible tree order instead of input order", () => {
    const deepItem = item("dogfight", "Soundtracks/Anime/Album/dogfight.flac");
    const rootItem = item("brown-noise", "brown_noise.flac");
    const reviewedRootItem = item("alpha-reviewed", "alpha_reviewed.flac");
    reviewedRootItem.reviewState = "reviewed";
    const items = [deepItem, rootItem, reviewedRootItem];

    expect(musicReviewTreeItemIds(buildMusicReviewTree(items))).toEqual([
      "alpha-reviewed",
      "brown-noise",
      "dogfight",
    ]);
    expect(firstMusicReviewTreeItemId(buildMusicReviewTree(items))).toBe("brown-noise");
  });

  it("finds the next pending item while wrapping around reviewed and session-skipped tracks", () => {
    const first = item("first", "first.flac");
    const second = item("second", "second.flac");
    const third = item("third", "third.flac");
    second.reviewState = "reviewed";

    expect(nextPendingMusicReviewTreeItemId(buildMusicReviewTree([first, second, third]), "first", new Set(["third"]))).toBe("first");
    expect(nextPendingMusicReviewTreeItemId(buildMusicReviewTree([first, second, third]), "first", new Set(["first", "third"]))).toBeNull();
    expect(nextPendingMusicReviewTreeItemId(buildMusicReviewTree([first, second, third]), "third", new Set())).toBe("first");
  });

  it("continues after a grouped selection without returning to one of its tracks", () => {
    const items = [
      item("one", "Album/one.flac"),
      item("two", "Album/two.flac"),
      item("three", "Other/three.flac"),
    ];
    expect(nextPendingMusicReviewSelectionItemId(buildMusicReviewTree(items), new Set(["one", "two"]))).toBe("three");
    expect(nextPendingMusicReviewSelectionItemId(buildMusicReviewTree(items), new Set(["one", "two", "three"]))).toBeNull();
  });

  it("keeps visible active rows still and centers rows outside the tree viewport", () => {
    expect(musicReviewTreeRevealScrollTop(400, 300, 40, 32)).toBeNull();
    expect(musicReviewTreeRevealScrollTop(400, 300, 350, 32)).toBe(616);
    expect(musicReviewTreeRevealScrollTop(400, 300, -40, 32)).toBe(226);
    expect(musicReviewTreeRevealScrollTop(20, 300, -100, 32)).toBe(0);
  });

  it("summarizes selected folders once without repeating descendants", () => {
    const reviewed = item("one", "Album/Disc 1/one.flac");
    reviewed.reviewState = "reviewed";
    const items = [reviewed, item("two", "Album/Disc 1/two.flac"), item("three", "Other/three.flac")];
    const tree = buildMusicReviewTree(items);
    const album = tree[0]?.children.find((node) => node.name === "Album");
    const disc = album?.children.find((node) => node.name === "Disc 1");
    expect(album).toBeDefined();
    expect(disc).toBeDefined();

    expect(summarizeMusicReviewSelection(
      items,
      new Set(["one", "two", "three"]),
      new Set([album!.id, disc!.id]),
    )).toEqual({
      itemCount: 3,
      contextLabels: ["Album", "three"],
      hiddenContextCount: 0,
    });
  });

  it("flattens only expanded branches and toggles complete descendants", () => {
    const tree = buildMusicReviewTree([item("one", "Album/one.flac"), item("two", "Album/two.flac")]);
    const root = tree[0]!;
    const album = root.children[0]!;
    const rows = flattenMusicReviewTree(tree, new Set([root.id, album.id]));
    expect(rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id)).toEqual(["Music", "Album", "one", "two"]);
    expect([...toggleMusicReviewTreeSelection(new Set(["other"]), album.itemIds)]).toEqual(["other", "one", "two"]);
    expect([...toggleMusicReviewTreeSelection(new Set(["one", "two", "other"]), album.itemIds)]).toEqual(["other"]);
  });

  it("collects every nested folder for the initial expanded state", () => {
    const tree = buildMusicReviewTree([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("video", null, "youtube-video"),
    ]);

    expect([...musicReviewTreeFolderIds(tree)]).toEqual([
      "review-root:local",
      "review-folder:Games",
      "review-folder:Games/Nier",
      "review-folder:Games/Nier/Disc 1",
      "review-root:online",
    ]);
    expect(
      flattenMusicReviewTree(tree, musicReviewTreeFolderIds(tree))
        .map((row) => row.kind === "folder" ? row.node.name : row.item.id),
    ).toEqual(["Music", "Games", "Nier", "Disc 1", "theme", "Online", "video"]);
  });

  it("returns every ancestor needed to reveal an active track", () => {
    const tree = buildMusicReviewTree([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("root", "loose.mp3"),
    ]);

    expect(musicReviewTreeAncestorFolderIds(tree, "theme")).toEqual([
      "review-root:local",
      "review-folder:Games",
      "review-folder:Games/Nier",
      "review-folder:Games/Nier/Disc 1",
    ]);
    expect(musicReviewTreeAncestorFolderIds(tree, "root")).toEqual(["review-root:local"]);
  });

  it("returns every match with ancestor folders while expanding matching folders", () => {
    const tree = buildMusicReviewTree([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("ending", "Games/Nier/ending.flac"),
      item("other", "Games/Other/other.flac"),
    ]);

    const trackResult = searchMusicReviewTree(tree, "theme");
    expect(trackResult.matchCount).toBe(1);
    expect(trackResult.rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id))
      .toEqual(["Music", "Games", "Nier", "Disc 1", "theme"]);

    const folderResult = searchMusicReviewTree(tree, "nier");
    expect(folderResult.matchCount).toBe(3);
    expect(folderResult.rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id))
      .toEqual(["Music", "Games", "Nier", "ending", "Disc 1", "theme"]);
    expect(folderResult.matchingItemIds.get("review-folder:Games")).toEqual(["ending", "theme"]);
    const missing = searchMusicReviewTree(tree, "missing");
    expect(missing.rows).toEqual([]);
    expect(missing.matchCount).toBe(0);
    expect(missing.matchingItemIds.size).toBe(0);
  });

  it("collects only matching tracks for folders shown as search context", () => {
    const tree = buildMusicReviewTree([
      item("opening-1", "Anime/Opening 1.flac"),
      item("ending-1", "Anime/Ending 1.flac"),
      item("opening-2", "Anime/Season 2/Opening 2.flac"),
      item("insert", "Anime/Season 2/Insert.flac"),
    ]);

    const result = searchMusicReviewTree(tree, "opening");

    expect(result.matchingItemIds.get("review-root:local")).toEqual(["opening-1", "opening-2"]);
    expect(result.matchingItemIds.get("review-folder:Anime")).toEqual(["opening-1", "opening-2"]);
    expect(result.matchingItemIds.get("review-folder:Anime/Season 2")).toEqual(["opening-2"]);
    expect(tree[0]?.itemIds).toHaveLength(4);
  });

  it("hides only the rows nested under collapsed folders in search results", () => {
    const tree = buildMusicReviewTree([
      item("opening-1", "Anime/Opening 1.flac"),
      item("opening-2", "Anime/Season 2/Opening 2.flac"),
      item("opening-3", "Games/Opening 3.flac"),
    ]);
    const { rows } = searchMusicReviewTree(tree, "opening");
    const names = (visible: ReturnType<typeof collapseMusicReviewTreeRows>): string[] =>
      visible.map((row) => row.kind === "folder" ? row.node.name : row.item.id);

    expect(names(collapseMusicReviewTreeRows(rows, new Set(["review-folder:Anime"]))))
      .toEqual(["Music", "Anime", "Games", "opening-3"]);
    expect(names(collapseMusicReviewTreeRows(rows, new Set(["review-folder:Anime/Season 2"]))))
      .toEqual(["Music", "Anime", "opening-1", "Season 2", "Games", "opening-3"]);
    expect(collapseMusicReviewTreeRows(rows, new Set())).toEqual(rows);
  });

  it("anchors a search with an edge space to word boundaries", () => {
    const matches = (search: string, text: string): boolean => {
      const query = parseMusicReviewTreeQuery(search);
      if (!query) throw new Error("Expected a search");
      return musicReviewTreeTextMatches(text, query);
    };
    expect(matches("op", "operation: cupid")).toBe(true);
    expect(matches(" op", "operation: cupid")).toBe(true);
    expect(matches(" op", "hope")).toBe(false);
    expect(matches(" op", "black clover s1 op1")).toBe(true);
    expect(matches(" op", "anime/berserk_op1.flac")).toBe(true);
    expect(matches("op ", "op1")).toBe(false);
    expect(matches("op ", "hip-hop")).toBe(true);
    expect(matches(" op ", "the op theme")).toBe(true);
    expect(matches(" op ", "the op1 theme")).toBe(false);
    expect(matches(" é", "café élan")).toBe(true);
    expect(parseMusicReviewTreeQuery("   ")).toBeNull();
    expect(musicReviewTreeQueryKey(parseMusicReviewTreeQuery(" OP"))).toBe(" op");
    expect(musicReviewTreeQueryKey(parseMusicReviewTreeQuery("OP"))).toBe("op");
  });

  it("finds only word-start matches for a search with a leading space", () => {
    const tree = buildMusicReviewTree([
      item("Black Clover S1 OP1", "Anime/Black Clover S1 OP1.flac"),
      item("Hope", "Anime/Hope.flac"),
      item("Operation", "Anime/Operation.flac"),
    ]);
    expect(searchMusicReviewTree(tree, "op").matchCount).toBe(3);
    expect(searchMusicReviewTree(tree, " op").matchingItemIds.get("review-folder:Anime"))
      .toEqual(["Black Clover S1 OP1", "Operation"]);
  });
});
