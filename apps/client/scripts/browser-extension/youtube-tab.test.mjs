import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

const SCRIPT = readFileSync(
  path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../../../../extensions/chromium/youtube-tab.js",
  ),
  "utf8",
);
const VIDEO = "dQw4w9WgXcQ";
const VIDEO_SECONDS = 200;

function eventSource() {
  const listeners = new Set();
  return {
    addListener: (listener) => listeners.add(listener),
    fire: (value) => {
      for (const listener of listeners) listener(value);
    },
  };
}

/** A media element that fires its events only when a test asks for them. */
function mediaElement() {
  const target = new EventTarget();
  return Object.assign(target, {
    readyState: 0,
    paused: true,
    ended: false,
    currentTime: 0,
    duration: Number.NaN,
    playbackRate: 1,
    volume: 1,
    muted: false,
    play: vi.fn(async function play() {
      target.paused = false;
    }),
    pause: vi.fn(() => {
      target.paused = true;
    }),
  });
}

function openPage({ playability = "OK", visible = true } = {}) {
  const video = mediaElement();
  const player = { ad: false, classList: { contains: (name) => name === "ad-showing" && player.ad } };
  const page = {
    playabilityStatus: { status: playability },
    ...(playability === "OK"
      ? {
          videoDetails: {
            videoId: VIDEO,
            title: "Song",
            author: "Artist",
            lengthSeconds: String(VIDEO_SECONDS),
          },
        }
      : {}),
  };
  const document = Object.assign(new EventTarget(), {
    readyState: "complete",
    visibilityState: visible ? "visible" : "hidden",
    scripts: [{ textContent: `var ytInitialPlayerResponse = ${JSON.stringify(page)};` }],
    querySelector: (selector) => (selector === "#movie_player" ? player : video),
  });
  const location = { pathname: "/watch", search: `?v=${VIDEO}` };
  const port = {
    sent: [],
    postMessage: (message) => port.sent.push(message),
    onMessage: eventSource(),
    onDisconnect: eventSource(),
  };
  const timers = [];
  runInNewContext(SCRIPT, {
    document,
    location,
    URLSearchParams,
    setTimeout: (callback, _delay, ...args) => timers.push(() => callback(...args)),
    chrome: { runtime: { connect: () => port } },
  });
  return {
    video,
    player,
    document,
    location,
    port,
    timers,
    fire: (type) => video.dispatchEvent(new Event(type)),
    send: (message) => port.onMessage.fire({ generation: 1, ...message }),
    load: (overrides = {}) =>
      port.onMessage.fire({
        type: "load",
        generation: 1,
        mediaId: VIDEO,
        positionMs: 0,
        playing: true,
        volume: 0.4,
        muted: false,
        rate: 1.5,
        played: true,
        ...overrides,
      }),
    media: (seconds) => {
      video.readyState = 4;
      video.duration = seconds;
      video.currentTime = 0;
      video.paused = false;
      video.dispatchEvent(new Event("loadedmetadata"));
      video.dispatchEvent(new Event("playing"));
    },
    states: () => port.sent.filter((message) => message.type === "state"),
  };
}

