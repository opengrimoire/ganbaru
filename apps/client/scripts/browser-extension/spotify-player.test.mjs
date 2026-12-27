import { describe, expect, it } from "vitest";

import { spotifyPlaylistUrl, trackUrl } from "../../../../extensions/chromium/spotify-page.js";
import { watchUrl } from "../../../../extensions/chromium/youtube-page.js";
import { HOME_TAB, settle, setup } from "./browser-fakes.mjs";

const SONG = "1".repeat(22);
const NEXT_SONG = "2".repeat(22);
const PLAYLIST = "3".repeat(22);
const VIDEO = "dQw4w9WgXcQ";
const COVER = `ab67616d00001e02${"a".repeat(24)}`;

function command(type, overrides = {}) {
  return { type, service: "spotify", session: "session", generation: 1, ...overrides };
}

function loadCommand(overrides = {}) {
  return command("load", {
    mediaId: SONG,
    positionMs: 0,
    autoplay: true,
    volume: 0.5,
    muted: false,
    rate: 1,
    ...overrides,
  });
}

function pageState(status, overrides = {}) {
  return {
    type: "state",
    generation: 1,
    mediaId: SONG,
    status,
    positionMs: 1000,
    durationMs: 200_000,
    title: "Song",
    creator: "Artist",
    imageId: COVER,
    ad: false,
    ...overrides,
  };
}

function start() {
  const context = setup();
  const app = context.connectApp();
  /** Runs the waits of a reading, one after another. */
  async function steps(count) {
    for (let step = 0; step < count; step += 1) {
      await settle();
      context.timers.splice(0).forEach((timer) => timer());
      await settle();
    }
  }
  const others = () => [...context.tabs.values()].filter((tab) => tab.id !== HOME_TAB);
  return { ...context, app, steps, others };
}

async function playing() {
  const context = start();
  context.app.onMessage.fire(loadCommand());
  await settle();
  const [tab] = context.others();
  const page = context.connectPage(tab.id, "spotify-tab");
  page.onMessage.fire(pageState("playing"));
  await settle();
  return { ...context, tab, page };
}

describe("Spotify playback tab", () => {
  it("opens one pinned tab in front and goes back to the user's tab once it plays", async () => {
    const { app, tab, tabs, page } = await playing();
    expect(tab).toMatchObject({ url: trackUrl(SONG), pinned: true, active: false });
    expect(tabs.get(HOME_TAB).active).toBe(true);
    expect(page.sent[0]).toMatchObject({ type: "load", mediaId: SONG, playing: true, volume: 0.5 });
    expect(app.sent.at(-1)).toMatchObject({
      type: "state",
      service: "spotify",
      mediaId: SONG,
      status: "playing",
      creator: "Artist",
      imageId: COVER,
    });
  });

  it("sends the next song to the open page, without a navigation or a change of tab", async () => {
    const { app, browser, others, page, player, tab } = await playing();
    browser.tabs.update.mockClear();
    app.onMessage.fire(loadCommand({ generation: 2, mediaId: NEXT_SONG }));
    await settle();
    expect(page.sent.at(-1)).toMatchObject({ type: "load", generation: 2, mediaId: NEXT_SONG });
    expect(browser.tabs.update).not.toHaveBeenCalled();
    expect(others()).toHaveLength(1);
    // The page still shows the first song until it opened the next one.
    expect(player.ownsPage(tab.id, trackUrl(SONG))).toBe(true);
    page.onMessage.fire(pageState("playing", { generation: 2, mediaId: NEXT_SONG }));
    expect(player.ownsPage(tab.id, trackUrl(SONG))).toBe(false);
    expect(player.ownsPage(tab.id, trackUrl(NEXT_SONG))).toBe(true);
  });

  it("leaves other Spotify pages to the blocker", async () => {
    const { player, tab } = await playing();
    expect(player.ownsPage(tab.id, "https://open.spotify.com/")).toBe(false);
    expect(player.ownsPage(tab.id, spotifyPlaylistUrl(PLAYLIST))).toBe(false);
    expect(player.ownsPage(HOME_TAB, trackUrl(SONG))).toBe(false);
  });

  it("keeps the YouTube tab apart", async () => {
    const { app, others } = await playing();
    app.onMessage.fire({ ...loadCommand({ mediaId: VIDEO }), service: "youtube" });
    await settle();
    expect(others().map((tab) => tab.url).sort()).toEqual([trackUrl(SONG), watchUrl(VIDEO)].sort());
  });

  it("lets the page put its own volume back before the tab closes", async () => {
    const { app, others, page, steps } = await playing();
    app.onMessage.fire(command("release"));
    await settle();
    expect(page.sent.at(-1)).toEqual({ type: "detach", pause: true });
    expect(others()).toHaveLength(1);
    await steps(1);
    expect(others()).toEqual([]);
  });

  it("goes on when the user walks through Spotify, and stops at another site", async () => {
    const { app, browser, tab } = await playing();
    app.sent.length = 0;
    browser.webNavigation.onHistoryStateUpdated.fire({ frameId: 0, tabId: tab.id, url: "https://open.spotify.com/search" });
    await settle();
    expect(app.sent).toEqual([]);
    await browser.tabs.update(tab.id, { url: "https://example.com/" });
    await settle();
    expect(app.sent).toEqual([{ type: "closed", service: "spotify", session: "session", generation: 1 }]);
  });
});

