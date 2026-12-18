import { describe, expect, it } from "vitest";
import { welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { EXTENSION_BEATS, EXTENSION_CURSOR, EXTENSION_CURSOR_TARGETS, extensionSceneFrame } from "./welcome-extension-scene";

const moments = Array.from({ length: Math.floor(EXTENSION_BEATS.end / 10) + 1 }, (_, index) => index * 10);
const B = EXTENSION_BEATS;
const T = EXTENSION_CURSOR_TARGETS;

describe("welcome extension scene", () => {
  it("starts on a site, before any step of the setup", () => {
    expect(extensionSceneFrame(0)).toEqual({
      page: "site", menu: 0, submenu: 0, developer: 0, actions: 0, dialog: 0, picked: false, card: 0, enabled: 0, loadPress: 0, selectPress: 0,
    });
  });

  it("ends with Ganbaru turned on in the list and every menu and dialog closed", () => {
    expect(extensionSceneFrame(B.end)).toEqual({
      page: "extensions", menu: 0, submenu: 0, developer: 1, actions: 1, dialog: 0, picked: true, card: 1, enabled: 1, loadPress: 0, selectPress: 0,
    });
  });

  it("goes from a new tab through the menu to the extensions page", () => {
    expect(extensionSceneFrame(B.newTabTap).page).toBe("newTab");
    expect(extensionSceneFrame(B.manageTap - 1)).toMatchObject({ page: "newTab", menu: 1, submenu: 1 });
    expect(extensionSceneFrame(B.manageTap).page).toBe("extensions");
  });

  it("rests the pointer on the control of each step as it happens", () => {
    expect(welcomeCursorScriptOrdered(EXTENSION_CURSOR)).toBe(true);
    const steps: [number, string][] = [
      [B.newTabTap, T.newTab],
      [B.menuTap, T.menu],
      [B.submenuHover, T.submenu],
      [B.manageTap, T.manage],
      [B.developerTap, T.developer],
      [B.loadTap, T.load],
      [B.pickTap, T.folder],
      [B.selectTap, T.select],
      [B.enableTap, T.enable],
    ];
    for (const [moment, target] of steps) expect(welcomeCursorHovered(EXTENSION_CURSOR, moment)).toBe(target);
  });

  it("sends the pointer only to controls that are fully in view", () => {
    const leavingFor = (target: string) => extensionSceneFrame(EXTENSION_CURSOR.find((stop) => stop.target === target)!.depart);
    expect(leavingFor(T.submenu).menu).toBe(1);
    expect(leavingFor(T.manage).submenu).toBe(1);
    expect(leavingFor(T.developer).page).toBe("extensions");
    expect(leavingFor(T.load).actions).toBe(1);
    expect(leavingFor(T.folder).dialog).toBe(1);
    expect(leavingFor(T.enable).card).toBe(1);
  });

  it("adds Ganbaru turned off, and only once the folder dialog has closed", () => {
    for (const elapsed of moments) {
      const frame = extensionSceneFrame(elapsed);
      if (frame.card > 0) expect(frame.dialog).toBe(0);
      if (frame.card < 1) expect(frame.enabled).toBe(0);
    }
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(extensionSceneFrame(elapsed)).filter((value) => typeof value === "number"))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
