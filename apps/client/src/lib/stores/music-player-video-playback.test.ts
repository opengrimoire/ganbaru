// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { NativeMusicEffect, NativeMusicObservation, NativeMusicSnapshot } from "$lib/music/session/native-session";
import { localFileSourceFromPath } from "$lib/music/sources";

const mocks = vi.hoisted(() => ({
  command: vi.fn(), snapshot: vi.fn(), start: vi.fn(), host: vi.fn(),
  observe: vi.fn<(subscriptionId: string, observation: NativeMusicObservation) => Promise<void>>(),
  subscribe: vi.fn(), readFrame: vi.fn(), acknowledge: vi.fn(), unsubscribe: vi.fn(),
  channels: [] as { onmessage: (value: unknown) => void }[],
  frames: new Map<number, unknown>(),
}));
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    constructor(public onmessage: (value: unknown) => void) { mocks.channels.push(this); }
  },
  invoke: vi.fn(async () => null),
  isTauri: () => false,
}));
vi.mock("$lib/api/music-session", () => ({
  musicSessionCommand: mocks.command, musicSessionStart: mocks.start,
  musicSessionSnapshot: mocks.snapshot, musicSessionObserve: mocks.observe, musicSessionHost: mocks.host,
  musicSessionSubscribe: mocks.subscribe, musicSessionAcknowledge: mocks.acknowledge, musicSessionUnsubscribe: mocks.unsubscribe,
  musicSessionReadFrame: mocks.readFrame,
}));
vi.mock("$lib/api/media-player", async (original) => ({
  ...await original<typeof import("$lib/api/media-player")>(), probeLocalMedia: vi.fn(async () => ({ playableStartMs: 0 })),
}));
vi.mock("$lib/api/music", async (original) => ({
  ...await original<typeof import("$lib/api/music")>(), registerMediaFile: vi.fn(async () => "http://127.0.0.1/opening.webm"),
}));

const source = localFileSourceFromPath("/music/opening.webm", "Opening", null);

function snapshot(revision: number, overrides: Partial<NativeMusicSnapshot> = {}): NativeMusicSnapshot {
  return { soundscapeVersion: null, sessionId: "session", revision, generation: 1, queueRevision: 1, currentIndex: 0,
    currentSource: source, backend: "browser", status: "playing", positionMs: 1_000, durationMs: 113_000,
    volume: 1, muted: false, rate: 1, order: "in-order", repeatMode: "off", owner: "manual",
    context: null, playlistId: null, queueName: "", ad: false, tabPlayers: { youtube: "waiting", spotify: "waiting" }, canPrevious: false, canNext: true,
    issue: null, error: null, reviewCheckpointId: null, queue: null, ...overrides };
}

const load: NativeMusicEffect = { kind: "load", sessionId: "session", generation: 1, source, backend: "browser",
  positionMs: 0, autoplay: true, volume: 1, muted: false, rate: 1 };

let subscriptionId = "";
function receive(sequence: number, value: NativeMusicSnapshot, effects: NativeMusicEffect[] = []): void {
  mocks.frames.set(sequence, { subscriptionId, sequence, snapshot: value, effects, effectsExpireAtMs: Date.now() + 60_000 });
  mocks.channels.at(-1)?.onmessage({ kind: "update", subscriptionId, sequence });
}

function observedStatuses(): string[] {
  return mocks.observe.mock.calls.map(([, observation]) => observation.status);
}

/** Connects the store and plays a local video whose play promise never settles. */
async function playingVideo() {
  const { getMusicPlayer } = await import("./music-player.svelte");
  const player = getMusicPlayer();
  const element = document.createElement("video");
  let paused = true;
  Object.defineProperty(element, "paused", { get: () => paused });
  Object.defineProperty(element, "readyState", { value: 4 });
  element.load = () => undefined;
  element.play = vi.fn(() => { paused = false; return new Promise<void>(() => undefined); });
  element.pause = vi.fn(() => { paused = true; });
  player.registerLocalMedia(element);
  player.init();
  await vi.waitFor(() => expect(mocks.acknowledge).toHaveBeenCalledWith(subscriptionId, 1));
  element.addEventListener("play", (event) => player.handleLocalPlay(event));
  element.addEventListener("ended", (event) => { void player.handleLocalEnded(event); });
  receive(2, snapshot(2, { status: "loading" }), [load]);
  await vi.waitFor(() => expect(element.play).toHaveBeenCalled());
  element.dispatchEvent(new Event("play"));
  await vi.waitFor(() => expect(observedStatuses()).toContain("playing"));
  // The next report starts its own send instead of joining one in flight.
  await new Promise((resolve) => setTimeout(resolve, 0));
  return { player, element };
}