describe("Spotify song reading", () => {
  const request = { type: "read_song", service: "spotify", requestId: 7, mediaId: SONG };

  it("reads one song in a hidden, muted tab and closes it", async () => {
    const { app, browser, others, pageData, steps, tabs } = start();
    pageData.set(trackUrl(SONG), {
      signedOut: false,
      complete: true,
      song: { title: "Song", creator: "Artist", imageId: COVER, durationMs: 200_000 },
    });
    app.onMessage.fire(request);
    await settle();
    expect(others()).toHaveLength(1);
    expect(others()[0]).toMatchObject({ active: false });
    expect(browser.tabs.update).toHaveBeenCalledWith(others()[0].id, { muted: true });
    await steps(1);
    expect(app.sent).toEqual([{
      type: "song",
      service: "spotify",
      requestId: 7,
      item: { mediaId: SONG, title: "Song", creator: "Artist", imageId: COVER, durationMs: 200_000 },
    }]);
    expect(others()).toEqual([]);
    expect(tabs.get(HOME_TAB).active).toBe(true);
  });

  it("does not open a second page while Spotify plays", async () => {
    const { app, others } = await playing();
    app.sent.length = 0;
    app.onMessage.fire({ ...request, mediaId: NEXT_SONG });
    await settle();
    expect(app.sent).toEqual([{ type: "read_failed", service: "spotify", requestId: 7, reason: "busy" }]);
    expect(others()).toHaveLength(1);

    const other = start();
    Object.assign(other.tabs.get(HOME_TAB), { url: "https://open.spotify.com/", audible: true });
    other.app.onMessage.fire(request);
    await settle();
    expect(other.app.sent.at(-1)).toMatchObject({ type: "read_failed", reason: "busy" });
    expect(other.others()).toEqual([]);
  });

  it("opens nothing without access, and gives up on a page without a song", async () => {
    const { access, app, others, steps } = start();
    access.granted = false;
    app.onMessage.fire(request);
    await settle();
    expect(app.sent.at(-1)).toMatchObject({ type: "read_failed", reason: "access" });
    access.granted = true;
    app.onMessage.fire(request);
    await steps(30);
    expect(app.sent.at(-1)).toMatchObject({ type: "read_failed", reason: "not_found" });
    expect(others()).toEqual([]);
  });

  it("says when the user must log in", async () => {
    const { app, pageData, steps } = start();
    pageData.set(trackUrl(SONG), { signedOut: true, complete: false, song: null });
    app.onMessage.fire(request);
    await steps(4);
    expect(app.sent.at(-1)).toMatchObject({ type: "read_failed", reason: "sign_in" });
  });
});

