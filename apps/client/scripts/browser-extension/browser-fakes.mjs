import { vi } from "vitest";

import { createMusicPlayer } from "../../../../extensions/chromium/music-player.js";

export const HOME_TAB = 1;

export function eventSource() {
  const listeners = new Set();
  return {
    addListener: (listener) => listeners.add(listener),
    fire: (...args) => {
      for (const listener of listeners) listener(...args);
    },
  };
}

export function fakePort(overrides = {}) {
  return {
    sent: [],
    postMessage(message) {
      this.sent.push(message);
    },
    disconnect: vi.fn(),
    onMessage: eventSource(),
    onDisconnect: eventSource(),
    ...overrides,
  };
}

/** Lets the queued tab work finish. */
export async function settle() {
  for (let turn = 0; turn < 50; turn += 1) await Promise.resolve();
}

/** A browser with one window, whose tabs commit each navigation at once. */
export function fakeBrowser() {
  const tabs = new Map([[HOME_TAB, { id: HOME_TAB, windowId: 1, url: "https://example.com/", active: true, pinned: false }]]);
  const stored = {};
  let nextTabId = 10;
  const nativePorts = [];
  const pageData = new Map();
  /** Arguments of the scripts that act on a page instead of reading it. */
  const scriptArgs = [];
  const onCommitted = eventSource();
  const onDOMContentLoaded = eventSource();
  const onRemoved = eventSource();
  const access = { granted: true };

  function activate(tab) {
    for (const other of tabs.values()) other.active = other === tab;
  }

  function navigate(tab, url) {
    tab.url = url;
    void Promise.resolve().then(() => {
      onCommitted.fire({ frameId: 0, tabId: tab.id, url });
      onDOMContentLoaded.fire({ frameId: 0, tabId: tab.id, url });
    });
  }

  const browser = {
    runtime: {
      id: "extension",
      getURL: (path) => `chrome-extension://extension/${path}`,
      lastError: undefined,
      onConnect: eventSource(),
      getManifest: () => ({ version: "9.9.9" }),
      connectNative: vi.fn(() => {
        const port = fakePort();
        nativePorts.push(port);
        return port;
      }),
    },
    permissions: {
      contains: vi.fn(async () => access.granted),
      onAdded: eventSource(),
      onRemoved: eventSource(),
    },
    storage: {
      session: {
        get: vi.fn(async (key) => ({ [key]: stored[key] })),
        set: vi.fn(async (values) => Object.assign(stored, values)),
        remove: vi.fn(async (key) => {
          delete stored[key];
        }),
      },
    },
    windows: {
      getLastFocused: vi.fn(async () => ({ id: 1, incognito: false })),
      create: vi.fn(async ({ url }) => ({ tabs: [await browser.tabs.create({ url, active: true })] })),
      get: vi.fn(async (windowId) => ({ id: windowId, state: "normal" })),
      update: vi.fn(async () => undefined),
    },
    tabs: {
      onRemoved,
      get: vi.fn(async (tabId) => {
        const tab = tabs.get(tabId);
        if (!tab) throw new Error("No tab");
        return { ...tab };
      }),
      query: vi.fn(async (query) =>
        [...tabs.values()].filter(
          (tab) =>
            (query.active === undefined || tab.active === query.active)
            && (query.pinned === undefined || tab.pinned === query.pinned)
            && (query.audible === undefined || (tab.audible ?? false) === query.audible)
            && (query.url === undefined || query.url.some((pattern) => tab.url.startsWith(pattern.slice(0, -1)))),
        )),
      create: vi.fn(async ({ url, active, pinned = false }) => {
        const tab = { id: nextTabId, windowId: 1, url: "", active: false, pinned };
        nextTabId += 1;
        tabs.set(tab.id, tab);
        if (active) activate(tab);
        navigate(tab, url);
        return { ...tab };
      }),
      update: vi.fn(async (tabId, changes) => {
        const tab = tabs.get(tabId);
        if (!tab) throw new Error("No tab");
        if (changes.active) activate(tab);
        if (changes.url) navigate(tab, changes.url);
        return { ...tab };
      }),
      remove: vi.fn(async (tabId) => {
        tabs.delete(tabId);
        onRemoved.fire(tabId);
      }),
    },
    scripting: {
      executeScript: vi.fn(async ({ target, func, args = [] }) => {
        if (!func) return [{}];
        if (args.length > 0) {
          scriptArgs.push(args);
          return [{ result: null }];
        }
        const data = pageData.get(tabs.get(target.tabId).url);
        if (data === undefined) return [{ result: null }];
        // The YouTube reader takes page data as text, and the Spotify reader takes read values.
        return [{ result: tabs.get(target.tabId).url.includes("youtube.com") ? JSON.stringify(data) : data }];
      }),
    },
    webNavigation: { onCommitted, onDOMContentLoaded, onHistoryStateUpdated: eventSource() },
  };
  return { browser, tabs, stored, nativePorts, pageData, scriptArgs, access };
}

export function setup() {
  const environment = fakeBrowser();
  const timers = [];
  const player = createMusicPlayer({
    browser: environment.browser,
    hostName: "host",
    setTimer: (callback) => timers.push(callback),
    clearTimer: () => undefined,
    random: () => 0,
  });

  function connectApp() {
    player.connect();
    const port = environment.nativePorts.at(-1);
    port.onMessage.fire({ type: "welcome" });
    port.sent.length = 0;
    return port;
  }

  function connectPage(tabId, name = "youtube-tab") {
    const page = fakePort({
      name,
      sender: { id: "extension", frameId: 0, tab: { id: tabId } },
    });
    environment.browser.runtime.onConnect.fire(page);
    return page;
  }

  return { ...environment, player, timers, connectApp, connectPage };
}

