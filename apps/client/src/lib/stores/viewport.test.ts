// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ANDROID_INSETS_EVENT_NAME } from "$lib/viewport";
import { KEYBOARD_SURFACE_ATTRIBUTE } from "$lib/mobile/keyboard";
import { initializeViewportTracking } from "./viewport.svelte";

const SCREEN_HEIGHT = 800;
const KEYBOARD_HEIGHT = 300;
const NAVIGATION_HEIGHT = 48;

let keyboard = 0;
let keyboardSlides = true;
let frames: FrameRequestCallback[] = [];

/** Run the pending animation frame, after every focus change of the current task as in a browser. */
function drawFrame(): void {
  const pending = frames;
  frames = [];
  for (const callback of pending) callback(0);
}

/** Report a keyboard of `height` the way the Android shell does on each frame of its slide. */
function slideKeyboard(height: number): void {
  keyboard = height;
  window.dispatchEvent(new Event(ANDROID_INSETS_EVENT_NAME));
  drawFrame();
}

function sheetHeight(): string {
  return document.documentElement.style.getPropertyValue("--visual-viewport-height");
}

function pageInset(): string {
  return document.documentElement.style.getPropertyValue("--page-keyboard-inset");
}

/** A full-screen modal layer whose dialog holds a text field and a button. */
function openSheet(): { layer: HTMLElement; dialog: HTMLElement; field: HTMLInputElement; button: HTMLButtonElement } {
  const layer = document.createElement("div");
  layer.style.position = "fixed";
  const dialog = document.createElement("div");
  dialog.setAttribute("aria-modal", "true");
  dialog.tabIndex = -1;
  dialog.getBoundingClientRect = () => new DOMRect(0, 400, 360, SCREEN_HEIGHT - 400);
  const field = document.createElement("input");
  const button = document.createElement("button");
  dialog.append(field, button);
  layer.append(dialog);
  document.body.append(layer);
  return { layer, dialog, field, button };
}

describe("surfaces under the soft keyboard", () => {
  let pageField: HTMLInputElement;

  beforeEach(() => {
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => frames.push(callback));
    vi.stubGlobal("innerHeight", SCREEN_HEIGHT);
    window.GanbaruAndroidInsets = {
      systemBars: () => `0,0,${NAVIGATION_HEIGHT},0`,
      keyboard: () => String(keyboard),
      keyboardSlides: () => keyboardSlides,
    };
    initializeViewportTracking();
    pageField = document.createElement("input");
    document.body.append(pageField);
  });

  afterEach(() => {
    slideKeyboard(0);
    keyboardSlides = true;
    document.body.replaceChildren();
    delete window.GanbaruAndroidInsets;
    vi.unstubAllGlobals();
  });

  it("rests a sheet opened from a page field at the bottom of the screen while the keyboard hides", () => {
    pageField.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    const { layer, dialog } = openSheet();
    dialog.focus();

    for (const height of [KEYBOARD_HEIGHT, 120, 0]) {
      slideKeyboard(height);
      expect(layer.hasAttribute(KEYBOARD_SURFACE_ATTRIBUTE)).toBe(false);
      expect(sheetHeight()).toBe(`${SCREEN_HEIGHT}px`);
      expect(pageInset()).toBe("0px");
    }
  });

  it("lifts a sheet above the keyboard once one of its fields has focus", () => {
    const { layer, dialog, field } = openSheet();
    dialog.focus();
    field.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    expect(layer.getAttribute(KEYBOARD_SURFACE_ATTRIBUTE)).toBe("lift");
  });

  it("keeps a lifted sheet on the keyboard when focus moves to one of its buttons", () => {
    const { layer, field, button } = openSheet();
    field.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    button.focus();
    slideKeyboard(120);
    expect(layer.getAttribute(KEYBOARD_SURFACE_ATTRIBUTE)).toBe("lift");
    slideKeyboard(0);
    expect(layer.hasAttribute(KEYBOARD_SURFACE_ATTRIBUTE)).toBe(false);
  });

  it.each([
    ["travels to its place when the keyboard reports only its final height", false, [[{ translate: ["0px 252px", "0px 0px"] }, expect.any(Object)]]],
    ["does not travel when it follows every frame of the keyboard", true, []],
  ])("a lifted sheet %s", (_behavior, slides, moves) => {
    keyboardSlides = slides;
    const { dialog, field } = openSheet();
    const animate = vi.fn();
    dialog.animate = animate;
    dialog.getBoundingClientRect = () => {
      const lift = Number.parseFloat(document.documentElement.style.getPropertyValue("--keyboard-inset")) || 0;
      return new DOMRect(0, 400 - lift, 360, SCREEN_HEIGHT - 400);
    };
    field.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    expect(animate.mock.calls).toEqual(moves);
  });

  it("keeps the page above the keyboard while one of its fields has focus", () => {
    pageField.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    expect(pageInset()).toBe(`${KEYBOARD_HEIGHT - NAVIGATION_HEIGHT}px`);
  });
});
