import { describe, expect, it } from "vitest";
import type { NativeMusicQueueEntry } from "$lib/music/session/native-session";
import type { MusicSource } from "$lib/music/sources";
import { presentMusicQueue, sameIdSet, sameMusicSource, sameSkipBreakdown } from "./queue-presentation";
import { emptyMusicSkipBreakdown } from "$lib/music/playlists/playback";

const NOW = 1_000_000;

const localSource: MusicSource = {
  kind: "local-file", originalInput: "a.flac", identity: "root:a.flac", title: "A", startMs: null, endMs: null,
  path: "/music/a.flac", artworkPath: null,
};
const streamedSource: MusicSource = {
  kind: "youtube-video", originalInput: "https://youtu.be/v", identity: "youtube:v", title: "V", startMs: null, endMs: null,
  videoId: "v", playlistId: null,
};

function entry(itemId: string, change: Partial<NativeMusicQueueEntry> = {}): NativeMusicQueueEntry {
  return {
    itemId, membershipId: `membership-${itemId}`, source: localSource, backend: "native-audio", availability: "available",
    enabled: true, weight: "normal", snoozedUntil: null, snoozedIndefinitely: false, embeddingBlocked: false, bound: true,
    phaseAllowed: true, skipRanges: [], volume: null, rate: null, ...change,
  };
}

describe("presentMusicQueue", () => {
  it("counts each skipped entry under its first reason", () => {
    const presentation = presentMusicQueue([
      entry("disabled", { enabled: false, snoozedIndefinitely: true }),
      entry("phase", { phaseAllowed: false }),
      entry("snoozed", { snoozedUntil: NOW + 10 }),
      entry("unbound", { bound: false }),
      entry("offline", { source: streamedSource }),
      entry("blocked", { embeddingBlocked: true }),
      entry("missing", { availability: "missing" }),
      entry("playable"),
    ], false, NOW);

    expect(presentation.skipBreakdown).toEqual({
      ...emptyMusicSkipBreakdown(),
      disabled: 1, "phase-constraint": 1, snoozed: 1, "unbound-root": 1, offline: 1, "embedding-blocked": 1, unavailable: 1,
    });
    expect([...presentation.snoozedItemIds]).toEqual(["disabled", "snoozed"]);
  });

  it("reports the earliest snooze end, ignoring snoozes without an end and ended ones", () => {
    const presentation = presentMusicQueue([
      entry("forever", { snoozedIndefinitely: true }),
      entry("later", { snoozedUntil: NOW + 500 }),
      entry("sooner", { snoozedUntil: NOW + 100 }),
      entry("ended", { snoozedUntil: NOW }),
    ], true, NOW);

    expect(presentation.nextSnoozeEnd).toBe(NOW + 100);
    expect(presentation.snoozedItemIds).toEqual(new Set(["forever", "later", "sooner"]));
    expect(presentMusicQueue([entry("forever", { snoozedIndefinitely: true })], true, NOW).nextSnoozeEnd).toBeNull();
  });

  it("streams online, so a streamed entry is not skipped", () => {
    expect(presentMusicQueue([entry("online", { source: streamedSource })], true, NOW).skipBreakdown.offline).toBe(0);
  });
});

describe("frame comparisons", () => {
  it("treats equal ids, counts, and source fields as the same", () => {
    expect(sameIdSet(new Set(["a", "b"]), new Set(["b", "a"]))).toBe(true);
    expect(sameIdSet(new Set(["a"]), new Set(["b"]))).toBe(false);
    expect(sameSkipBreakdown(emptyMusicSkipBreakdown(), emptyMusicSkipBreakdown())).toBe(true);
    expect(sameSkipBreakdown(emptyMusicSkipBreakdown(), { ...emptyMusicSkipBreakdown(), offline: 1 })).toBe(false);
    expect(sameMusicSource(localSource, { ...localSource })).toBe(true);
    expect(sameMusicSource(localSource, { ...localSource, title: "B" })).toBe(false);
    expect(sameMusicSource(localSource, null)).toBe(false);
    expect(sameMusicSource(null, null)).toBe(true);
  });
});
