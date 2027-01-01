import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import { SETTINGS_SECTION_IDS } from "$lib/settings/types";
import { titleBarShortcutAction, TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import {
  TOUR_EXCLUSIONS,
  appRunTourSteps,
  chatViewLoad,
  notesViewLoad,
  parseAppRunPlan,
  shortcutKeyboardEventInit,
  tourExclusions,
  tourSettingsSections,
  tourViews,
  visitedRows,
} from "./plan";

const PLAN = {
  tour: "full", sampleHoldMs: 3000, tourStepMs: 1500, calendarWeekSteps: 60, calendarSettleMs: 5000,
  visitedItems: 20, rounds: 10, roundSettleMs: 30_000,
};

describe("parseAppRunPlan", () => {
  it("accepts a plan of non-negative integers and drops nothing it needs", () => {
    expect(parseAppRunPlan({ ...PLAN })).toEqual(PLAN);
    expect(parseAppRunPlan({ ...PLAN, calendarWeekSteps: 0 }).calendarWeekSteps).toBe(0);
  });

  it("refuses values that are not objects", () => {
    expect(() => parseAppRunPlan(null)).toThrow("not an object");
    expect(() => parseAppRunPlan("plan")).toThrow("not an object");
  });

  it("names the first missing, negative, fractional, or non-numeric field", () => {
    const { tourStepMs: _omitted, ...missing } = PLAN;
    expect(() => parseAppRunPlan(missing)).toThrow("tourStepMs");
    expect(() => parseAppRunPlan({ ...PLAN, sampleHoldMs: -1 })).toThrow("sampleHoldMs");
    expect(() => parseAppRunPlan({ ...PLAN, calendarSettleMs: 1.5 })).toThrow("calendarSettleMs");
    expect(() => parseAppRunPlan({ ...PLAN, calendarWeekSteps: "60" })).toThrow("calendarWeekSteps");
    expect(() => parseAppRunPlan({ ...PLAN, rounds: undefined })).toThrow("rounds");
  });

  it("accepts both tours and refuses another one or a field it does not know", () => {
    expect(parseAppRunPlan({ ...PLAN, tour: "reduced" }).tour).toBe("reduced");
    expect(() => parseAppRunPlan({ ...PLAN, tour: "everything" })).toThrow("tour");
    expect(() => parseAppRunPlan({ ...PLAN, tour: undefined })).toThrow("tour");
    expect(() => parseAppRunPlan({ ...PLAN, panels: 1 })).toThrow("unknown field panels");
  });
});

describe("tours", () => {
  it("opens the four main views in one fixed order on a reduced tour", () => {
    const available = ["projects", "calendar", "chat", "music", "notes"] as View[];
    expect(tourViews("reduced", available)).toEqual(["calendar", "notes", "chat", "projects"]);
    expect(tourViews("reduced", ["notes", "calendar"])).toEqual(["calendar", "notes"]);
    expect(tourViews("full", available)).toBe(available);
  });

  it("names the surfaces each tour leaves out", () => {
    expect(tourExclusions("full")).toBe(TOUR_EXCLUSIONS);
    expect(tourExclusions("reduced").map(({ surface }) => surface)).toEqual(["title bar panels", "settings"]);
  });
});

describe("notesViewLoad", () => {
  const loaded = { loaded: true, loading: false, loadError: null, navigationPages: [{}, {}] };

  it("counts the pages of a loaded workspace, none in an empty vault", () => {
    expect(notesViewLoad(loaded)).toEqual({ phase: "loaded", items: 2 });
    expect(notesViewLoad({ ...loaded, navigationPages: [] })).toEqual({ phase: "loaded", items: 0 });
  });

  it("waits while the workspace or a page loads and fails on any load error", () => {
    expect(notesViewLoad({ ...loaded, loaded: false })).toEqual({ phase: "loading" });
    expect(notesViewLoad({ ...loaded, loading: true })).toEqual({ phase: "loading" });
    expect(notesViewLoad({ ...loaded, loadError: "create person identity" })).toEqual({ phase: "failed", error: "create person identity" });
  });
});

describe("chatViewLoad", () => {
  const loaded = { loaded: true, loading: false, error: null, channelMessagesLoading: false, channelMessagesError: null, channelMessages: [{}] };

  it("counts the shown channel's messages, none without a channel", () => {
    expect(chatViewLoad(loaded)).toEqual({ phase: "loaded", items: 1 });
    expect(chatViewLoad({ ...loaded, channelMessages: [] })).toEqual({ phase: "loaded", items: 0 });
  });

  it("waits for the store and the channel and fails on an error of either", () => {
    expect(chatViewLoad({ ...loaded, loaded: false })).toEqual({ phase: "loading", waiting: "not loaded" });
    expect(chatViewLoad({ ...loaded, loading: true })).toEqual({ phase: "loading", waiting: "Chat loading" });
    expect(chatViewLoad({ ...loaded, channelMessagesLoading: true })).toEqual({ phase: "loading", waiting: "channel messages loading" });
    expect(chatViewLoad({ ...loaded, loaded: false, error: "open Chat database" })).toEqual({ phase: "failed", error: "open Chat database" });
    expect(chatViewLoad({ ...loaded, channelMessagesError: "read failed" })).toEqual({ phase: "failed", error: "read failed" });
  });
});

describe("visitedRows", () => {
  it("opens the same rows whatever order a list has, and all of them when there are fewer", () => {
    const rows = [{ id: "c" }, { id: "a" }, { id: "b" }];
    expect(visitedRows(rows, 2)).toEqual([{ id: "a" }, { id: "b" }]);
    expect(visitedRows([...rows].reverse(), 2)).toEqual(visitedRows(rows, 2));
    expect(visitedRows(rows, 20)).toHaveLength(3);
    expect(visitedRows([], 20)).toEqual([]);
    expect(rows[0].id).toBe("c");
  });
});

describe("appRunTourSteps", () => {
  it("visits views, then panels, then Settings sections, and returns to Calendar", () => {
    const steps = appRunTourSteps(["calendar", "notes"], ["Mod + Shift + Q"], ["appearance", "data"]);
    expect(steps).toEqual([
      { kind: "view", view: "calendar" },
      { kind: "view", view: "notes" },
      { kind: "panel", shortcut: "Mod + Shift + Q" },
      { kind: "settings", section: "appearance" },
      { kind: "settings", section: "data" },
      { kind: "view", view: "calendar" },
    ]);
  });

  it("does not return to Calendar on a platform without it", () => {
    const steps = appRunTourSteps(["notes"], [], []);
    expect(steps).toEqual([{ kind: "view", view: "notes" }]);
  });

  it("covers every Settings section once except the one that starts the LAN listener", () => {
    const sections = appRunTourSteps([], [], tourSettingsSections(SETTINGS_SECTION_IDS))
      .flatMap((step) => (step.kind === "settings" ? [step.section] : []));
    expect(sections).toEqual(SETTINGS_SECTION_IDS.filter((section) => section !== "profile"));
    expect(TOUR_EXCLUSIONS).toContainEqual({
      surface: "settings profile",
      reason: expect.stringContaining("LAN listener"),
    });
  });
});

describe("shortcutKeyboardEventInit", () => {
  it("builds events the title bar shortcut matcher maps to each panel", () => {
    const cases = [
      [TITLE_BAR_SHORTCUTS.quickNotes, "quick-notes-toggle"],
      [TITLE_BAR_SHORTCUTS.music, "music-toggle"],
      [TITLE_BAR_SHORTCUTS.notifications, "notifications-toggle"],
    ] as const;
    for (const [shortcut, action] of cases) {
      const init = shortcutKeyboardEventInit(shortcut, "Linux x86_64");
      expect(titleBarShortcutAction({
        key: init.key ?? "",
        altKey: init.altKey ?? false,
        ctrlKey: init.ctrlKey ?? false,
        metaKey: init.metaKey ?? false,
        shiftKey: init.shiftKey ?? false,
      })).toBe(action);
    }
  });

  it("uses Command instead of Control on Apple platforms", () => {
    const init = shortcutKeyboardEventInit("Mod + Shift + M", "MacIntel");
    expect(init).toMatchObject({ key: "m", metaKey: true, ctrlKey: false, shiftKey: true });
  });

  it("keeps named keys and refuses unknown modifiers or an empty shortcut", () => {
    expect(shortcutKeyboardEventInit("F1", "Linux x86_64")).toMatchObject({ key: "F1", ctrlKey: false });
    expect(() => shortcutKeyboardEventInit("Hyper + K", "Linux x86_64")).toThrow("unknown modifier Hyper");
    expect(() => shortcutKeyboardEventInit(" + ", "Linux x86_64")).toThrow("has no key");
  });
});
