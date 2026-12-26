import { describe, expect, it, vi } from "vitest";

import { withYouTubeAccess } from "../../../../extensions/chromium/youtube-access.js";
import { createYouTubePlayer } from "../../../../extensions/chromium/youtube-player.js";
import { playlistUrl, watchUrl } from "../../../../extensions/chromium/youtube-page.js";

const VIDEO = "dQw4w9WgXcQ";
const NEXT_VIDEO = "jNQXAC9IVRw";
const HOME_TAB = 1;

function eventSource() {
  const listeners = new Set();
  return {
    addListener: (listener) => listeners.add(listener),
    fire: (...args) => {
      for (const listener of listeners) listener(...args);
    },
  };
}

function fakePort(overrides = {}) {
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
async function settle() {
  for (let turn = 0; turn < 50; turn += 1) await Promise.resolve();
}

/** A browser with one window, whose tabs commit each navigation at once. */
function fakeBrowser() {
  const tabs = new Map([[HOME_TAB, { id: HOME_TAB, windowId: 1, url: "https://example.com/", active: true, pinned: false }]]);
  const stored = {};
  let nextTabId = 10;
  const nativePorts = [];
  const pageData = new Map();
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
            && (query.pinned === undefined || tab.pinned === query.pinned),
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
      executeScript: vi.fn(async ({ target, func }) => {
        if (!func) return [{}];
        const data = pageData.get(tabs.get(target.tabId).url);
        return [{ result: data === undefined ? null : JSON.stringify(data) }];
      }),
    },
    webNavigation: { onCommitted, onDOMContentLoaded, onHistoryStateUpdated: eventSource() },
  };
  return { browser, tabs, stored, nativePorts, pageData, access };
}

function setup() {
  const environment = fakeBrowser();
  const timers = [];
  const player = createYouTubePlayer({
    browser: environment.browser,
    hostName: "host",
    setTimer: (callback) => timers.push(callback),
    clearTimer: () => undefined,
  });

  function connectApp() {
    player.connect();
    const port = environment.nativePorts.at(-1);
    port.onMessage.fire({ type: "welcome" });
    port.sent.length = 0;
    return port;
  }

  function connectPage(tabId) {
    const page = fakePort({
      name: "youtube-tab",
      sender: { id: "extension", frameId: 0, tab: { id: tabId } },
    });
    environment.browser.runtime.onConnect.fire(page);
    return page;
  }

  return { ...environment, player, timers, connectApp, connectPage };
}

function loadCommand(overrides = {}) {
  return {
    type: "load",
    service: "youtube",
    session: "session",
    generation: 1,
    mediaId: VIDEO,
    positionMs: 0,
    autoplay: true,
    volume: 0.5,
    muted: false,
    rate: 1,
    ...overrides,
  };
}

function command(type, overrides = {}) {
  return { type, service: "youtube", session: "session", generation: 1, ...overrides };
}

function pageState(status, overrides = {}) {
  return {
    type: "state",
    generation: 1,
    videoId: VIDEO,
    status,
    positionMs: 1000,
    durationMs: 200_000,
    title: "Song",
    channel: "Artist",
    ad: false,
    ...overrides,
  };
}

function managedTab(tabs) {
  return [...tabs.values()].find((tab) => tab.id !== HOME_TAB);
}

async function playing() {
  const context = setup();
  const app = context.connectApp();
  app.onMessage.fire(loadCommand());
  await settle();
  const tab = managedTab(context.tabs);
  const page = context.connectPage(tab.id);
  page.onMessage.fire(pageState("playing"));
  await settle();
  return { ...context, app, tab, page };
}

