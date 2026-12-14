import { describe, expect, it } from "vitest";
import { SETTINGS_SECTION_IDS } from "$lib/settings/types";
import { titleBarShortcutAction, TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import {
  TOUR_EXCLUSIONS,
  appRunTourSteps,
  parseAppRunPlan,
  shortcutKeyboardEventInit,
  tourSettingsSections,
} from "./plan";

const PLAN = { sampleHoldMs: 3000, tourStepMs: 1500, calendarWeekSteps: 60, calendarSettleMs: 5000 };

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
