// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { focusFirstMenuItem, menuFocusIndex, moveMenuFocus } from "./menu-keyboard";

describe("menuFocusIndex", () => {
  it("wraps arrows at both ends and jumps with Home and End", () => {
    expect(menuFocusIndex("ArrowDown", 2, 3)).toBe(0);
    expect(menuFocusIndex("ArrowUp", 0, 3)).toBe(2);
    expect(menuFocusIndex("ArrowDown", 0, 3)).toBe(1);
    expect(menuFocusIndex("Home", 2, 3)).toBe(0);
    expect(menuFocusIndex("End", 0, 3)).toBe(2);
  });

  it("starts from an end when no row has focus and ignores other keys or an empty menu", () => {
    expect(menuFocusIndex("ArrowDown", -1, 3)).toBe(0);
    expect(menuFocusIndex("ArrowUp", -1, 3)).toBe(2);
    expect(menuFocusIndex("Enter", 1, 3)).toBeNull();
    expect(menuFocusIndex("ArrowDown", -1, 0)).toBeNull();
  });
});

describe("moveMenuFocus", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  function menu(): HTMLElement {
    document.body.innerHTML = `
      <div role="menu">
        <button role="menuitem">One</button>
        <button role="menuitem" disabled>Off</button>
        <button role="menuitem" aria-disabled="true">Unavailable</button>
        <button role="menuitem">Two</button>
      </div>`;
    const root = document.querySelector<HTMLElement>('[role="menu"]');
    if (root === null) throw new Error("menu missing");
    return root;
  }

  it("skips disabled rows and reports whether the key moved focus", () => {
    const root = menu();
    focusFirstMenuItem(root);
    expect(document.activeElement?.textContent).toBe("One");
    expect(moveMenuFocus(root, "ArrowDown")).toBe(true);
    expect(document.activeElement?.textContent).toBe("Two");
    expect(moveMenuFocus(root, "ArrowDown")).toBe(true);
    expect(document.activeElement?.textContent).toBe("One");
    expect(moveMenuFocus(root, "Tab")).toBe(false);
    expect(document.activeElement?.textContent).toBe("One");
  });
});
