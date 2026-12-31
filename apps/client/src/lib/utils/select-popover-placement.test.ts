// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ANDROID_INSETS_EVENT_NAME } from "$lib/viewport";
import { initializeViewportTracking } from "$lib/stores/viewport.svelte";
import { placeSelectPopover } from "./select-popover-placement";
import type { SelectPopoverGeometry } from "./select-popover-position";

const SCREEN_HEIGHT = 800;
const KEYBOARD_HEIGHT = 300;
const TRIGGER_TOP = 420;
const TRIGGER_HEIGHT = 30;
const CONTENT_HEIGHT = 250;

let keyboard = 0;
let frames: FrameRequestCallback[] = [];

/** Report a keyboard of `height` the way the Android shell does on each frame of its slide. */
function slideKeyboard(height: number): void {
  keyboard = height;
  window.dispatchEvent(new Event(ANDROID_INSETS_EVENT_NAME));
  const pending = frames;
  frames = [];
  for (const callback of pending) callback(0);
}

/**
 * A modal dialog with a text field, a trigger inside a scrolling form, and a popover. Its boxes follow the keyboard
 * as the shared styles make them: a full dialog lifts its bottom edge, and a centered one moves up by its shift.
 */
function openDialog({ top, bottom, scrolled = 0 }: { top: number; bottom: number; scrolled?: number }) {
  const layer = document.createElement("div");
  layer.style.position = "fixed";
  const dialog = document.createElement("div");
  dialog.setAttribute("aria-modal", "true");
  const form = document.createElement("div");
  form.style.overflowY = "auto";
  const field = document.createElement("input");
  const trigger = document.createElement("button");
  const popover = document.createElement("div");
  form.append(field, trigger);
  dialog.append(form, popover);
  layer.append(dialog);
  document.body.append(layer);

  const lifted = () => layer.dataset.keyboardSurface === "lift" ? keyboard : 0;
  const shifted = () => Number.parseFloat(layer.style.getPropertyValue("--keyboard-shift")) || 0;
  const height = () => bottom - top - lifted();
  // The form scrolls `scrolled` pixels past its resting end while the keyboard is fully open.
  const clamped = () => Math.min(scrolled, lifted());
  dialog.getBoundingClientRect = () => new DOMRect(0, top - shifted(), 360, height());
  form.getBoundingClientRect = dialog.getBoundingClientRect;
  trigger.getBoundingClientRect = () => new DOMRect(200, TRIGGER_TOP - shifted() - clamped(), 100, TRIGGER_HEIGHT);
  Object.defineProperties(form, {
    clientHeight: { get: height },
    scrollHeight: { value: bottom - top + 1 },
    scrollTop: { get: () => 1 + clamped() },
  });
  const place = () => placeSelectPopover({ trigger, popover, boundary: form, contentHeight: CONTENT_HEIGHT });
  return { field, trigger, place };
}

describe("placeSelectPopover under the soft keyboard", () => {
  beforeEach(() => {
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => frames.push(callback));
    vi.stubGlobal("innerHeight", SCREEN_HEIGHT);
    window.GanbaruAndroidInsets = { systemBars: () => "0,0,0,0", keyboard: () => String(keyboard), keyboardSlides: () => true };
    initializeViewportTracking();
    slideKeyboard(0);
  });

  afterEach(() => {
    slideKeyboard(0);
    document.body.replaceChildren();
    delete window.GanbaruAndroidInsets;
    vi.unstubAllGlobals();
  });

  /** The placements on each frame of a keyboard that hides after a tap on the trigger. */
  function placementsWhileHiding({ field, trigger, place }: ReturnType<typeof openDialog>): SelectPopoverGeometry[] {
    field.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    trigger.focus();
    return [KEYBOARD_HEIGHT, 180, 60, 0].map((height) => {
      slideKeyboard(height);
      return place();
    });
  }

  it("opens at its final place in a lifted dialog and keeps it while the keyboard hides", () => {
    const placements = placementsWhileHiding(openDialog({ top: 0, bottom: SCREEN_HEIGHT }));
    const resting = placements.at(-1);
    expect(resting).toMatchObject({ placement: "below", top: TRIGGER_TOP + TRIGGER_HEIGHT + 6 });
    for (const placement of placements) expect(placement).toEqual(resting);
  });

  it("keeps its size and side, and stays beside a trigger that settles with the form's scroll", () => {
    const placements = placementsWhileHiding(openDialog({ top: 0, bottom: SCREEN_HEIGHT, scrolled: 100 }));
    const resting = placements.at(-1);
    expect(placements.map(({ top }) => (resting?.top ?? 0) - top)).toEqual([100, 100, 60, 0]);
    for (const { placement, maxHeight } of placements) {
      expect({ placement, maxHeight }).toEqual({ placement: resting?.placement, maxHeight: resting?.maxHeight });
    }
  });

  it("holds one place inside a shifted dialog, which carries it along", () => {
    const placements = placementsWhileHiding(openDialog({ top: 100, bottom: 720 }));
    for (const placement of placements) expect(placement).toEqual(placements.at(-1));
  });

  it("stays above a keyboard that a focused text field keeps open", () => {
    const { field, place } = openDialog({ top: 0, bottom: SCREEN_HEIGHT });
    field.focus();
    slideKeyboard(KEYBOARD_HEIGHT);
    const { placement, top } = place();
    expect(placement).toBe("above");
    expect(top + CONTENT_HEIGHT).toBeLessThanOrEqual(SCREEN_HEIGHT - KEYBOARD_HEIGHT);
  });
});
