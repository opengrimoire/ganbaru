// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicItemListEntry } from "$lib/music/library/contracts";
import { MUSIC_SKIP_TO_END_MS } from "$lib/music/builder/skip-parts";

const api = vi.hoisted(() => ({ getMusicInspectorDetail: vi.fn(), saveMusicAdvancedMembership: vi.fn() }));

vi.mock("$lib/api/music-library", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/music-library")>(),
  ...api,
}));

const item: MusicItemListEntry = {
  id: "song", identityKey: "youtube:song", sourceKind: "youtube-video", mediaKind: "video",
  title: "Song", artist: "Artist", album: "", localRootId: null, relativePath: null,
  sourceCollectionIds: [], originalArtworkIdentity: null, artworkOverride: null, youtubeResolutionState: null, spotifyImageId: null, durationMs: 200_000,
  availability: "available", reviewState: "reviewed", discoveredAtMs: 1, updatedAtMs: 1, version: 1,
  playlistCount: 2, activeSnoozeCount: 0, lastPlayedAtMs: null, playCount: 0,
  membershipId: "m1", membershipOrderKey: "a0", membershipWeight: "normal",
  membershipEnabled: true, membershipVersion: 1, fileReceived: false, membershipSkipCount: 0,
};

const membership = (id: string, playlistId: string) => ({
  id, playlistId, itemId: "song", weight: "normal", enabled: true, startMs: null, endMs: null, volumeMilli: null, rateMilli: null, version: 1,
});

describe("MusicSkipPartsDialog", () => {
  let component: ReturnType<typeof mount> | null = null;
  const onClose = vi.fn();
  const onSaved = vi.fn(async () => undefined);

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class { observe(): void {} disconnect(): void {} });
    api.saveMusicAdvancedMembership.mockResolvedValue({});
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  async function open(positionMs: number | null = null): Promise<void> {
    const { default: MusicSkipPartsDialog } = await import("./MusicSkipPartsDialog.svelte");
    component = mount(MusicSkipPartsDialog, { target: document.body, props: { item, playlistId: "p1", positionMs, onSaved, onClose } });
    await tick();
  }

  const inputs = () => [...document.querySelectorAll<HTMLInputElement>("[data-skip-part] input")];
  const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((entry) => entry.textContent?.trim() === text);
  function type(input: HTMLInputElement, value: string): void {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  it("saves a skipped ending in every playlist that skipped the same parts", async () => {
    api.getMusicInspectorDetail.mockResolvedValue({ memberships: [membership("m1", "p1"), membership("m2", "p2")], membershipSkipRanges: [] });
    await open();
    await vi.waitFor(() => expect(inputs()).toHaveLength(2));
    type(inputs()[0], "310");
    inputs()[0].dispatchEvent(new FocusEvent("blur"));
    await tick();
    expect(inputs()[0].value).toBe("3:10");
    button("Save")?.click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(api.saveMusicAdvancedMembership.mock.calls.map(([write]) => [write.membership.playlistId, write.skipRanges])).toEqual([
      ["p1", [{ startMs: 190_000, endMs: MUSIC_SKIP_TO_END_MS }]],
      ["p2", [{ startMs: 190_000, endMs: MUSIC_SKIP_TO_END_MS }]],
    ]);
    expect(onSaved).toHaveBeenCalledOnce();
  });

  it("leaves other playlists alone when their skipped parts differ", async () => {
    api.getMusicInspectorDetail.mockResolvedValue({
      memberships: [membership("m1", "p1"), membership("m2", "p2")],
      membershipSkipRanges: [{ membershipId: "m2", ordinal: 0, startMs: 0, endMs: 5_000 }],
    });
    await open();
    await vi.waitFor(() => expect(inputs()).toHaveLength(2));
    type(inputs()[1], "0:20");
    button("Save")?.click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(api.saveMusicAdvancedMembership).toHaveBeenCalledOnce();
    expect(api.saveMusicAdvancedMembership.mock.calls[0][0].membership.playlistId).toBe("p1");
  });

  it("keeps the editor open with the reason when a time cannot be used", async () => {
    api.getMusicInspectorDetail.mockResolvedValue({ memberships: [membership("m1", "p1")], membershipSkipRanges: [] });
    await open();
    await vi.waitFor(() => expect(inputs()).toHaveLength(2));
    type(inputs()[0], "later");
    button("Save")?.click();
    await tick();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("1:30");
    expect(inputs()[0].getAttribute("aria-invalid")).toBe("true");
    expect(api.saveMusicAdvancedMembership).not.toHaveBeenCalled();
  });

  it("offers the current time only while the track is in the player", async () => {
    api.getMusicInspectorDetail.mockResolvedValue({ memberships: [membership("m1", "p1")], membershipSkipRanges: [] });
    await open(65_900);
    await vi.waitFor(() => expect(inputs()).toHaveLength(2));
    document.querySelectorAll<HTMLButtonElement>('[aria-label="Use the current time"]')[1].click();
    await tick();
    expect(inputs()[1].value).toBe("1:05");
  });

  it("shows a failed load with a retry", async () => {
    api.getMusicInspectorDetail.mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValue({ memberships: [membership("m1", "p1")], membershipSkipRanges: [] });
    await open();
    await vi.waitFor(() => expect(document.querySelector('[role="alert"]')).not.toBeNull());
    document.querySelector<HTMLButtonElement>('[role="alert"] button')?.click();
    await vi.waitFor(() => expect(inputs()).toHaveLength(2));
  });
});