describe("local video playback", () => {
  beforeEach(() => {
    vi.resetModules(); vi.clearAllMocks();
    mocks.channels.length = 0; mocks.frames.clear();
    mocks.host.mockResolvedValue(undefined); mocks.unsubscribe.mockResolvedValue(undefined);
    mocks.acknowledge.mockResolvedValue(undefined); mocks.observe.mockResolvedValue(undefined);
    mocks.command.mockResolvedValue(snapshot(1, { status: "idle" }));
    mocks.readFrame.mockImplementation(async (_id: string, sequence: number) => mocks.frames.get(sequence));
    mocks.subscribe.mockImplementation(async (id: string) => { subscriptionId = id; receive(1, snapshot(1, { status: "idle" })); });
  });

  afterEach(async () => {
    const { getMusicPlayer } = await import("./music-player.svelte");
    getMusicPlayer().destroy();
  });

  it("reports the end of a video when a volume change is answered before the report is sent", async () => {
    const { player, element } = await playingVideo();
    let finishProgress = () => {};
    mocks.observe.mockImplementationOnce(() => new Promise<void>((resolve) => { finishProgress = () => resolve(); }));
    element.dispatchEvent(new Event("play"));
    element.dispatchEvent(new Event("ended"));
    mocks.command.mockResolvedValueOnce(snapshot(5, { status: "playing", volume: 0.4 }));
    await player.setVolume(0.4);
    expect(player.snapshot.status).toBe("playing");

    finishProgress();

    await vi.waitFor(() => expect(observedStatuses().at(-1)).toBe("ended"));
  });

  it("applies the volume, mute, and rate another window or a media key changed", async () => {
    const { player, element } = await playingVideo();
    receive(3, snapshot(3, { volume: 0.3, muted: true, rate: 1.5 }), [{ kind: "settings", generation: 1, volume: 0.3, muted: true, rate: 1.5 }]);
    await vi.waitFor(() => expect(element.playbackRate).toBe(1.5));
    expect(player.volumeControlValue).toBe(0.3);
    expect(player.muted).toBe(true);
  });

  it("goes quiet for the Focus completion sound and returns to the session volume", async () => {
    const { element } = await playingVideo();
    receive(3, snapshot(3, { volume: 0.8 }), [{ kind: "settings", generation: 1, volume: 0, muted: false, rate: 1 }]);
    await vi.waitFor(() => expect(element.volume).toBe(0));
    receive(4, snapshot(4, { volume: 0.8 }), [{ kind: "settings", generation: 1, volume: 0.8, muted: false, rate: 1 }]);
    await vi.waitFor(() => expect(element.volume).toBeCloseTo(0.8));
  });

  it("pauses a video whose play request never settles", async () => {
    const { element } = await playingVideo();
    receive(3, snapshot(3, { status: "paused" }), [{ kind: "pause", generation: 1 }]);
    await vi.waitFor(() => expect(element.paused).toBe(true));
  });

  it("repeats an end report that failed to send", async () => {
    const { player, element } = await playingVideo();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    mocks.observe.mockRejectedValueOnce(new Error("busy"));
    element.dispatchEvent(new Event("ended"));
    await vi.waitFor(() => expect(observedStatuses().at(-1)).toBe("ended"));
    const sends = mocks.observe.mock.calls.length;
    player.resumeSnapshotScheduler();
    await vi.waitFor(() => expect(mocks.observe).toHaveBeenCalledTimes(sends + 1));
    expect(observedStatuses().at(-1)).toBe("ended");
  });
});
