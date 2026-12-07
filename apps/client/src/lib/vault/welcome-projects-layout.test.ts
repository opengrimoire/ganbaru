import { describe, expect, it } from "vitest";
import {
  projectsCellMenuPlace,
  projectsListScrollPx,
  projectsPalettePlace,
  projectsSettingsOffsets,
  projectsSettingsPlays,
  type Box,
  type ListLayout,
  type SettingsLayout,
} from "./welcome-projects-layout";
import { welcomeSwipeFit } from "./welcome-cursor";
import { PROJECTS_DESKTOP_SETTINGS_PLAYS, PROJECTS_SETTINGS_SCROLLS, PROJECTS_TIMELINE, projectsTimeline } from "./welcome-projects-scene";
import { welcomeTimelineReal, welcomeTimelineSlot } from "./welcome-timeline";

function box(top: number, left: number, width: number, height: number): Box {
  return { top, left, width, height };
}

function listLayout(overrides: Partial<ListLayout> = {}): ListLayout {
  return {
    viewportWidth: 300,
    contentWidth: 600,
    status: box(0, 100, 50, 20),
    subtaskStatus: null,
    priority: box(0, 400, 80, 20),
    menuWidth: 120,
    statusMenuHeight: 80,
    priorityMenuHeight: 60,
    ...overrides,
  };
}

function settingsLayout(overrides: Partial<SettingsLayout> = {}): SettingsLayout {
  return {
    viewport: box(0, 0, 300, 200),
    contentHeight: 1300,
    defaultsTop: 240,
    controls: {
      name: box(250, 0, 200, 30),
      color: box(300, 0, 200, 30),
      duration: box(500, 0, 200, 30),
      pomodoro: box(540, 0, 200, 30),
      focus: box(800, 0, 200, 30),
      "short-break": box(840, 0, 200, 30),
      "long-break": box(1100, 0, 200, 30),
    },
    paletteWidth: 200,
    paletteHeight: 100,
    durationMenuHeight: 100,
    pomodoroMenuHeight: 100,
    durationMenuWidth: 100,
    pomodoroMenuWidth: 100,
    playlistMenuHeight: 100,
    rem: 16,
    ...overrides,
  };
}

describe("projectsListScrollPx", () => {
  it("stays put for a status already in view and eases toward the priority", () => {
    const layout = listLayout();
    expect(projectsListScrollPx(layout, { status: 1, priority: 0 })).toBe(0);
    expect(projectsListScrollPx(layout, { status: 1, priority: 0.5 })).toBe(96);
    expect(projectsListScrollPx(layout, { status: 1, priority: 1 })).toBe(192);
  });

  it("scrolls to the status first, then only the rest of the way to the priority", () => {
    const layout = listLayout({ status: box(0, 300, 50, 20) });
    expect(projectsListScrollPx(layout, { status: 0.5, priority: 0 })).toBe(31);
    expect(projectsListScrollPx(layout, { status: 1, priority: 0 })).toBe(62);
    expect(projectsListScrollPx(layout, { status: 1, priority: 1 })).toBe(192);
  });

  it("never scrolls past the end of the list", () => {
    const layout = listLayout({ priority: box(0, 560, 80, 20) });
    expect(projectsListScrollPx(layout, { status: 1, priority: 1 })).toBe(300);
  });

  it("swipes each scroll on a phone as far as its reach of the list's width while the cell stays in view", () => {
    const layout = listLayout();
    expect(projectsListScrollPx(layout, { status: 1, priority: 0 }, true)).toBe(88);
    expect(projectsListScrollPx(layout, { status: 1, priority: 1 }, true)).toBe(268);
    const far = listLayout({ priority: box(0, 560, 80, 20) });
    expect(projectsListScrollPx(far, { status: 1, priority: 1 }, true)).toBe(300);
  });
});

