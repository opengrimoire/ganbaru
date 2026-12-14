import { describe, expect, it } from "vitest";
import { DEFAULT_PLAYBACK_SNAPSHOT } from "$lib/music/playback";
import { MusicBrowserPlayback } from "./browser-playback";

describe("MusicBrowserPlayback", () => {
  it("keeps the decoder's ended status when a native snapshot replaces the presented one", () => {
    const presentation = { snapshot: { ...DEFAULT_PLAYBACK_SNAPSHOT } };
    const playback = new MusicBrowserPlayback(presentation);
    playback.snapshot = { ...playback.snapshot, status: "ended", positionMs: 113_000, durationMs: 113_000 };
    expect(presentation.snapshot.status).toBe("ended");

    presentation.snapshot = { ...presentation.snapshot, status: "playing", positionMs: 112_800, volume: 0.3, rate: 1.5 };

    expect(playback.snapshot).toEqual({
      status: "ended", positionMs: 113_000, durationMs: 113_000, error: null, volume: 0.3, rate: 1.5,
    });
  });

  it("leaves the presented playback of another backend alone when the decoder is cleared", () => {
    const presentation = { snapshot: { ...DEFAULT_PLAYBACK_SNAPSHOT } };
    const playback = new MusicBrowserPlayback(presentation);
    playback.snapshot = { ...playback.snapshot, status: "ended" };
    presentation.snapshot = { ...presentation.snapshot, status: "playing" };

    playback.clear();

    expect(playback.status).toBe("idle");
    expect(presentation.snapshot.status).toBe("playing");
  });
});
