import { describe, expect, it } from "vitest";
import { welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { EXTENSION_BEATS, EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "./welcome-extension-scene";

const moments = Array.from({ length: Math.floor(EXTENSION_BEATS.end / 10) + 1 }, (_, index) => index * 10);

describe("welcome extension scene", () => {
  it("starts on a page without developer mode or Ganbaru", () => {
    expect(extensionSceneFrame(0)).toEqual({ developer: 0, actions: 0, dialog: 0, picked: false, card: 0, loadPress: 0, openPress: 0 });
  });

  it("ends with Ganbaru in the list and the dialog closed", () => {
    expect(extensionSceneFrame(EXTENSION_BEATS.end)).toEqual({ developer: 1, actions: 1, dialog: 0, picked: true, card: 1, loadPress: 0, openPress: 0 });
  });

  it("lands every click on a control that is fully in view", () => {
    expect(welcomeCursorScriptOrdered(EXTENSION_CURSOR)).toBe(true);
    const { developerTap, loadTap, pickTap, openTap } = EXTENSION_BEATS;
    expect(welcomeCursorHovered(EXTENSION_CURSOR, developerTap)).toBe(EXTENSION_CURSOR_TARGETS.developer);
    expect(welcomeCursorHovered(EXTENSION_CURSOR, loadTap)).toBe(EXTENSION_CURSOR_TARGETS.load);
    expect(welcomeCursorHovered(EXTENSION_CURSOR, pickTap)).toBe(EXTENSION_CURSOR_TARGETS.folder);
    expect(welcomeCursorHovered(EXTENSION_CURSOR, openTap)).toBe(EXTENSION_CURSOR_TARGETS.open);
    const stopAt = (target: string) => EXTENSION_CURSOR.find((stop) => stop.target === target)!;
    expect(extensionSceneFrame(stopAt(EXTENSION_CURSOR_TARGETS.load).depart).actions).toBe(1);
    expect(extensionSceneFrame(stopAt(EXTENSION_CURSOR_TARGETS.folder).depart).dialog).toBe(1);
  });

  it("adds Ganbaru only once the folder dialog has closed", () => {
    for (const elapsed of moments) {
      const frame = extensionSceneFrame(elapsed);
      if (frame.card > 0) expect(frame.dialog).toBe(0);
    }
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(extensionSceneFrame(elapsed)).filter((value) => typeof value === "number"))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
