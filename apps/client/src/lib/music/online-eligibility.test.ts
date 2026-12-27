import { describe, expect, it } from "vitest";
import { musicItemCountsAsPlayable, onlineResolutionAllowsPlayback } from "./online-eligibility";

describe("online resolution eligibility", () => {
  it.each([
    ["ready", true],
    ["resolving", true],
    [null, true],
    ["unavailable", false],
  ] as const)("treats %s as playable: %s", (state, playable) => {
    expect(onlineResolutionAllowsPlayback(state)).toBe(playable);
  });

  it("counts online items by resolution state and local files by device availability", () => {
    expect(musicItemCountsAsPlayable({ sourceKind: "youtube-video", availability: "unknown", youtubeResolutionState: "ready" })).toBe(true);
    expect(musicItemCountsAsPlayable({ sourceKind: "youtube-video", availability: "available", youtubeResolutionState: "unavailable" })).toBe(false);
    expect(musicItemCountsAsPlayable({ sourceKind: "spotify-track", availability: "unknown", youtubeResolutionState: "resolving" })).toBe(true);
    expect(musicItemCountsAsPlayable({ sourceKind: "spotify-track", availability: "available", youtubeResolutionState: "unavailable" })).toBe(false);
    expect(musicItemCountsAsPlayable({ sourceKind: "local-file", availability: "available", youtubeResolutionState: null })).toBe(true);
    expect(musicItemCountsAsPlayable({ sourceKind: "local-file", availability: "unknown", youtubeResolutionState: null })).toBe(false);
  });
});
