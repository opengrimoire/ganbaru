import { describe, expect, it } from "vitest";
import {
  PLAYLIST_READ_BEATS,
  PLAYLIST_READ_SONGS,
  playlistReadSceneFrame,
  playlistReadSong,
} from "./welcome-playlist-read-scene";

const B = PLAYLIST_READ_BEATS;
const moments = Array.from({ length: Math.floor(B.end / 10) + 1 }, (_, index) => index * 10);

describe("playlist read scene", () => {
  it("starts in the page that the person had open", () => {
    expect(playlistReadSceneFrame(0)).toEqual({ tab: 0, read: 0, result: 0 });
  });

  it("reads only while the tab of the playlist is fully open", () => {
    expect(playlistReadSceneFrame(B.readStart)).toMatchObject({ tab: 1, read: 0 });
    expect(playlistReadSceneFrame(B.readEnd)).toMatchObject({ tab: 1, read: 1 });
  });

  it("shows the songs in Ganbaru once the tab has closed", () => {
    expect(playlistReadSceneFrame(B.result)).toEqual({ tab: 0, read: 1, result: 0 });
    expect(playlistReadSceneFrame(B.end)).toEqual({ tab: 0, read: 1, result: 1 });
  });

  it("marks the songs one after another", () => {
    expect(playlistReadSong(0, 0)).toBe(0);
    expect(playlistReadSong(0.5, PLAYLIST_READ_SONGS / 2 - 1)).toBe(1);
    expect(playlistReadSong(0.5, PLAYLIST_READ_SONGS / 2)).toBe(0);
    expect(playlistReadSong(1, PLAYLIST_READ_SONGS - 1)).toBe(1);
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(playlistReadSceneFrame(elapsed)))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});