describe("Spotify playlist reading", () => {
  const request = { type: "read_playlist", service: "spotify", requestId: 8, playlistId: PLAYLIST };
  const url = spotifyPlaylistUrl(PLAYLIST);

  function row(index, title = `Song ${index}`) {
    const mediaId = String(index).padStart(22, "0");
    return { index, item: { mediaId, title, creator: "Artist", imageId: null, durationMs: 1000 } };
  }

  function page(rows, overrides = {}) {
    return { drawn: true, signedOut: false, title: "Mix", total: 3, rows, ...overrides };
  }

  function rows(from, to) {
    return Array.from({ length: to - from + 1 }, (_, offset) => row(from + offset));
  }

  /** A playlist whose page draws a few rows from the one that the reader asked for. */
  function longPlaylist(context, total, { draws = 10, never = [] } = {}) {
    const state = { drawn: true, first: 1 };
    Object.defineProperty(context.scriptArgs, "push", {
      value: ([index]) => {
        if (state.drawn) state.first = index;
      },
    });
    context.pageData.get = (key) => key === url
      ? page(rows(state.first, Math.min(total, state.first + draws - 1)).filter((entry) => !never.includes(entry.index)),
        { drawn: state.drawn, total })
      : undefined;
    return state;
  }

  it("shows the playlist while it reads, tells the progress, and gives the user's tab back", async () => {
    const { app, others, pageData, player, steps, tabs } = start();
    pageData.set(url, page([row(2), row(1)], { imageId: COVER }));
    app.onMessage.fire(request);
    await settle();
    expect(others()[0]).toMatchObject({ url, active: true, pinned: false });
    expect(player.ownsPage(others()[0].id, url)).toBe(true);
    await steps(1);
    expect(app.sent).toEqual([
      { type: "read_progress", service: "spotify", requestId: 8, read: 2, total: 3, hidden: false },
    ]);
    pageData.set(url, page([row(2), row(3)], { imageId: "not a cover" }));
    await steps(1);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", requestId: 8, title: "Mix", imageId: COVER, total: 3, end: "complete" });
    expect(app.sent.at(-1).items.map((item) => item.title)).toEqual(["Song 1", "Song 2", "Song 3"]);
    expect(others()).toEqual([]);
    expect(tabs.get(HOME_TAB).active).toBe(true);
    expect(player.ownsPage(HOME_TAB, url)).toBe(false);
  });

  it("does not count rows that are not songs as missing", async () => {
    const { app, pageData, steps } = start();
    pageData.set(url, page([row(1), { index: 2, item: null }, row(3)]));
    app.onMessage.fire(request);
    await steps(1);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 2 });
    expect(app.sent.at(-1).items).toHaveLength(2);
  });

  it("asks for the rows after those it has until it read them all", async () => {
    const context = start();
    longPlaylist(context, 47);
    context.app.onMessage.fire(request);
    await context.steps(6);
    expect(context.app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "complete" });
    expect(context.app.sent.at(-1).items.map((item) => item.title)).toEqual(rows(1, 47).map(({ item }) => item.title));
  });

  it("waits while the browser does not draw the page, and goes on after that", async () => {
    const context = start();
    const { app, steps } = context;
    const list = longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(2);
    list.drawn = false;
    await steps(60);
    // The rows of the last scroll were drawn before the page went out of sight.
    expect(app.sent.at(-1)).toMatchObject({ type: "read_progress", read: 28, total: 47, hidden: true });
    list.drawn = true;
    await steps(8);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "complete" });
    expect(app.sent.at(-1).items).toHaveLength(47);
  });

  it("waits for the user to come back to the page", async () => {
    const context = start();
    const { app, browser, others, steps, tabs } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    await browser.tabs.update(HOME_TAB, { active: true });
    await steps(5);
    expect(app.sent.at(-1)).toMatchObject({ type: "read_progress", read: 10, hidden: true });
    expect(tabs.get(HOME_TAB).active).toBe(true);
    await browser.tabs.update(others()[0].id, { active: true });
    await steps(5);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", end: "complete" });
  });

  it("reads every song when the user scrolls the page meanwhile", async () => {
    const context = start();
    const list = longPlaylist(context, 47);
    context.app.onMessage.fire(request);
    for (const first of [30, 1, 1, 38]) {
      await context.steps(1);
      list.first = first;
    }
    await context.steps(6);
    expect(context.app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "complete" });
    expect(context.app.sent.at(-1).items.map((item) => item.title)).toEqual(rows(1, 47).map(({ item }) => item.title));
  });

  it("does not take the results of a search in the playlist for the whole playlist", async () => {
    const context = start();
    const { app, pageData, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    pageData.get = (key) => key === url ? page([{ ...row(20), index: 1 }], { total: 1 }) : undefined;
    await steps(3);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "changed" });
    expect(app.sent.at(-1).items).toHaveLength(10);
  });

  it("goes on when the user clears the search", async () => {
    const context = start();
    const { app, pageData, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    const whole = pageData.get;
    pageData.get = (key) => key === url ? page([row(1)], { total: 1 }) : undefined;
    await steps(2);
    expect(app.sent.at(-1)).toMatchObject({ type: "read_progress", read: 10, total: 47 });
    pageData.get = whole;
    await steps(6);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "complete" });
  });

  it("ends the read when the user sorts the playlist", async () => {
    const context = start();
    const { app, pageData, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(2);
    const whole = pageData.get;
    pageData.get = (key) => {
      const shown = whole(key);
      return shown && { ...shown, rows: shown.rows.map(({ index }) => ({ ...row(48 - index), index })) };
    };
    await steps(3);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "changed" });
    expect(app.sent.at(-1).items.map((item) => item.title)).toEqual(rows(1, 19).map(({ item }) => item.title));
  });

  it("ends with what it read when the page stays out of sight", async () => {
    const context = start();
    const { app, browser, others, steps, tabs } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    await browser.tabs.update(HOME_TAB, { active: true });
    await steps(180);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "hidden" });
    expect(app.sent.at(-1).items).toHaveLength(10);
    expect(others()).toEqual([]);
    expect(tabs.get(HOME_TAB).active).toBe(true);
  });

  it("says that the page never came into view when it read nothing", async () => {
    const { app, browser, steps } = start();
    app.onMessage.fire(request);
    await settle();
    await browser.tabs.update(HOME_TAB, { active: true });
    await steps(181);
    expect(app.sent.at(-1)).toMatchObject({ type: "read_failed", reason: "hidden" });
  });

  it("goes on past a row that never arrives and says that the read stalled", async () => {
    const context = start();
    longPlaylist(context, 47, { never: [12] });
    context.app.onMessage.fire(request);
    await context.steps(40);
    expect(context.app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "stalled" });
    expect(context.app.sent.at(-1).items).toHaveLength(46);
  });

  it("keeps what it read when the user closes the page", async () => {
    const context = start();
    const { app, browser, others, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    await browser.tabs.remove(others()[0].id);
    await steps(1);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", total: 47, end: "closed" });
    expect(app.sent.at(-1).items).toHaveLength(10);
  });

  it("leaves the tab to the user who opens another page in it", async () => {
    const context = start();
    const { app, browser, others, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    await browser.tabs.update(others()[0].id, { url: "https://open.spotify.com/search" });
    await steps(1);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", end: "closed" });
    expect(others()).toMatchObject([{ url: "https://open.spotify.com/search", active: true }]);
  });

  it("closes the page of a cancelled read and starts the next one", async () => {
    const context = start();
    const { app, others, steps } = context;
    longPlaylist(context, 47);
    app.onMessage.fire(request);
    await steps(1);
    app.sent.length = 0;
    app.onMessage.fire({ type: "cancel_read", service: "spotify", requestId: 7 });
    await settle();
    expect(others()).toHaveLength(1);
    app.onMessage.fire({ type: "cancel_read", service: "spotify", requestId: 8 });
    app.onMessage.fire({ ...request, requestId: 9 });
    await settle();
    expect(others()).toHaveLength(1);
    await steps(6);
    expect(app.sent.filter((message) => message.requestId === 8)).toEqual([]);
    expect(app.sent.at(-1)).toMatchObject({ type: "playlist", requestId: 9, end: "complete" });
    expect(others()).toEqual([]);
  });

  it("reads one page at a time", async () => {
    const { app, others, pageData } = start();
    pageData.set(url, page([row(1)]));
    app.onMessage.fire(request);
    await settle();
    app.onMessage.fire({ ...request, requestId: 9 });
    await settle();
    expect(app.sent).toEqual([{ type: "read_failed", service: "spotify", requestId: 9, reason: "busy" }]);
    expect(others()).toHaveLength(1);
  });

  it("closes the page without an answer when the app is gone", async () => {
    const { app, others, pageData, steps } = start();
    pageData.set(url, page([row(1)]));
    app.onMessage.fire(request);
    await steps(1);
    app.sent.length = 0;
    app.onDisconnect.fire();
    await steps(2);
    expect(others()).toEqual([]);
    expect(app.sent).toEqual([]);
  });
});
