import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SONGS, cover, openSpotify, runScript } from "./spotify-fake-page.mjs";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

async function seconds(count) {
  await vi.advanceTimersByTimeAsync(count * 1000);
}

function openTab(options) {
  const spotify = openSpotify(options);
  const listeners = { message: [], disconnect: [] };
  const port = {
    sent: [],
    postMessage: (message) => port.sent.push(message),
    onMessage: { addListener: (listener) => listeners.message.push(listener) },
    onDisconnect: { addListener: (listener) => listeners.disconnect.push(listener) },
  };
  spotify.window.chrome = { runtime: { connect: vi.fn(() => port) } };
  runScript(spotify.window, "spotify-dom.js");
  runScript(spotify.window, "spotify-tab.js");
  const send = (message) => {
    for (const listener of listeners.message) listener({ generation: 1, ...message });
  };
  return {
    ...spotify,
    spotify,
    port,
    send,
    load: (song, overrides = {}) =>
      send({
        type: "load",
        mediaId: song.id,
        positionMs: 0,
        playing: true,
        volume: 0.4,
        muted: false,
        rate: 1,
        played: true,
        ...overrides,
      }),
    disconnect: () => listeners.disconnect.forEach((listener) => listener()),
    states: () => port.sent.filter((message) => message.type === "state"),
    statuses: () =>
      port.sent.filter((message) => message.type === "state").map((message) => message.status)
        .filter((status, index, all) => status !== all[index - 1]),
    others: () => port.sent.filter((message) => message.type !== "state"),
  };
}

async function playing(options) {
  const tab = openTab(options);
  tab.load(SONGS.first, { played: false });
  await seconds(5);
  expect(tab.states().at(-1)).toMatchObject({ status: "playing", mediaId: SONGS.first.id });
  return tab;
}

describe("Spotify tab playback", () => {
  it("reports the song that the page starts by itself, with its names and length", async () => {
    const tab = await playing();
    expect(tab.statuses()).toEqual(["loading", "playing"]);
    expect(tab.states().at(-1)).toMatchObject({
      generation: 1,
      title: "First song",
      creator: "Artist One",
      imageId: cover("1", "1e02"),
      durationMs: 200_000,
      ad: false,
    });
    expect(tab.states().at(-1).positionMs).toBeGreaterThan(0);
    expect(tab.player.clicks).toBe(0);
  });

  it("continues a song where it stopped", async () => {
    const tab = openTab();
    tab.load(SONGS.first, { positionMs: 60_000 });
    await seconds(6);
    expect(tab.player.seeks).toEqual([60_000]);
    expect(tab.states().at(-1).positionMs).toBeGreaterThanOrEqual(60_000);
    expect(tab.states().every((state) => state.positionMs >= 60_000 || state.status === "loading")).toBe(true);
  });

  it("pauses, resumes, and seeks with the controls of the page", async () => {
    const tab = await playing();
    tab.send({ type: "pause" });
    expect(tab.player.playing).toBe(false);
    await seconds(5);
    expect(tab.states().at(-1).status).toBe("paused");
    tab.send({ type: "play" });
    expect(tab.player.playing).toBe(true);
    await seconds(3);
    expect(tab.states().at(-1).status).toBe("playing");
    tab.send({ type: "seek", positionMs: 100_000 });
    expect(tab.states().at(-1).positionMs).toBe(100_000);
    await seconds(3);
    expect(tab.states().at(-1).positionMs).toBeGreaterThan(100_000);
    expect(tab.player.clicks).toBe(2);
  });

  it("follows the pause and play that the user presses in the page", async () => {
    const tab = await playing();
    await seconds(3);
    tab.document.querySelector('[data-testid="control-button-playpause"]').click();
    await seconds(1);
    expect(tab.states().at(-1).status).toBe("paused");
    tab.document.querySelector('[data-testid="control-button-playpause"]').click();
    await seconds(1);
    expect(tab.states().at(-1).status).toBe("playing");
    expect(tab.others()).toEqual([{ type: "resumed", generation: 1 }]);
  });

  it("opens the next song in the same page and leaves nothing of the old one in its reports", async () => {
    const tab = await playing();
    tab.load(SONGS.second, { generation: 2 });
    await seconds(5);
    const reports = tab.states().filter((state) => state.generation === 2);
    expect(tab.spotify.songId).toBe(SONGS.second.id);
    expect(reports.every((state) => state.mediaId === SONGS.second.id)).toBe(true);
    expect(reports.every((state) => state.title === null || state.title === "Second song")).toBe(true);
    expect(reports.at(-1).status).toBe("playing");
    expect(tab.others()).toEqual([]);
  });

  it("starts the next song after a pause", async () => {
    const tab = await playing();
    tab.send({ type: "pause" });
    await seconds(3);
    tab.load(SONGS.second, { generation: 2 });
    await seconds(6);
    expect(tab.spotify.songId).toBe(SONGS.second.id);
    expect(tab.states().at(-1)).toMatchObject({ generation: 2, status: "playing" });
  });

  it("presses play once when the page does not start the next song by itself", async () => {
    const tab = await playing();
    tab.player.autoplays = false;
    tab.send({ type: "pause" });
    await seconds(3);
    const clicks = tab.player.clicks;
    tab.load(SONGS.second, { generation: 2 });
    await seconds(9);
    expect(tab.player.clicks).toBe(clicks + 1);
    expect(tab.states().at(-1)).toMatchObject({ generation: 2, status: "playing" });
  });

  it("plays the same song again from its start", async () => {
    const tab = await playing();
    await seconds(20);
    tab.load(SONGS.first, { generation: 2 });
    await seconds(4);
    expect(tab.player.seeks.at(-1)).toBe(0);
    expect(tab.states().at(-1)).toMatchObject({ generation: 2, status: "playing" });
    expect(tab.states().at(-1).positionMs).toBeLessThan(10_000);
  });
});

