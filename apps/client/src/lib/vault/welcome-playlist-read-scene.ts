/**
 * Timing and scrolling for the scene that explains how the songs of a Spotify playlist are read: the playlist opens in a
 * new tab of the browser, its list scrolls to the end, and the tab closes. It has no pointer, since all of it happens by
 * itself. A frame is a pure function of the milliseconds elapsed since the scene started.
 */

import { easeInOutCubic, easeInOutSine, filmSpan } from "./welcome-film";

/** How long the tab takes to open and to close. */
const TAB_MS = 240;

/** Moments of the scene, in milliseconds from its start. */
export const PLAYLIST_READ_BEATS = {
  opened: 900,
  readStart: 2000,
  readEnd: 5400,
  closed: 6000,
  end: 6600,
} as const;

/** The playlist's panel in logical pixels: its heading, its row of buttons, the names of its columns, and its songs. */
export const PLAYLIST_PANEL = {
  headingH: 104,
  actionsH: 40,
  columnsH: 20,
  rowH: 28,
  songs: 22,
  /** The room below the last song. */
  endH: 12,
  /** The bar with the playlist's name, which stays at the top once the heading has scrolled away. */
  pinnedH: 34,
} as const;

/** The height of all that the playlist's panel scrolls through. */
export const PLAYLIST_CONTENT_H =
  PLAYLIST_PANEL.headingH + PLAYLIST_PANEL.actionsH + PLAYLIST_PANEL.columnsH
  + PLAYLIST_PANEL.songs * PLAYLIST_PANEL.rowH + PLAYLIST_PANEL.endH;

/** How much of the scroll it takes for the pinned bar to show. */
const PINNED_FADE_H = 24;

/** One frame of the scene, each number from 0 to 1. */
export interface PlaylistReadSceneFrame {
  /** How far the tab of the playlist is open. */
  tab: number;
  /** How much of the playlist is read, which is also how far its list is scrolled. */
  read: number;
}

/** Where the parts of the playlist's panel stand at one moment, in logical pixels from the top of the panel. */
export interface PlaylistPanelScroll {
  /** How far the content is scrolled. */
  offset: number;
  /** How much the pinned bar shows, from 0 to 1. */
  pinned: number;
  /** The top of the names of the columns, which stop below the pinned bar. */
  columnsTop: number;
  thumbTop: number;
  thumbH: number;
}

/** The scene at `elapsed`. */
export function playlistReadSceneFrame(elapsed: number): PlaylistReadSceneFrame {
  const B = PLAYLIST_READ_BEATS;
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  return {
    tab: eased(B.opened, TAB_MS) * (1 - eased(B.closed, TAB_MS)),
    read: easeInOutSine(filmSpan(elapsed, B.readStart, B.readEnd)),
  };
}

/** The playlist's panel, `panelH` tall, once the `read` share of its scroll is done. */
export function playlistPanelScroll(read: number, panelH: number): PlaylistPanelScroll {
  const { headingH, actionsH, pinnedH } = PLAYLIST_PANEL;
  const offset = Math.max(0, PLAYLIST_CONTENT_H - panelH) * read;
  const thumbH = Math.min(panelH, (panelH * panelH) / PLAYLIST_CONTENT_H);
  return {
    offset,
    pinned: filmSpan(offset, headingH - PINNED_FADE_H, headingH),
    columnsTop: Math.max(pinnedH, headingH + actionsH - offset),
    thumbTop: (panelH - thumbH) * read,
    thumbH,
  };
}
