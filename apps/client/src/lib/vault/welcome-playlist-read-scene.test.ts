import { describe, expect, it } from "vitest";
import {
  PLAYLIST_CONTENT_H,
  PLAYLIST_PANEL,
  PLAYLIST_READ_BEATS,
  playlistPanelScroll,
  playlistReadSceneFrame,
} from "./welcome-playlist-read-scene";

const B = PLAYLIST_READ_BEATS;
const PANEL_H = 300;
const moments = Array.from({ length: Math.floor(B.end / 10) + 1 }, (_, index) => index * 10);

describe("playlist read scene", () => {
  it("starts and ends in the page that the person had open", () => {
    expect(playlistReadSceneFrame(0)).toEqual({ tab: 0, read: 0 });
    expect(playlistReadSceneFrame(B.end)).toEqual({ tab: 0, read: 1 });
  });

  it("scrolls only while the tab of the playlist is fully open", () => {
    expect(playlistReadSceneFrame(B.readStart)).toEqual({ tab: 1, read: 0 });
    expect(playlistReadSceneFrame(B.readEnd)).toEqual({ tab: 1, read: 1 });
  });

  it("keeps every value between 0 and 1 throughout", () => {
    for (const value of moments.flatMap((elapsed) => Object.values(playlistReadSceneFrame(elapsed)))) {
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
  });
});

describe("playlist panel", () => {
  it("starts at its heading, with the columns under the buttons", () => {
    expect(playlistPanelScroll(0, PANEL_H)).toMatchObject({
      offset: 0,
      pinned: 0,
      columnsTop: PLAYLIST_PANEL.headingH + PLAYLIST_PANEL.actionsH,
      thumbTop: 0,
    });
  });

  it("ends with the last song in view, below the pinned bar and the columns", () => {
    const { offset, pinned, columnsTop, thumbTop, thumbH } = playlistPanelScroll(1, PANEL_H);
    expect(PLAYLIST_CONTENT_H - offset).toBe(PANEL_H);
    expect(pinned).toBe(1);
    expect(columnsTop).toBe(PLAYLIST_PANEL.pinnedH);
    expect(thumbTop + thumbH).toBeCloseTo(PANEL_H);
  });

  it("shows the pinned bar before the columns reach it", () => {
    for (const read of moments.map((elapsed) => playlistReadSceneFrame(elapsed).read)) {
      const { pinned, columnsTop } = playlistPanelScroll(read, PANEL_H);
      if (columnsTop === PLAYLIST_PANEL.pinnedH) expect(pinned).toBe(1);
    }
  });

  it("does not scroll when all of it fits", () => {
    const panelH = PLAYLIST_CONTENT_H + 40;
    expect(playlistPanelScroll(1, panelH)).toMatchObject({ offset: 0, thumbTop: 0, thumbH: panelH });
  });
});
