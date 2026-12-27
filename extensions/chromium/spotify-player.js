import { SPOTIFY_ACCESS } from "./music-access.js";
import { createMusicTab } from "./music-tab.js";
import { pageCoverId, pageMilliseconds, pageText } from "./page-values.js";
import {
  isSpotifyId,
  isSpotifyPage,
  spotifyPlaylistIdFromUrl,
  spotifyPlaylistUrl,
  trackIdFromUrl,
  trackUrl,
} from "./spotify-page.js";
import { raiseWindow, returnToTab, userWindowId } from "./tab-focus.js";

const MAX_PLAYLIST_SONGS = 5000;
const SONG_READ_LIMIT_MS = 20_000;
const PLAYLIST_OPEN_LIMIT_MS = 15_000;
const PLAYLIST_STALL_LIMIT_MS = 20_000;
/** How long a page may stay out of sight before the reading ends with what it has. */
const PLAYLIST_HIDDEN_LIMIT_MS = 180_000;
/** Steps that wait for one row before the reading goes on to the next missing one. */
const ROW_STEPS = 3;
/** The page may show its login button for a moment while it still loads the account. */
const SIGNED_OUT_STEPS = 3;
/** Steps with another list, such as one the user searches or sorts, before the reading ends. */
const CHANGED_LIST_STEPS = 3;

/** @type {import("./music-tab.js").MusicSite} */
const SPOTIFY = {
  service: "spotify",
  storageKey: "spotifyTab",
  portName: "spotify-tab",
  files: ["spotify-dom.js", "spotify-tab.js"],
  access: SPOTIFY_ACCESS,
  isMediaId: isSpotifyId,
  mediaUrl: trackUrl,
  mediaIdFromUrl: trackIdFromUrl,
  isSitePage: isSpotifyPage,
  userHost: "accounts.spotify.com",
  changesSongsInPage: true,
  movesOnAfterEnd: false,
  releaseMs: 500,
};

/**
 * Plays Spotify songs in the managed tab, and reads the names of songs and playlists that the user
 * adds. Reading opens one page at a time and waits between its steps, so it asks little of Spotify.
 *
 * @param {{ browser: typeof chrome, send: (message: Record<string, unknown>) => void, setTimer: typeof setTimeout, random: () => number }} options
 *   Browser API and the way to the app.
 */
