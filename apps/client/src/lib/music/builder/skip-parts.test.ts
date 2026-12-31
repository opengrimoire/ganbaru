import { describe, expect, it } from "vitest";
import {
  beginMusicPartAt,
  endMusicPartAt,
  formatMusicSkipTime,
  keepsWholeMusicTrack,
  keptMusicParts,
  moveMusicPartEdge,
  musicPlaybackRanOn,
  musicSkipReachesEnd,
  nextMusicSkipJump,
  skippedMusicParts,
  MUSIC_SKIP_TO_END_MS,
} from "./skip-parts";

const DURATION_MS = 300_000;
const END = MUSIC_SKIP_TO_END_MS;
const whole = [{ startMs: 0, endMs: END }];
const intro = { startMs: 0, endMs: 60_000 };
const middle = { startMs: 60_000, endMs: 90_000 };
const ending = { startMs: 180_000, endMs: END };

describe("formatMusicSkipTime", () => {
  it("shows tenths and carries them into the seconds", () => {
    expect(formatMusicSkipTime(90_540)).toBe("1:30.5");
    expect(formatMusicSkipTime(59_960)).toBe("1:00.0");
  });
});

describe("kept and skipped parts", () => {
  it("are the opposite of each other", () => {
    for (const skipped of [[], [middle], [middle, ending], [{ startMs: 0, endMs: 12_000 }, middle]]) {
      expect(skippedMusicParts(keptMusicParts(skipped, DURATION_MS))).toEqual(skipped);
    }
    expect(keptMusicParts([middle, ending], DURATION_MS)).toEqual([intro, { startMs: 90_000, endMs: 180_000 }]);
  });

  it("keeps nothing after a skipped part that ends with the track", () => {
    expect(keptMusicParts([{ startMs: 180_000, endMs: DURATION_MS }], DURATION_MS)).toEqual([{ startMs: 0, endMs: 180_000 }]);
  });

  it("skips nothing when no part is left", () => {
    expect(skippedMusicParts([])).toEqual([]);
  });

  it("tells the whole track from a part of it", () => {
    expect(keepsWholeMusicTrack(whole)).toBe(true);
    expect(keepsWholeMusicTrack([intro])).toBe(false);
    expect(keepsWholeMusicTrack([intro, ending])).toBe(false);
  });
});

describe("setting where kept parts begin and end", () => {
  it("keeps two parts of a track by going through it once", () => {
    const first = endMusicPartAt(whole, 60_000, DURATION_MS);
    expect(first).toEqual([intro]);
    const second = beginMusicPartAt(first, 180_000, DURATION_MS)!;
    expect(second).toEqual([intro, ending]);
    expect(endMusicPartAt(second, 270_000, DURATION_MS)).toEqual([intro, { startMs: 180_000, endMs: 270_000 }]);
  });

  it("moves an end later or earlier when it is set again", () => {
    expect(endMusicPartAt([intro], 65_000, DURATION_MS)).toEqual([{ startMs: 0, endMs: 65_000 }]);
    expect(endMusicPartAt([intro], 55_000, DURATION_MS)).toEqual([{ startMs: 0, endMs: 55_000 }]);
    expect(endMusicPartAt([intro, ending], 65_000, DURATION_MS)).toEqual([{ startMs: 0, endMs: 65_000 }, ending]);
  });

  it("moves a beginning later or earlier when it is set again", () => {
    expect(beginMusicPartAt([intro, ending], 185_000, DURATION_MS)).toEqual([intro, { startMs: 185_000, endMs: END }]);
    expect(beginMusicPartAt([intro, ending], 175_000, DURATION_MS)).toEqual([intro, { startMs: 175_000, endMs: END }]);
  });

  it("joins parts that meet", () => {
    expect(endMusicPartAt([intro, ending], 179_800, DURATION_MS)).toEqual(whole);
    expect(beginMusicPartAt([intro], 60_000, DURATION_MS)).toEqual(whole);
  });

  it("takes a moment beside an end of the track as that end", () => {
    expect(beginMusicPartAt([{ startMs: 5_000, endMs: 60_000 }], 300, DURATION_MS)).toEqual([intro]);
    expect(endMusicPartAt([intro], DURATION_MS - 300, DURATION_MS)).toEqual(whole);
  });

  it("changes nothing where a part would be too short or has no beginning", () => {
    const parts = [intro, ending];
    expect(beginMusicPartAt(parts, 59_500, DURATION_MS)).toBe(parts);
    expect(beginMusicPartAt([intro], DURATION_MS, DURATION_MS)).toEqual([intro]);
    expect(endMusicPartAt(parts, 180_500, DURATION_MS)).toBe(parts);
    const late = [ending];
    expect(endMusicPartAt(late, 60_000, DURATION_MS)).toBe(late);
    expect(endMusicPartAt(whole, DURATION_MS, DURATION_MS)).toBe(whole);
  });

  it("refuses a fourth part, but still moves the three", () => {
    const parts = [intro, { startMs: 100_000, endMs: 120_000 }, { startMs: 180_000, endMs: 200_000 }];
    expect(beginMusicPartAt(parts, 250_000, DURATION_MS)).toBeNull();
    expect(beginMusicPartAt(parts, 170_000, DURATION_MS)?.[2]).toEqual({ startMs: 170_000, endMs: 200_000 });
    expect(endMusicPartAt(parts, 250_000, DURATION_MS)[2]).toEqual({ startMs: 180_000, endMs: 250_000 });
  });
});