describe("YouTube player connection", () => {
  it("opens one connection and ignores commands before the app accepts it", async () => {
    const { player, nativePorts, tabs } = setup();
    player.connect();
    player.connect();
    expect(nativePorts).toHaveLength(1);
    expect(nativePorts[0].sent).toEqual([
      { type: "player_connect", protocol: 2, extensionVersion: "9.9.9" },
    ]);
    nativePorts[0].onMessage.fire(loadCommand());
    await settle();
    expect(tabs.size).toBe(1);
  });

  it("connects again after the app refused or closed", () => {
    const { player, nativePorts } = setup();
    player.connect();
    nativePorts[0].onMessage.fire({ type: "rejected", reason: "busy" });
    nativePorts[0].onDisconnect.fire();
    player.connect();
    expect(nativePorts).toHaveLength(2);
  });

  it("pauses the tab when the app is gone", async () => {
    const { app, page } = await playing();
    app.onDisconnect.fire();
    expect(page.sent.at(-1)).toEqual({ type: "pause", generation: 1 });
  });
});

describe("YouTube player tab", () => {
  it("shows a new tab until the video plays, then returns to the tab the user had", async () => {
    const context = setup();
    const app = context.connectApp();
    app.onMessage.fire(loadCommand({ positionMs: 5000 }));
    await settle();
    const tab = managedTab(context.tabs);
    expect(tab).toMatchObject({ url: watchUrl(VIDEO), pinned: true, active: true });
    const page = context.connectPage(tab.id);
    expect(page.sent).toEqual([
      {
        type: "load",
        generation: 1,
        videoId: VIDEO,
        positionMs: 5000,
        playing: true,
        volume: 0.5,
        muted: false,
        rate: 1,
        played: false,
      },
    ]);
    page.onMessage.fire(pageState("loading"));
    await settle();
    expect(tab.active).toBe(true);
    page.onMessage.fire(pageState("playing"));
    await settle();
    expect(context.tabs.get(HOME_TAB).active).toBe(true);
    expect(app.sent.at(-1)).toMatchObject({ type: "state", session: "session", sequence: 2, status: "playing" });
  });

  it("leaves the focus alone when the user moved on by themselves", async () => {
    const context = setup();
    context.connectApp().onMessage.fire(loadCommand());
    await settle();
    const tab = managedTab(context.tabs);
    const page = context.connectPage(tab.id);
    const other = await context.browser.tabs.create({ url: "https://example.org/", active: true });
    page.onMessage.fire(pageState("playing"));
    await settle();
    expect(context.tabs.get(other.id).active).toBe(true);
  });

  it("reuses the tab for the next song without showing it", async () => {
    const { app, tabs, tab } = await playing();
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    expect(tabs.size).toBe(2);
    expect(tab).toMatchObject({ url: watchUrl(NEXT_VIDEO), active: false });
  });

  it("shows the tab again for the next song when the first one never played", async () => {
    const context = setup();
    const app = context.connectApp();
    app.onMessage.fire(loadCommand());
    await settle();
    const tab = managedTab(context.tabs);
    context.connectPage(tab.id).onMessage.fire(pageState("unavailable"));
    await settle();
    expect(context.tabs.get(HOME_TAB).active).toBe(true);
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    expect(tab).toMatchObject({ url: watchUrl(NEXT_VIDEO), active: true });
    const page = context.connectPage(tab.id);
    expect(page.sent[0].played).toBe(false);
    page.onMessage.fire(pageState("playing", { generation: 2, videoId: NEXT_VIDEO }));
    await settle();
    expect(context.tabs.get(HOME_TAB).active).toBe(true);
    expect(context.stored.youtubeTab.played).toBe(true);
  });

  it("touches no other tab when its own closes while it is brought to the front", async () => {
    const context = setup();
    const app = context.connectApp();
    app.onMessage.fire(loadCommand());
    await settle();
    const tab = managedTab(context.tabs);
    context.browser.tabs.query.mockImplementationOnce(async () => {
      await context.browser.tabs.remove(tab.id);
      return [{ id: HOME_TAB }];
    });
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    expect(context.tabs.get(HOME_TAB).url).toBe("https://example.com/");
    expect(context.browser.tabs.update.mock.calls.every(([tabId]) => Number.isInteger(tabId))).toBe(true);
  });

  it.each([
    ["restores a minimized window", "minimized", { focused: true, state: "normal" }],
    ["keeps the size of an open window", "maximized", { focused: true }],
  ])("%s when the user asks for the tab", async (_, state, changes) => {
    const { app, browser, tab } = await playing();
    browser.windows.get.mockResolvedValueOnce({ id: 1, state });
    app.onMessage.fire(command("show"));
    await settle();
    expect(tab.active).toBe(true);
    expect(browser.windows.update).toHaveBeenLastCalledWith(1, changes);
  });

  it("ignores reports of the song before the current one", async () => {
    const { app, page } = await playing();
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    app.sent.length = 0;
    page.onMessage.fire(pageState("ended"));
    expect(app.sent).toEqual([]);
  });

  it("opens no tab for a paused load until the first play", async () => {
    const { connectApp, tabs } = setup();
    const app = connectApp();
    app.onMessage.fire(loadCommand({ autoplay: false, positionMs: 7000 }));
    await settle();
    expect(tabs.size).toBe(1);
    expect(app.sent).toEqual([expect.objectContaining({ status: "ready", positionMs: 7000 })]);
    app.onMessage.fire(command("play"));
    await settle();
    expect(managedTab(tabs).url).toBe(watchUrl(VIDEO));
  });

  it("pauses the song before a paused load", async () => {
    const { app, page } = await playing();
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO, autoplay: false }));
    await settle();
    expect(page.sent.at(-1)).toEqual({ type: "detach", pause: true });
  });

  it("does not navigate twice when play follows a load at once", async () => {
    const { connectApp, browser, tabs } = setup();
    const app = connectApp();
    app.onMessage.fire(loadCommand());
    app.onMessage.fire(command("pause"));
    app.onMessage.fire(command("play"));
    await settle();
    expect(tabs.size).toBe(2);
    expect(browser.tabs.create).toHaveBeenCalledTimes(1);
    expect(browser.tabs.update.mock.calls.filter(([, changes]) => changes.url)).toEqual([]);
  });

  it("reports a closed tab once and opens it again at the kept position", async () => {
    const { app, browser, tab, tabs, connectPage } = await playing();
    app.sent.length = 0;
    await browser.tabs.remove(tab.id);
    await settle();
    expect(app.sent).toEqual([{ type: "closed", service: "youtube", session: "session", generation: 1 }]);
    app.onMessage.fire(command("play"));
    await settle();
    const reopened = managedTab(tabs);
    expect(connectPage(reopened.id).sent[0]).toMatchObject({ positionMs: 1000, playing: true });
  });

  it("lets go of a tab that the user takes to another video", async () => {
    const { app, browser, tab, tabs, page } = await playing();
    app.sent.length = 0;
    await browser.tabs.update(tab.id, { url: watchUrl(NEXT_VIDEO) });
    await settle();
    expect(app.sent).toEqual([{ type: "closed", service: "youtube", session: "session", generation: 1 }]);
    expect(tabs.has(tab.id)).toBe(true);
    expect(page.sent.some((message) => message.type === "pause")).toBe(false);
  });

  it("closes the tab on release without reporting it as closed", async () => {
    const { app, tabs } = await playing();
    app.sent.length = 0;
    app.onMessage.fire(command("release"));
    await settle();
    expect(tabs.size).toBe(1);
    expect(app.sent).toEqual([]);
  });

  it("finds its tab again after the worker restarted", async () => {
    const context = setup();
    const tab = await context.browser.tabs.create({ url: watchUrl(VIDEO), pinned: true });
    context.stored.youtubeTab = { tabId: tab.id, videoId: VIDEO, played: true };
    context.connectApp().onMessage.fire(loadCommand({ mediaId: NEXT_VIDEO }));
    await settle();
    expect(context.tabs.size).toBe(2);
    expect(context.tabs.get(tab.id).url).toBe(watchUrl(NEXT_VIDEO));
  });

  it("asks for the user when YouTube wants a sign-in for two songs in a row", async () => {
    const { app, page, connectPage, tab } = await playing();
    app.sent.length = 0;
    page.onMessage.fire({ type: "sign_in", generation: 1 });
    expect(app.sent.at(-1)).toMatchObject({ type: "state", status: "refused" });
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    connectPage(tab.id).onMessage.fire({ type: "sign_in", generation: 2 });
    expect(app.sent.at(-1)).toEqual({
      type: "attention",
      service: "youtube",
      reason: "click",
      session: "session",
      generation: 2,
    });
  });

  it("refuses a page script from any other tab", async () => {
    const { connectPage } = await playing();
    const stranger = connectPage(HOME_TAB);
    expect(stranger.disconnect).toHaveBeenCalled();
    expect(stranger.sent).toEqual([]);
  });
});

