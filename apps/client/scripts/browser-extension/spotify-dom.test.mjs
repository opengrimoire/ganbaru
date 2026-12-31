import { JSDOM } from "jsdom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SONGS, cover, openSpotify, runScript } from "./spotify-fake-page.mjs";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

const ROW_HEIGHT = 50;
const VIEW_HEIGHT = 200;

function trackId(number) {
  return String(number).padStart(22, "0");
}

function rowHtml(number, { track = true } = {}) {
  const link = track
    ? `<a href="/intl-es/track/${trackId(number)}"><div>Song ${number}</div></a>`
    : `<a href="/episode/${trackId(number)}"><div>Episode ${number}</div></a>`;
  return `<div role="row" aria-rowindex="${number + 1}"><div data-testid="tracklist-row">
    <img src="https://i.scdn.co/image/${cover("a")}">${link}
    <span><a href="/artist/a">One</a>, <a href="/artist/b">Two</a></span>
    <a href="/album/a">3:33</a><div>3 days</div><div><span>1:02:03</span></div>
  </div></div>`;
}

/** A playlist page that draws only the rows near its view, with a list of suggestions below. */
function openPlaylist(count, rowOptions = () => ({}), header = "") {
  const { window } = new JSDOM(
    `<!doctype html><body><main><section data-testid="playlist-page">${header}<h1> My mix </h1>
      <div data-overlayscrollbars-viewport>
        <div role="grid" aria-rowcount="${count + 1}"></div>
        <div role="grid" aria-rowcount="11"><div role="row" aria-rowindex="2"><div data-testid="tracklist-row">
          <a href="/track/${trackId(999)}">Suggestion</a></div></div></div>
      </div></section></main></body>`,
    { url: `https://open.spotify.com/playlist/${trackId(1)}`, runScripts: "outside-only" },
  );
  let drawing = true;
  window.requestAnimationFrame = (callback) => (drawing ? setTimeout(callback, 16) : 0);
  window.setTimeout = setTimeout;
  const box = window.document.querySelector("[data-overlayscrollbars-viewport]");
  const grid = window.document.querySelector("[role=grid]");
  let scrollTop = 0;
  const rect = (top, height) => ({ top, bottom: top + height });
  function draw() {
    const first = Math.max(1, Math.floor(scrollTop / ROW_HEIGHT));
    const last = Math.min(count, first + VIEW_HEIGHT / ROW_HEIGHT + 1);
    grid.innerHTML = "";
    for (let number = first; number <= last; number += 1) grid.innerHTML += rowHtml(number, rowOptions(number));
    for (const row of grid.querySelectorAll('[role="row"]')) {
      const number = Number(row.getAttribute("aria-rowindex")) - 1;
      row.getBoundingClientRect = () => rect((number - 1) * ROW_HEIGHT - scrollTop, ROW_HEIGHT);
    }
  }
  Object.defineProperty(box, "clientHeight", { value: VIEW_HEIGHT });
  Object.defineProperty(box, "scrollTop", {
    get: () => scrollTop,
    set: (value) => {
      scrollTop = Math.min(Math.max(0, value), Math.max(0, count * ROW_HEIGHT - VIEW_HEIGHT));
      if (drawing) draw();
    },
  });
  box.getBoundingClientRect = () => rect(0, VIEW_HEIGHT);
  grid.getBoundingClientRect = () => rect(-scrollTop, count * ROW_HEIGHT);
  draw();
  runScript(window, "spotify-dom.js");
  return {
    async read() {
      const step = window.ganbaruSpotify.readPlaylist();
      await vi.advanceTimersByTimeAsync(1000);
      return step;
    },
    show: (index) => window.ganbaruSpotify.showPlaylistRow(index),
    setDrawing(value) {
      drawing = value;
      if (value) draw();
    },
    clear: () => {
      grid.innerHTML = "";
    },
  };
}

