import { describe, expect, it } from "vitest";
import type {
  MusicItemListEntry,
  MusicSourceCollection,
  MusicSourceSummary,
} from "$lib/music/library/contracts";
import {
  buildMusicSourceBrowser,
  allMusicSourceBrowserItems,
  findMusicSourceBrowserNode,
  LOCAL_MUSIC_SOURCE_ID,
  localMusicSourceGroupId,
  musicSourceBrowserPath,
  type MusicSourceBrowserNode,
  type MusicSourceLocalGroups,
  type MusicSourceOtherDevice,
  UNLINKED_LOCAL_FILES_ID,
  musicSourceBrowserItems,
  SAVED_SPOTIFY_SONGS_ID,
  SAVED_YOUTUBE_VIDEOS_ID,
  SPOTIFY_MUSIC_SOURCE_ID,
  YOUTUBE_MUSIC_SOURCE_ID,
} from "./browser";

function item(
  id: string,
  sourceKind: MusicItemListEntry["sourceKind"],
  patch: Partial<MusicItemListEntry> = {},
): MusicItemListEntry {
  return {
    id,
    identityKey: id,
    sourceKind,
    mediaKind: "audio",
    title: id,
    artist: "",
    album: "",
    localRootId: null,
    relativePath: null,
    originalArtworkIdentity: null,
    artworkOverride: null,
    youtubeResolutionState: null, spotifyImageId: null,
    durationMs: null,
    availability: "available",
    reviewState: "unreviewed",
    discoveredAtMs: 1,
    updatedAtMs: 1,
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
    ...patch,
    sourceCollectionIds: patch.sourceCollectionIds ?? [],
  };
}

function collection(
  id: string,
  kind: MusicSourceCollection["kind"],
  name: string,
): MusicSourceCollection {
  return {
    id,
    kind,
    identityKey: id,
    name,
    localRootId: kind === "local-root" ? `${id}-root` : null,
    youtubePlaylistId: kind === "youtube-playlist" ? `${id}-list` : null,
    spotifyPlaylistId: kind === "spotify-playlist" ? `${id}-list` : null,
    spotifyImageId: null,
    firstItemPictureId: null,
    refreshState: "idle",
    lastSuccessfulRefreshAtMs: null,
    previousSuccessfulRefreshAtMs: null,
    lastRefreshErrorCode: null,
    snapshotGeneration: 1,
    createdAtMs: 1,
    updatedAtMs: 1,
    version: 1,
    discoveryEnabled: true,
    removedAtMs: null,
  };
}

function summary(source: MusicSourceCollection): MusicSourceSummary {
  return {
    id: source.id,
    kind: source.kind,
    name: source.name,
    refreshState: "idle",
    lastSuccessfulRefreshAtMs: null,
    localRootId: source.localRootId,
    youtubePlaylistId: source.youtubePlaylistId,
    spotifyPlaylistId: source.spotifyPlaylistId,
    itemCount: 0,
    missingCount: 0,
    newCount: 0,
    unreviewedCount: 0,
    unavailableCount: 0,
    ambiguousCount: 0,
    openIssueCount: 0,
    health: "healthy",
    discoveryEnabled: true,
    version: 1,
  };
}

const NAMES = {
  youtube: "YouTube",
  savedVideos: "Saved videos",
  spotify: "Spotify",
  savedSongs: "Saved songs",
  unlinkedFiles: "Unlinked files",
};

function groups(thisDeviceRootIds: string[] = [], otherDevices: MusicSourceOtherDevice[] = []): MusicSourceLocalGroups {
  return {
    thisDevice: { name: "Local music on laptop (this device)", pathName: "Local music on laptop", rootIds: new Set(thisDeviceRootIds) },
    otherDevices,
  };
}

function nodeIds(node: MusicSourceBrowserNode): string[] {
  return [node.id, ...node.children.flatMap(nodeIds)];
}

