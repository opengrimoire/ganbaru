import { describe, expect, it } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import {
  collapseMusicReviewTreeRows,
  firstMusicReviewTreeItemId,
  flattenMusicReviewTree,
  musicReviewTreeAncestorFolderIds,
  musicReviewTreeItemIds,
  musicReviewTreeFolderIds,
  musicReviewTreeFullySelectedFolderIds,
  musicReviewTreeRevealScrollTop,
  musicUnreviewedItemCount,
  nextPendingMusicReviewSelectionItemId,
  nextPendingMusicReviewTreeItemId,
  musicReviewTreeQuery,
  searchMusicReviewTree,
  summarizeMusicReviewTreeSelection,
  toggleMusicReviewTreeSelection,
  type MusicReviewTreeNode,
  type MusicReviewTreeRow,
} from "./tree";
import { localRootCollection, reviewTreeOf, youtubePlaylistCollection } from "./tree.fixtures";

function item(id: string, relativePath: string | null, sourceKind: MusicItemListEntry["sourceKind"] = "local-file"): MusicItemListEntry {
  return {
    id, identityKey: id, sourceKind, mediaKind: "audio", title: id, artist: "", album: "",
    localRootId: sourceKind === "local-file" ? "root-1" : null, relativePath, sourceCollectionIds: [], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, spotifyImageId: null, durationMs: null, availability: "available", reviewState: "unreviewed",
    discoveredAtMs: 1, updatedAtMs: 1, version: 1, playlistCount: 0, activeSnoozeCount: 0,
    lastPlayedAtMs: null, playCount: 0, membershipId: null, membershipOrderKey: null,
    membershipWeight: null, membershipEnabled: null, membershipVersion: null, fileReceived: false, skipRangeCount: 0,
  };
}

const THIS_DEVICE = "Local (this device)";

function names(rows: readonly MusicReviewTreeRow[]): string[] {
  return rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id);
}

function openRows(tree: readonly MusicReviewTreeNode[]): string[] {
  return names(flattenMusicReviewTree(tree, musicReviewTreeFolderIds(tree)));
}

