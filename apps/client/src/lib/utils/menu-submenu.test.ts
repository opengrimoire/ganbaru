// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { escapeMenuSubmenu, forwardMenuSubmenuKey, MENU_SUBMENU_KEY_EVENT, readForwardedMenuKey, submenuElementOf } from "./menu-submenu";

function keydown(key: string, target: EventTarget | null): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, cancelable: true });
  Object.defineProperty(event, "target", { value: target });
  return event;
}

function collect(element: HTMLElement): KeyboardEvent[] {
  const received: KeyboardEvent[] = [];
  element.addEventListener(MENU_SUBMENU_KEY_EVENT, (event) => {
    const key = readForwardedMenuKey(event);
    if (key !== null) received.push(key);
  });
  return received;
}

describe("menu submenu key forwarding", () => {
  afterEach(() => document.body.replaceChildren());

  it("hands a key pressed inside a submenu panel to that panel", () => {
    const panel = document.createElement("div");
    panel.setAttribute("data-menu-submenu", "");
    const row = document.createElement("button");
    panel.append(row);
    document.body.append(panel);
    const received = collect(panel);
    const key = keydown("ArrowDown", row);
    expect(submenuElementOf(row)).toBe(panel);
    expect(forwardMenuSubmenuKey(key)).toBe(true);
    expect(received).toEqual([key]);
  });

  it("leaves a key the trigger does not take to the surrounding menu", () => {
    const trigger = document.createElement("button");
    trigger.setAttribute("data-menu-submenu-trigger", "");
    document.body.append(trigger);
    const received = collect(trigger);
    trigger.addEventListener(MENU_SUBMENU_KEY_EVENT, (event) => {
      const key = readForwardedMenuKey(event);
      if (key?.key === "ArrowRight") key.preventDefault();
    });
    const opens = keydown("ArrowRight", trigger);
    const moves = keydown("ArrowDown", trigger);
    expect(forwardMenuSubmenuKey(opens)).toBe(true);
    expect(forwardMenuSubmenuKey(moves)).toBe(false);
    expect(received).toEqual([opens, moves]);
  });

  it("sends Escape only to a submenu panel holding focus", () => {
    const panel = document.createElement("div");
    panel.setAttribute("data-menu-submenu", "");
    const row = document.createElement("button");
    panel.append(row);
    const trigger = document.createElement("button");
    trigger.setAttribute("data-menu-submenu-trigger", "");
    document.body.append(panel, trigger);
    const received = collect(panel);
    expect(escapeMenuSubmenu(trigger)).toBe(false);
    expect(escapeMenuSubmenu(null)).toBe(false);
    expect(escapeMenuSubmenu(row)).toBe(true);
    expect(received.map((event) => event.key)).toEqual(["Escape"]);
  });

  it("leaves a key pressed outside any submenu alone", () => {
    const button = document.createElement("button");
    document.body.append(button);
    expect(forwardMenuSubmenuKey(keydown("ArrowDown", button))).toBe(false);
    expect(forwardMenuSubmenuKey(keydown("ArrowDown", null))).toBe(false);
    expect(readForwardedMenuKey(new Event(MENU_SUBMENU_KEY_EVENT))).toBeNull();
  });
});
