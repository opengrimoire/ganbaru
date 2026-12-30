import { describe, expect, it } from "vitest";
import type { MusicInspectorDetail, MusicPlaylistMembership } from "$lib/music/library/contracts";
import {
  MUSIC_SKIP_TO_END_MS,
  musicSkipPartDraft,
  musicSkipPartsWrites,
  normalizeMusicSkipTime,
  parseMusicSkipTime,
  readMusicSkipParts,
  selectMusicSkipParts,
} from "./skip-parts";

const draft = (start: string, end: string) => ({ start, end, saved: null });

function membership(id: string, playlistId: string): MusicPlaylistMembership {
  return {
    id, playlistId, itemId: "song", weight: "more-often", enabled: true, startMs: null, endMs: null,
    volumeMilli: 800, rateMilli: null, orderKey: "a0", createdAtMs: 1, updatedAtMs: 1, version: 3,
  };
}

function detail(ranges: MusicInspectorDetail["membershipSkipRanges"]): MusicInspectorDetail {
  return {
    memberships: [membership("m1", "p1"), membership("m2", "p2")],
    membershipSkipRanges: ranges,
  } as Partial<MusicInspectorDetail> as MusicInspectorDetail;
}

describe("skipped part times", () => {
  it("reads times with and without a separator", () => {
    expect(parseMusicSkipTime("1:30")).toBe(90_000);
    expect(parseMusicSkipTime("1.30")).toBe(90_000);
    expect(parseMusicSkipTime("1:02:03")).toBe(3_723_000);
    expect(parseMusicSkipTime("90")).toBe(90_000);
    expect(parseMusicSkipTime("130")).toBe(90_000);
    expect(parseMusicSkipTime("1230")).toBe(750_000);
    expect(parseMusicSkipTime("10203")).toBe(3_723_000);
    expect(parseMusicSkipTime(" 5 ")).toBe(5_000);
  });

  it("rejects text that is not a time", () => {
    for (const text of ["", "abc", "1:7", "1:75", "175", "1:75:00", "-5", "1:2:3:4"]) {
      expect(parseMusicSkipTime(text)).toBeNull();
    }
  });

  it("shows a typed time in the usual form and keeps other text for correction", () => {
    expect(normalizeMusicSkipTime("130")).toBe("1:30");
    expect(normalizeMusicSkipTime("soon")).toBe("soon");
    expect(normalizeMusicSkipTime("")).toBe("");
  });
});

describe("skipped part rows", () => {
  it("uses the ends of the track for empty fields and leaves out empty rows", () => {
    expect(readMusicSkipParts([draft("3:00", ""), draft("", ""), draft("", "0:10")], 200_000)).toEqual({
      kind: "valid",
      parts: [{ startMs: 0, endMs: 10_000 }, { startMs: 180_000, endMs: MUSIC_SKIP_TO_END_MS }],
    });
  });

  it("orders parts and joins the ones that overlap or touch", () => {
    expect(readMusicSkipParts([draft("1:00", "1:20"), draft("0:30", "0:40"), draft("0:40", "1:10")], null)).toEqual({
      kind: "valid",
      parts: [{ startMs: 30_000, endMs: 80_000 }],
    });
  });

  it("names the row that cannot be saved", () => {
    expect(readMusicSkipParts([draft("0:10", "0:20"), draft("x", "")], null)).toEqual({ kind: "invalid", issue: "time", index: 1 });
    expect(readMusicSkipParts([draft("0:20", "0:20")], null)).toEqual({ kind: "invalid", issue: "order", index: 0 });
    expect(readMusicSkipParts([draft("4:00", "")], 200_000)).toEqual({ kind: "invalid", issue: "outside", index: 0 });
  });

  it("refuses parts that leave nothing to play", () => {
    expect(readMusicSkipParts([draft("", "2:00"), draft("1:30", "")], null)).toEqual({ kind: "invalid", issue: "whole-track", index: null });
    expect(readMusicSkipParts([draft("", "3:30")], 200_000)).toEqual({ kind: "invalid", issue: "whole-track", index: null });
  });

  it("keeps the exact saved times while their text is unchanged", () => {
    const saved = musicSkipPartDraft({ startMs: 10_400, endMs: 20_300 });
    expect(saved).toMatchObject({ start: "0:10", end: "0:20" });
    expect(readMusicSkipParts([{ ...saved, end: "0:25" }], null)).toEqual({ kind: "valid", parts: [{ startMs: 10_400, endMs: 25_000 }] });
    expect(musicSkipPartDraft({ startMs: 0, endMs: MUSIC_SKIP_TO_END_MS })).toMatchObject({ start: "", end: "" });
  });
});

describe("skipped parts across playlists", () => {
  const range = (membershipId: string, startMs: number) => ({ membershipId, ordinal: 0, startMs, endMs: startMs + 1_000 });

  it("tells whether every playlist skips the same parts", () => {
    expect(selectMusicSkipParts(detail([]), "p1")).toEqual({ parts: [], shared: true, uniform: true });
    expect(selectMusicSkipParts(detail([range("m1", 0), range("m2", 0)]), "p1")?.uniform).toBe(true);
    expect(selectMusicSkipParts(detail([range("m2", 5_000)]), "p1")).toEqual({ parts: [], shared: true, uniform: false });
    expect(selectMusicSkipParts(detail([]), "gone")).toBeNull();
  });

  it("writes one playlist or all of them and keeps their other settings", () => {
    const parts = [{ startMs: 0, endMs: 1_000 }];
    const one = musicSkipPartsWrites(detail([]), "p2", parts, false, 50);
    expect(one).toHaveLength(1);
    expect(one[0].membership).toMatchObject({ playlistId: "p2", weight: "more-often", volumeMilli: 800, expectedVersion: 3, updatedAtMs: 50 });
    expect(one[0].skipRanges).toEqual(parts);
    expect(musicSkipPartsWrites(detail([]), "p2", parts, true, 50).map((write) => write.membership.playlistId)).toEqual(["p1", "p2"]);
  });
});
