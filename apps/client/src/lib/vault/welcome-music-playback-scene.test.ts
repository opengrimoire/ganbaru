import { describe, expect, it } from "vitest";
import {
  formatSceneCountdown,
  MUSIC_PLAYBACK_BEATS,
  MUSIC_PLAYBACK_SESSION_MS,
  musicPlaybackSceneFrame,
} from "./welcome-music-playback-scene";

const B = MUSIC_PLAYBACK_BEATS;
const moments = Array.from({ length: Math.floor(B.end / 10) + 1 }, (_, index) => index * 10);

describe("music playback scene", () => {
  it("starts and ends without a session or a pinned tab", () => {
    expect(musicPlaybackSceneFrame(0)).toEqual({ session: 0, remainingMs: MUSIC_PLAYBACK_SESSION_MS, fast: 0, tab: 0, sound: 0 });
    expect(musicPlaybackSceneFrame(B.end)).toEqual({ session: 0, remainingMs: 0, fast: 0, tab: 0, sound: 0 });
  });

  it("opens the tab after the session starts and closes it after the session ends", () => {
    expect(musicPlaybackSceneFrame(B.tabOpened)).toMatchObject({ session: 1, tab: 0 });
    expect(musicPlaybackSceneFrame(B.fastStart)).toMatchObject({ session: 1, tab: 1 });
    expect(musicPlaybackSceneFrame(B.tabClosed)).toMatchObject({ session: 0, tab: 1 });
  });

  it("shows the mark of the open tab before and after the sign of sound", () => {
    expect(musicPlaybackSceneFrame(B.soundStart)).toMatchObject({ tab: 1, sound: 0 });
    expect(musicPlaybackSceneFrame(B.fastStart)).toMatchObject({ tab: 1, sound: 1 });
    expect(musicPlaybackSceneFrame(B.tabClosed)).toMatchObject({ tab: 1, sound: 0 });
  });

  it("counts real seconds before the fast part", () => {
    expect(musicPlaybackSceneFrame(B.sessionStart + 2000).remainingMs).toBe(MUSIC_PLAYBACK_SESSION_MS - 2000);
  });

  it("only ever counts down, and keeps every share between 0 and 1", () => {
    let last = MUSIC_PLAYBACK_SESSION_MS;
    for (const { session, remainingMs, fast, tab, sound } of moments.map(musicPlaybackSceneFrame)) {
      expect(remainingMs).toBeLessThanOrEqual(last);
      last = remainingMs;
      for (const share of [session, fast, tab, sound]) {
        expect(share).toBeGreaterThanOrEqual(0);
        expect(share).toBeLessThanOrEqual(1);
      }
    }
  });
});

describe("scene countdown", () => {
  it("writes the time as the popup does", () => {
    expect(formatSceneCountdown(MUSIC_PLAYBACK_SESSION_MS)).toBe("25:00");
    expect(formatSceneCountdown(60_001)).toBe("1:01");
    expect(formatSceneCountdown(400)).toBe("0:01");
    expect(formatSceneCountdown(0)).toBe("0:00");
  });
});