describe("YouTube pages the blocker leaves alone", () => {
  it("covers only the managed tab on its own song", async () => {
    const { player, tab } = await playing();
    expect(player.ownsPage(tab.id, watchUrl(VIDEO))).toBe(true);
    expect(player.ownsPage(tab.id, watchUrl(NEXT_VIDEO))).toBe(false);
    expect(player.ownsPage(tab.id, "https://www.youtube.com/")).toBe(false);
    expect(player.ownsPage(HOME_TAB, watchUrl(VIDEO))).toBe(false);
  });

  it("covers the video that YouTube moves to after the end, which stays paused", async () => {
    const { player, tab, page } = await playing();
    page.onMessage.fire(pageState("ended"));
    expect(player.ownsPage(tab.id, watchUrl(NEXT_VIDEO))).toBe(true);
    expect(player.ownsPage(tab.id, "https://www.youtube.com/")).toBe(false);
  });

  it("ends with the connection to the app", async () => {
    const { app, player, tab } = await playing();
    app.onDisconnect.fire();
    expect(player.ownsPage(tab.id, watchUrl(VIDEO))).toBe(false);
  });
});

describe("YouTube access", () => {
  const attention = { type: "attention", service: "youtube", reason: "access", session: "session", generation: 1 };
  const closed = { type: "closed", service: "youtube", session: "session", generation: 1 };

  function openUrls(tabs) {
    return [...tabs.values()].map((tab) => tab.url);
  }

  async function waiting(overrides = {}) {
    const context = setup();
    context.access.granted = false;
    const app = context.connectApp();
    app.onMessage.fire(loadCommand(overrides));
    await settle();
    return { ...context, app };
  }

  async function grant({ access, browser }) {
    access.granted = true;
    browser.permissions.onAdded.fire({ origins: ["https://www.youtube.com/*"] });
    await settle();
  }

  async function revoke({ access, browser }) {
    access.granted = false;
    browser.permissions.onRemoved.fire({ origins: ["https://www.youtube.com/*"] });
    await settle();
  }

  it("is asked for in the app, so nothing opens in the browser", async () => {
    const { app, tabs } = await waiting();
    expect(app.sent).toEqual([attention]);
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    expect(app.sent.at(-1)).toEqual({ ...attention, generation: 2 });
    expect(openUrls(tabs)).toEqual(["https://example.com/"]);
  });

  it("is not asked for by a paused load until it plays", async () => {
    const { app } = await waiting({ autoplay: false });
    expect(app.sent.map((report) => report.type)).toEqual(["state"]);
    app.onMessage.fire(command("play"));
    await settle();
    expect(app.sent.at(-1)).toEqual(attention);
  });

  it("starts the current song once granted, and still returns to the tab the user had", async () => {
    const context = await waiting();
    context.app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_VIDEO }));
    await settle();
    await grant(context);
    expect(openUrls(context.tabs)).toEqual(["https://example.com/", watchUrl(NEXT_VIDEO)]);
    const page = context.connectPage(managedTab(context.tabs).id);
    page.onMessage.fire(pageState("playing", { generation: 2, videoId: NEXT_VIDEO }));
    await settle();
    expect(context.tabs.get(HOME_TAB).active).toBe(true);
  });

  it("opens nothing after a grant when the user paused meanwhile", async () => {
    const context = await waiting();
    context.app.onMessage.fire(command("pause"));
    await settle();
    await grant(context);
    expect(openUrls(context.tabs)).toEqual(["https://example.com/"]);
    expect(context.app.sent.at(-1)).toMatchObject({ type: "state", status: "ready" });
  });

  it("closes the tab when it is turned off, and asks again on the next play", async () => {
    const context = await playing();
    await revoke(context);
    expect(openUrls(context.tabs)).toEqual(["https://example.com/"]);
    expect(context.app.sent.filter((report) => report.type === "closed")).toEqual([closed]);
    context.app.onMessage.fire(command("play"));
    await settle();
    expect(context.app.sent.at(-1)).toEqual(attention);
    await grant(context);
    expect(openUrls(context.tabs)).toEqual(["https://example.com/", watchUrl(VIDEO)]);
  });

  it("leaves the tab alone when another access is removed", async () => {
    const context = await playing();
    context.browser.permissions.onRemoved.fire({ origins: [] });
    await settle();
    expect(context.tabs.size).toBe(2);
    expect(context.app.sent.filter((report) => report.type === "closed")).toEqual([]);
  });

  it("is the reason that a playlist fails, without opening anything", async () => {
    const { access, connectApp, tabs } = setup();
    access.granted = false;
    const app = connectApp();
    app.onMessage.fire({ type: "read_playlist", service: "youtube", requestId: "read", playlistId: "PL12" });
    await settle();
    expect(app.sent).toEqual([{ type: "read_failed", service: "youtube", requestId: "read", reason: "access" }]);
    expect(openUrls(tabs)).toEqual(["https://example.com/"]);
  });

  it("goes with every message to the native host, which keeps only the newest one", async () => {
    const { browser, access } = setup();
    expect(await withYouTubeAccess(browser.permissions, { type: "decide_url", host: "a.com" }))
      .toEqual({ type: "decide_url", host: "a.com", youtubeAccess: true });
    access.granted = false;
    expect(await withYouTubeAccess(browser.permissions, { type: "get_state" }))
      .toEqual({ type: "get_state", youtubeAccess: false });
  });
});

