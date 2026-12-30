import { describe, expect, it } from "vitest";
import {
  addMusicSkipPart,
  formatMusicSkipTime,
  moveMusicSkipEdge,
  musicPlaybackRanOn,
  musicSkipLeadInMs,
  musicSkipReachesEnd,
  nextMusicSkipJump,
  MUSIC_SKIP_PART_LIMIT,
  MUSIC_SKIP_TO_END_MS,
} from "./skip-parts";

const DURATION_MS = 200_000;
const middle = { startMs: 60_000, endMs: 90_000 };
const ending = { startMs: 180_000, endMs: MUSIC_SKIP_TO_END_MS };

describe("formatMusicSkipTime", () => {
  it("shows tenths and carries them into the seconds", () => {
    expect(formatMusicSkipTime(90_540)).toBe("1:30.5");
    expect(formatMusicSkipTime(59_960)).toBe("1:00.0");
  });
});

describe("addMusicSkipPart", () => {
  it("marks a part in either direction and keeps the order of the track", () => {
    expect(addMusicSkipPart([ending], 90_000, 60_000, DURATION_MS)).toEqual({ kind: "added", parts: [middle, ending], index: 0 });
  });

  it("stores an end beside the end of the track as the end of the track", () => {
    expect(addMusicSkipPart([middle], 180_000, DURATION_MS - 300, DURATION_MS)).toEqual({ kind: "added", parts: [middle, ending], index: 1 });
  });

  it("joins the parts it meets", () => {
    expect(addMusicSkipPart([middle, { startMs: 100_000, endMs: 110_000 }], 80_000, 100_000, DURATION_MS)).toEqual({
      kind: "added", parts: [{ startMs: 60_000, endMs: 110_000 }], index: 0,
    });
  });

  it("refuses a part that is too short, leaves nothing to play, or is one too many", () => {
    expect(addMusicSkipPart([], 1_000, 1_200, DURATION_MS)).toEqual({ kind: "too-short" });
    expect(addMusicSkipPart([{ startMs: 0, endMs: 100_000 }], 100_000, MUSIC_SKIP_TO_END_MS, DURATION_MS)).toEqual({ kind: "whole-track" });
    const full = Array.from({ length: MUSIC_SKIP_PART_LIMIT }, (_, index) => ({ startMs: index * 2_000, endMs: index * 2_000 + 1_000 }));
    expect(addMusicSkipPart(full, 150_000, 160_000, DURATION_MS)).toEqual({ kind: "full" });
  });
});

describe("moveMusicSkipEdge", () => {
  it("stops an edge at the other edge and at the parts beside it", () => {
    expect(moveMusicSkipEdge([middle, ending], 0, "start", 95_000, DURATION_MS)[0]).toEqual({ startMs: 89_500, endMs: 90_000 });
    expect(moveMusicSkipEdge([middle, ending], 0, "end", 190_000, DURATION_MS)[0]).toEqual({ startMs: 60_000, endMs: 179_500 });
    expect(moveMusicSkipEdge([middle, ending], 1, "start", 10_000, DURATION_MS)[1]).toEqual({ startMs: 90_500, endMs: MUSIC_SKIP_TO_END_MS });
  });

  it("brings an end back from the end of the track and returns it there", () => {
    const shorter = moveMusicSkipEdge([ending], 0, "end", 195_000, DURATION_MS);
    expect(shorter).toEqual([{ startMs: 180_000, endMs: 195_000 }]);
    expect(moveMusicSkipEdge(shorter, 0, "end", 250_000, DURATION_MS)).toEqual([ending]);
  });

  it("returns the same parts when nothing moves or nothing would be left to play", () => {
    const parts = [ending];
    expect(moveMusicSkipEdge(parts, 0, "start", 180_020, DURATION_MS)).toBe(parts);
    expect(moveMusicSkipEdge(parts, 0, "start", 0, DURATION_MS)).toBe(parts);
    expect(moveMusicSkipEdge(parts, 3, "start", 0, DURATION_MS)).toBe(parts);
  });
});

describe("musicSkipLeadInMs", () => {
  it("starts shortly before a part, but after the part before it", () => {
    expect(musicSkipLeadInMs([middle, { startMs: 91_000, endMs: 95_000 }], 0)).toBe(58_000);
    expect(musicSkipLeadInMs([middle, { startMs: 91_000, endMs: 95_000 }], 1)).toBe(90_000);
  });

  it("starts after a part that opens the track", () => {
    expect(musicSkipLeadInMs([{ startMs: 0, endMs: 12_000 }], 0)).toBe(12_000);
  });
});

describe("musicSkipReachesEnd", () => {
  it("counts an end at or past the end of a known duration", () => {
    expect(musicSkipReachesEnd(ending, 0)).toBe(true);
    expect(musicSkipReachesEnd({ startMs: 0, endMs: 200_000 }, DURATION_MS)).toBe(true);
    expect(musicSkipReachesEnd(middle, 0)).toBe(false);
  });
});

describe("musicPlaybackRanOn", () => {
  it("tells playback from a seek by how far the position moved", () => {
    const before = { positionMs: 10_000, atMs: 0 };
    expect(musicPlaybackRanOn(before, { positionMs: 10_260, atMs: 250 }, 1)).toBe(true);
    expect(musicPlaybackRanOn(before, { positionMs: 12_000, atMs: 1_000 }, 2)).toBe(true);
    expect(musicPlaybackRanOn(before, { positionMs: 11_000, atMs: 250 }, 1)).toBe(false);
    expect(musicPlaybackRanOn(before, { positionMs: 9_000, atMs: 250 }, 1)).toBe(false);
  });
});

describe("nextMusicSkipJump", () => {
  it("plans a jump only when the next part is close", () => {
    expect(nextMusicSkipJump([middle, ending], 50_000, 50_250, true)).toBeNull();
    expect(nextMusicSkipJump([middle, ending], 58_750, 59_000, true)).toEqual({ aheadMs: 1_000, part: middle });
  });

  it("jumps at once after playback ran into a part", () => {
    expect(nextMusicSkipJump([middle], 59_900, 60_150, true)).toEqual({ aheadMs: 0, part: middle });
  });

  it("plays a part that a person seeks into", () => {
    expect(nextMusicSkipJump([middle], null, 60_150, true)).toBeNull();
    expect(nextMusicSkipJump([middle], 61_000, 61_250, true)).toBeNull();
  });

  it("jumps over an opening part unless it is being edited", () => {
    const opening = { startMs: 0, endMs: 12_000 };
    expect(nextMusicSkipJump([opening], null, 0, true)).toEqual({ aheadMs: 0, part: opening });
    expect(nextMusicSkipJump([opening], null, 0, false)).toBeNull();
    expect(nextMusicSkipJump([opening], null, 5_000, true)).toBeNull();
  });
});
