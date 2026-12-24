// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import SidebarOrderMenu from "./SidebarOrderMenu.svelte";

vi.mock("$lib/components/ui/picker-presentation", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/components/ui/picker-presentation")>()),
  TOUCH_MENUS: true,
}));

describe("SidebarOrderMenu on phones", () => {
  let target: HTMLElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
  });

  it("lists the orders in a titled sheet outside the sidebar and closes it after a choice", async () => {
    const onSelect = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(SidebarOrderMenu, { target, props: { label: "Sort", order: "name-asc", onSelect } });
    await tick();
    target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    flushSync();

    const menu = document.querySelector<HTMLElement>("[role='menu'][aria-label='Sort']");
    expect(menu).not.toBeNull();
    expect(target.contains(menu)).toBe(false);
    const items = [...document.querySelectorAll<HTMLButtonElement>("[data-sidebar-order-menu] [role='menuitemradio']")];
    expect(items.find((item) => item.getAttribute("aria-checked") === "true")).toBeDefined();

    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(document.querySelector("[data-sidebar-order-menu]")).not.toBeNull();

    items.at(-1)?.click();
    flushSync();
    expect(onSelect).toHaveBeenCalledWith("custom");
    expect(document.querySelector("[data-sidebar-order-menu]")).toBeNull();
  });
});