describe("Spotify tab at the end of a song", () => {
  async function nearEnd() {
    const tab = await playing();
    tab.send({ type: "seek", positionMs: 190_000 });
    await seconds(8);
    return tab;
  }

  it("ends before Spotify starts a song of its own, then pauses when no song follows", async () => {
    const tab = await nearEnd();
    expect(tab.states().at(-1).status).toBe("ended");
    await seconds(20);
    expect(tab.spotify.songId).toBe(SONGS.first.id);
    expect(tab.player.playing).toBe(false);
    expect(tab.states().filter((state) => state.status === "ended")).toHaveLength(1);
    expect(tab.others()).toEqual([]);
  });

  it("goes to the next song without a pause between", async () => {
    const tab = await nearEnd();
    const clicks = tab.player.clicks;
    tab.load(SONGS.second, { generation: 2 });
    await seconds(5);
    expect(tab.states().at(-1)).toMatchObject({ generation: 2, status: "playing" });
    expect(tab.player.clicks).toBe(clicks);
  });

  it("gives the page back when the user plays something in it after the end", async () => {
    const tab = await nearEnd();
    await seconds(5);
    tab.document.querySelector('[data-testid="control-button-playpause"]').click();
    await seconds(1);
    expect(tab.others()).toEqual([{ type: "left", generation: 1 }]);
    expect(tab.player.volume).toBe(0.8);
  });
});

describe("Spotify tab and ads", () => {
  it("waits for an ad before the song without touching it", async () => {
    const tab = openTab();
    tab.player.ads = [30_000];
    tab.load(SONGS.first, { positionMs: 50_000 });
    await seconds(20);
    expect(tab.states().at(-1)).toMatchObject({ status: "loading", ad: true });
    expect(tab.player.seeks).toEqual([]);
    expect(tab.player.clicks).toBe(0);
    await seconds(20);
    expect(tab.player.seeks).toEqual([50_000]);
    expect(tab.states().at(-1)).toMatchObject({ status: "playing", ad: false });
    expect(tab.others()).toEqual([]);
  });

  it("sends a seek to the song only after the ad", async () => {
    const tab = await playing();
    tab.player.ad = { title: "Advertisement", artist: "Brand", durationMs: 200_000 };
    tab.spotify.renderBar();
    await seconds(2);
    tab.send({ type: "seek", positionMs: 90_000 });
    await seconds(2);
    expect(tab.states().at(-1)).toMatchObject({ ad: true });
    expect(tab.player.seeks).toEqual([]);
    tab.player.ad = null;
    tab.spotify.renderBar();
    await seconds(3);
    expect(tab.player.seeks).toEqual([90_000]);
  });
});

describe("Spotify tab volume", () => {
  it("uses the volume of the app and gives the user's own back", async () => {
    const tab = await playing();
    expect(tab.player.volume).toBe(0.4);
    tab.send({ type: "settings", volume: 0.25, muted: false, rate: 1 });
    expect(tab.player.volume).toBe(0.25);
    tab.send({ type: "settings", volume: 0.25, muted: true, rate: 1 });
    expect(tab.player.volume).toBe(0);
    tab.send({ type: "detach", pause: true });
    expect(tab.player.volume).toBe(0.8);
    expect(tab.player.playing).toBe(false);
  });

  it("keeps a volume that the user chose in the page", async () => {
    const tab = await playing();
    tab.player.volume = 1;
    tab.spotify.renderBar();
    tab.disconnect();
    expect(tab.player.volume).toBe(1);
    expect(tab.player.playing).toBe(false);
  });
});

describe("Spotify tab that cannot play", () => {
  it("says that a tab never shown needs to be in front, and plays once it was", async () => {
    const tab = openTab({ visible: false });
    tab.load(SONGS.first, { played: false });
    await seconds(8);
    expect(tab.others()).toEqual([{ type: "attention", reason: "hidden", generation: 1 }]);
    tab.spotify.show();
    await seconds(3);
    expect(tab.states().at(-1).status).toBe("playing");
  });

  it("asks for a click when the page stays silent in front", async () => {
    const tab = openTab();
    tab.player.stopped = true;
    tab.load(SONGS.first, { played: false });
    await seconds(12);
    expect(tab.others()).toEqual([{ type: "attention", reason: "click", generation: 1 }]);
  });

  it("asks the user to log in", async () => {
    const tab = openTab({ signedOut: true });
    tab.load(SONGS.first, { played: false });
    await seconds(6);
    expect(tab.others()).toEqual([{ type: "attention", reason: "click", generation: 1 }]);
  });

  it("reports a song without a play button and a page without a song as unavailable", async () => {
    const tab = await playing();
    SONGS.second.playable = false;
    try {
      tab.load(SONGS.second, { generation: 2 });
      await seconds(9);
    } finally {
      SONGS.second.playable = true;
    }
    expect(tab.states().at(-1)).toMatchObject({ generation: 2, status: "unavailable" });
    tab.load({ id: "9".repeat(22) }, { generation: 3 });
    await seconds(14);
    expect(tab.states().at(-1)).toMatchObject({ generation: 3, status: "unavailable" });
  });

  it("gives the page back when the user plays another song in it", async () => {
    const tab = await playing();
    tab.spotify.start(SONGS.suggested);
    await seconds(2);
    expect(tab.others()).toEqual([{ type: "left", generation: 1 }]);
    expect(tab.player.playing).toBe(true);
    expect(tab.player.volume).toBe(0.8);
  });
});
