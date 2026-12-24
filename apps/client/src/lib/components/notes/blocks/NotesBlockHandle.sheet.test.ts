// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
import NotesBlockHandle from "./NotesBlockHandle.svelte";

vi.mock("$lib/components/ui/picker-presentation", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/components/ui/picker-presentation")>()),
  TOUCH_MENUS: true,
}));

const MENU_HEIGHT = 320;

describe("Notes block menu on touch", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(async () => {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(MENU_HEIGHT);
    target = document.createElement("div");
    document.body.append(target);
    component = mount(NotesBlockHandle, {
      target,
      props: {
        onTurnInto: vi.fn(),
        canSetColor: false,
        currentColor: "default",
        onColorSelect: vi.fn(),
        onCopyLink: vi.fn(),
        onDuplicate: vi.fn(),
        onComment: vi.fn(),
        onMoveUp: vi.fn(),
        onMoveDown: vi.fn(),
        moveTargets: [],
        onMoveToPage: vi.fn(),
        onDelete: vi.fn(),
        contextMenuRequest: { x: 10, y: 10, id: 1 },
      },
    });
    await tick();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  const menu = () => target.querySelector<HTMLElement>('[role="menu"]');
  const row = (label: string) => [...(menu()?.querySelectorAll<HTMLButtonElement>(".menu-item") ?? [])]
    .find((item) => item.textContent?.trim() === label);
  const backRow = () => menu()?.querySelector<HTMLButtonElement>("[data-notes-block-move-back]") ?? null;

  it("gives the whole menu to the destinations at the same height and returns from its title", async () => {
    expect(row("Turn into")).toBeDefined();
    row("Move to note")?.click();
    await tick();
    expect(backRow()).not.toBeNull();
    expect(row("Turn into")).toBeUndefined();
    expect(menu()?.getAttribute("style")).toContain(`${MENU_HEIGHT}px`);

    backRow()?.click();
    await tick();
    expect(backRow()).toBeNull();
    expect(row("Turn into")).toBeDefined();
  });

  it("leaves the destinations on Android Back before closing the menu", async () => {
    const backStack = getMobileBackStack(() => true);
    row("Move to note")?.click();
    await tick();

    expect(backStack.consume()).toBe(true);
    await tick();
    expect(backRow()).toBeNull();
    expect(menu()).not.toBeNull();

    expect(backStack.consume()).toBe(true);
    await tick();
    expect(menu()).toBeNull();
    expect(backStack.consume()).toBe(false);
  });
});