describe("music source browser", () => {
  it("keeps stable roots and places content in folder-shaped children", () => {
    const local = collection("local", "local-root", "Main folder");
    const playlist = collection("playlist", "youtube-playlist", "Focus videos");
    const songs = collection("songs", "spotify-playlist", "Focus songs");
    const tree = buildMusicSourceBrowser([
      item("local-track", "local-file", {
        localRootId: "local-root",
        relativePath: "Games/Nier/theme.flac",
        sourceCollectionIds: ["local"],
      }),
      item("playlist-video", "youtube-video", { sourceCollectionIds: ["playlist"] }),
      item("single-video", "youtube-video"),
      item("playlist-song", "spotify-track", { sourceCollectionIds: ["songs"] }),
      item("single-song", "spotify-track"),
    ], [local, playlist, songs], [summary(local), summary(playlist), summary(songs)], NAMES, groups());

    expect(tree.map((node) => node.id)).toEqual([LOCAL_MUSIC_SOURCE_ID, YOUTUBE_MUSIC_SOURCE_ID, SPOTIFY_MUSIC_SOURCE_ID]);
    expect(findMusicSourceBrowserNode(tree, "source-collection:songs")?.itemIds).toEqual(["playlist-song"]);
    expect(findMusicSourceBrowserNode(tree, SAVED_SPOTIFY_SONGS_ID)?.itemIds).toEqual(["single-song"]);
    expect(findMusicSourceBrowserNode(tree, SPOTIFY_MUSIC_SOURCE_ID)?.itemIds.toSorted()).toEqual(["playlist-song", "single-song"]);
    expect(findMusicSourceBrowserNode(tree, "source-collection:local")?.children[0]?.name).toBe("Games");
    expect(findMusicSourceBrowserNode(tree, "source-collection:playlist")?.itemIds).toEqual(["playlist-video"]);
    expect(findMusicSourceBrowserNode(tree, SAVED_YOUTUBE_VIDEOS_ID)?.itemIds).toEqual(["single-video"]);
    expect(findMusicSourceBrowserNode(tree, YOUTUBE_MUSIC_SOURCE_ID)?.itemIds.toSorted()).toEqual([
      "playlist-video",
      "single-video",
    ]);
  });

  it("shows a playlist by its own cover first and by its first song otherwise", () => {
    const covered = { ...collection("covered", "spotify-playlist", "Covered"), spotifyImageId: "own", firstItemPictureId: "first" };
    const plain = { ...collection("plain", "youtube-playlist", "Plain"), firstItemPictureId: "video" };
    const tree = buildMusicSourceBrowser([item("single-song", "spotify-track")], [covered, plain], [summary(covered), summary(plain)], NAMES, groups());
    const pictures = (id: string): string[] | undefined => findMusicSourceBrowserNode(tree, id)?.pictureIds;

    expect(pictures("source-collection:covered")).toEqual(["own", "first"]);
    expect(pictures("source-collection:plain")).toEqual(["video"]);
    expect(pictures(SAVED_SPOTIFY_SONGS_ID)).toEqual([]);
    expect(pictures(SPOTIFY_MUSIC_SOURCE_ID)).toEqual([]);
  });

  it("returns a complete breadcrumb path for nested local folders", () => {
    const local = collection("local", "local-root", "Main folder");
    const tree = buildMusicSourceBrowser([
      item("track", "local-file", {
        localRootId: "local-root",
        relativePath: "Games/Nier/theme.flac",
      }),
    ], [local], [summary(local)], NAMES, groups());
    const nier = findMusicSourceBrowserNode(tree, "source-folder:local-root:Games/Nier");

    expect(nier).not.toBeNull();
    expect(musicSourceBrowserPath(tree, nier!.id).map((node) => node.name)).toEqual([
      "Local music on laptop (this device)",
      "Main folder",
      "Games",
      "Nier",
    ]);
    expect(musicSourceBrowserItems(findMusicSourceBrowserNode(tree, LOCAL_MUSIC_SOURCE_ID)!).map((entry) => entry.id)).toEqual(["track"]);
    expect(allMusicSourceBrowserItems(tree).map((entry) => entry.id)).toEqual(["track"]);
  });

  it("lists a root under every device that links it, with distinct node ids", () => {
    const shared = collection("shared", "local-root", "Soundtracks");
    const phoneOnly = collection("phone", "local-root", "Podcasts");
    const tree = buildMusicSourceBrowser([
      item("shared-track", "local-file", { localRootId: "shared-root", relativePath: "Games/theme.flac" }),
      item("phone-track", "local-file", { localRootId: "phone-root", relativePath: "episode.mp3" }),
    ], [shared, phoneOnly], [summary(shared), summary(phoneOnly)], NAMES, groups(["shared-root"], [
      { deviceId: "phone", name: "Local music on phone", rootIds: new Set(["shared-root", "phone-root"]) },
    ]));
    const phoneGroup = findMusicSourceBrowserNode(tree, localMusicSourceGroupId("phone"))!;

    expect(tree.map((node) => node.name)).toEqual([
      "Local music on laptop (this device)",
      "Local music on phone",
      "YouTube",
      "Spotify",
    ]);
    expect(findMusicSourceBrowserNode(tree, LOCAL_MUSIC_SOURCE_ID)!.children.map((node) => node.name)).toEqual(["Soundtracks"]);
    expect(phoneGroup.children.map((node) => node.name)).toEqual(["Podcasts", "Soundtracks"]);
    expect(phoneGroup.children.every((node) => node.deviceId === "phone")).toBe(true);
    const ids = tree.flatMap(nodeIds);
    expect(new Set(ids).size).toBe(ids.length);
    expect(findMusicSourceBrowserNode(tree, "source-folder:shared-root:Games")).not.toBeNull();
    expect(findMusicSourceBrowserNode(tree, "source-folder:shared-root:Games@phone")).not.toBeNull();
    expect(allMusicSourceBrowserItems(tree).map((entry) => entry.id).toSorted()).toEqual(["phone-track", "shared-track"]);
  });

  it("keeps roots no device links under this device and files of no known root under no device", () => {
    const orphan = collection("orphan", "local-root", "Old folder");
    const tree = buildMusicSourceBrowser([
      item("orphan-track", "local-file", { localRootId: "orphan-root", relativePath: "a.flac" }),
      item("loose-track", "local-file", { localRootId: null, relativePath: "b.flac" }),
    ], [orphan], [summary(orphan)], NAMES, groups([], [
      { deviceId: "phone", name: "Local music on phone", rootIds: new Set(["gone-root"]) },
    ]));

    const phone = findMusicSourceBrowserNode(tree, localMusicSourceGroupId("phone"))!;

    expect(tree.map((node) => node.id)).toEqual([
      LOCAL_MUSIC_SOURCE_ID,
      localMusicSourceGroupId("phone"),
      UNLINKED_LOCAL_FILES_ID,
      YOUTUBE_MUSIC_SOURCE_ID,
      SPOTIFY_MUSIC_SOURCE_ID,
    ]);
    expect(tree[0]!.children.map((node) => node.name)).toEqual(["Old folder"]);
    expect(tree[0]!.pathName).toBe("Local music on laptop");
    expect(tree[0]!.children[0]!.pathName).toBe("Old folder");
    expect(phone.children).toEqual([]);
    expect(phone.deviceId).toBe("phone");
    expect(tree[2]!.directItems.map((entry) => entry.id)).toEqual(["loose-track"]);
    expect(tree[2]!.deviceId).toBeNull();
  });

  it("sums the open issues of a device group from its own roots", () => {
    const here = collection("here", "local-root", "Here");
    const there = collection("there", "local-root", "There");
    const tree = buildMusicSourceBrowser([], [here, there], [
      { ...summary(here), openIssueCount: 2 },
      { ...summary(there), openIssueCount: 5 },
    ], NAMES, groups(["here-root"], [
      { deviceId: "phone", name: "Local music on phone", rootIds: new Set(["there-root"]) },
    ]));

    expect(tree.map((node) => node.issueCount)).toEqual([2, 5, 0, 0]);
  });
});