describe("moveMusicPartEdge", () => {
  const second = { startMs: 90_000, endMs: 180_000 };

  it("stops an edge at the other edge and at the parts beside it", () => {
    expect(moveMusicPartEdge([intro, second], 1, "start", 10_000, DURATION_MS)[1].startMs).toBe(60_500);
    expect(moveMusicPartEdge([intro, second], 1, "start", 190_000, DURATION_MS)[1].startMs).toBe(179_000);
    expect(moveMusicPartEdge([intro, second], 0, "end", 100_000, DURATION_MS)[0].endMs).toBe(89_500);
    expect(moveMusicPartEdge([intro, second], 1, "end", 10_000, DURATION_MS)[1].endMs).toBe(91_000);
  });

  it("brings an end back from the end of the track and returns it there", () => {
    const shorter = moveMusicPartEdge(whole, 0, "end", 295_000, DURATION_MS);
    expect(shorter).toEqual([{ startMs: 0, endMs: 295_000 }]);
    expect(moveMusicPartEdge(shorter, 0, "end", 350_000, DURATION_MS)).toEqual(whole);
  });

  it("returns the same parts when nothing moves", () => {
    const parts = [intro, second];
    expect(moveMusicPartEdge(parts, 1, "start", 90_020, DURATION_MS)).toBe(parts);
    expect(moveMusicPartEdge(parts, 3, "start", 0, DURATION_MS)).toBe(parts);
  });
});

describe("musicSkipReachesEnd", () => {
  it("counts an end at or past the end of a known duration", () => {
    expect(musicSkipReachesEnd(ending, 0)).toBe(true);
    expect(musicSkipReachesEnd({ startMs: 0, endMs: DURATION_MS }, DURATION_MS)).toBe(true);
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
    expect(nextMusicSkipJump([middle, ending], 50_000, 50_250)).toBeNull();
    expect(nextMusicSkipJump([middle, ending], 58_750, 59_000)).toEqual({ aheadMs: 1_000, part: middle });
  });

  it("jumps at once after playback ran into a part", () => {
    expect(nextMusicSkipJump([middle], 59_900, 60_150)).toEqual({ aheadMs: 0, part: middle });
  });

  it("plays a part that a person seeks into", () => {
    expect(nextMusicSkipJump([middle], null, 60_150)).toBeNull();
    expect(nextMusicSkipJump([middle], 61_000, 61_250)).toBeNull();
  });

  it("jumps over an opening part from the first moment only", () => {
    const opening = { startMs: 0, endMs: 12_000 };
    expect(nextMusicSkipJump([opening], null, 0)).toEqual({ aheadMs: 0, part: opening });
    expect(nextMusicSkipJump([opening], null, 5_000)).toBeNull();
  });
});
