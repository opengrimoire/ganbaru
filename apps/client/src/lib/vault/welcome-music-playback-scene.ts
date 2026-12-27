/**
 * Timing for the scene that explains how online music plays: the extension's popup shows no session, a session starts and
 * the music opens in a pinned tab, the time runs fast to its end, and the tab closes. It has no pointer, since all of it
 * happens by itself. A frame is a pure function of the milliseconds elapsed since the scene started.
 */

import { easeInOutCubic, easeInOutSine, filmSpan } from "./welcome-film";

/** How long the tab takes to open and to close, and the session to show and to leave. */
const CHANGE_MS = 260;

/** The length of the session in the scene. */
export const MUSIC_PLAYBACK_SESSION_MS = 25 * 60_000;

/** Moments of the scene, in milliseconds from its start. */
export const MUSIC_PLAYBACK_BEATS = {
  sessionStart: 1500,
  tabOpened: 2100,
  /** Late enough after the tab opens for its mark to be noticed first. */
  soundStart: 3300,
  fastStart: 4600,
  sessionEnd: 8000,
  tabClosed: 8800,
  end: 9600,
} as const;

/** One frame of the scene. */
export interface MusicPlaybackSceneFrame {
  /** How far the popup shows the session instead of its absence, from 0 to 1. */
  session: number;
  /** What is left of the session, in milliseconds. */
  remainingMs: number;
  /** How far the sign of the faster time shows, from 0 to 1. */
  fast: number;
  /** How far the pinned tab is open, from 0 to 1. */
  tab: number;
  /** How far the tab shows the sign of sound instead of its mark, from 0 to 1. */
  sound: number;
}

/** The scene at `elapsed`. */
export function musicPlaybackSceneFrame(elapsed: number): MusicPlaybackSceneFrame {
  const B = MUSIC_PLAYBACK_BEATS;
  const eased = (start: number) => easeInOutCubic(filmSpan(elapsed, start, start + CHANGE_MS));
  const shown = (from: number, to: number) => eased(from) * (1 - eased(to));
  // The time runs as a real one until the fast part takes what is left of it.
  const real = Math.min(Math.max(0, elapsed - B.sessionStart), B.fastStart - B.sessionStart);
  const fast = easeInOutSine(filmSpan(elapsed, B.fastStart, B.sessionEnd));
  return {
    session: shown(B.sessionStart, B.sessionEnd),
    remainingMs: (MUSIC_PLAYBACK_SESSION_MS - real) * (1 - fast),
    fast: shown(B.fastStart, B.sessionEnd - CHANGE_MS),
    tab: shown(B.tabOpened, B.tabClosed),
    sound: shown(B.soundStart, B.sessionEnd),
  };
}

/** A time that is left as the popup writes it, such as `24:59`. */
export function formatSceneCountdown(remainingMs: number): string {
  const seconds = Math.ceil(remainingMs / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}
