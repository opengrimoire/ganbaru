// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import MusicBuilderDestinationMenu from "./MusicBuilderDestinationMenu.svelte";

describe("MusicBuilderDestinationMenu", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    document.body.replaceChildren();
    component = null;
    target = null;
  });

  async function render(props: Partial<{ showShortcuts: boolean; includeSoundscapes: boolean }> = {}) {
    const onNavigate = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(MusicBuilderDestinationMenu, {
      target,
      props: { destination: { kind: "playlist", playlistId: "p1" }, reviewCount: 1234, onNavigate, ...props },
    });
    await tick();
    const trigger = target.querySelector<HTMLButtonElement>('button[aria-haspopup="listbox"]');
    if (!trigger) throw new Error("Missing destination menu trigger");
    return { onNavigate, trigger };
  }

  it("shows the current destination and lists every destination with its count and key", async () => {
    const { trigger } = await render();
    expect(trigger.textContent).toContain("Playlists");
    expect(trigger.textContent).not.toContain("(press");

    trigger.click();
    await tick();
    const options = [...document.querySelectorAll<HTMLButtonElement>('[role="option"]')];
    expect(options.map((option) => option.textContent?.replace(/\s+/g, " ").trim())).toEqual([
      "Review1,234 (press 1)",
      "Playlists (press 2)",
      "Sources (press 3)",
      "Soundscapes (press 4)",
    ]);
    expect(options[1]?.getAttribute("aria-selected")).toBe("true");
  });

  it("navigates to the chosen destination", async () => {
    const { onNavigate, trigger } = await render();
    trigger.click();
    await tick();
    const sources = [...document.querySelectorAll<HTMLButtonElement>('[role="option"]')]
      .find((option) => option.textContent?.includes("Sources"));
    sources?.click();
    expect(onNavigate).toHaveBeenCalledWith({ kind: "sources" });
  });

  it("hides key hints and soundscapes when asked", async () => {
    const { trigger } = await render({ showShortcuts: false, includeSoundscapes: false });
    trigger.click();
    await tick();
    const text = [...document.querySelectorAll('[role="option"]')].map((option) => option.textContent ?? "").join(" ");
    expect(text).not.toContain("(press");
    expect(text).not.toContain("Soundscapes");
  });

  it("picks a destination with its number key while the menu is open", async () => {
    const { onNavigate, trigger } = await render();
    trigger.click();
    await tick();
    trigger.dispatchEvent(new KeyboardEvent("keydown", { key: "3", bubbles: true }));
    await tick();
    expect(onNavigate).toHaveBeenCalledWith({ kind: "sources" });
    expect(document.querySelector('[role="option"]')).toBeNull();
  });
});