describe("Spotify playlist page", () => {
  it("reads every song as it shows the next rows, and none of the suggestions", async () => {
    const page = openPlaylist(47);
    const songs = new Map();
    let step;
    for (let next = 1; next <= 47; next = Math.max(...songs.keys()) + 1) {
      page.show(next);
      step = await page.read();
      expect(step.rows.map((row) => row.index)).toContain(next);
      for (const row of step.rows) songs.set(row.index, row.item);
    }
    expect(step).toMatchObject({ drawn: true, title: "My mix", total: 47, signedOut: false });
    expect([...songs.keys()].sort((a, b) => a - b)).toEqual(Array.from({ length: 47 }, (_, index) => index + 1));
    expect(songs.get(12)).toEqual({
      mediaId: trackId(12),
      title: "Song 12",
      creator: "One, Two",
      imageId: cover("a", "1e02"),
      durationMs: 3_723_000,
    });
  });

  it("names the medium JPEG of an album cover, whichever size the page shows", async () => {
    for (const size of ["4851", "b273", "11eb"]) {
      const picture = `<img data-testid="playlist-image" src="https://i.scdn.co/image/${cover("b", size)}">`;
      const page = openPlaylist(3, undefined, `<div data-testid="entity-header">${picture}</div>`);
      expect((await page.read()).imageId).toBe(cover("b", "1e02"));
    }
  });

  it("finds a row far away in either direction, also while the list has no rows", async () => {
    const page = openPlaylist(300);
    const shown = async () => (await page.read()).rows.map((row) => row.index);
    page.show(250);
    expect(await shown()).toContain(250);
    page.show(20);
    expect(await shown()).toContain(20);
    page.clear();
    page.show(120);
    expect(await shown()).toContain(1);
  });

  it("tells when the browser does not draw the page, which then keeps its old rows", async () => {
    const page = openPlaylist(47);
    page.setDrawing(false);
    page.show(30);
    const step = await page.read();
    expect(step).toMatchObject({ drawn: false, total: 47 });
    expect(step.rows.map((row) => row.index)).not.toContain(30);
    page.setDrawing(true);
    expect((await page.read()).rows.map((row) => row.index)).toContain(30);
  });

  it("reads the cover of the playlist, and not another picture when it has none of its own", async () => {
    const image = (address) => `<img src="${address}">`;
    const address = "https://i.scdn.co/image/";
    const own = `ab67706c0000da84${"c".repeat(24)}`;
    const owner = `<a data-testid="creator-link">${image(`${address}ab6775700000ee85${"d".repeat(24)}`)}</a>`;
    const imageId = async (picture) => {
      const page = openPlaylist(3, undefined, `<div data-testid="entity-header">${picture}${owner}</div>`);
      return (await page.read()).imageId;
    };
    expect(await imageId(`<div data-testid="playlist-image">${image(address + own)}</div>`)).toBe(own);
    expect(await imageId(`<img data-testid="playlist-image" src="${address}${own}">`)).toBe(own);
    const mosaic = `https://mosaic.scdn.co/300/${cover("a")}${cover("b")}${cover("c")}${cover("e")}`;
    expect(await imageId(`<div data-testid="playlist-image">${image(mosaic)}</div>`)).toBeNull();
    expect(await imageId("")).toBeNull();
  });

  it("names a row that is not a song without an item", async () => {
    const page = openPlaylist(3, (number) => ({ track: number !== 2 }));
    expect((await page.read()).rows.map((row) => row.item?.mediaId ?? null)).toEqual([trackId(1), null, trackId(3)]);
  });
});

describe("Spotify song page", () => {
  it("is complete once the bar holds the song, also in a tab never shown", async () => {
    const spotify = openSpotify({ visible: false, open: SONGS.second });
    runScript(spotify.window, "spotify-dom.js");
    const read = () => spotify.window.ganbaruSpotify.readSong();
    expect(read()).toEqual({ signedOut: false, song: null, complete: false });
    await vi.advanceTimersByTimeAsync(400);
    expect(read()).toMatchObject({ song: { title: "Second song", durationMs: null }, complete: false });
    await vi.advanceTimersByTimeAsync(2000);
    expect(read()).toEqual({
      signedOut: false,
      complete: true,
      song: { title: "Second song", creator: "Artist Two", imageId: cover("2", "1e02"), durationMs: 180_000 },
    });
  });

  it("does not take the length of another song in the bar", async () => {
    const spotify = openSpotify({ open: SONGS.second });
    runScript(spotify.window, "spotify-dom.js");
    spotify.player.autoplays = false;
    spotify.start(SONGS.first);
    await vi.advanceTimersByTimeAsync(2000);
    expect(spotify.window.ganbaruSpotify.readSong()).toMatchObject({
      song: { title: "Second song", durationMs: null },
      complete: false,
    });
  });
});