describe("YouTube tab script", () => {
  it("does nothing before the worker sends a video", () => {
    const { media, port, video } = openPage();
    media(VIDEO_SECONDS);
    expect(port.sent).toEqual([]);
    expect(video.pause).not.toHaveBeenCalled();
    expect(video.volume).toBe(1);
  });

  it("starts at the requested position, rate, and volume", () => {
    const { load, media, video, states } = openPage();
    load({ positionMs: 30_000 });
    media(VIDEO_SECONDS);
    expect(video).toMatchObject({ currentTime: 30, playbackRate: 1.5, volume: 0.4 });
    expect(states().at(-1)).toMatchObject({
      status: "playing",
      positionMs: 30_000,
      durationMs: 200_000,
      title: "Song",
      creator: "Artist",
      ad: false,
    });
  });

  it("lets ads play untouched and places the song after them", () => {
    const { load, media, player, video, states, send } = openPage();
    load({ positionMs: 30_000 });
    player.ad = true;
    media(15);
    send({ type: "seek", positionMs: 50_000 });
    send({ type: "settings", volume: 0.4, muted: false, rate: 2 });
    expect(video).toMatchObject({ currentTime: 0, playbackRate: 1 });
    expect(states().at(-1)).toMatchObject({ status: "playing", positionMs: 50_000, ad: true });
    player.ad = false;
    media(VIDEO_SECONDS);
    expect(video).toMatchObject({ currentTime: 50, playbackRate: 2 });
  });

  it("does not seek an ad that the page has not marked yet", () => {
    const { load, media, video } = openPage();
    load({ positionMs: 30_000 });
    media(15);
    expect(video).toMatchObject({ currentTime: 0, playbackRate: 1 });
  });

  it("does not take the change between ads for a pause", () => {
    const { load, media, player, fire, video, states } = openPage();
    load();
    player.ad = true;
    media(15);
    video.paused = true;
    video.readyState = 0;
    fire("pause");
    expect(states().at(-1).status).toBe("playing");
  });

  it("reports a pause and a later play from the page", () => {
    const { load, media, fire, video, port } = openPage();
    load();
    media(VIDEO_SECONDS);
    video.paused = true;
    fire("pause");
    expect(port.sent.at(-1)).toMatchObject({ type: "state", status: "paused" });
    video.paused = false;
    fire("playing");
    expect(port.sent.slice(-2)).toMatchObject([
      { type: "resumed" },
      { type: "state", status: "playing" },
    ]);
  });

  it("holds the video that YouTube starts after the end, then leaves a second start to the user", () => {
    const { load, media, fire, video, port, location } = openPage();
    load();
    media(VIDEO_SECONDS);
    video.paused = true;
    video.ended = true;
    fire("pause");
    fire("ended");
    expect(port.sent.at(-1)).toMatchObject({ status: "ended" });
    location.search = "?v=jNQXAC9IVRw";
    video.ended = false;
    media(90);
    expect(video.paused).toBe(true);
    expect(port.sent.at(-1)).toMatchObject({ status: "ended" });
    media(90);
    expect(video.paused).toBe(false);
    expect(port.sent.at(-1)).toMatchObject({ type: "left" });
  });

  it("keeps a video paused when the app paused before it loaded", () => {
    const { load, media, video, states } = openPage();
    load({ playing: false });
    media(VIDEO_SECONDS);
    expect(video.paused).toBe(true);
    expect(states().some((state) => state.status === "paused")).toBe(false);
    video.dispatchEvent(new Event("pause"));
    expect(states().at(-1).status).toBe("paused");
  });

  it("asks for a click when the browser refuses to start", async () => {
    const { load, video, fire, port } = openPage();
    load();
    video.play.mockRejectedValueOnce(Object.assign(new Error(), { name: "NotAllowedError" }));
    video.readyState = 4;
    fire("canplay");
    await Promise.resolve();
    await Promise.resolve();
    expect(port.sent.at(-1)).toEqual({ type: "attention", generation: 1, reason: "click" });
  });

  it("asks to be shown when a hidden tab that never played loads nothing", () => {
    const { load, timers, port } = openPage({ visible: false });
    load({ played: false });
    timers[0]();
    expect(port.sent.at(-1)).toEqual({ type: "attention", generation: 1, reason: "hidden" });
  });

  it("reports a video that YouTube cannot play", () => {
    const removed = openPage({ playability: "ERROR" });
    removed.load();
    expect(removed.states()[0].status).toBe("unavailable");
    const restricted = openPage({ playability: "LOGIN_REQUIRED" });
    restricted.load();
    expect(restricted.port.sent[0]).toEqual({ type: "sign_in", generation: 1 });
  });

  it("ignores commands for another generation", () => {
    const { load, media, send, video } = openPage();
    load();
    media(VIDEO_SECONDS);
    send({ type: "pause", generation: 7 });
    expect(video.paused).toBe(false);
  });

  it("pauses when the extension goes away, but not after the user took the tab over", () => {
    const lost = openPage();
    lost.load();
    lost.media(VIDEO_SECONDS);
    lost.port.onDisconnect.fire();
    expect(lost.video.paused).toBe(true);
    const taken = openPage();
    taken.load();
    taken.media(VIDEO_SECONDS);
    taken.send({ type: "detach", pause: false });
    taken.port.onDisconnect.fire();
    expect(taken.video.paused).toBe(false);
  });
});