describe("projectsCellMenuPlace", () => {
  const base = { menuWidth: 120, menuHeight: 80, scrollX: 0, scrollY: 0, canvasW: 400, canvasH: 400 };

  it("opens below the cell when the menu fits there", () => {
    expect(projectsCellMenuPlace({ ...base, cell: box(100, 50, 60, 20) })).toEqual({ left: 50, top: 126 });
  });

  it("follows the list's scroll", () => {
    expect(projectsCellMenuPlace({ ...base, cell: box(100, 50, 60, 20), scrollX: 30, scrollY: 10 }))
      .toEqual({ left: 20, top: 116 });
  });

  it("opens above a cell near the bottom of the canvas", () => {
    expect(projectsCellMenuPlace({ ...base, cell: box(350, 50, 60, 20) })).toEqual({ left: 50, top: 264 });
  });

  it("keeps the menu inside the canvas edges", () => {
    expect(projectsCellMenuPlace({ ...base, cell: box(100, 380, 60, 20) }).left).toBe(272);
    expect(projectsCellMenuPlace({ ...base, cell: box(100, -20, 60, 20) }).left).toBe(8);
  });
});

describe("projectsSettingsOffsets", () => {
  it("swipes a phone's settings further than the least scroll, by the finger's reach, keeping each control in view", () => {
    const layout = settingsLayout();
    const least = projectsSettingsOffsets(layout, 0, 400);
    const swiped = projectsSettingsOffsets(layout, 0, 400, true);
    expect(swiped.name).toBe(least.name);
    expect(swiped.duration).toBeGreaterThan(least.duration);
    for (const target of ["duration", "pomodoro", "focus", "short-break", "long-break"] as const) {
      const control = layout.controls[target];
      expect(swiped[target]).toBeGreaterThanOrEqual(least[target]);
      expect(control.top - swiped[target]).toBeGreaterThanOrEqual(0);
      expect(control.top + control.height - swiped[target]).toBeLessThanOrEqual(layout.viewport.height);
    }
  });

  it("rests on the Defaults heading, then scrolls the least that brings each control into view", () => {
    expect(projectsSettingsOffsets(settingsLayout(), 0, 400)).toEqual({
      name: 236,
      color: 236,
      duration: 338,
      pomodoro: 378,
      focus: 638,
      "short-break": 678,
      "long-break": 938,
    });
  });

  it("scrolls further for the color on a short canvas so its palette fits below it", () => {
    const layout = settingsLayout({ paletteHeight: 150 });
    expect(projectsSettingsOffsets(layout, 0, 400).color).toBe(236);
    expect(projectsSettingsOffsets(layout, 0, 250).color).toBe(243);
  });

  it("never scrolls past the end of the settings", () => {
    const offsets = projectsSettingsOffsets(settingsLayout({ contentHeight: 500 }), 0, 400);
    expect(offsets["long-break"]).toBe(300);
  });

  it("keeps the settings where they rest for a control that already shows whole, on desktop and on a phone", () => {
    const layout = settingsLayout({ controls: { ...settingsLayout().controls, pomodoro: box(505, 0, 200, 30) } });
    for (const touch of [false, true]) {
      const offsets = projectsSettingsOffsets(layout, 0, 400, touch);
      expect(offsets.pomodoro).toBe(offsets.duration);
      expect(offsets.color).toBe(offsets.name);
    }
  });

  it("stays at the top when the event name already shows there, scrolling only once a control needs it", () => {
    const controls = { ...settingsLayout().controls, name: box(50, 0, 200, 30), color: box(100, 0, 200, 30) };
    const offsets = projectsSettingsOffsets(settingsLayout({ defaultsTop: 40, controls }), 0, 400);
    expect(offsets.name).toBe(0);
    expect(offsets.color).toBe(0);
    expect(offsets.duration).toBe(338);
  });

  it("scrolls for a color that shows but whose palette would not fit", () => {
    const layout = settingsLayout({ paletteHeight: 150 });
    const offsets = projectsSettingsOffsets(layout, 0, 250);
    const color = layout.controls.color;
    expect(color.top - offsets.name).toBeGreaterThanOrEqual(0);
    expect(color.top + color.height - offsets.name).toBeLessThanOrEqual(layout.viewport.height);
    expect(offsets.color).toBeGreaterThan(offsets.name);
  });
});

