import { describe, expect, it } from "vitest";
import { welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { MUSIC_TAB_BEATS, MUSIC_TAB_CURSOR, MUSIC_TAB_CURSOR_TARGETS, musicTabSceneFrame } from "./welcome-music-tab-scene";

const moments = Array.from({ length: Math.floor(MUSIC_TAB_BEATS.end / 10) + 1 }, (_, index) => index * 10);
const B = MUSIC_TAB_BEATS;
const T = MUSIC_TAB_CURSOR_TARGETS;

describe("browser music scene", () => {
  it("starts on a plain page with nothing open", () => {
    expect(musicTabSceneFrame(0)).toEqual({ menu: 0, popup: 0, enabled: 0, question: 0 });
  });

  it("ends on the popup with the switch on, which is also the reduced-motion still", () => {
    expect(musicTabSceneFrame(B.end)).toEqual({ menu: 0, popup: 1, enabled: 1, question: 0 });
  });

  it("closes the popup while the browser asks, as a real browser does", () => {
    expect(musicTabSceneFrame(B.switchTap)).toMatchObject({ popup: 1, question: 0 });
    expect(musicTabSceneFrame(B.allowTap)).toMatchObject({ popup: 0, question: 1 });
  });

  it("rests the pointer on the control of each step as it happens", () => {
    expect(welcomeCursorScriptOrdered(MUSIC_TAB_CURSOR)).toBe(true);
    const steps: [number, string][] = [
      [B.menuTap, T.menu],
      [B.popupTap, T.extension],
      [B.switchTap, T.switch],
      [B.allowTap, T.allow],
      [B.menuAgainTap, T.menu],
      [B.popupAgainTap, T.extension],
    ];
    for (const [moment, target] of steps) expect(welcomeCursorHovered(MUSIC_TAB_CURSOR, moment)).toBe(target);
  });

  it("sends the pointer only to controls that are fully in view", () => {
    const surfaceOf = { [T.extension]: "menu", [T.switch]: "popup", [T.allow]: "question" } as const;
    for (const stop of MUSIC_TAB_CURSOR) {
      if (!Object.hasOwn(surfaceOf, stop.target)) continue;
      expect(musicTabSceneFrame(stop.depart)[surfaceOf[stop.target as keyof typeof surfaceOf]], stop.target).toBe(1);
    }
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(musicTabSceneFrame(elapsed)))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
