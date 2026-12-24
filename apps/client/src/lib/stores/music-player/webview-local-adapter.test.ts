import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_PLAYBACK_SNAPSHOT, type PlaybackSnapshot } from "$lib/music/playback";
import { localFileSourceFromPath } from "$lib/music/sources";
import { NO_WEBVIEW_LOCAL_MEDIA } from "./local-media-state";
import {
  canNudgePlayableStart,
  createMusicWebviewLocalAdapter,
  nextPlayableStartCandidateMs,
  type MusicWebviewLocalState,
} from "./webview-local-adapter";

/** The parts of a media element the adapter drives, with a play promise each test settles itself. */
class FakeMediaElement {
  paused = true;
  ended = false;
  muted = false;
  volume = 1;
  playbackRate = 1;
  currentTime = 0;
  duration = 113;
  readyState = 4;
  error: { code: number } | null = null;
  seekable = { length: 0, start: () => 0, end: () => 0 };
  private settle: { resolve: () => void; reject: (error: Error) => void } | null = null;

  play(): Promise<void> {
    this.paused = false;
    return new Promise((resolve, reject) => { this.settle = { resolve, reject }; });
  }
  pause(): void { this.paused = true; }
  load(): void {}
  removeAttribute(): void {}
  startPlaying(): void { this.settle?.resolve(); }
  rejectPlay(name: string): void { this.settle?.reject(Object.assign(new Error(name), { name })); }
}

async function flush(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
}

function setup() {
  const element = new FakeMediaElement();
  const state: MusicWebviewLocalState & { snapshot: PlaybackSnapshot } = {
    currentSource: localFileSourceFromPath("/music/opening.webm", "Opening", null),
    snapshot: { ...DEFAULT_PLAYBACK_SNAPSHOT, status: "loading" },
    playerError: null,
    muted: false,
    localMediaElement: element as unknown as HTMLMediaElement,
    localMedia: NO_WEBVIEW_LOCAL_MEDIA,
  };
  const persist = vi.fn(async () => undefined);
  const adapter = createMusicWebviewLocalAdapter({
    state, playback: state, effectiveVolume: () => 1, updateExternalControls: vi.fn(), persist,
  });
  const event = { currentTarget: element } as unknown as Event;
  return { element, state, persist, adapter, event };
}

describe("Music WebView local adapter", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("HTMLMediaElement", FakeMediaElement);
    vi.stubGlobal("window", globalThis);
    vi.spyOn(console, "error").mockImplementation(() => undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("prefers the seekable start and then a bounded forward nudge", () => {
    expect(nextPlayableStartCandidateMs(0, 2_500, 0)).toBe(2_500);
    expect(nextPlayableStartCandidateMs(2_500, 2_500, 0)).toBe(3_500);
  });

  it("stops nudging after decoded data or the retry bound", () => {
    expect(canNudgePlayableStart(0, 11)).toBe(true);
    expect(canNudgePlayableStart(0, 12)).toBe(false);
    expect(canNudgePlayableStart(2, 0)).toBe(false);
  });

  it("reports playback once the element starts", async () => {
    const { element, state, persist, adapter } = setup();
    adapter.play();
    expect(state.snapshot.status).toBe("loading");
    element.startPlaying();
    await flush();
    expect(state.snapshot.status).toBe("playing");
    expect(persist).toHaveBeenCalled();
  });

  it("pauses while a play request is still pending and ignores its late outcome", async () => {
    for (const outcome of ["resolved", "AbortError"]) {
      const { element, state, adapter } = setup();
      adapter.play();
      adapter.pause();
      expect(element.paused).toBe(true);
      if (outcome === "resolved") element.startPlaying();
      else element.rejectPlay(outcome);
      await flush();
      expect(state.snapshot.status).toBe("paused");
      expect(state.playerError).toBeNull();
    }
  });

  it("reports a rejected play that nothing superseded", async () => {
    const { element, state, persist, adapter } = setup();
    adapter.play();
    element.rejectPlay("NotAllowedError");
    await flush();
    expect(state.snapshot).toMatchObject({ status: "error", error: "local-play-rejected" });
    expect(persist).toHaveBeenCalled();
  });

  it("keeps the media error when the pending play then rejects and the element pauses", async () => {
    const { element, state, adapter, event } = setup();
    adapter.play();
    element.error = { code: 3 };
    adapter.handleError(event);
    element.rejectPlay("NotSupportedError");
    await flush();
    adapter.handlePause(event);
    expect(state.snapshot).toMatchObject({ status: "error", error: "local-decode" });
  });

  it("ignores a queued play event that a pause followed", () => {
    const { state, adapter, event } = setup();
    adapter.play();
    adapter.pause();
    adapter.handlePlay(event);
    expect(state.snapshot.status).toBe("paused");
  });

  it("ignores a queued pause event that a new play followed", () => {
    const { state, adapter, event } = setup();
    adapter.play();
    adapter.handlePlay(event);
    adapter.pause();
    adapter.play();
    adapter.handlePlay(event);
    adapter.handlePause(event);
    expect(state.snapshot.status).toBe("playing");
  });

  it("reports an ended element whose event was missed, once", () => {
    const { element, state, persist, adapter } = setup();
    state.snapshot = { ...state.snapshot, status: "playing" };
    adapter.reconcileEnded();
    expect(persist).not.toHaveBeenCalled();
    element.ended = true;
    adapter.reconcileEnded();
    adapter.reconcileEnded();
    expect(state.snapshot.status).toBe("ended");
    expect(persist).toHaveBeenCalledTimes(1);
  });

  it("fails a file that never decodes a frame so the session can move on", async () => {
    const { element, state, persist, adapter } = setup();
    element.readyState = 0;
    adapter.play();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(state.snapshot.status).not.toBe("error");
    await vi.advanceTimersByTimeAsync(10_000);
    expect(state.snapshot).toMatchObject({ status: "error", error: "local-failed" });
    expect(element.paused).toBe(true);
    expect(persist).toHaveBeenCalled();
  });

  it("does not expire a start that was paused", async () => {
    const { element, state, adapter } = setup();
    element.readyState = 0;
    adapter.play();
    adapter.pause();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(state.snapshot.status).toBe("paused");
  });
});
