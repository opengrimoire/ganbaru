import { pageCoverId, pageMilliseconds, pageText } from "./page-values.js";
import { returnToTab, userWindowId } from "./tab-focus.js";

const TAB_STATUSES = new Set(["loading", "ready", "playing", "paused", "ended", "refused", "unavailable"]);

/**
 * What differs between the sites that play music.
 *
 * @typedef {object} MusicSite
 * @property {"youtube" | "spotify"} service Name in messages of the app.
 * @property {string} storageKey Session storage key of the managed tab.
 * @property {string} portName Name of the port that the page script opens.
 * @property {string[]} files Scripts of the page, in order.
 * @property {chrome.permissions.Permissions} access Site access that the tab needs.
 * @property {(value: unknown) => value is string} isMediaId
 * @property {(mediaId: string) => string} mediaUrl
 * @property {(url: unknown) => string | null} mediaIdFromUrl
 * @property {(url: unknown) => boolean} isSitePage
 * @property {string} userHost Host where the site sends a person who must answer something first.
 * @property {boolean} changesSongsInPage Whether the page script opens the next song in the same
 *   page. The person may then also look around in the page while a song plays.
 * @property {boolean} movesOnAfterEnd Whether the page goes to a song of its own after the end.
 * @property {number} releaseMs Time the page needs to put its own settings back before it closes.
 */

/**
 * Runs the music of one site for the Ganbaru app in one pinned tab. The tab stays a normal page of
 * the site, and the script in it uses only the page's own player.
 *
 * @param {{ browser: typeof chrome, site: MusicSite, send: (message: Record<string, unknown>) => void, setTimer: typeof setTimeout }} options
 *   Browser API, the site, and the way to the app.
 */
