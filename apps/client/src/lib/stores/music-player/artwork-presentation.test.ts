import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createMusicArtworkPresenter,
  NO_MUSIC_ARTWORK,
  PREVIOUS_ARTWORK_LOADING_LIMIT_MS,
  PREVIOUS_ARTWORK_SWAP_LIMIT_MS,
  presentedArtworkUrl,
  previousArtworkUrl,
  type MusicArtworkPresentation,
  type MusicArtworkSubject,
} from "./artwork-presentation";
import { createMusicHostedMediaController } from "./hosted-media-controller";

type Reply = { resolve(url: string | null): void; reject(error: unknown): void };

function track(key: string): MusicArtworkSubject & { kind: "local-file" } {
  return { key, kind: "local-file", path: `/music/${key}.flac`, artworkPath: null };
}

function setup() {
  const state: { artwork: MusicArtworkPresentation } = { artwork: NO_MUSIC_ARTWORK };
  const replies = new Map<string, Reply[]>();
  const retained: string[][] = [];
  const presenter = createMusicArtworkPresenter({
    state,
    hostedMedia: createMusicHostedMediaController({
      currentUrls: () => [presentedArtworkUrl(state.artwork), previousArtworkUrl(state.artwork)]
        .filter((url): url is string => url !== null),
      retain: async (urls) => { retained.push(urls); },
      firstGeneration: 1,
    }),
    load: (subject) => new Promise((resolve, reject) => {
      if (subject.kind !== "local-file") throw new Error("Only local tracks load here");
      const { path } = subject;
      replies.set(path, [...(replies.get(path) ?? []), { resolve, reject }]);
    }),
  });
  async function reply(key: string, url: string | null, attempt = 0): Promise<void> {
    const pending = replies.get(track(key).path)?.[attempt];
    if (!pending) throw new Error(`No load for ${key}`);
    pending.resolve(url);
    await vi.advanceTimersByTimeAsync(0);
  }
  async function show(key: string, url: string): Promise<void> {
    presenter.present(track(key));
    await reply(key, url);
    presenter.imageLoaded();
    await vi.advanceTimersByTimeAsync(PREVIOUS_ARTWORK_SWAP_LIMIT_MS);
  }
  return {
    state, presenter, replies, retained, reply, show,
    shown: () => presentedArtworkUrl(state.artwork),
    previous: () => previousArtworkUrl(state.artwork),
  };
}

describe("Music artwork presentation", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => setTimeout(() => callback(0), 16));
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("keeps the previous cover until the next one paints", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    expect([player.shown(), player.previous()]).toEqual(["cover-a", "cover-a"]);

    await player.reply("b", "cover-b");
    expect([player.shown(), player.previous()]).toEqual(["cover-b", "cover-a"]);
    expect(player.retained.at(-1)).toEqual(["cover-b", "cover-a"]);

    player.presenter.imageLoaded();
    await vi.advanceTimersByTimeAsync(100);
    expect([player.shown(), player.previous()]).toEqual(["cover-b", null]);
    expect(player.retained.at(-1)).toEqual(["cover-b"]);
  });

  it("drops the previous cover at once for a track without one", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    await player.reply("b", null);
    expect([player.shown(), player.previous()]).toEqual([null, null]);
  });

  it("ends the transition at once when both tracks share the cover", async () => {
    const player = setup();
    await player.show("a", "shared");
    player.presenter.present(track("b"));
    await player.reply("b", "shared");
    expect([player.shown(), player.previous()]).toEqual(["shared", null]);
  });

  it("drops the previous cover when no surface reports the new image", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    await player.reply("b", "cover-b");
    await vi.advanceTimersByTimeAsync(PREVIOUS_ARTWORK_SWAP_LIMIT_MS);
    expect([player.shown(), player.previous()]).toEqual(["cover-b", null]);
  });

  it("drops the previous cover in a hidden window without animation frames", async () => {
    vi.stubGlobal("requestAnimationFrame", () => 0);
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    await player.reply("b", "cover-b");
    player.presenter.imageLoaded();
    await vi.advanceTimersByTimeAsync(PREVIOUS_ARTWORK_SWAP_LIMIT_MS);
    expect(player.previous()).toBeNull();
  });

  it("drops the previous cover when the next one takes too long, then still shows it", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    await vi.advanceTimersByTimeAsync(PREVIOUS_ARTWORK_LOADING_LIMIT_MS);
    expect([player.shown(), player.previous()]).toEqual([null, null]);
    await player.reply("b", "cover-b");
    expect([player.shown(), player.previous()]).toEqual(["cover-b", null]);
  });

  it("shows no cover when loading it fails", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    player.replies.get("/music/b.flac")?.[0]?.reject(new Error("unreadable"));
    await vi.advanceTimersByTimeAsync(0);
    expect([player.shown(), player.previous()]).toEqual([null, null]);
  });

  it("clears both covers at once when a video takes over, even with a load in flight", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    player.presenter.present(null);
    expect(player.state.artwork).toEqual(NO_MUSIC_ARTWORK);
    await player.reply("b", "cover-b");
    expect(player.state.artwork).toEqual(NO_MUSIC_ARTWORK);
    expect(player.retained.at(-1)).toEqual([]);
  });

  it("ignores the cover of a skipped track that arrives last", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.present(track("b"));
    player.presenter.present(track("c"));
    await player.reply("c", "cover-c");
    await player.reply("b", "cover-b");
    expect([player.shown(), player.previous()]).toEqual(["cover-c", "cover-a"]);
  });

  it("loads once for repeated snapshots of one track", async () => {
    const player = setup();
    player.presenter.present(track("a"));
    player.presenter.present(track("a"));
    await player.reply("a", "cover-a");
    player.presenter.present(track("a"));
    expect(player.replies.get("/music/a.flac")).toHaveLength(1);
  });

  it("loads a refused image once more before giving up", async () => {
    const player = setup();
    await player.show("a", "cover-a");
    player.presenter.imageFailed();
    expect(player.shown()).toBeNull();
    await player.reply("a", "cover-a", 1);
    expect(player.shown()).toBe("cover-a");
    player.presenter.imageFailed();
    expect(player.shown()).toBeNull();
    expect(player.replies.get("/music/a.flac")).toHaveLength(2);
  });
});