describe("music review tree", () => {
  it("counts canonical unreviewed items without relying on source summaries", () => {
    const pending = item("pending", "pending.flac");
    const reviewed = { ...item("reviewed", "reviewed.flac"), reviewState: "reviewed" as const };

    expect(musicUnreviewedItemCount([pending, pending, reviewed])).toBe(1);
  });

  it("preserves nested folders and keeps online items visible", () => {
    const tree = reviewTreeOf([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("ending", "Games/Nier/ending.flac"),
      item("root", "loose.mp3"),
      item("video", null, "youtube-video"),
    ]);

    expect(tree.map((node) => [node.kind, node.name])).toEqual([["heading", THIS_DEVICE], ["heading", "Online"]]);
    expect(tree[0]?.itemIds).toEqual(["root", "ending", "theme"]);
    expect(openRows(tree)).toEqual([THIS_DEVICE, "Music", "root", "Games", "Nier", "ending", "Disc 1", "theme", "Online", "YouTube", "video"]);
    expect(tree[1]?.itemIds).toEqual(["video"]);
  });

  it("keeps folders of the same name in different local roots apart", () => {
    const tree = reviewTreeOf(
      [item("one", "Album/one.flac"), { ...item("two", "Album/two.flac"), localRootId: "root-2" }],
      { collections: [localRootCollection("root-1", "Music"), localRootCollection("root-2", "Music")] },
    );

    expect(tree[0]?.children.map((node) => [node.name, node.itemIds])).toEqual([["Music", ["one"]], ["Music", ["two"]]]);
    expect(musicReviewTreeFolderIds(tree).size).toBe(5);
  });

  it("lists this device first and a folder of several devices only once", () => {
    const tree = reviewTreeOf([
      item("here", "here.flac"),
      { ...item("both", "both.flac"), localRootId: "root-2" },
      { ...item("phones", "phones.flac"), localRootId: "root-3" },
      { ...item("nowhere", "nowhere.flac"), localRootId: "root-4" },
      { ...item("lost", "Old/lost.flac"), localRootId: "root-5" },
    ], {
      collections: [
        localRootCollection("root-1", "Here"),
        localRootCollection("root-2", "Both"),
        localRootCollection("root-3", "Phones"),
        localRootCollection("root-4", "Nowhere"),
      ],
      localGroups: {
        thisDevice: { name: THIS_DEVICE, pathName: "Local (this device)", rootIds: new Set(["root-1", "root-2"]) },
        otherDevices: [
          { deviceId: "tablet", name: "Local (Tablet)", rootIds: new Set(["root-3"]) },
          { deviceId: "phone", name: "Local (Phone)", rootIds: new Set(["root-2", "root-3"]) },
        ],
      },
    });

    expect(openRows(tree)).toEqual([
      THIS_DEVICE, "Both", "both", "Here", "here", "Nowhere", "nowhere",
      "Local (Phone)", "Phones", "phones",
      "Unlinked files", "Old", "lost",
    ]);
  });

  it("shows YouTube before Spotify and empty services only where music can be added", () => {
    const song = item("song", null, "spotify-track");

    expect(openRows(reviewTreeOf([song]))).toEqual(["Online", "Spotify", "song"]);
    expect(openRows(reviewTreeOf([song], { emptyServices: true }))).toEqual(["Online", "YouTube", "Spotify", "song"]);
    expect(reviewTreeOf([])).toEqual([]);
  });

  describe("with added playlists", () => {
    const video = (id: string, ...sourceCollectionIds: string[]): MusicItemListEntry =>
      ({ ...item(id, null, "youtube-video"), sourceCollectionIds });
    const collections = [
      youtubePlaylistCollection("a", "Alpha"),
      youtubePlaylistCollection("b", "Beta"),
      youtubePlaylistCollection("empty", "Empty"),
    ];
    const items = [video("a1", "a"), video("b1", "b"), video("b2", "b"), video("shared", "a", "b"), video("single")];
    const tree = reviewTreeOf(items, { collections });

    it("shows a track in every playlist that holds it and counts it once", () => {
      expect(openRows(tree)).toEqual(["Online", "YouTube", "single", "Alpha", "a1", "shared", "Beta", "b1", "b2", "shared"]);
      expect(tree[0]?.itemIds).toEqual(["single", "a1", "shared", "b1", "b2"]);
      const folders = flattenMusicReviewTree(tree, musicReviewTreeFolderIds(tree))
        .flatMap((row) => row.kind === "item" && row.item.id === "shared" ? [row.folderId] : []);
      expect(new Set(folders).size).toBe(2);
    });

    it("goes on inside the playlist where the user opened a shared track", () => {
      const beta = "review-playlist:b";
      expect(musicReviewTreeItemIds(tree)).toEqual(["single", "a1", "shared", "b1", "b2"]);
      expect(musicReviewTreeItemIds(tree, beta)).toEqual(["single", "a1", "b1", "b2", "shared"]);
      expect(nextPendingMusicReviewTreeItemId(tree, "b2", new Set(), beta)).toBe("shared");
      expect(musicReviewTreeAncestorFolderIds(tree, "shared").at(-1)).toBe("review-playlist:a");
      expect(musicReviewTreeAncestorFolderIds(tree, "shared", beta).at(-1)).toBe(beta);
      expect(musicReviewTreeAncestorFolderIds(tree, "a1", beta).at(-1)).toBe("review-playlist:a");
    });

    it("finds a playlist by its name and counts a shared match once", () => {
      expect(names(searchMusicReviewTree(tree, "beta").rows)).toEqual(["Online", "YouTube", "Beta", "b1", "b2", "shared"]);
      const shared = searchMusicReviewTree(tree, "shared");
      expect(names(shared.rows)).toEqual(["Online", "YouTube", "Alpha", "shared", "Beta", "shared"]);
      expect(shared.matchCount).toBe(1);
    });

    it("names a selected shared track once", () => {
      const summary = summarizeMusicReviewTreeSelection(tree, items, new Set(["shared"]), new Set());
      expect(summary).toMatchObject({ itemCount: 1, contextLabels: ["shared"] });
    });
  });

  it("does not match headings in a search", () => {
    const tree = reviewTreeOf([item("one", "one.flac"), item("video", null, "youtube-video")]);

    expect(searchMusicReviewTree(tree, "laptop").rows).toEqual([]);
    expect(searchMusicReviewTree(tree, "online").rows).toEqual([]);
    expect(names(searchMusicReviewTree(tree, "youtube").rows)).toEqual(["Online", "YouTube", "video"]);
  });

  it("unmarks a selected folder that is empty or gained a track that is not selected", () => {
    const youtube = new Set(["review-service:youtube"]);
    const first = item("first", null, "youtube-video");
    const marked = (items: MusicItemListEntry[]): Set<string> =>
      musicReviewTreeFullySelectedFolderIds(reviewTreeOf(items, { emptyServices: true }), youtube, new Set(["first"]));

    expect(marked([first])).toEqual(youtube);
    expect(marked([first, item("second", null, "youtube-video")])).toEqual(new Set());
    expect(marked([])).toEqual(new Set());
  });

  it("chooses the first pending item in visible tree order instead of input order", () => {
    const deepItem = item("dogfight", "Soundtracks/Anime/Album/dogfight.flac");
    const rootItem = item("brown-noise", "brown_noise.flac");
    const reviewedRootItem = item("alpha-reviewed", "alpha_reviewed.flac");
    reviewedRootItem.reviewState = "reviewed";
    const items = [deepItem, rootItem, reviewedRootItem];

    expect(musicReviewTreeItemIds(reviewTreeOf(items))).toEqual([
      "alpha-reviewed",
      "brown-noise",
      "dogfight",
    ]);
    expect(firstMusicReviewTreeItemId(reviewTreeOf(items))).toBe("brown-noise");
  });

  it("finds the next pending item while wrapping around reviewed and session-skipped tracks", () => {
    const first = item("first", "first.flac");
    const second = item("second", "second.flac");
    const third = item("third", "third.flac");
    second.reviewState = "reviewed";

    expect(nextPendingMusicReviewTreeItemId(reviewTreeOf([first, second, third]), "first", new Set(["third"]))).toBe("first");
    expect(nextPendingMusicReviewTreeItemId(reviewTreeOf([first, second, third]), "first", new Set(["first", "third"]))).toBeNull();
    expect(nextPendingMusicReviewTreeItemId(reviewTreeOf([first, second, third]), "third", new Set())).toBe("first");
  });

  it("continues after a grouped selection without returning to one of its tracks", () => {
    const items = [
      item("one", "Album/one.flac"),
      item("two", "Album/two.flac"),
      item("three", "Other/three.flac"),
    ];
    expect(nextPendingMusicReviewSelectionItemId(reviewTreeOf(items), new Set(["one", "two"]))).toBe("three");
    expect(nextPendingMusicReviewSelectionItemId(reviewTreeOf(items), new Set(["one", "two", "three"]))).toBeNull();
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
    const tree = reviewTreeOf(items);
    const album = tree[0]?.children[0]?.children.find((node) => node.name === "Album");
    const disc = album?.children.find((node) => node.name === "Disc 1");
    expect(album).toBeDefined();
    expect(disc).toBeDefined();

    expect(summarizeMusicReviewTreeSelection(
      tree,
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
    const tree = reviewTreeOf([item("one", "Album/one.flac"), item("two", "Album/two.flac")]);
    const [device] = tree;
    const root = device!.children[0]!;
    const album = root.children[0]!;
    const rows = flattenMusicReviewTree(tree, new Set([device!.id, root.id, album.id]));
    expect(rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id)).toEqual([THIS_DEVICE, "Music", "Album", "one", "two"]);
    expect([...toggleMusicReviewTreeSelection(new Set(["other"]), album.itemIds)]).toEqual(["other", "one", "two"]);
    expect([...toggleMusicReviewTreeSelection(new Set(["one", "two", "other"]), album.itemIds)]).toEqual(["other"]);
  });

  it("collects every nested folder for the initial expanded state", () => {
    const tree = reviewTreeOf([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("video", null, "youtube-video"),
    ]);

    expect([...musicReviewTreeFolderIds(tree)]).toEqual([
      "review-device:",
      "review-folder:root-1",
      "review-folder:root-1/Games",
      "review-folder:root-1/Games/Nier",
      "review-folder:root-1/Games/Nier/Disc 1",
      "review-online",
      "review-service:youtube",
    ]);
    expect(
      flattenMusicReviewTree(tree, musicReviewTreeFolderIds(tree))
        .map((row) => row.kind === "folder" ? row.node.name : row.item.id),
    ).toEqual([THIS_DEVICE, "Music", "Games", "Nier", "Disc 1", "theme", "Online", "YouTube", "video"]);
  });

  it("returns every ancestor needed to reveal an active track", () => {
    const tree = reviewTreeOf([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("root", "loose.mp3"),
    ]);

    expect(musicReviewTreeAncestorFolderIds(tree, "theme")).toEqual([
      "review-device:",
      "review-folder:root-1",
      "review-folder:root-1/Games",
      "review-folder:root-1/Games/Nier",
      "review-folder:root-1/Games/Nier/Disc 1",
    ]);
    expect(musicReviewTreeAncestorFolderIds(tree, "root")).toEqual(["review-device:", "review-folder:root-1"]);
  });

  it("returns every match with ancestor folders while expanding matching folders", () => {
    const tree = reviewTreeOf([
      item("theme", "Games/Nier/Disc 1/theme.flac"),
      item("ending", "Games/Nier/ending.flac"),
      item("other", "Games/Other/other.flac"),
    ]);

    const trackResult = searchMusicReviewTree(tree, "theme");
    expect(trackResult.matchCount).toBe(1);
    expect(trackResult.rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id))
      .toEqual([THIS_DEVICE, "Music", "Games", "Nier", "Disc 1", "theme"]);

    const folderResult = searchMusicReviewTree(tree, "nier");
    expect(folderResult.matchCount).toBe(3);
    expect(folderResult.rows.map((row) => row.kind === "folder" ? row.node.name : row.item.id))
      .toEqual([THIS_DEVICE, "Music", "Games", "Nier", "ending", "Disc 1", "theme"]);
    expect(folderResult.matchingItemIds.get("review-folder:root-1/Games")).toEqual(["ending", "theme"]);
    const missing = searchMusicReviewTree(tree, "missing");
    expect(missing.rows).toEqual([]);
    expect(missing.matchCount).toBe(0);
    expect(missing.matchingItemIds.size).toBe(0);
  });

  it("collects only matching tracks for folders shown as search context", () => {
    const tree = reviewTreeOf([
      item("opening-1", "Anime/Opening 1.flac"),
      item("ending-1", "Anime/Ending 1.flac"),
      item("opening-2", "Anime/Season 2/Opening 2.flac"),
      item("insert", "Anime/Season 2/Insert.flac"),
    ]);

    const result = searchMusicReviewTree(tree, "opening");

    expect(result.matchingItemIds.get("review-folder:root-1")).toEqual(["opening-1", "opening-2"]);
    expect(result.matchingItemIds.get("review-folder:root-1/Anime")).toEqual(["opening-1", "opening-2"]);
    expect(result.matchingItemIds.get("review-folder:root-1/Anime/Season 2")).toEqual(["opening-2"]);
    expect(tree[0]?.itemIds).toHaveLength(4);
  });

  it("hides only the rows nested under collapsed folders in search results", () => {
    const tree = reviewTreeOf([
      item("opening-1", "Anime/Opening 1.flac"),
      item("opening-2", "Anime/Season 2/Opening 2.flac"),
      item("opening-3", "Games/Opening 3.flac"),
    ]);
    const { rows } = searchMusicReviewTree(tree, "opening");
    const names = (visible: ReturnType<typeof collapseMusicReviewTreeRows>): string[] =>
      visible.map((row) => row.kind === "folder" ? row.node.name : row.item.id);

    expect(names(collapseMusicReviewTreeRows(rows, new Set(["review-folder:root-1/Anime"]))))
      .toEqual([THIS_DEVICE, "Music", "Anime", "Games", "opening-3"]);
    expect(names(collapseMusicReviewTreeRows(rows, new Set(["review-folder:root-1/Anime/Season 2"]))))
      .toEqual([THIS_DEVICE, "Music", "Anime", "opening-1", "Season 2", "Games", "opening-3"]);
    expect(collapseMusicReviewTreeRows(rows, new Set())).toEqual(rows);
  });

  it("keeps spaces in the search so they must match literally", () => {
    const tree = reviewTreeOf([
      item("Black Clover S1 OP1", "Anime/Black Clover S1 OP1.flac"),
      item("OP2", "Anime/OP2.flac"),
      item("Hope", "Anime/Hope.flac"),
    ]);
    expect(searchMusicReviewTree(tree, "op").matchCount).toBe(3);
    expect(searchMusicReviewTree(tree, " op").matchingItemIds.get("review-folder:root-1/Anime")).toEqual(["Black Clover S1 OP1"]);
    expect(searchMusicReviewTree(tree, "op ").matchCount).toBe(0);
    expect(musicReviewTreeQuery(" OP")).toBe(" op");
    expect(musicReviewTreeQuery("   ")).toBe("");
  });
});