export function createMusicTab({ browser, site, send, setTimer }) {
  /**
   * The last request of the app, kept so a closed tab can open again where it stopped. `opened`
   * tells whether the tab was sent to the song for this request.
   * @type {null | { session: string, generation: number, mediaId: string, positionMs: number, playing: boolean, volume: number, muted: boolean, rate: number, sequence: number, opened: boolean, ended: boolean }}
   */
  let load = null;
  /**
   * `awaitingUser` is set while the site shows a page that only the person can answer. `leaving`
   * holds the songs that the page may still show while it waits to open the current one.
   * @type {{ kind: "none" } | { kind: "opening", mediaId: string } | { kind: "managed", tabId: number, mediaId: string, played: boolean, returnTo: number | null, awaitingUser: boolean, leaving: string[], page: chrome.runtime.Port | null }}
   */
  let tab = { kind: "none" };
  let signInRefusals = 0;
  let work = Promise.resolve();

  /** Runs tab changes one after another, so a late answer never lands on a newer request. */
  function enqueue(task) {
    work = work.then(task).catch((error) => {
      console.warn(`Ganbaru ${site.service} tab:`, error);
    });
    return work;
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
      mediaId: load.mediaId,
      status,
      positionMs: load.positionMs,
      durationMs: null,
      title: null,
      creator: null,
      imageId: null,
      ad: false,
      ...details,
    });
  }

  /** The page that plays the current request, if any. */
  function currentPage() {
    return tab.kind === "managed" && load?.opened ? tab.page : null;
  }

  function postToPage(message) {
    currentPage()?.postMessage({ ...message, generation: load.generation });
  }

  function postLoad() {
    postToPage({
      type: "load",
      mediaId: load.mediaId,
      positionMs: load.positionMs,
      playing: load.playing,
      volume: load.volume,
      muted: load.muted,
      rate: load.rate,
      played: tab.played,
    });
  }

  /** Pauses the page and takes its song away, so it reports nothing until the next load. */
  function detachPage() {
    if (tab.kind === "managed") tab.page?.postMessage({ type: "detach", pause: true });
  }

  async function remember() {
    if (tab.kind === "managed") {
      await browser.storage.session.set({
        [site.storageKey]: { tabId: tab.tabId, mediaId: tab.mediaId, played: tab.played },
      });
    } else {
      await browser.storage.session.remove(site.storageKey);
    }
  }

  /** Whether the managed tab may stay on this page. */
  function belongsToTab(url, mediaId) {
    return site.changesSongsInPage ? site.isSitePage(url) : site.mediaIdFromUrl(url) === mediaId;
  }

  /** Finds the tab of an earlier worker again, if it still shows the same music. */
  async function recoverTab() {
    if (tab.kind !== "none") return;
    const stored = (await browser.storage.session.get(site.storageKey))[site.storageKey];
    if (!Number.isInteger(stored?.tabId) || !site.isMediaId(stored.mediaId)) return;
    const existing = await browser.tabs.get(stored.tabId).catch(() => null);
    if (!belongsToTab(existing?.url, stored.mediaId)) {
      await remember();
      return;
    }
    tab = managedTab(stored.tabId, stored.mediaId, { played: stored.played === true });
  }

  function managedTab(tabId, mediaId, details = {}) {
    return { kind: "managed", tabId, mediaId, played: false, returnTo: null, awaitingUser: false, leaving: [], page: null, ...details };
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
    return browser.permissions.contains(site.access);
  }

  /** Opens the tab in front, since a browser loads no media in a hidden tab that never played any. */
  async function openTab(mediaId) {
    tab = { kind: "opening", mediaId };
    try {
      await createTab(mediaId);
    } catch (error) {
      if (tab.kind === "opening") tab = { kind: "none" };
      if (load) load.opened = false;
      throw error;
    }
  }

  async function createTab(mediaId) {
    const url = site.mediaUrl(mediaId);
    const windowId = await userWindowId(browser);
    let created;
    let returnTo = null;
    if (windowId !== null) {
      const [previous] = await browser.tabs.query({ active: true, windowId });
      returnTo = previous?.id ?? null;
      // A restarted browser brings the pinned tab back, usually on the entry the app resumes.
      const pinned = await browser.tabs.query({ pinned: true, windowId });
      const restored = pinned.find((candidate) => site.mediaIdFromUrl(candidate.url) === mediaId);
      created = restored
        ? await browser.tabs.update(restored.id, { url, active: true })
        : await browser.tabs.create({ windowId, url, active: true, pinned: true });
      if (returnTo === created.id) returnTo = null;
    } else {
      const opened = await browser.windows.create({ url, focused: false });
      created = opened.tabs[0];
    }
    tab = managedTab(created.id, mediaId, { returnTo });
    await remember();
    await browser.tabs.update(created.id, { autoDiscardable: false });
    await injectPage(created.id);
  }

  async function returnFocus() {
    if (tab.kind !== "managed") return;
    const { tabId, returnTo } = tab;
    tab.returnTo = null;
    await returnToTab(browser, tabId, returnTo);
  }

  async function injectPage(tabId) {
    if (tab.kind !== "managed" || tab.tabId !== tabId || tab.page) return;
    const current = await browser.tabs.get(tabId).catch(() => null);
    if (!belongsToTab(current?.url, tab.mediaId)) return;
    await browser.scripting.executeScript({
      target: { tabId },
      files: site.files,
      injectImmediately: true,
    }).catch(() => undefined);
  }

  /**
   * Sends the tab to the requested song. A paused request waits for its first play, and a request
   * without access waits until the user turns the site on in the popup.
   */
  async function startLoad(request) {
    await recoverTab();
    if (load !== request) return;
    if (!request.playing) {
      detachPage();
      sendState("ready");
      return;
    }
    if (!(await hasAccess())) {
      if (load === request) sendForLoad({ type: "attention", reason: "access" });
      return;
    }
    if (load !== request) return;
    request.opened = true;
    if (tab.kind !== "managed") {
      await openTab(request.mediaId);
      return;
    }
    const previousMediaId = tab.mediaId;
    tab.mediaId = request.mediaId;
    if (site.changesSongsInPage && tab.page && tab.played) {
      tab.leaving.push(previousMediaId);
      postLoad();
      await remember();
      return;
    }
    await settlePage();
    if (load !== request) return;
    if (tab.kind !== "managed") {
      await openTab(request.mediaId);
      return;
    }
    const { tabId } = tab;
    tab.page = null;
    tab.awaitingUser = false;
    await remember();
    const url = site.mediaUrl(request.mediaId);
    const updated = await (tab.played ? browser.tabs.update(tabId, { url }) : openInFront(tabId, url))
      .catch(() => null);
    if (!updated) await openTab(request.mediaId);
  }

  /** Shows the tab again, because its songs so far never played. */
  async function openInFront(tabId, url) {
    const { windowId } = await browser.tabs.get(tabId);
    const [previous] = await browser.tabs.query({ active: true, windowId });
    if (tab.kind === "managed" && previous && previous.id !== tabId) tab.returnTo = previous.id;
    return browser.tabs.update(tabId, { url, active: true });
  }

  /** Starts the current request, or continues it when the tab already has its song. */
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
      mediaId: message.mediaId,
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

  async function showTab() {
    if (tab.kind !== "managed") return;
    tab.returnTo = null;
    const shown = await browser.tabs.update(tab.tabId, { active: true });
    const window = await browser.windows.get(shown.windowId);
    // Focus alone leaves a minimized window minimized, and its tabs hidden.
    await browser.windows.update(window.id, {
      focused: true,
      ...(window.state === "minimized" ? { state: "normal" } : {}),
    });
  }

  /** Gives a page that is about to go away the time to put its own settings back. */
  async function settlePage() {
    if (tab.kind !== "managed" || !tab.page || site.releaseMs === 0) return;
    detachPage();
    await new Promise((resolve) => {
      setTimer(resolve, site.releaseMs);
    });
  }

  async function releaseTab() {
    await recoverTab();
    if (tab.kind !== "managed") return;
    const { tabId } = tab;
    await settlePage();
    if (tab.kind !== "managed") return;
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
    if (!TAB_STATUSES.has(message.status) || message.mediaId !== load.mediaId) return;
    const positionMs = pageMilliseconds(message.positionMs);
    if (positionMs !== null) load.positionMs = positionMs;
    if (message.status === "ended") load.ended = true;
    if (message.status === "playing") {
      load.playing = true;
      signInRefusals = 0;
      tab.leaving = [];
      if (!tab.played) {
        tab.played = true;
        void enqueue(remember);
      }
    } else if (message.status === "paused") {
      load.playing = false;
    }
    sendState(message.status, {
      durationMs: pageMilliseconds(message.durationMs),
      title: pageText(message.title),
      creator: pageText(message.creator),
      imageId: pageCoverId(message.imageId),
      ad: message.ad === true,
    });
    if (message.status !== "loading") void enqueue(returnFocus);
  }

  /** Stops managing a tab that the user took over, and leaves the page alone. */
  async function leaveTab() {
    if (tab.kind !== "managed") return;
    await forgetTab();
    reportClosed();
  }

  function reportClosed() {
    if (!load) return;
    load.playing = false;
    if (!load.ended) sendForLoad({ type: "closed" });
  }

  /** Closes the tab after the user turned the site off, since its page can no longer be controlled. */
  async function loseAccess() {
    if (await hasAccess()) return;
    await releaseTab();
    reportClosed();
  }

  browser.runtime.onConnect.addListener((page) => {
    if (page.name !== site.portName) return;
    if (
      !load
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
    if (load.opened) postLoad();
  });

  browser.webNavigation.onCommitted.addListener((details) => {
    if (details.frameId !== 0 || tab.kind !== "managed" || tab.tabId !== details.tabId) return;
    // The script of the page before this one is gone, even if its port has not closed yet.
    tab.page = null;
    void enqueue(async () => {
      if (tab.kind !== "managed" || tab.tabId !== details.tabId) return;
      const current = await browser.tabs.get(details.tabId).catch(() => null);
      if (!current) return;
      if (belongsToTab(current.url, tab.mediaId)) {
        tab.awaitingUser = false;
        await injectPage(details.tabId);
      } else if (hostOf(current.url) === site.userHost) {
        tab.awaitingUser = true;
        sendForLoad({ type: "attention", reason: "click" });
        await returnFocus();
      } else if (!current.pendingUrl && !tab.awaitingUser) {
        await leaveTab();
      }
    });
  });

  browser.webNavigation.onHistoryStateUpdated.addListener((details) => {
    if (details.frameId !== 0 || tab.kind !== "managed" || tab.tabId !== details.tabId) return;
    if (belongsToTab(details.url, tab.mediaId)) return;
    // After the end, the page moves to its next song by itself. The tab stays managed and paused.
    if (site.movesOnAfterEnd && load?.ended) return;
    void enqueue(leaveTab);
  });

  browser.permissions.onAdded.addListener(() => {
    if (!load || load.opened) return;
    if (load.playing) requestStart();
    else sendState("ready");
  });

  browser.permissions.onRemoved.addListener(() => {
    void enqueue(loseAccess);
  });

  browser.tabs.onRemoved.addListener((tabId) => {
    if (tab.kind !== "managed" || tab.tabId !== tabId) return;
    void enqueue(async () => {
      if (tab.kind === "managed" && tab.tabId === tabId) await leaveTab();
    });
  });

  return {
    /** @param {Record<string, unknown>} message Playback command of the app for this site. */
    handleCommand(message) {
      if (message.type === "load") {
        if (site.isMediaId(message.mediaId)) handleLoad(message);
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
          if (currentPage()) postToPage({ type: "pause" });
          else sendState("paused");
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
    },

    /** Pauses the tab when the app is gone, so music never plays without its controls. */
    appClosed() {
      detachPage();
      load = null;
    },

    /** Whether the tab plays or is about to, so nothing else may use the player of the site. */
    isPlaying: () => load?.playing === true && load.opened,

    /**
     * Whether a page is the song that the app plays, so the blocker leaves it alone.
     *
     * @param {number} tabId Tab that shows the page.
     * @param {string} url Page URL.
     */
    ownsPage(tabId, url) {
      const mediaId = site.mediaIdFromUrl(url);
      if (!mediaId) return false;
      if (tab.kind === "opening") return tab.mediaId === mediaId;
      if (tab.kind !== "managed" || tab.tabId !== tabId) return false;
      if (tab.mediaId === mediaId || tab.leaving.includes(mediaId)) return true;
      return site.movesOnAfterEnd && load?.ended === true;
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
