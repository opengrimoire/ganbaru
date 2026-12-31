import { describe, expect, it } from "vitest";
import {
  canGoBackInMusicSources,
  canGoForwardInMusicSources,
  createMusicSourceHistory,
  currentMusicSourceLocation,
  existingMusicSourceHistory,
  stepMusicSourceHistory,
  visitMusicSourceLocation,
} from "./navigation-history";

describe("Sources navigation history", () => {
  it("starts at all sources with both directions off", () => {
    const history = createMusicSourceHistory();
    expect(currentMusicSourceLocation(history)).toBeNull();
    expect(canGoBackInMusicSources(history)).toBe(false);
    expect(canGoForwardInMusicSources(history)).toBe(false);
  });

  it("goes back and forward through visited folders", () => {
    let history = visitMusicSourceLocation(visitMusicSourceLocation(createMusicSourceHistory(), "a"), "b");
    history = stepMusicSourceHistory(history, -1);
    expect(currentMusicSourceLocation(history)).toBe("a");
    expect(canGoForwardInMusicSources(history)).toBe(true);
    history = stepMusicSourceHistory(history, -1);
    expect(currentMusicSourceLocation(history)).toBeNull();
    expect(canGoBackInMusicSources(history)).toBe(false);
    expect(stepMusicSourceHistory(history, -1)).toBe(history);
    history = stepMusicSourceHistory(stepMusicSourceHistory(history, 1), 1);
    expect(currentMusicSourceLocation(history)).toBe("b");
    expect(stepMusicSourceHistory(history, 1)).toBe(history);
  });

  it("drops forward entries when a new folder is visited after going back", () => {
    let history = visitMusicSourceLocation(visitMusicSourceLocation(createMusicSourceHistory(), "a"), "b");
    history = visitMusicSourceLocation(stepMusicSourceHistory(history, -1), "c");
    expect(history.entries).toEqual([null, "a", "c"]);
    expect(canGoForwardInMusicSources(history)).toBe(false);
  });

  it("ignores a visit to the folder already shown", () => {
    const history = visitMusicSourceLocation(createMusicSourceHistory(), "a");
    expect(visitMusicSourceLocation(history, "a")).toBe(history);
  });

  it("steps over places that are gone and never repeats a place", () => {
    const history = ["a", "gone", "a", "b"].reduce(visitMusicSourceLocation, createMusicSourceHistory());
    const existing = existingMusicSourceHistory(history, (location) => location !== "gone");
    expect(existing).toEqual({ entries: [null, "a", "b"], index: 2 });
    expect(currentMusicSourceLocation(stepMusicSourceHistory(existing, -1))).toBe("a");
  });

  it("keeps the current place even when it is gone", () => {
    const history = visitMusicSourceLocation(visitMusicSourceLocation(createMusicSourceHistory(), "a"), "gone");
    expect(existingMusicSourceHistory(history, (location) => location !== "gone")).toEqual({ entries: [null, "a", "gone"], index: 2 });
  });
});
