// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicPlaylist, MusicPlaylistFileSyncSize, MusicPlaylistSummary } from "$lib/music/library/contracts";
import type { MusicLibraryController } from "$lib/music/library/controller.svelte";

const api = vi.hoisted(() => ({
  getMusicPlaylist: vi.fn(), getMusicPlaylistFileSyncSize: vi.fn(), setMusicPlaylistFileSync: vi.fn(), updateMusicPlaylist: vi.fn(),
}));

vi.mock("$lib/api/music-library", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/music-library")>(),
  ...api,
}));
vi.mock("$lib/stores/music-player.svelte", () => ({ getMusicPlayer: () => ({}) }));

const playlist = (patch: Partial<MusicPlaylist> = {}): MusicPlaylist => ({
  id: "p1", name: "Focus", icon: "lucide:list-music", shuffleEnabled: false, mixEnabled: false, repeatMode: "all",
  syncFiles: false, orderKey: "a0", createdAtMs: 1, updatedAtMs: 1, version: 3, ...patch,
});
const summary = (localCount: number, onlineCount: number): MusicPlaylistSummary => ({
  id: "p1", name: "Focus", icon: "lucide:list-music", shuffleEnabled: false, mixEnabled: false, repeatMode: "all",
  syncFiles: false, orderKey: "a0", totalCount: localCount + onlineCount, eligibleCount: 0, unavailableCount: 0,
  snoozedCount: 0, localCount, onlineCount, version: 3,
});
const size = (patch: Partial<MusicPlaylistFileSyncSize> = {}): MusicPlaylistFileSyncSize => ({
  trackCount: 2, totalBytes: 380 * 1024 ** 2, sharedBytes: 0, unknownSizeCount: 0, excludedCount: 0, ...patch,
});

describe("MusicPlaylistDialog", () => {
  let component: ReturnType<typeof mount> | null = null;
  const onSaved = vi.fn();
  const onClose = vi.fn();

  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class { observe(): void {} disconnect(): void {} });
    api.setMusicPlaylistFileSync.mockResolvedValue({ id: "p1", version: 4 });
    api.updateMusicPlaylist.mockResolvedValue({ id: "p1", version: 5 });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  async function open(detail: MusicPlaylist, playlists: MusicPlaylistSummary[]): Promise<void> {
    api.getMusicPlaylist.mockResolvedValue(detail);
    const { MusicPlaylistController } = await import("$lib/music/playlists/controller.svelte");
    const { default: MusicPlaylistDialog } = await import("./MusicPlaylistDialog.svelte");
    const library = {
      playlistSummaries: playlists,
      runOptimistic: async (mutation: { apply: () => void; persist: () => Promise<unknown> }) => {
        mutation.apply();
        return mutation.persist();
      },
    } as unknown as MusicLibraryController;
    const controller = new MusicPlaylistController(library, () => 10);
    await controller.load("p1");
    component = mount(MusicPlaylistDialog, { target: document.body, props: { controller, mode: "edit", playlists, onClose, onSaved } });
    await tick();
  }

  const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((entry) => entry.textContent?.trim() === text);
  const fileSwitch = () => document.querySelector<HTMLButtonElement>("[role=switch]");

  it("turns on file sync only after showing the current size", async () => {
    api.getMusicPlaylistFileSyncSize.mockResolvedValue(size({ sharedBytes: 100 * 1024 ** 2, excludedCount: 1 }));
    await open(playlist(), [summary(3, 0)]);
    fileSwitch()?.click();
    await tick();
    button("Save playlist")?.click();
    await vi.waitFor(() => expect(document.body.textContent).toContain("2 tracks take up 380 MB on each device, and more as you add tracks."));
    expect(document.body.textContent).toContain("100 MB of it already syncs with other playlists.");
    expect(document.body.textContent).toContain("1 file does not sync");
    expect(api.setMusicPlaylistFileSync).not.toHaveBeenCalled();

    button("Sync files")?.click();
    await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith("p1"));
    expect(api.setMusicPlaylistFileSync).toHaveBeenCalledWith({ playlistId: "p1", syncFiles: true, expectedVersion: 3, updatedAtMs: 10 });
    expect(api.updateMusicPlaylist).toHaveBeenCalledWith(expect.objectContaining({ expectedVersion: 4 }));
  });

  it("offers a retry in place of the size and does not confirm without it", async () => {
    api.getMusicPlaylistFileSyncSize.mockRejectedValueOnce(new Error("busy")).mockResolvedValueOnce(size());
    await open(playlist(), [summary(3, 0)]);
    fileSwitch()?.click();
    await tick();
    button("Save playlist")?.click();
    await vi.waitFor(() => expect(document.querySelector("[role=alert]")).not.toBeNull());
    expect(button("Sync files")?.disabled).toBe(true);
    document.querySelector<HTMLButtonElement>("[role=alert] button")?.click();
    await vi.waitFor(() => expect(button("Sync files")?.disabled).toBe(false));
  });

  it("turns off file sync without a confirmation and names the consequence", async () => {
    await open(playlist({ syncFiles: true }), [summary(3, 0)]);
    fileSwitch()?.click();
    await tick();
    expect(document.body.textContent).toContain("Your other devices will remove their copies");
    button("Save playlist")?.click();
    await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(api.setMusicPlaylistFileSync).toHaveBeenCalledWith(expect.objectContaining({ syncFiles: false }));
    expect(api.getMusicPlaylistFileSyncSize).not.toHaveBeenCalled();
  });

  it("leaves the choice out of a playlist with only online tracks", async () => {
    await open(playlist(), [summary(0, 4)]);
    expect(fileSwitch()).toBeNull();
  });

  it("opens its menus above the dialog and stays open after a choice", async () => {
    await open(playlist(), [summary(3, 0)]);
    const trigger = document.querySelector<HTMLButtonElement>("#music-playlist-repeat")!;
    trigger.click();
    await tick();
    const menu = document.querySelector<HTMLElement>("[role=listbox]")!;
    expect(menu.closest("[aria-modal=true]")).not.toBeNull();
    const choice = [...menu.querySelectorAll<HTMLButtonElement>("[role=option]")].at(-1)!;
    choice.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    choice.click();
    await tick();
    expect(onClose).not.toHaveBeenCalled();
    button("Save playlist")?.click();
    await vi.waitFor(() => expect(api.updateMusicPlaylist).toHaveBeenCalledWith(expect.objectContaining({ repeatMode: "one" })));
  });
});