export function createSpotifyPlayer({ browser, send, setTimer, random }) {
  const music = createMusicTab({ browser, site: SPOTIFY, send, setTimer });
  /**
   * The page that is open for reading. `stopped` is set when the app no longer wants the answer, and
   * `wake` ends the current wait.
   * @type {null | { requestId: unknown, url: string, tabId: number | null, returnTo: number | null, stopped: boolean, wake: () => void, finished: Promise<void> }}
   */
  let reading = null;

  /** Waits a random time within the bounds and returns how long that was. A stop ends the wait. */
  async function pause(current, fromMs, toMs) {
    const delay = Math.round(fromMs + random() * (toMs - fromMs));
    if (current.stopped) return delay;
    await new Promise((resolve) => {
      current.wake = resolve;
      setTimer(resolve, delay);
    });
    return delay;
  }

  function stopReading() {
    if (!reading) return;
    reading.stopped = true;
    reading.wake();
  }

  /** Runs one step of the page reader. Returns null while the page is not there yet. */
  async function runStep(tabId, func, args = []) {
    const target = { tabId };
    await browser.scripting.executeScript({ target, files: ["spotify-dom.js"], injectImmediately: true });
    const [result] = await browser.scripting.executeScript({ target, func, args, injectImmediately: true });
    return result?.result ?? null;
  }

  function readStep(tabId, func) {
    return runStep(tabId, func).catch(() => null);
  }

  async function read(requestId, url, task) {
    if (!(await browser.permissions.contains(SPOTIFY_ACCESS))) {
      send({ type: "read_failed", requestId, reason: "access" });
      return;
    }
    // A reading that was stopped is about to close its page.
    while (reading?.stopped) await reading.finished;
    if (reading) {
      send({ type: "read_failed", requestId, reason: "busy" });
      return;
    }
    let finish = () => undefined;
    const finished = new Promise((resolve) => {
      finish = resolve;
    });
    const current = { requestId, url, tabId: null, returnTo: null, stopped: false, wake: () => undefined, finished };
    reading = current;
    const result = await task(current).catch((error) => {
      console.warn("Ganbaru Spotify reading:", error);
      return { type: "read_failed", reason: "failed" };
    });
    if (current.tabId !== null) {
      await returnToTab(browser, current.tabId, current.returnTo);
      await browser.tabs.remove(current.tabId).catch(() => undefined);
    }
    reading = null;
    finish();
    if (!current.stopped && result) send({ ...result, requestId });
  }

  /** Reads one song in a hidden, muted tab, which never gets far enough to play. */
  async function readSong(mediaId, current) {
    // A second page that starts a song would stop the one that plays now.
    const audible = await browser.tabs.query({ url: SPOTIFY_ACCESS.origins, audible: true });
    if (music.isPlaying() || audible.length > 0) return { type: "read_failed", reason: "busy" };
    const created = await browser.tabs.create({ url: current.url, active: false });
    current.tabId = created.id;
    await browser.tabs.update(created.id, { muted: true });
    let waited = 0;
    let signedOutSteps = 0;
    let song = null;
    while (waited < SONG_READ_LIMIT_MS) {
      waited += await pause(current, 800, 1500);
      if (current.stopped) return null;
      const step = await readStep(created.id, () => globalThis.ganbaruSpotify.readSong());
      if (!step) continue;
      song = step.song ?? song;
      if (step.complete) break;
      signedOutSteps = step.signedOut ? signedOutSteps + 1 : 0;
      if (signedOutSteps >= SIGNED_OUT_STEPS) return { type: "read_failed", reason: "sign_in" };
    }
    const item = song && pageItem({ mediaId, ...song });
    return item ? { type: "song", item } : { type: "read_failed", reason: "not_found" };
  }

  /**
   * Reads a playlist in a tab in front, since the page draws its rows only while it is on screen.
   * Reading waits while the page is out of sight. The user gets what was read when it ends early.
   * Rows count only while they agree with those read before, so a list that the user searches or
   * sorts meanwhile is never taken for the whole playlist.
   */
  async function readPlaylist(requestId, playlistId, current) {
    await openInFront(current);
    const songs = new Map();
    const seen = new Set();
    let title = null;
    let imageId = null;
    let total = null;
    let end = null;
    let wanted = 0;
    let wantedSteps = 0;
    let openingMs = 0;
    let hiddenMs = 0;
    let stalledMs = 0;
    let signedOutSteps = 0;
    let changedSteps = 0;
    const lastRow = () => Math.min(total ?? 0, MAX_PLAYLIST_SONGS);
    while (end === null) {
      const waited = await pause(current, 1000, 2500);
      if (current.stopped) return null;
      const page = await browser.tabs.get(current.tabId).catch(() => null);
      if (page && total !== null && page.url && spotifyPlaylistIdFromUrl(page.url) !== playlistId) {
        // The user went on to another page here, so the tab is theirs now.
        current.tabId = null;
      }
      if (!page || current.tabId === null) {
        end = "closed";
        break;
      }
      const step = page.active
        ? await readStep(current.tabId, () => globalThis.ganbaruSpotify.readPlaylist())
        : null;
      if (current.stopped) return null;
      signedOutSteps = step?.signedOut ? signedOutSteps + 1 : 0;
      if (signedOutSteps >= SIGNED_OUT_STEPS) return { type: "read_failed", reason: "sign_in" };
      const before = seen.size;
      const listed = step !== null && step.total !== null;
      const changed = listed && listChanged(step, songs, total);
      if (listed) changedSteps = changed ? changedSteps + 1 : 0;
      if (listed && !changed) {
        title = pageText(step.title) ?? title;
        imageId = pageCoverId(step.imageId) ?? imageId;
        total = step.total;
        for (const row of step.rows) {
          if (seen.has(row.index) || row.index > lastRow()) continue;
          seen.add(row.index);
          const item = pageItem(row.item);
          if (item) songs.set(row.index, item);
        }
      }
      const grew = seen.size > before;
      const hidden = !grew && (!page.active || step?.drawn === false);
      hiddenMs = hidden ? hiddenMs + waited : 0;
      if (!hidden && total === null) openingMs += waited;
      if (!hidden && total !== null) stalledMs = grew ? 0 : stalledMs + waited;
      send({ type: "read_progress", requestId, read: songs.size, total: total === null ? null : lastRow(), hidden });
      if (total !== null && seen.size >= lastRow()) end = total > MAX_PLAYLIST_SONGS ? "limit" : "complete";
      else if (changedSteps >= CHANGED_LIST_STEPS) end = "changed";
      else if (hiddenMs >= PLAYLIST_HIDDEN_LIMIT_MS) end = "hidden";
      else if (stalledMs >= PLAYLIST_STALL_LIMIT_MS || openingMs >= PLAYLIST_OPEN_LIMIT_MS) end = "stalled";
      else if (!hidden && total !== null) {
        wantedSteps += 1;
        if (seen.has(wanted) || wantedSteps > ROW_STEPS || wanted === 0) {
          // A row that does not arrive waits until the rows after it are read.
          wanted = missingRow(seen, wanted, lastRow()) ?? missingRow(seen, 0, lastRow());
          wantedSteps = 0;
        }
        // The row before it is known, so it shows whether the list is still the same.
        const from = Math.max(1, wanted - 1);
        await runStep(current.tabId, (index) => globalThis.ganbaruSpotify.showPlaylistRow(index), [from])
          .catch(() => null);
      }
    }
    const items = [...songs].sort(([left], [right]) => left - right)
      .map(([, item]) => item)
      .slice(0, MAX_PLAYLIST_SONGS);
    if (items.length > 0) {
      // Rows without a song, such as podcast episodes, are not missing.
      return { type: "playlist", title, imageId, total: total - (seen.size - songs.size), items, end };
    }
    if (end === "hidden" || end === "closed") return { type: "read_failed", reason: end };
    return { type: "read_failed", reason: stalledMs >= PLAYLIST_STALL_LIMIT_MS ? "timeout" : "not_found" };
  }

  async function openInFront(current) {
    const windowId = await userWindowId(browser);
    if (windowId === null) {
      const opened = await browser.windows.create({ url: current.url, focused: true });
      current.tabId = opened.tabs[0].id;
      return;
    }
    const [previous] = await browser.tabs.query({ active: true, windowId });
    const created = await browser.tabs.create({ windowId, url: current.url, active: true });
    current.tabId = created.id;
    current.returnTo = previous?.id ?? null;
    // Some desktops refuse this, and then the app asks the user to bring the page into view.
    await raiseWindow(browser, windowId).catch(() => undefined);
  }

  return {
    /** @param {Record<string, unknown>} message Command of the app for Spotify. */
    handleCommand(message) {
      switch (message.type) {
        case "read_song":
          if (!isSpotifyId(message.mediaId)) return;
          void read(message.requestId, trackUrl(message.mediaId), (current) =>
            readSong(message.mediaId, current));
          break;
        case "read_playlist":
          if (!isSpotifyId(message.playlistId)) return;
          void read(message.requestId, spotifyPlaylistUrl(message.playlistId), (current) =>
            readPlaylist(message.requestId, message.playlistId, current));
          break;
        case "cancel_read":
          if (reading?.requestId === message.requestId) stopReading();
          break;
        default:
          music.handleCommand(message);
      }
    },

    appClosed() {
      stopReading();
      music.appClosed();
    },

    /** @param {number} tabId Tab that shows the page. @param {string} url Page URL. */
    ownsPage(tabId, url) {
      if (reading && (reading.tabId === null || reading.tabId === tabId) && samePage(url, reading.url)) return true;
      return music.ownsPage(tabId, url);
    },
  };
}

function samePage(url, expected) {
  const trackId = trackIdFromUrl(expected);
  if (trackId) return trackIdFromUrl(url) === trackId;
  return spotifyPlaylistIdFromUrl(url) === spotifyPlaylistIdFromUrl(expected);
}

/** Returns the first row after the given one that is not read yet, or null. */
function missingRow(seen, after, last) {
  for (let index = after + 1; index <= last; index += 1) {
    if (!seen.has(index)) return index;
  }
  return null;
}

/** Whether a page shows another list than the one read so far: a shorter one, or other songs in the same rows. */
function listChanged(step, songs, total) {
  if (songs.size === 0) return false;
  return step.total < total || step.rows.some(({ index, item }) => {
    const known = songs.get(index);
    return known !== undefined && isSpotifyId(item?.mediaId) && item.mediaId !== known.mediaId;
  });
}

/** Validates a song read from a page. Returns null for a row that is not a song. */
function pageItem(value) {
  const title = pageText(value?.title);
  if (!title || !isSpotifyId(value.mediaId)) return null;
  return {
    mediaId: value.mediaId,
    title,
    creator: pageText(value.creator),
    imageId: pageCoverId(value.imageId),
    durationMs: pageMilliseconds(value.durationMs),
  };
}
