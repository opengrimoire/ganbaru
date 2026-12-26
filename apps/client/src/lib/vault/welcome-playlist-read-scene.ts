/**
 * Timing for the scene that explains how the songs of a Spotify playlist are read: the playlist opens in a new tab of the
 * browser, its page scrolls while its songs are read, the tab closes, and the songs show in Ganbaru. It has no pointer,
 * since all of it happens by itself. A frame is a pure function of the milliseconds elapsed since the scene started.
 */

import { easeInOutCubic, easeInOutSine, filmSpan } from "./welcome-film";

/** How long the tab takes to open and to close, and the songs to show in Ganbaru. */
const TAB_MS = 240;
const RESULT_MS = 320;

/** Moments of the scene, in milliseconds from its start. */
export const PLAYLIST_READ_BEATS = {
  opened: 900,
  readStart: 1700,
  readEnd: 4400,
  closed: 4900,
  result: 5400,
  end: 6900,
} as const;

/** How many songs the drawn playlist has. */
export const PLAYLIST_READ_SONGS = 12;

/** One frame of the scene, each number from 0 to 1. */
export interface PlaylistReadSceneFrame {
  /** How far the tab of the playlist is open. */
  tab: number;
  /** How much of the playlist is read, which is also how far its page is scrolled. */
  read: number;
  /** How far the songs show in Ganbaru. */
  result: number;
}

/** The scene at `elapsed`. */
export function playlistReadSceneFrame(elapsed: number): PlaylistReadSceneFrame {
  const B = PLAYLIST_READ_BEATS;
  const eased = (start: number, length: number) => easeInOutCubic(filmSpan(elapsed, start, start + length));
  return {
    tab: eased(B.opened, TAB_MS) * (1 - eased(B.closed, TAB_MS)),
    read: easeInOutSine(filmSpan(elapsed, B.readStart, B.readEnd)),
    result: eased(B.result, RESULT_MS),
  };
}

/** How far the song at `index` is marked as read, from 0 to 1. */
export function playlistReadSong(read: number, index: number): number {
  return Math.min(1, Math.max(0, read * PLAYLIST_READ_SONGS - index));
}
