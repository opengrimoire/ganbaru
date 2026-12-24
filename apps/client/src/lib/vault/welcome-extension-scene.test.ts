import { describe, expect, it } from "vitest";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { EXTENSION_BEATS, EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "./welcome-extension-scene";

const moments = Array.from({ length: Math.floor(EXTENSION_BEATS.end / 10) + 1 }, (_, index) => index * 10);
const B = EXTENSION_BEATS;
const T = EXTENSION_CURSOR_TARGETS;

describe("welcome extension scene", () => {
  it("starts on an empty new tab, before any step of the setup", () => {
    expect(extensionSceneFrame(0)).toEqual({
      page: "newTab", menu: 0, developer: 0, actions: 0, files: 0, dragging: false, over: false, card: 0, enabled: 0,
    });
  });

  it("ends with Ganbaru turned on in the list and every menu and window closed", () => {
    expect(extensionSceneFrame(B.end)).toEqual({
      page: "extensions", menu: 0, developer: 1, actions: 1, files: 0, dragging: false, over: false, card: 1, enabled: 1,
    });
  });

  it("goes from the new tab to the extensions page through the address bar's context menu", () => {
    expect(extensionSceneFrame(B.addressTap)).toMatchObject({ page: "newTab", menu: 0 });
    expect(extensionSceneFrame(B.pasteTap - 1)).toMatchObject({ page: "newTab", menu: 1 });
    expect(extensionSceneFrame(B.pasteTap).page).toBe("extensions");
  });

  it("rests the pointer on the control of each step as it happens", () => {
    expect(welcomeCursorScriptOrdered(EXTENSION_CURSOR)).toBe(true);
    const steps: [number, string][] = [
      [B.addressTap, T.address],
      [B.pasteTap, T.paste],
      [B.developerTap, T.developer],
      [B.grab, T.folder],
      [B.drop, T.drop],
      [B.closeTap, T.close],
      [B.enableTap, T.enable],
    ];
    for (const [moment, target] of steps) expect(welcomeCursorHovered(EXTENSION_CURSOR, moment)).toBe(target);
  });

  it("leaves the drawing to copy the address before pasting it, and to show the folder before the file manager opens", () => {
    expect(EXTENSION_CURSOR.filter((stop) => stop.outside).map((stop) => [stop.target, stop.press?.end])).toEqual([
      [T.copy, B.copyTap],
      [T.showFolder, B.showFolderTap],
    ]);
    for (const tap of [B.copyTap, B.showFolderTap]) {
      expect(welcomeCursorHovered(EXTENSION_CURSOR, tap)).toBeNull();
      expect(welcomeCursorFrame(EXTENSION_CURSOR, tap).shown).toBe(1);
    }
    expect(B.copyTap).toBeLessThan(B.addressTap);
    expect(extensionSceneFrame(B.showFolderTap)).toMatchObject({ developer: 1, files: 0 });
  });

  it("sends the pointer only to controls that are fully in view", () => {
    const leavingFor = (target: string) => extensionSceneFrame(EXTENSION_CURSOR.find((stop) => stop.target === target)!.depart);
    expect(leavingFor(T.paste).menu).toBe(1);
    expect(leavingFor(T.developer).page).toBe("extensions");
    expect(leavingFor(T.folder).files).toBe(1);
    expect(leavingFor(T.close)).toMatchObject({ files: 1, card: 1 });
    expect(leavingFor(T.enable)).toMatchObject({ files: 0, card: 1 });
  });

  it("holds the button from the folder to the page, and drops it there", () => {
    const held = (elapsed: number) => welcomeCursorFrame(EXTENSION_CURSOR, elapsed).pressed;
    for (const elapsed of moments.filter((elapsed) => extensionSceneFrame(elapsed).dragging && elapsed < B.drop - 200)) expect(held(elapsed)).toBe(1);
    expect(extensionSceneFrame(B.drop - 1)).toMatchObject({ dragging: true, over: true, card: 0 });
    expect(extensionSceneFrame(B.drop)).toMatchObject({ dragging: false, over: false });
  });

  it("adds Ganbaru turned off, and only once the folder is dropped", () => {
    for (const elapsed of moments) {
      const frame = extensionSceneFrame(elapsed);
      if (frame.card > 0) expect(frame).toMatchObject({ dragging: false });
      if (frame.card < 1) expect(frame.enabled).toBe(0);
    }
  });

  it("leaves the file manager open after the drop, until the pointer closes it", () => {
    expect(extensionSceneFrame(B.closeTap).files).toBe(1);
    expect(extensionSceneFrame(B.enableTap).files).toBe(0);
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(extensionSceneFrame(elapsed)).filter((value) => typeof value === "number"))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
