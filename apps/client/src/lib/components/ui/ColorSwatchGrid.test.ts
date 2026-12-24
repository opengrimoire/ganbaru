// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
import { lightTheme } from "$lib/themes";
import ColorSwatchGrid from "./ColorSwatchGrid.svelte";

describe("ColorSwatchGrid", () => {
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
  });

  function render(props: Partial<{
    selected: number | null;
    inMenu: boolean;
    onEscape: () => void;
  }> = {}) {
    const onSelect = vi.fn();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ColorSwatchGrid, {
      target,
      props: {
        selected: 2,
        theme: lightTheme,
        label: "Color",
        swatchLabel: (_color: number, index: number) => `Color ${index + 1}`,
        onSelect,
        ...props,
      },
    });
    flushSync();
    const swatches = [...target.querySelectorAll<HTMLButtonElement>("[data-color-index]")];
    return { onSelect, swatches };
  }

  function press(element: HTMLElement, key: string): void {
    element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    flushSync();
  }

  it("draws one round swatch per palette color in four rows with a check on the current one", () => {
    const { swatches } = render();
    expect(swatches).toHaveLength(EVENT_COLOR_OPTIONS.length);
    expect(swatches.every((swatch) => swatch.classList.contains("rounded-full"))).toBe(true);
    const grid = target!.querySelector<HTMLElement>("[role='group']")!;
    expect(grid.style.gridTemplateColumns).toContain(`repeat(${EVENT_COLOR_OPTIONS.length / 4},`);
    expect(swatches[2].getAttribute("aria-pressed")).toBe("true");
    expect(swatches[2].querySelector("svg")).not.toBeNull();
    expect(swatches.filter((swatch) => swatch.querySelector("svg"))).toHaveLength(1);
    expect(swatches[3].getAttribute("aria-label")).toBe("Color 4");
  });

  it("gives Tab focus to the current color, or the first swatch without one", async () => {
    const first = render();
    expect(first.swatches.filter((swatch) => swatch.tabIndex === 0)).toEqual([first.swatches[2]]);
    await unmount(component!);
    target!.remove();
    component = undefined;

    const none = render({ selected: null });
    expect(none.swatches.filter((swatch) => swatch.tabIndex === 0)).toEqual([none.swatches[0]]);
    expect(none.swatches.some((swatch) => swatch.querySelector("svg"))).toBe(false);
  });

  it("moves focus across rows and columns with the arrow keys", () => {
    const { swatches } = render();
    swatches[2].focus();
    press(swatches[2], "ArrowRight");
    expect(document.activeElement).toBe(swatches[3]);
    press(swatches[3], "ArrowDown");
    expect(document.activeElement).toBe(swatches[11]);
    press(swatches[11], "ArrowUp");
    expect(document.activeElement).toBe(swatches[3]);
    press(swatches[3], "End");
    expect(document.activeElement).toBe(swatches[swatches.length - 1]);
    press(swatches[swatches.length - 1], "Home");
    expect(document.activeElement).toBe(swatches[0]);
    expect(swatches[0].tabIndex).toBe(0);
  });

  it("reports pointer and keyboard picks", () => {
    const { onSelect, swatches } = render();
    swatches[5].dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    expect(onSelect).toHaveBeenLastCalledWith(5, "pointer");
    swatches[6].click();
    expect(onSelect).toHaveBeenLastCalledWith(6, "keyboard");
  });

  it("hands Escape to the host only when it asks for it", () => {
    const onEscape = vi.fn();
    const { swatches } = render({ onEscape });
    const escape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    swatches[0].dispatchEvent(escape);
    expect(onEscape).toHaveBeenCalledOnce();
    expect(escape.defaultPrevented).toBe(true);
  });

  it("marks swatches as radio items inside a menu", () => {
    const { swatches } = render({ inMenu: true });
    expect(swatches[2].getAttribute("role")).toBe("menuitemradio");
    expect(swatches[2].getAttribute("aria-checked")).toBe("true");
    expect(swatches[2].hasAttribute("aria-pressed")).toBe(false);
  });
});