describe("YouTube playlist reading", () => {
  const request = { type: "read_playlist", service: "youtube", requestId: "read", playlistId: "PL12" };

  it("reads the list in a background tab and closes it", async () => {
    const { connectApp, pageData, tabs, browser } = setup();
    pageData.set(playlistUrl("PL12"), { list: [{ lockupViewModel: { contentId: VIDEO } }] });
    pageData.set(watchUrl(VIDEO, "PL12"), {
      contents: {
        twoColumnWatchNextResults: {
          playlist: {
            playlist: {
              title: "Mix",
              totalVideos: 1,
              contents: [{ playlistPanelVideoRenderer: { videoId: VIDEO } }],
            },
          },
        },
      },
    });
    const app = connectApp();
    app.onMessage.fire(request);
    await settle();
    expect(app.sent).toEqual([
      {
        type: "playlist",
        service: "youtube",
        requestId: "read",
        title: "Mix",
        total: 1,
        items: [{ mediaId: VIDEO, title: null, creator: null, imageId: null, durationMs: null }],
      },
    ]);
    expect(browser.tabs.create).toHaveBeenCalledWith({ url: playlistUrl("PL12"), active: false });
    expect(tabs.size).toBe(1);
  });

  it("reports a playlist without videos as not found", async () => {
    const { connectApp, pageData, tabs } = setup();
    pageData.set(playlistUrl("PL12"), {});
    const app = connectApp();
    app.onMessage.fire(request);
    await settle();
    expect(app.sent).toEqual([{ type: "read_failed", service: "youtube", requestId: "read", reason: "not_found" }]);
    expect(tabs.size).toBe(1);
  });

  it("gives up on a page that never loads and closes its tab", async () => {
    const { connectApp, browser, tabs, timers } = setup();
    browser.tabs.create.mockImplementationOnce(async () => {
      tabs.set(99, { id: 99, windowId: 1, url: "", active: false, pinned: false });
      return { id: 99 };
    });
    const app = connectApp();
    app.onMessage.fire(request);
    await settle();
    timers[0]();
    await settle();
    expect(app.sent).toEqual([{ type: "read_failed", service: "youtube", requestId: "read", reason: "timeout" }]);
    expect(tabs.has(99)).toBe(false);
  });
});
