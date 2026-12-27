import { describe, expect, it } from "vitest";
import type { MusicYouTubeSourcePreview } from "./youtube-source-resolver";
import {
  IDLE_ONLINE_RESOLUTION,
  isCurrentOnlineResolution,
  transitionOnlineResolution,
  type OnlineResolutionState,
} from "./online-resolution-state";

const preview: MusicYouTubeSourcePreview = {
  kind: "youtube-video", videoId: "abcDEF_1234", playlistId: null, title: "Video", channel: "Channel",
  durationMs: 1_000, videoIds: ["abcDEF_1234"], videos: [], partial: false, duplicateCount: 0,
};

function resolving(controller = new AbortController()): Extract<OnlineResolutionState, { phase: "resolving" }> {
  return { phase: "resolving", controller, progress: null };
}

describe("transitionOnlineResolution", () => {
  it("starts from every phase and replaces an earlier outcome", () => {
    const controller = new AbortController();
    const states: OnlineResolutionState[] = [
      IDLE_ONLINE_RESOLUTION,
      resolving(),
      { phase: "resolved", preview },
      { phase: "failed", error: "offline", needsAccess: false, progress: null },
    ];
    for (const state of states) {
      expect(transitionOnlineResolution(state, { type: "started", controller })).toEqual(resolving(controller));
    }
  });

  it("keeps the latest progress of the running request only", () => {
    const current = resolving();
    const progress = { phase: "reading", read: 30, total: 47, hidden: false } as const;
    const progressed = transitionOnlineResolution(current, { type: "progressed", controller: current.controller, progress });
    expect(progressed).toEqual({ ...current, progress });
    expect(transitionOnlineResolution(progressed, { type: "progressed", controller: new AbortController(), progress: { phase: "connecting" } }))
      .toBe(progressed);
    const resolved: OnlineResolutionState = { phase: "resolved", preview };
    expect(transitionOnlineResolution(resolved, { type: "progressed", controller: current.controller, progress })).toBe(resolved);
  });

  it("settles only the running request", () => {
    const current = resolving();
    const stale = new AbortController();
    expect(isCurrentOnlineResolution(current, current.controller)).toBe(true);
    expect(isCurrentOnlineResolution(current, stale)).toBe(false);
    expect(transitionOnlineResolution(current, { type: "resolved", controller: stale, preview })).toBe(current);
    expect(transitionOnlineResolution(current, { type: "failed", controller: stale, error: "x", needsAccess: false })).toBe(current);
    expect(transitionOnlineResolution(current, { type: "settled", controller: stale })).toBe(current);
  });

  it("records the running request's preview or error", () => {
    const current = resolving();
    expect(transitionOnlineResolution(current, { type: "resolved", controller: current.controller, preview }))
      .toEqual({ phase: "resolved", preview });
    expect(transitionOnlineResolution(current, { type: "failed", controller: current.controller, error: "offline", needsAccess: false }))
      .toEqual({ phase: "failed", error: "offline", needsAccess: false, progress: null });
  });

  it("returns to idle when the running request settles without an outcome", () => {
    const current = resolving();
    expect(transitionOnlineResolution(current, { type: "settled", controller: current.controller }))
      .toBe(IDLE_ONLINE_RESOLUTION);
  });

  it("ignores a settle or outcome once the request already finished", () => {
    const controller = new AbortController();
    const resolved: OnlineResolutionState = { phase: "resolved", preview };
    expect(transitionOnlineResolution(resolved, { type: "settled", controller })).toBe(resolved);
    expect(transitionOnlineResolution(resolved, { type: "failed", controller, error: "late", needsAccess: false })).toBe(resolved);
  });

  it("cancels only a running request and keeps a finished outcome", () => {
    expect(transitionOnlineResolution(resolving(), { type: "cancelled" })).toBe(IDLE_ONLINE_RESOLUTION);
    const resolved: OnlineResolutionState = { phase: "resolved", preview };
    const failed: OnlineResolutionState = { phase: "failed", error: "offline", needsAccess: false, progress: null };
    expect(transitionOnlineResolution(resolved, { type: "cancelled" })).toBe(resolved);
    expect(transitionOnlineResolution(failed, { type: "cancelled" })).toBe(failed);
    expect(transitionOnlineResolution(IDLE_ONLINE_RESOLUTION, { type: "cancelled" })).toBe(IDLE_ONLINE_RESOLUTION);
  });
});
