// @vitest-environment jsdom

import { mount, tick, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MusicAttentionController, type MusicAttentionApi } from "$lib/music/library/attention.svelte";
import type { MusicAttentionTrack } from "$lib/music/library/contracts";
import MusicAttentionDialog from "./MusicAttentionDialog.svelte";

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

describe("MusicAttentionDialog", () => {
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.stubGlobal("IntersectionObserver", class {
      observe(): void {}
      disconnect(): void {}
    });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    document.body.replaceChildren();
    vi.unstubAllGlobals();
  });

  async function open(tracks: MusicAttentionTrack[], overrides: Partial<ComponentProps<typeof MusicAttentionDialog>> = {}) {
    const api = {
      tracks: vi.fn<MusicAttentionApi["tracks"]>(async (offset, limit) => tracks.slice(offset, offset + limit)),
      remove: vi.fn<MusicAttentionApi["remove"]>(async (request) => ({ changedCount: request.itemIds.length })),
      useFoundFiles: vi.fn<MusicAttentionApi["useFoundFiles"]>(async (request) => ({ changedCount: request.itemIds.length })),
    };
    const props = {
      controller: new MusicAttentionController(api, () => 5),
      issues: [],
      sources: [],
      onRefresh: vi.fn(),
      onRefreshSource: vi.fn(),
      onRelink: vi.fn(),
      onFindFile: vi.fn(),
      onChanged: vi.fn(),
      onClose: vi.fn(),
      ...overrides,
    };
    component = mount(MusicAttentionDialog, { target: document.body, props });
    await settle();
    return { api, props };
  }

  async function settle(): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve));
    await tick();
  }

  function dialog(): HTMLElement {
    const element = document.body.querySelector<HTMLElement>("[role='dialog']");
    if (!element) throw new Error("The dialog is not open.");
    return element;
  }

  function button(name: string): HTMLButtonElement {
    const found = [...dialog().querySelectorAll("button")].find((entry) =>
      entry.textContent?.trim() === name || entry.getAttribute("aria-label") === name);
    if (!found) throw new Error(`No button named ${name}.`);
    return found;
  }

  async function press(name: string): Promise<void> {
    button(name).click();
    await settle();
  }

  it("removes every selected track after it names their playlists", async () => {
    const { api, props } = await open([
      track("a", { playlistNames: ["Focus"] }),
      track("b"),
    ]);
    dialog().querySelector<HTMLInputElement>("input[type='checkbox']")?.click();
    await settle();
    await press("Remove from library");
    expect(dialog().querySelector("[role='alert']")?.textContent)
      .toBe("Remove these 2 tracks from your library on every device, including from Focus?");
    expect(api.remove).not.toHaveBeenCalled();
    await press("Remove from library");
    expect(api.remove).toHaveBeenCalledWith({ itemIds: ["a", "b"], requestedAtMs: 5 });
    expect(props.onChanged).toHaveBeenCalledOnce();
    expect(props.onClose).toHaveBeenCalledOnce();
  });

  it("continues a moved track with the file found for it and stays open for the rest", async () => {
    const { api, props } = await open([
      track("a", { relativePath: "old/a.flac", foundPath: "new/a.flac" }),
      track("b"),
    ]);
    expect(dialog().textContent).toContain("Now in new/a.flac");
    await press("Use new location");
    expect(api.useFoundFiles).toHaveBeenCalledWith({ itemIds: ["a"], requestedAtMs: 5 });
    expect(props.onChanged).toHaveBeenCalledOnce();
    expect(props.onClose).not.toHaveBeenCalled();
    expect(dialog().textContent).not.toContain("Track a");
  });

  it("finds one file by hand and relinks a whole folder", async () => {
    const { props } = await open([track("a")], { canRelink: (id) => id === "folder" });
    await press("Find file");
    await press("Relink folder");
    expect(props.onFindFile).toHaveBeenCalledWith("a");
    expect(props.onRelink).toHaveBeenCalledWith("folder");
  });

  it("offers a retry in place when the tracks cannot be read", async () => {
    const controller = new MusicAttentionController({
      tracks: vi.fn<MusicAttentionApi["tracks"]>().mockRejectedValueOnce(new Error("busy")).mockResolvedValue([track("a")]),
      remove: vi.fn(),
      useFoundFiles: vi.fn(),
    });
    await open([], { controller });
    expect(dialog().querySelector("[role='alert']")).not.toBeNull();
    expect(dialog().querySelector("[role='status']")).toBeNull();
    dialog().querySelector<HTMLButtonElement>("[role='alert'] button")?.click();
    await settle();
    expect(dialog().textContent).toContain("Track a");
  });

  it("Escape withdraws the question before it closes the dialog", async () => {
    const { props } = await open([track("a")]);
    await press("Remove Track a from library");
    const escape = () => dialog().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    escape();
    await settle();
    expect(props.onClose).not.toHaveBeenCalled();
    escape();
    expect(props.onClose).toHaveBeenCalledOnce();
  });
});
