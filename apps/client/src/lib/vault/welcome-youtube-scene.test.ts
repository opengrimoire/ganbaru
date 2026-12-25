import { describe, expect, it } from "vitest";
import { welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { YOUTUBE_BEATS, YOUTUBE_CURSOR, YOUTUBE_CURSOR_TARGETS, youtubeSceneFrame } from "./welcome-youtube-scene";

const moments = Array.from({ length: Math.floor(YOUTUBE_BEATS.end / 10) + 1 }, (_, index) => index * 10);
const B = YOUTUBE_BEATS;
const T = YOUTUBE_CURSOR_TARGETS;

describe("YouTube music scene", () => {
  it("starts on a plain page with nothing open", () => {
    expect(youtubeSceneFrame(0)).toEqual({ menu: 0, popup: 0, enabled: 0, question: 0 });
  });

  it("ends on the popup with the switch on, which is also the reduced-motion still", () => {
    expect(youtubeSceneFrame(B.end)).toEqual({ menu: 0, popup: 1, enabled: 1, question: 0 });
  });

  it("closes the popup while the browser asks, as a real browser does", () => {
    expect(youtubeSceneFrame(B.switchTap)).toMatchObject({ popup: 1, question: 0 });
    expect(youtubeSceneFrame(B.allowTap)).toMatchObject({ popup: 0, question: 1 });
  });

  it("rests the pointer on the control of each step as it happens", () => {
    expect(welcomeCursorScriptOrdered(YOUTUBE_CURSOR)).toBe(true);
    const steps: [number, string][] = [
      [B.menuTap, T.menu],
      [B.popupTap, T.extension],
      [B.switchTap, T.switch],
      [B.allowTap, T.allow],
      [B.menuAgainTap, T.menu],
      [B.popupAgainTap, T.extension],
    ];
    for (const [moment, target] of steps) expect(welcomeCursorHovered(YOUTUBE_CURSOR, moment)).toBe(target);
  });

  it("sends the pointer only to controls that are fully in view", () => {
    const surfaceOf = { [T.extension]: "menu", [T.switch]: "popup", [T.allow]: "question" } as const;
    for (const stop of YOUTUBE_CURSOR) {
      if (!Object.hasOwn(surfaceOf, stop.target)) continue;
      expect(youtubeSceneFrame(stop.depart)[surfaceOf[stop.target as keyof typeof surfaceOf]], stop.target).toBe(1);
    }
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(youtubeSceneFrame(elapsed)))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
