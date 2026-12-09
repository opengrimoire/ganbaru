// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import MusicBuilderHeader from "./MusicBuilderHeader.svelte";

describe("MusicBuilderHeader", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = null;
    target = null;
  });

  async function render(props: Partial<{ showShortcuts: boolean; includeSoundscapes: boolean; locked: boolean; presentation: "desktop" | "mobile" }> = {}) {
    const onNavigate = vi.fn();
    const onOpenPlayer = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicBuilderHeader, {
      target,
      props: { destination: { kind: "playlist", playlistId: "p1" }, reviewCount: 1234, onNavigate, onOpenPlayer, ...props },
    });
    await tick();
    const tabs = [...target.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    return { onNavigate, onOpenPlayer, tabs };
  }

  it("returns to the player from a button named for it", async () => {
    const { onOpenPlayer } = await render();
    const button = target?.querySelector<HTMLButtonElement>("[data-music-focus-key='builder:back-to-player']");
    expect(button?.getAttribute("aria-label")).toBe("Return to player");
    button?.click();
    expect(onOpenPlayer).toHaveBeenCalledOnce();
  });

  it("puts the way back first on mobile and last on desktop", async () => {
    await render({ presentation: "mobile" });
    let buttons = [...target!.querySelectorAll<HTMLButtonElement>("header button")];
    expect(buttons[0]?.dataset.musicFocusKey).toBe("builder:back-to-player");
    await unmount(component!);
    target?.remove();
    await render({ presentation: "desktop" });
    buttons = [...target!.querySelectorAll<HTMLButtonElement>("header button")];
    expect(buttons.at(-1)?.dataset.musicFocusKey).toBe("builder:back-to-player");
    expect(target!.querySelectorAll("[data-music-focus-key='builder:back-to-player']")).toHaveLength(1);
  });

  it("shows one tab per view with the review count, selecting Playlists inside a playlist", async () => {
    const { tabs } = await render();
    expect(tabs.map((tab) => tab.textContent?.replace(/\s+/g, " ").trim())).toEqual(["Review 1,234", "Playlists", "Sources", "Soundscapes"]);
    expect(tabs.map((tab) => tab.getAttribute("aria-selected"))).toEqual(["false", "true", "false", "false"]);
    expect(tabs.map((tab) => tab.tabIndex)).toEqual([-1, 0, -1, -1]);
    expect(tabs[2]?.title).toBe("Sources (press 3)");
  });

  it("navigates with a click and with the arrow keys", async () => {
    const { onNavigate, tabs } = await render();
    tabs[2]?.click();
    expect(onNavigate).toHaveBeenLastCalledWith({ kind: "sources" });
    tabs[1]?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expect(onNavigate).toHaveBeenLastCalledWith({ kind: "review" });
    tabs[1]?.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
    expect(onNavigate).toHaveBeenLastCalledWith({ kind: "soundscapes" });
  });

  it("leaves out key hints and soundscapes when asked", async () => {
    const { tabs } = await render({ showShortcuts: false, includeSoundscapes: false });
    expect(tabs.map((tab) => tab.title)).toEqual(["Review", "Playlists", "Sources"]);
  });

  it("makes the whole row inert while locked", async () => {
    await render({ locked: true });
    const header = target?.querySelector<HTMLElement>("header");
    expect(header?.inert).toBe(true);
    expect(header?.getAttribute("aria-disabled")).toBe("true");
  });
});
