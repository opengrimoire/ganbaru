import { YOUTUBE_ACCESS, YOUTUBE_ACCESS_PAGE } from "./youtube-access.js";
import {
  firstPlaylistVideo,
  isPlaylistId,
  isVideoId,
  pageText,
  playlistIdFromUrl,
  playlistUrl,
  readPlaylistPanel,
  videoIdFromUrl,
  watchUrl,
} from "./youtube-page.js";

const PROTOCOL_VERSION = 1;
const MANAGED_TAB_STORAGE_KEY = "youtubeTab";
const PLAYLIST_READ_TIMEOUT_MS = 20_000;
const TAB_STATUSES = new Set(["loading", "ready", "playing", "paused", "ended", "refused", "unavailable"]);
const CONSENT_HOST = "consent.youtube.com";

/**
 * Runs YouTube playback for the Ganbaru app in one pinned tab.
 *
 * The app sends commands over a native messaging port. The tab stays a normal YouTube page: the
 * script in it uses only the media element.
 *
 * @param {{ browser: typeof chrome, hostName: string, setTimer?: typeof setTimeout, clearTimer?: typeof clearTimeout }} options
 *   Browser API and native host name.
 */
export function createYouTubePlayer({
  browser,
  hostName,
  setTimer = (callback, delay) => setTimeout(callback, delay),
  clearTimer = (timer) => clearTimeout(timer),
}) {
  /** @type {{ kind: "closed" } | { kind: "connecting" | "open", port: chrome.runtime.Port }} */
  let connection = { kind: "closed" };
  /**
   * The last request of the app, kept so a closed tab can open again where it stopped. `opened`
   * tells whether the tab was sent to the video for this request.
   * @type {null | { session: string, generation: number, videoId: string, positionMs: number, playing: boolean, volume: number, muted: boolean, rate: number, sequence: number, opened: boolean, ended: boolean }}
   */
  let load = null;
  /**
   * @type {{ kind: "none" } | { kind: "opening", videoId: string } | { kind: "managed", tabId: number, videoId: string, played: boolean, returnTo: number | null, page: chrome.runtime.Port | null }}
   */
  let tab = { kind: "none" };
  /**
   * The page that asks for access to YouTube, while it is open.
   * @type {null | { tabId: number, returnTo: number | null }}
   */
  let accessPage = null;
  let signInRefusals = 0;
  /** Playlist pages that are open for reading, by playlist ID. */
  const readings = new Map();
  let work = Promise.resolve();

  /** Runs tab changes one after another, so a late answer never lands on a newer request. */
  function enqueue(task) {
    work = work.then(task).catch((error) => {
      console.warn("Ganbaru YouTube tab:", error);
    });
    return work;
  }

  function send(message) {
    if (connection.kind === "open") connection.port.postMessage(message);
  }

  function sendForLoad(message) {
    if (load) send({ ...message, session: load.session, generation: load.generation });
  }

  function sendState(status, details = {}) {
    if (!load) return;
    load.sequence += 1;
    sendForLoad({
      type: "state",
      sequence: load.sequence,
      videoId: load.videoId,
      status,
      positionMs: load.positionMs,
      durationMs: null,
      title: null,
      channel: null,
      ad: false,
      ...details,
    });
  }

  function postToPage(message) {
    if (tab.kind === "managed" && load) {
      tab.page?.postMessage({ ...message, generation: load.generation });
    }
  }

  async function remember() {
    if (tab.kind === "managed") {
      await browser.storage.session.set({
        [MANAGED_TAB_STORAGE_KEY]: { tabId: tab.tabId, videoId: tab.videoId, played: tab.played },
      });
    } else {
      await browser.storage.session.remove(MANAGED_TAB_STORAGE_KEY);
    }
  }

  /** Finds the tab of an earlier worker again, if it still shows the same video. */
  async function recoverTab() {
    if (tab.kind !== "none") return;
    const stored = (await browser.storage.session.get(MANAGED_TAB_STORAGE_KEY))[MANAGED_TAB_STORAGE_KEY];
    if (!Number.isInteger(stored?.tabId) || !isVideoId(stored.videoId)) return;
    const existing = await browser.tabs.get(stored.tabId).catch(() => null);
    if (videoIdFromUrl(existing?.url) !== stored.videoId) {
      await remember();
      return;
    }
    tab = {
      kind: "managed",
      tabId: stored.tabId,
      videoId: stored.videoId,
      played: stored.played === true,
      returnTo: null,
      page: null,
    };
  }

  async function forgetTab() {
    if (tab.kind === "managed") {
      tab.page?.postMessage({ type: "detach", pause: false });
      tab.page?.disconnect();
    }
    tab = { kind: "none" };
    if (load) load.opened = false;
    await remember();
  }

  function hasAccess() {
    return browser.permissions.contains(YOUTUBE_ACCESS);
  }

  /** Asks for access to YouTube on a page of the extension, since a browser wants a click for it. */
  async function openAccessPage() {
    if (accessPage) return;
    const url = browser.runtime.getURL(YOUTUBE_ACCESS_PAGE);
    const windowId = await userWindowId();
    if (windowId === null) {
      const opened = await browser.windows.create({ url, focused: false });
      accessPage = { tabId: opened.tabs[0].id, returnTo: null };
      return;
    }
    const [previous] = await browser.tabs.query({ active: true, windowId });
    const created = await browser.tabs.create({ windowId, url, active: true });
    accessPage = { tabId: created.id, returnTo: previous?.id ?? null };
  }

  async function closeAccessPage() {
    if (!accessPage) return;
    const { tabId, returnTo } = accessPage;
    accessPage = null;
    if (returnTo !== null) await activateInstead(tabId, returnTo);
    await browser.tabs.remove(tabId).catch(() => undefined);
  }

  /** Returns the window that the user used last, if YouTube can open there. */
  async function userWindowId() {
    const window = await browser.windows.getLastFocused({ windowTypes: ["normal"] }).catch(() => null);
    return typeof window?.id === "number" && !window.incognito ? window.id : null;
  }

  /** Opens the tab in front, since a browser loads no media in a hidden tab that never played any. */
  async function openTab(videoId) {
    tab = { kind: "opening", videoId };
    try {
      await createTab(videoId);
    } catch (error) {
      if (tab.kind === "opening") tab = { kind: "none" };
      if (load) load.opened = false;
      throw error;
    }
  }

  async function createTab(videoId) {
    const url = watchUrl(videoId);
    const windowId = await userWindowId();
    let created;
    let returnTo = null;
    if (windowId !== null) {
      const [previous] = await browser.tabs.query({ active: true, windowId });
      returnTo = previous?.id ?? null;
      // A restarted browser brings the pinned tab back, usually on the entry the app resumes.
      const pinned = await browser.tabs.query({ pinned: true, windowId });
      const restored = pinned.find((candidate) => candidate.url === url);
      created = restored
        ? await browser.tabs.update(restored.id, { url, active: true })
        : await browser.tabs.create({ windowId, url, active: true, pinned: true });
      if (returnTo === created.id) returnTo = null;
    } else {
      const opened = await browser.windows.create({ url, focused: false });
      created = opened.tabs[0];
    }
    tab = { kind: "managed", tabId: created.id, videoId, played: false, returnTo, page: null };
    await remember();
    await browser.tabs.update(created.id, { autoDiscardable: false });
    await injectPage(created.id);
  }

  /** Gives the window back to the tab the user had in front, unless they moved on already. */
  async function returnFocus() {
    if (tab.kind !== "managed" || tab.returnTo === null) return;
    const { tabId, returnTo } = tab;
    tab.returnTo = null;
    await activateInstead(tabId, returnTo);
  }

  /** Brings a tab back in place of one of the player, unless the user moved on already. */
  async function activateInstead(tabId, returnTo) {
    const current = await browser.tabs.get(tabId).catch(() => null);
    if (current?.active) await browser.tabs.update(returnTo, { active: true }).catch(() => undefined);
  }

  async function injectPage(tabId) {
    if (tab.kind !== "managed" || tab.tabId !== tabId || tab.page) return;
    const current = await browser.tabs.get(tabId).catch(() => null);
    if (videoIdFromUrl(current?.url) !== tab.videoId) return;
    await browser.scripting.executeScript({
      target: { tabId },
      files: ["youtube-tab.js"],
      injectImmediately: true,
    }).catch(() => undefined);
  }

  /** Sends the tab to the requested video. A paused request waits for its first play. */
  async function startLoad(request) {
    await recoverTab();
    if (load !== request) return;
    if (!request.playing) {
      if (tab.kind === "managed") {
        tab.page?.postMessage({ type: "detach", pause: true });
        tab.page = null;
      }
      sendState("ready");
      return;
    }
    if (!(await hasAccess())) {
      await openAccessPage();
      if (load === request) sendForLoad({ type: "attention", reason: "click" });
      return;
    }
    if (load !== request) return;
    request.opened = true;
    if (tab.kind !== "managed") {
      await openTab(request.videoId);
      return;
    }
    const { tabId } = tab;
    tab.videoId = request.videoId;
    tab.page = null;
    await remember();
    const url = watchUrl(request.videoId);
    const updated = await (tab.played ? browser.tabs.update(tabId, { url }) : openInFront(tabId, url))
      .catch(() => null);
    if (!updated) await openTab(request.videoId);
  }

  /** Shows the tab again, because its videos so far never played. */
  async function openInFront(tabId, url) {
    const { windowId } = await browser.tabs.get(tabId);
    const [previous] = await browser.tabs.query({ active: true, windowId });
    if (tab.kind === "managed" && previous && previous.id !== tabId) tab.returnTo = previous.id;
    return browser.tabs.update(tabId, { url, active: true });
  }

  /** Starts the current request, or continues it when the tab already has its video. */
  function requestStart() {
    const request = load;
    void enqueue(async () => {
      if (load !== request) return;
      if (request.opened) postToPage({ type: "play" });
      else await startLoad(request);
    });
  }

  function handleLoad(message) {
    load = {
      session: message.session,
      generation: message.generation,
      videoId: message.videoId,
      positionMs: message.positionMs,
      playing: message.autoplay,
      volume: message.volume,
      muted: message.muted,
      rate: message.rate,
      sequence: 0,
      opened: false,
      ended: false,
    };
    requestStart();
  }

  function handleCommand(message) {
    if (message.type === "load") {
      if (isVideoId(message.videoId)) handleLoad(message);
      return;
    }
    if (message.type === "read_playlist") {
      if (isPlaylistId(message.playlistId)) void readPlaylist(message.requestId, message.playlistId);
      return;
    }
    if (!load || message.session !== load.session || message.generation !== load.generation) return;
    switch (message.type) {
      case "play":
        load.playing = true;
        if (load.ended) {
          load.ended = false;
          load.opened = false;
          load.positionMs = 0;
        }
        requestStart();
        break;
      case "pause":
        load.playing = false;
        postToPage({ type: "pause" });
        if (tab.kind !== "managed" || !tab.page) sendState("paused");
        break;
      case "seek":
        load.positionMs = message.positionMs;
        postToPage({ type: "seek", positionMs: message.positionMs });
        break;
      case "settings":
        load.volume = message.volume;
        load.muted = message.muted;
        load.rate = message.rate;
        postToPage({
          type: "settings",
          volume: message.volume,
          muted: message.muted,
          rate: message.rate,
        });
        break;
      case "show":
        void enqueue(showTab);
        break;
      case "release":
        void enqueue(releaseTab);
        break;
    }
  }

  /** Shows the tab that waits for the user, which is the access page while it is open. */
  async function showTab() {
    const waiting = accessPage ?? (tab.kind === "managed" ? tab : null);
    if (!waiting) return;
    waiting.returnTo = null;
    const shown = await browser.tabs.update(waiting.tabId, { active: true });
    const window = await browser.windows.get(shown.windowId);
    // Focus alone leaves a minimized window minimized, and its tabs hidden.
    await browser.windows.update(window.id, {
      focused: true,
      ...(window.state === "minimized" ? { state: "normal" } : {}),
    });
  }

  async function releaseTab() {
    await closeAccessPage();
    await recoverTab();
    if (tab.kind !== "managed") return;
    const { tabId } = tab;
    await forgetTab();
    await browser.tabs.remove(tabId).catch(() => undefined);
  }

  function handlePageMessage(page, message) {
    if (tab.kind !== "managed" || tab.page !== page || !load) return;
    if (message?.generation !== load.generation) return;
    switch (message.type) {
      case "state":
        handlePageState(message);
        break;
      case "resumed":
        load.playing = true;
        sendForLoad({ type: "resumed" });
        break;
      case "attention":
        if (message.reason !== "click" && message.reason !== "hidden") return;
        sendForLoad({ type: "attention", reason: message.reason });
        void enqueue(returnFocus);
        break;
      case "sign_in":
        // One refused video may be age restricted, which this account cannot play. A second in a row
        // means the page wants the user.
        signInRefusals += 1;
        if (signInRefusals > 1) sendForLoad({ type: "attention", reason: "click" });
        else sendState("refused");
        void enqueue(returnFocus);
        break;
      case "left":
        void enqueue(leaveTab);
        break;
    }
  }

  function handlePageState(message) {
    if (!TAB_STATUSES.has(message.status) || message.videoId !== load.videoId) return;
    if (milliseconds(message.positionMs) !== null) load.positionMs = message.positionMs;
    if (message.status === "ended") load.ended = true;
    if (message.status === "playing") {
      load.playing = true;
      signInRefusals = 0;
      if (!tab.played) {
        tab.played = true;
        void enqueue(remember);
      }
    } else if (message.status === "paused") {
      load.playing = false;
    }
    sendState(message.status, {
      durationMs: milliseconds(message.durationMs),
      title: pageText(message.title),
      channel: pageText(message.channel),
      ad: message.ad === true,
    });
    if (message.status !== "loading") void enqueue(returnFocus);
  }

  /** Stops managing a tab that the user took over, and leaves the page alone. */
  async function leaveTab() {
    if (tab.kind !== "managed") return;
    await forgetTab();
    if (!load) return;
    load.playing = false;
    if (!load.ended) sendForLoad({ type: "closed" });
  }

  async function readPlaylist(requestId, playlistId) {
    if (!(await hasAccess())) {
      await enqueue(async () => {
        await openAccessPage();
        await showTab();
      });
      send({ type: "playlist_failed", requestId, reason: "access" });
      return;
    }
    if (readings.has(playlistId)) {
      send({ type: "playlist_failed", requestId, reason: "failed" });
      return;
    }
    const reading = { tabId: null, loaded: null };
    readings.set(playlistId, reading);
    let timer;
    const timeout = new Promise((resolve) => {
      timer = setTimer(() => resolve({ reason: "timeout" }), PLAYLIST_READ_TIMEOUT_MS);
    });
    const result = await Promise.race([
      readPlaylistPages(playlistId, reading).catch(() => ({ reason: "failed" })),
      timeout,
    ]);
    clearTimer(timer);
    if (reading.tabId !== null) await browser.tabs.remove(reading.tabId).catch(() => undefined);
    readings.delete(playlistId);
    if (result.playlist) send({ type: "playlist", requestId, ...result.playlist });
    else send({ type: "playlist_failed", requestId, reason: result.reason });
  }

  /** Reads a playlist from two pages of a tab that stays in the background, so nothing plays. */
  async function readPlaylistPages(playlistId, reading) {
    let loaded = pageLoaded(reading);
    const created = await browser.tabs.create({ url: playlistUrl(playlistId), active: false });
    reading.tabId = created.id;
    await loaded;
    const firstVideo = firstPlaylistVideo(await readPageData(created.id));
    if (!firstVideo) return { reason: "not_found" };
    loaded = pageLoaded(reading);
    await browser.tabs.update(created.id, { url: watchUrl(firstVideo, playlistId) });
    await loaded;
    const playlist = readPlaylistPanel(await readPageData(created.id));
    return playlist?.videos.length ? { playlist } : { reason: "not_found" };
  }

  function pageLoaded(reading) {
    return new Promise((resolve) => {
      reading.loaded = resolve;
    });
  }

  async function readPageData(tabId) {
    const [result] = await browser.scripting.executeScript({ target: { tabId }, func: pageDataText });
    if (typeof result?.result !== "string") return null;
    return JSON.parse(result.result);
  }

  function milliseconds(value) {
    return Number.isSafeInteger(value) && value >= 0 ? value : null;
  }

  /** Pauses the tab when the app is gone, so music never plays without its controls. */
  function closeConnection() {
    postToPage({ type: "pause" });
    connection = { kind: "closed" };
    load = null;
    void enqueue(closeAccessPage);
  }

  /** Reports that the user closed the access page, which declines the video like closing its tab. */
  function declineAccess() {
    accessPage = null;
    if (!load || load.opened) return;
    load.playing = false;
    sendForLoad({ type: "closed" });
  }

  browser.runtime.onConnect.addListener((page) => {
    if (page.name !== "youtube-tab") return;
    if (
      connection.kind !== "open"
      || !load
      || tab.kind !== "managed"
      || page.sender?.tab?.id !== tab.tabId
      || page.sender.frameId !== 0
      || page.sender.id !== browser.runtime.id
    ) {
      page.disconnect();
      return;
    }
    tab.page = page;
    page.onMessage.addListener((message) => handlePageMessage(page, message));
    page.onDisconnect.addListener(() => {
      if (tab.kind === "managed" && tab.page === page) tab.page = null;
    });
    postToPage({
      type: "load",
      videoId: load.videoId,
      positionMs: load.positionMs,
      playing: load.playing,
      volume: load.volume,
      muted: load.muted,
      rate: load.rate,
      played: tab.played,
    });
  });

  browser.webNavigation.onDOMContentLoaded.addListener((details) => {
    if (details.frameId !== 0) return;
    for (const [playlistId, reading] of readings) {
      // The page may load before the browser answers with the ID of its new tab.
      const opening = reading.tabId === null && playlistIdFromUrl(details.url) === playlistId;
      if (opening || reading.tabId === details.tabId) reading.loaded?.();
    }
  });

  browser.webNavigation.onCommitted.addListener((details) => {
    if (details.frameId !== 0 || tab.kind !== "managed" || tab.tabId !== details.tabId) return;
    // The script of the page before this one is gone, even if its port has not closed yet.
    tab.page = null;
    void enqueue(async () => {
      if (tab.kind !== "managed" || tab.tabId !== details.tabId) return;
      const current = await browser.tabs.get(details.tabId).catch(() => null);
      if (!current) return;
      if (videoIdFromUrl(current.url) === tab.videoId) {
        await injectPage(details.tabId);
      } else if (hostOf(current.url) === CONSENT_HOST) {
        sendForLoad({ type: "attention", reason: "click" });
        await returnFocus();
      } else if (!current.pendingUrl) {
        await leaveTab();
      }
    });
  });

  browser.webNavigation.onHistoryStateUpdated.addListener((details) => {
    if (details.frameId !== 0 || tab.kind !== "managed" || tab.tabId !== details.tabId) return;
    // After the end, the page moves to its next video by itself. The tab stays managed and paused.
    if (videoIdFromUrl(details.url) === tab.videoId || load?.ended) return;
    void enqueue(leaveTab);
  });

  browser.permissions.onAdded.addListener(() => {
    void enqueue(async () => {
      if (!accessPage || !(await hasAccess())) return;
      await closeAccessPage();
      if (load && !load.opened) requestStart();
    });
  });

  browser.tabs.onRemoved.addListener((tabId) => {
    if (accessPage?.tabId === tabId) {
      declineAccess();
      return;
    }
    if (tab.kind !== "managed" || tab.tabId !== tabId) return;
    void enqueue(async () => {
      if (tab.kind === "managed" && tab.tabId === tabId) await leaveTab();
    });
  });

  return {
    /** Connects to the app when it asks for a player. Safe to call on every state poll. */
    connect() {
      if (connection.kind !== "closed") return;
      const port = browser.runtime.connectNative(hostName);
      connection = { kind: "connecting", port };
      port.onMessage.addListener((message) => {
        if (connection.kind === "closed" || connection.port !== port) return;
        if (connection.kind === "connecting") {
          if (message?.type === "welcome") connection = { kind: "open", port };
          return;
        }
        if (message && typeof message === "object") handleCommand(message);
      });
      port.onDisconnect.addListener(() => {
        void browser.runtime.lastError;
        if (connection.kind !== "closed" && connection.port === port) closeConnection();
      });
      port.postMessage({
        type: "player_connect",
        protocol: PROTOCOL_VERSION,
        extensionVersion: browser.runtime.getManifest().version,
      });
    },

    /**
     * Returns whether a page is music that the app plays, so the blocker leaves it alone. Only the
     * managed tab on its own video, and pages open for reading a playlist, qualify.
     *
     * @param {number} tabId Tab that shows the page.
     * @param {string} url Page URL.
     * @returns {boolean} Whether the page belongs to the player.
     */
    ownsPage(tabId, url) {
      if (connection.kind !== "open") return false;
      const reading = readings.get(playlistIdFromUrl(url));
      if (reading && (reading.tabId === null || reading.tabId === tabId)) return true;
      const videoId = videoIdFromUrl(url);
      if (!videoId) return false;
      if (tab.kind === "opening") return tab.videoId === videoId;
      if (tab.kind !== "managed" || tab.tabId !== tabId) return false;
      return tab.videoId === videoId || load?.ended === true;
    },
  };
}

function hostOf(url) {
  try {
    return new URL(url).hostname;
  } catch {
    return null;
  }
}

/** Returns the data that YouTube embeds in its own page. Runs inside the page's tab. */
function pageDataText() {
  const prefix = "var ytInitialData = ";
  for (const script of document.scripts) {
    const text = script.textContent.trim();
    if (text.startsWith(prefix)) return text.slice(prefix.length).replace(/;$/, "");
  }
  return null;
}
