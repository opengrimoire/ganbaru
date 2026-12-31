// @vitest-environment jsdom

import { mount, tick, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import { createMusicReviewTreeViewState } from "$lib/music/builder/view-state";
import { reviewTreeOf, youtubePlaylistCollection } from "$lib/music/review/tree.fixtures";
import MusicReviewTree from "./MusicReviewTree.svelte";

type TreeProps = ComponentProps<typeof MusicReviewTree>;

function mountTree(target: HTMLElement, props: Omit<TreeProps, "tree"> & { tree?: TreeProps["tree"] }): ReturnType<typeof mount> {
  return mount(MusicReviewTree, { target, props: { ...props, tree: props.tree ?? reviewTreeOf(props.items) } });
}

function item(id: string, title: string, relativePath: string): MusicItemListEntry {
  return {
    id, identityKey: id, sourceKind: "local-file", mediaKind: "audio", title, artist: "", album: "",
    localRootId: "root-1", relativePath, sourceCollectionIds: ["source-1"], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, spotifyImageId: null, durationMs: null, availability: "available", reviewState: "unreviewed",
    discoveredAtMs: 1, updatedAtMs: 1, version: 1, playlistCount: 0, activeSnoozeCount: 0,
    lastPlayedAtMs: null, playCount: 0, membershipId: null, membershipOrderKey: null,
    membershipWeight: null, membershipEnabled: null, membershipVersion: null, fileReceived: false, skipRangeCount: 0,
  };
}

describe("MusicReviewTree", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      disconnect(): void {}
    });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    vi.unstubAllGlobals();
    target?.remove();
    component = null;
    target = null;
  });

  /** Fold or unfold the row whose button has this label. */
  function clickRow(label: string): void {
    const button = target?.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
    if (!button) throw new Error(`missing row ${label}`);
    button.click();
  }

  /** The labels of the group headers, which sit outside the list that scrolls. */
  function groupHeaders(): (string | null)[] {
    return [...target?.querySelectorAll("button[aria-expanded]") ?? []]
      .filter((button) => !button.closest("[data-music-scrollable] [data-music-scrollable]"))
      .map((button) => button.getAttribute("aria-label"));
  }

  /** Mount many local tracks beside one Spotify song. */
  function mountGroups(props: Partial<TreeProps> = {}): void {
    const items = [
      ...Array.from({ length: 500 }, (_, index) => item(`local-${index}`, `Local ${index}`, `Album/${index}.flac`)),
      { ...item("song", "Online song", ""), sourceKind: "spotify-track" as const, localRootId: null, relativePath: null },
    ];
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, { items, totalCount: items.length, activeItemId: null, onActivate: vi.fn(), ...props });
  }

  it("keeps every group in reach and opens one at a time", async () => {
    mountGroups();
    await tick();
    expect(groupHeaders()).toEqual(["Collapse Local (Laptop) (this device)", "Expand Online"]);
    expect(target?.textContent).toContain("Local 0");
    expect(target?.textContent).not.toContain("Online song");

    clickRow("Expand Online");
    await tick();
    expect(groupHeaders()).toEqual(["Expand Local (Laptop) (this device)", "Collapse Online"]);
    expect(target?.textContent).toContain("Online song");
    expect(target?.textContent).not.toContain("Local 0");

    clickRow("Collapse Online");
    await tick();
    expect(groupHeaders()).toEqual(["Expand Local (Laptop) (this device)", "Expand Online"]);
    expect(target?.querySelector("[data-review-item-id]")).toBeNull();
  });

  it("starts another group at its top and shows its rows after a long scroll", async () => {
    mountGroups();
    await tick();
    const list = target?.querySelector<HTMLElement>("[data-music-scrollable] [data-music-scrollable]");
    if (!list) throw new Error("missing list");
    list.scrollTop = 9_000;
    list.dispatchEvent(new Event("scroll"));
    await tick();
    expect(target?.textContent).not.toContain("Album");

    clickRow("Expand Online");
    await tick();
    expect(target?.textContent).toContain("Online song");
  });

  it("opens the group of the active track, but not again when the user comes back to the tree", async () => {
    mountGroups({ activeItemId: "song" });
    await tick();
    expect(groupHeaders()).toEqual(["Expand Local (Laptop) (this device)", "Collapse Online"]);
    if (component) await unmount(component);
    target?.remove();

    mountGroups({
      activeItemId: "song",
      viewState: { ...createMusicReviewTreeViewState(), openGroupId: "review-device:", revealedItemId: "song" },
    });
    await tick();
    expect(groupHeaders()[1]).toBe("Expand Online");
  });

  it("keeps the playlist where the user opened a track that another folded playlist also holds", async () => {
    const shared = {
      ...item("shared", "Shared", ""), sourceKind: "youtube-video" as const, localRootId: null, relativePath: null,
      sourceCollectionIds: ["a", "b"],
    };
    const onActivate = vi.fn();
    const onViewStateChange = vi.fn();
    const mountShared = (props: Partial<TreeProps>): void => {
      target = document.createElement("div");
      document.body.append(target);
      component = mountTree(target, {
        items: [shared], totalCount: 1, activeItemId: null, onActivate, onViewStateChange,
        tree: reviewTreeOf([shared], { collections: [youtubePlaylistCollection("a", "Alpha"), youtubePlaylistCollection("b", "Beta")] }),
        ...props,
      });
    };
    mountShared({});
    await tick();
    clickRow("Collapse Alpha");
    await tick();
    clickRow("Shared");
    await tick();
    expect(onActivate).toHaveBeenCalledWith("shared");
    const viewState = onViewStateChange.mock.lastCall?.[0];
    if (component) await unmount(component);
    target?.remove();

    mountShared({ activeItemId: "shared", viewState });
    await tick();
    expect(target?.querySelector('[aria-label="Expand Alpha"]')).not.toBeNull();
    expect(target?.querySelector('[aria-label="Collapse Beta"]')).not.toBeNull();
    expect(target?.querySelectorAll('[data-review-item-id="shared"]')).toHaveLength(1);
  });

  it("searches every group at once", async () => {
    mountGroups();
    await tick();
    const search = target?.querySelector<HTMLInputElement>('input[aria-label="Search tracks and metadata"]');
    if (!search) throw new Error("Missing search field");
    search.value = "l 499";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();
    expect(target?.textContent).toContain("Local 499");
    search.value = "online song";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();
    expect(target?.textContent).toContain("Online song");
  });

  it("selects a complete folder as the active review selection", async () => {
    const onViewStateChange = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [item("one", "One", "Album/one.flac"), item("two", "Two", "Album/two.flac")],
      totalCount: 2,
      activeItemId: "one",
      onActivate: vi.fn(),
      onViewStateChange,
    });
    await tick();

    const album = target.querySelector<HTMLInputElement>('input[aria-label="Select all 2 tracks in Album"]');
    expect(album).not.toBeNull();
    album?.click();
    await tick();
    expect(onViewStateChange).toHaveBeenLastCalledWith(expect.objectContaining({
      selectedItemIds: ["one", "two"],
    }));
    expect(target.textContent).not.toContain("Add 2 selected to playlists");
  });

  it("toggles ignored tracks beside refresh and marks ignored rows with an eye", async () => {
    const onShowIgnoredChange = vi.fn();
    const ignored = item("ignored", "Ignored", "Album/ignored.flac");
    ignored.reviewState = "ignored";
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [ignored],
      totalCount: 1,
      activeItemId: null,
      onActivate: vi.fn(),
      showIgnored: true,
      onShowIgnoredChange,
    });
    await tick();

    const ignoredToggle = target.querySelector<HTMLButtonElement>('button[aria-label="Ignored tracks (shown)"]');
    const refresh = target.querySelector<HTMLButtonElement>('button[aria-label="Refresh local folders"]');
    expect(ignoredToggle?.nextElementSibling).toBe(refresh);
    expect(ignoredToggle?.getAttribute("aria-pressed")).toBe("true");
    expect(ignoredToggle?.querySelector(".lucide-eye")).not.toBeNull();
    expect(target.querySelector('[data-review-state="ignored"] .lucide-eye-off')).not.toBeNull();
    ignoredToggle?.click();

    expect(onShowIgnoredChange).toHaveBeenCalledWith(false);
  });

  it("propagates folder selection downward without marking ancestors", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [item("one", "One", "Album/one.flac"), item("two", "Two", "Album/two.flac")],
      totalCount: 2,
      activeItemId: null,
      onActivate: vi.fn(),
    });
    await tick();

    const music = target.querySelector<HTMLInputElement>('input[aria-label="Select all 2 tracks in Music"]');
    const album = target.querySelector<HTMLInputElement>('input[aria-label="Select all 2 tracks in Album"]');
    const one = target.querySelector<HTMLInputElement>('input[aria-label="Select One"]');
    expect(music).not.toBeNull();
    expect(album).not.toBeNull();
    expect(one).not.toBeNull();

    one?.click();
    await tick();
    expect(one?.checked).toBe(true);
    expect(album?.checked).toBe(false);
    expect(album?.indeterminate).toBe(false);
    expect(music?.checked).toBe(false);
    expect(music?.indeterminate).toBe(false);

    album?.click();
    await tick();
    expect(album?.checked).toBe(true);
    expect(music?.checked).toBe(false);
    expect(music?.indeterminate).toBe(false);
  });

  it("opens every nested folder when Review first appears", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [
        item("theme", "Theme", "Games/Nier/Disc 1/theme.flac"),
        item("ending", "Ending", "Games/Nier/ending.flac"),
      ],
      totalCount: 2,
      activeItemId: null,
      onActivate: vi.fn(),
    });
    expect(target.textContent).toContain("Theme");
    expect(target.textContent).toContain("Ending");
    await tick();

    expect(
      [...target.querySelectorAll<HTMLButtonElement>("button[aria-expanded]")]
        .map((button) => button.getAttribute("aria-label")),
    ).toEqual([
      "Collapse Local (Laptop) (this device)",
      "Collapse Music",
      "Collapse Games",
      "Collapse Nier",
      "Collapse Disc 1",
    ]);
  });

  it("shows every search match with folder context and clears with Escape", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [
        item("morning", "Morning Theme", "Albums/Morning/theme.flac"),
        item("night", "Night Theme", "Albums/Night/theme.flac"),
        item("ending", "Ending", "Albums/Ending/ending.flac"),
      ],
      totalCount: 3,
      activeItemId: null,
      onActivate: vi.fn(),
    });
    await tick();

    const search = target.querySelector<HTMLInputElement>('input[aria-label="Search tracks and metadata"]');
    expect(search).not.toBeNull();
    if (!search) return;
    search.value = "theme";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();

    expect(target.textContent).toContain("Morning Theme");
    expect(target.textContent).toContain("Night Theme");
    expect(target.textContent).not.toContain("Ending");
    expect(target.querySelector('[aria-label="2 matches"]')).not.toBeNull();

    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await tick();
    expect(search.value).toBe("");
    expect(target.textContent).toContain("Ending");
  });

  it("counts and selects only a folder's search matches", async () => {
    const onViewStateChange = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [
        item("op1", "Opening 1", "Anime/op1.flac"),
        item("op2", "Opening 2", "Anime/op2.flac"),
        item("ed1", "Ending 1", "Anime/ed1.flac"),
        item("op3", "Opening 3", "Anime/Openings/op3.flac"),
      ],
      totalCount: 4,
      activeItemId: null,
      onActivate: vi.fn(),
      onViewStateChange,
    });
    await tick();

    const search = target.querySelector<HTMLInputElement>('input[aria-label="Search tracks and metadata"]');
    if (!search) throw new Error("Missing search field");
    search.value = "opening";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();

    expect(target.querySelector('[aria-label="Clear folder and track search"]')).toBeNull();
    expect(target.textContent).toContain("3 (4)");
    const anime = target.querySelector<HTMLInputElement>('input[aria-label="Select the 3 matching tracks in Anime"]');
    if (!anime) throw new Error("Missing folder checkbox");
    anime.click();
    await tick();
    expect(onViewStateChange).toHaveBeenLastCalledWith(expect.objectContaining({
      selectedItemIds: ["op1", "op2", "op3"],
      selectedFolderIds: ["review-folder:root-1/Anime/Openings"],
    }));
    expect(anime.checked).toBe(true);
    expect(target.querySelector<HTMLInputElement>('input[aria-label="Select all 1 tracks in Openings"]')?.checked).toBe(true);

    anime.click();
    await tick();
    expect(onViewStateChange).toHaveBeenLastCalledWith(expect.objectContaining({ selectedItemIds: [] , selectedFolderIds: [] }));
  });

  it("collapses folders inside search results until the query changes", async () => {
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [item("op1", "Opening 1", "Anime/op1.flac"), item("op2", "Opening 2", "Games/op2.flac")],
      totalCount: 2,
      activeItemId: null,
      onActivate: vi.fn(),
    });
    await tick();

    const search = target.querySelector<HTMLInputElement>('input[aria-label="Search tracks and metadata"]');
    if (!search) throw new Error("Missing search field");
    search.value = "opening";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();

    target.querySelector<HTMLButtonElement>('button[aria-label="Collapse Anime"]')?.click();
    await tick();
    expect(target.textContent).not.toContain("Opening 1");
    expect(target.textContent).toContain("Opening 2");
    expect(target.querySelector('button[aria-label="Expand Anime"]')?.getAttribute("aria-expanded")).toBe("false");

    search.value = "OPENING";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();
    expect(target.textContent).not.toContain("Opening 1");

    search.value = "open";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();
    expect(target.textContent).toContain("Opening 1");
  });

  it("renders only the rows near the viewport of a large library", async () => {
    const items = Array.from({ length: 500 }, (_, index) => {
      const number = String(index).padStart(3, "0");
      return item(`track-${number}`, `Track ${number}`, `Album/track-${number}.flac`);
    });
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, { items, totalCount: items.length, activeItemId: null, onActivate: vi.fn() });
    await tick();

    const renderedTracks = target.querySelectorAll("[data-review-item-id]");
    expect(renderedTracks.length).toBeGreaterThan(0);
    expect(renderedTracks.length).toBeLessThan(40);
    expect(target.textContent).toContain("Track 000");
    expect(target.textContent).not.toContain("Track 499");
    const spacers = target.querySelectorAll<HTMLElement>('[data-music-scrollable] > [aria-hidden="true"]');
    const bottomSpacer = spacers[spacers.length - 1];
    expect(Number.parseFloat(bottomSpacer?.style.height ?? "0")).toBeGreaterThan(0);
  });

  it("shows device and online headings without a checkbox or a selected look", async () => {
    const items = [item("one", "One", "Album/one.flac"), item("two", "Two", "Album/two.flac")];
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items,
      tree: reviewTreeOf(items, { emptyServices: true }),
      totalCount: 2,
      activeItemId: null,
      onActivate: vi.fn(),
    });
    await tick();

    const folderCheckboxes = () => [...target?.querySelectorAll<HTMLInputElement>('input[aria-label^="Select all"]') ?? []]
      .map((input) => [input.getAttribute("aria-label"), input.disabled]);
    expect(folderCheckboxes()).toEqual([
      ["Select all 2 tracks in Music", false],
      ["Select all 2 tracks in Album", false],
    ]);

    clickRow("Expand Online");
    await tick();
    expect(folderCheckboxes()).toEqual([
      ["Select all 0 tracks in YouTube", true],
      ["Select all 0 tracks in Spotify", true],
    ]);
    expect(target.querySelector('button[aria-label="Collapse YouTube"]')).toBeNull();

    const search = target.querySelector<HTMLInputElement>('input[aria-label="Search tracks and metadata"]');
    if (!search) throw new Error("Missing search field");
    search.value = "one";
    search.dispatchEvent(new InputEvent("input", { bubbles: true }));
    await tick();
    target.querySelector<HTMLInputElement>('input[aria-label="Select One"]')?.click();
    await tick();
    const row = (name: string) => target?.querySelector(`button[aria-label="Collapse ${name}"]`)?.parentElement;
    expect(row("Album")?.className).toContain("bg-primary/10");
    expect(row("Local (Laptop) (this device)")?.className).not.toContain("bg-primary/10");
  });

  it("adds online music from the Online heading alone, without folding it", async () => {
    const onAddOnline = vi.fn();
    const items = [{ ...item("song", "Song", ""), sourceKind: "spotify-track" as const, localRootId: null, relativePath: null }];
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items,
      tree: reviewTreeOf(items, { emptyServices: true }),
      totalCount: 1,
      activeItemId: null,
      onActivate: vi.fn(),
      onAddOnline,
    });
    await tick();

    const buttons = target.querySelectorAll<HTMLButtonElement>('button[aria-label="Add song or playlist link"]');
    expect(buttons).toHaveLength(1);
    expect(buttons[0]?.parentElement?.textContent).toContain("Online");
    buttons[0]?.click();
    await tick();
    expect(onAddOnline).toHaveBeenCalledOnce();
    expect(target.textContent).toContain("Song");
  });

  it("offers no way to add online music where it cannot be added", async () => {
    const items = [{ ...item("song", "Song", ""), sourceKind: "spotify-track" as const, localRootId: null, relativePath: null }];
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, { items, totalCount: 1, activeItemId: null, onActivate: vi.fn() });
    await tick();

    expect(target.textContent).toContain("Spotify");
    expect(target.querySelector('button[aria-label="Add song or playlist link"]')).toBeNull();
  });

  it("requests a local-folder refresh from the search toolbar", async () => {
    const onRefresh = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [item("one", "One", "Album/one.flac")],
      totalCount: 1,
      activeItemId: null,
      onActivate: vi.fn(),
      onRefresh,
    });
    await tick();

    target.querySelector<HTMLButtonElement>('button[aria-label="Refresh local folders"]')?.click();
    expect(onRefresh).toHaveBeenCalledOnce();
  });

  it("opens attention work from one quiet entry and marks affected tracks", async () => {
    const onOpenIssues = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mountTree(target, {
      items: [item("one", "One", "Album/one.flac"), item("two", "Two", "Album/two.flac")],
      totalCount: 2,
      activeItemId: "one",
      onActivate: vi.fn(),
      issueCount: 1,
      issueItemIds: new Set(["two"]),
      onOpenIssues,
    });
    await tick();

    expect(target.querySelector('[aria-label="Two needs attention"]')).not.toBeNull();
    target.querySelector<HTMLButtonElement>('button[aria-label="1 item needs attention"]')?.click();
    expect(onOpenIssues).toHaveBeenCalledOnce();
  });
});