describe("projectsSettingsPlays", () => {
  const offsets = { name: 236, color: 236, duration: 338, pomodoro: 338, focus: 638, "short-break": 600, "long-break": 600 };

  it("skips every scroll with nowhere to go and keeps the beats for the rest on desktop, with a slower first wheel", () => {
    expect(projectsSettingsPlays(offsets, 200, 0.75)).toEqual({
      name: PROJECTS_DESKTOP_SETTINGS_PLAYS.name,
      color: { kind: "skip" },
      duration: { kind: "beats" },
      pomodoro: { kind: "skip" },
      focus: { kind: "beats" },
      "short-break": { kind: "beats" },
      "long-break": { kind: "skip" },
    });
  });

  it("turns the desktop wheel for a second and a half on its first scroll, keeping the beats' pace after it", () => {
    const timeline = projectsTimeline(projectsSettingsPlays(offsets, 200, 0.75));
    const first = PROJECTS_SETTINGS_SCROLLS[0];
    const second = PROJECTS_SETTINGS_SCROLLS[2];
    if (!first || !second) throw new Error("The scene has its settings scrolls");
    const played = welcomeTimelineReal(timeline, first.wheel.end) - welcomeTimelineReal(timeline, first.wheel.start);
    expect(played).toBeGreaterThanOrEqual(1490);
    expect(played).toBeLessThanOrEqual(1510);
    expect(welcomeTimelineReal(timeline, second.wheel.end) - welcomeTimelineReal(timeline, second.wheel.start)).toBe(second.wheel.end - second.wheel.start);
  });

  it("swipes a phone's settings with the drags each distance needs, either way, and skips the same scrolls", () => {
    const plays = projectsSettingsPlays(offsets, 200, 0.75, true);
    expect(plays.name).toEqual({ kind: "swipe", fit: welcomeSwipeFit(236, { extent: 200, anchor: 0.75, forward: true }) });
    expect(plays["short-break"]).toEqual({ kind: "swipe", fit: welcomeSwipeFit(38, { extent: 200, anchor: 0.75, forward: false }) });
    expect(plays.color).toEqual({ kind: "skip" });
    expect(plays.pomodoro).toEqual({ kind: "skip" });
    expect(plays["long-break"]).toEqual({ kind: "skip" });
  });

  it("removes the time of each skipped scroll from the scene, and adds the first wheel's stretch", () => {
    const timeline = projectsTimeline(projectsSettingsPlays(offsets, 200, 0.75));
    const skipped = (["color", "pomodoro", "long-break"] as const).map((key) => {
      const slot = welcomeTimelineSlot(timeline, key);
      return (slot?.base.end ?? 0) - (slot?.base.start ?? 0);
    });
    const name = welcomeTimelineSlot(timeline, "name");
    const stretch = (name?.real.end ?? 0) - (name?.real.start ?? 0) - ((name?.base.end ?? 0) - (name?.base.start ?? 0));
    expect(stretch).toBeGreaterThan(0);
    expect(timeline.end).toBe(PROJECTS_TIMELINE.end + stretch - skipped.reduce((sum, length) => sum + length, 0));
  });
});

describe("projectsPalettePlace", () => {
  const layout = { paletteWidth: 200, paletteHeight: 100, rem: 16 };

  it("opens below the trigger when the palette fits there", () => {
    expect(projectsPalettePlace({ top: 100, left: 20, bottom: 130 }, layout, 400, 400)).toEqual({ left: 20, top: 134 });
  });

  it("opens above the trigger when it does not fit below", () => {
    expect(projectsPalettePlace({ top: 180, left: 20, bottom: 210 }, layout, 400, 300)).toEqual({ left: 20, top: 76 });
  });

  it("pins the palette to the canvas when it fits on neither side", () => {
    expect(projectsPalettePlace({ top: 100, left: 20, bottom: 130 }, layout, 400, 200).top).toBe(92);
  });

  it("keeps the palette inside the canvas sideways", () => {
    expect(projectsPalettePlace({ top: 100, left: 350, bottom: 130 }, layout, 400, 400).left).toBe(192);
    expect(projectsPalettePlace({ top: 100, left: 0, bottom: 130 }, layout, 400, 400).left).toBe(8);
  });
});
