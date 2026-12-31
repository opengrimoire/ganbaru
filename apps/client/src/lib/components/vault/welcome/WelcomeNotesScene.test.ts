// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import notesEditorSource from "$lib/components/notes/NotesEditor.svelte?raw";
import { NOTES_BEATS, NOTES_ROLE_ORDER } from "$lib/vault/welcome-notes-scene";
import WelcomeNotesScene, { NOTES_SCENE_MAX_WIDTH, NOTES_SCENE_MIN_HEIGHT, NOTES_SCENE_MIN_WIDTH } from "./WelcomeNotesScene.svelte";

describe("welcome notes scene drawing", () => {
  let root: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  async function draw(elapsed: number, width = NOTES_SCENE_MAX_WIDTH): Promise<HTMLDivElement> {
    root = document.createElement("div");
    document.body.append(root);
    component = mount(WelcomeNotesScene, { target: root, props: { elapsed, width, height: NOTES_SCENE_MIN_HEIGHT } });
    await tick();
    return root;
  }

  afterEach(async () => {
    if (component) await unmount(component);
    root?.remove();
    component = undefined;
    root = undefined;
  });

  /** The Lucide icon names within `element`, in document order, without the older names an icon also carries. */
  function icons(element: Element): string[] {
    return [...element.querySelectorAll("svg")].flatMap((svg) => [...svg.classList].find((name) => name.startsWith("lucide-") && name !== "lucide-icon") ?? []);
  }

  it("draws the page's actions in the order of the real page header", async () => {
    const order = ["{@render dictationControl()}\n        {/if}\n        <ShareEntry", "<Star class=", "<MoreHorizontal class="].map((part) => notesEditorSource.indexOf(part));
    expect(order.every((index) => index >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((a, b) => a - b));

    const canvas = await draw(0);
    const header = canvas.querySelector('[data-cursor="notes-breadcrumb"]')?.parentElement?.parentElement;
    if (!header) throw new Error("The scene draws no page header");
    const drawn = icons(header);
    const start = drawn.indexOf("lucide-mic");
    expect(drawn.slice(start, start + 6)).toEqual(["lucide-mic", "lucide-share-2", "lucide-star", "lucide-ellipsis", "lucide-settings-2", "lucide-settings"]);
  });

  it("shows when the page was edited only where the window has the room", async () => {
    expect((await draw(0)).textContent).toContain("Edited just now");
    if (component) await unmount(component);
    root?.remove();
    expect((await draw(0, NOTES_SCENE_MIN_WIDTH)).textContent).not.toContain("Edited just now");
  });

  it("ends the board with an empty column for rows without a role, each column with its New card row below its cards", async () => {
    const canvas = await draw(NOTES_BEATS.boardScrollEnd);
    const columns = [...canvas.querySelectorAll(".scene-board-column")];
    expect(columns).toHaveLength(NOTES_ROLE_ORDER.length + 1);
    expect(columns.at(-1)?.textContent).toContain("No value");
    expect(columns.at(-1)?.querySelector(".collection-card")).toBeNull();
    for (const column of columns) {
      expect(column.lastElementChild?.lastElementChild?.querySelector("[data-scene-hover^='add-card:']")).not.toBeNull();
    }
  });
});
