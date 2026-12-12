import { describe, expect, it } from "vitest";
import { expectScrollFollowsDrags, expectSwipes, expectTouchLeavesForTyping, type WelcomeSwipeExpectation } from "./welcome-cursor.test-helpers";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorScriptOrdered, welcomeSwipeLength } from "./welcome-cursor";
import { FILM_SHEET_RISE_MS, FILM_TAP_MS, filmPress, filmTap } from "./welcome-film";
import {
  PROJECTS_BEATS,
  PROJECTS_COLOR,
  PROJECTS_CREATE_PRESS_MS,
  PROJECTS_CURSOR,
  PROJECTS_DEFAULT_MINUTES,
  PROJECTS_DEFAULT_RAIL,
  PROJECTS_EVENT,
  PROJECTS_PHASES,
  PROJECTS_PHONE_CALENDAR_TARGET,
  PROJECTS_SETTINGS_CONTENT_TARGET,
  PROJECTS_PLAYLISTS,
  PROJECTS_CALENDAR_TAB_TARGET,
  PROJECTS_PRESET,
  PROJECTS_PRIORITY_COLORS,
  PROJECTS_PRIORITY_ORDER,
  PROJECTS_RAIL,
  PROJECTS_STATUS_COLORS,
  PROJECTS_STATUS_ORDER,
  PROJECTS_STILL,
  PROJECTS_TOUCH,
  projectsCalendarShown,
  projectsCalendarTabActive,
  projectsDefaultColor,
  projectsDefaultMinutes,
  projectsDefaultPreset,
  projectsEventCreating,
  projectsEventDrawnIn,
  projectsEventMinutes,
  projectsEventName,
  projectsEventNameCaretOn,
  projectsEventNameFocused,
  projectsEventPanelFrame,
  projectsEventRail,
  projectsListShown,
  projectsPanelOpen,
  projectsOptionHovered,
  projectsPlaylist,
  projectsSettingsDirty,
  projectsSettingsOpen,
  projectsSettingsPicker,
  projectsSettingsScroll,
  PROJECTS_SETTINGS_SCROLLS,
  projectsTimeline,
  type ProjectsScenePhase,
  type ProjectsSettingsTarget,
} from "./welcome-projects-scene";
import { welcomeTimelineReal, welcomeTimelineScript, welcomeTimelineSlot } from "./welcome-timeline";

const B = PROJECTS_BEATS;
const NAME = "Writing session";
const PHASE_TAPS: Readonly<Record<ProjectsScenePhase, { tap: number; pick: number }>> = {
  focus: { tap: B.focusTap, pick: B.focusPick },
  "short-break": { tap: B.shortBreakTap, pick: B.shortBreakPick },
  "long-break": { tap: B.longBreakTap, pick: B.longBreakPick },
};

/** How far the phone's settings have scrolled to `target`, from 0 before its scroll to 1 once it, or a later one, has. */
function settingsScrolled(elapsed: number, target: ProjectsSettingsTarget): number {
  const settings = projectsSettingsScroll(elapsed, true);
  const order = (to: ProjectsSettingsTarget | null) => PROJECTS_SETTINGS_SCROLLS.findIndex((scroll) => scroll.target === to);
  if (settings.to === target) return settings.progress;
  return order(settings.to) > order(target) ? 1 : 0;
}

/** The phone finger's drags of the settings, up to each control before its tap, each moving them as far as the finger. */
const SETTINGS_SWIPES: readonly WelcomeSwipeExpectation[] = PROJECTS_SETTINGS_SCROLLS.map((scroll) => ({
  content: PROJECTS_SETTINGS_CONTENT_TARGET,
  drags: scroll.drags,
  scrolled: (elapsed: number) => settingsScrolled(elapsed, scroll.target),
}));

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

/** The beats the scene's taps land on, outside the event panel: the settings, their pickers and options, Save, close, and the Calendar's tab. */
const TAP_BEATS: readonly number[] = [
  B.settingsTap,
  B.nameTap,
  B.colorTap,
  B.colorPick,
  B.durationTap,
  B.durationPick,
  B.pomodoroTap,
  B.pomodoroPick,
  ...Object.values(PHASE_TAPS).flatMap(({ tap, pick }) => [tap, pick]),
  B.settingsSaveTap,
  B.settingsCloseTap,
  B.calendarTap,
];

/** How far each of the scene's taps presses at `elapsed`, as one flat list. */
function touchValues(elapsed: number): number[] {
  return TAP_BEATS.map((beat) => filmTap(elapsed, beat));
}

describe("welcome projects scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const values = [projectsSettingsScroll(elapsed).progress, projectsSettingsScroll(elapsed, true).progress, ...touchValues(elapsed)];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("lists every default status and priority with the colors a new project seeds", () => {
    expect(PROJECTS_STATUS_ORDER).toHaveLength(Object.keys(PROJECTS_STATUS_COLORS).length);
    expect(PROJECTS_PRIORITY_ORDER).toHaveLength(Object.keys(PROJECTS_PRIORITY_COLORS).length);
  });

  it("opens the settings with their tap, keeps them open after Save, and closes them with the close button", () => {
    expect(projectsSettingsOpen(B.settingsTap - 1)).toBe(false);
    expect(projectsSettingsOpen(B.settingsTap)).toBe(true);
    expect(projectsSettingsOpen(B.settingsSaveTap)).toBe(true);
    expect(projectsSettingsDirty(B.settingsCloseTap - 1)).toBe(false);
    expect(projectsSettingsOpen(B.settingsCloseTap - 1)).toBe(true);
    expect(projectsSettingsOpen(B.settingsCloseTap)).toBe(false);
    expect(projectsSettingsOpen(B.end)).toBe(false);
  });

  it("scrolls each control into view before its tap, from the one before it", () => {
    expect(projectsSettingsScroll(B.settingsTap)).toEqual({ from: null, to: null, progress: 0 });
    expect(projectsSettingsScroll(B.nameTap)).toEqual({ from: null, to: "name", progress: 1 });
    const taps: readonly [ProjectsSettingsTarget, number][] = [
      ["color", B.colorTap],
      ["duration", B.durationTap],
      ["pomodoro", B.pomodoroTap],
      ["focus", B.focusTap],
      ["short-break", B.shortBreakTap],
      ["long-break", B.longBreakTap],
    ];
    let previous: ProjectsSettingsTarget = "name";
    for (const [target, tap] of taps) {
      expect(projectsSettingsScroll(tap)).toEqual({ from: previous, to: target, progress: 1 });
      previous = target;
    }
    const color = PROJECTS_SETTINGS_SCROLLS[1];
    const midColor = projectsSettingsScroll((color.wheel.start + color.wheel.end) / 2);
    expect(midColor.progress).toBeGreaterThan(0);
    expect(midColor.progress).toBeLessThan(1);
    expect(projectsSettingsScroll(B.end)).toEqual({ from: "short-break", to: "long-break", progress: 1 });
  });

  it("drags the settings once to each control on a phone, done before its tap, while the desktop wheel scrolls them as the drag starts", () => {
    const scrolls: readonly [ProjectsSettingsTarget, number, number][] = [
      ["name", B.nameScrollStart, B.nameScrollEnd],
      ["color", B.colorScrollStart, B.colorScrollEnd],
      ["duration", B.durationScrollStart, B.durationScrollEnd],
      ["pomodoro", B.pomodoroScrollStart, B.pomodoroScrollEnd],
      ["focus", B.focusScrollStart, B.focusScrollEnd],
      ["short-break", B.shortBreakScrollStart, B.shortBreakScrollEnd],
      ["long-break", B.longBreakScrollStart, B.longBreakScrollEnd],
    ];
    expect(PROJECTS_SETTINGS_SCROLLS.map((scroll) => scroll.target)).toEqual(scrolls.map(([target]) => target));
    PROJECTS_SETTINGS_SCROLLS.forEach((scroll, index) => {
      const [target, start, end] = scrolls[index];
      expect(scroll.drags).toHaveLength(1);
      expect(scroll.drags[0]?.press).toEqual({ start, end });
      expect(end - start).toBe(welcomeSwipeLength(1));
      expect(scroll.wheel.start).toBe(scroll.drags[0]?.move.start);
      expect(scroll.wheel.end).toBeLessThanOrEqual(end);
      expect(projectsSettingsScroll(end, true)).toMatchObject({ to: target, progress: 1 });
      expectScrollFollowsDrags(scroll.drags, (elapsed) => settingsScrolled(elapsed, target));
    });
  });

  it("skips the scrolls a layout has no need of, tapping each control sooner, on desktop and on a phone", () => {
    const skipped: readonly ProjectsSettingsTarget[] = ["name", "color", "pomodoro"];
    const timeline = projectsTimeline(Object.fromEntries(skipped.map((target) => [target, { kind: "skip" }])));
    const lost = skipped.reduce((sum, target) => {
      const slot = welcomeTimelineSlot(timeline, target);
      return sum + (slot?.base.end ?? 0) - (slot?.base.start ?? 0);
    }, 0);
    expect(timeline.end).toBe(B.end - lost);
    for (const script of [PROJECTS_CURSOR, PROJECTS_TOUCH]) {
      const real = welcomeTimelineScript(timeline, script);
      expect(welcomeCursorScriptOrdered(real)).toBe(true);
      expect(real.filter((stop) => stop.holds).map((stop) => stop.holds)).toHaveLength(script === PROJECTS_TOUCH ? 4 : 0);
      const tap = (target: string) => real.find((stop) => stop.target === target && stop.press)?.press?.end;
      expect(tap("projects-close")).toBe(B.settingsCloseTap - lost);
    }
    for (const touch of [false, true]) {
      const pomodoro = welcomeTimelineSlot(timeline, "pomodoro")?.real.start ?? 0;
      expect(projectsSettingsScroll(pomodoro, touch, timeline)).toMatchObject({ from: "duration", to: "pomodoro", progress: 1 });
      expect(projectsSettingsScroll(welcomeTimelineReal(timeline, B.pomodoroTap), touch, timeline)).toMatchObject({ to: "pomodoro", progress: 1 });
    }
  });

  it("types the event name into its focused field", () => {
    expect(projectsEventNameFocused(B.nameTap - 1)).toBe(false);
    expect(projectsEventNameFocused(B.nameTap)).toBe(true);
    expect(projectsEventName(B.nameTypeStart, NAME)).toBe("");
    expect(projectsEventName(B.nameTypeEnd, NAME)).toBe(NAME);
    expect(projectsEventNameCaretOn(B.nameTypeEnd - 1)).toBe(true);
    expect(projectsEventNameFocused(B.colorTap)).toBe(false);
    expect(projectsEventNameCaretOn(B.colorTap)).toBe(false);
    expect(projectsEventName(B.end, NAME)).toBe(NAME);
  });

  it("opens the color palette whole on the tap of its select, with no animation, and closes it as its swatch is picked", () => {
    expect(projectsSettingsPicker(B.colorTap - 1)).not.toBe("color");
    expect(projectsSettingsPicker(B.colorTap)).toBe("color");
    expect(projectsSettingsPicker(B.colorPick)).toBeNull();
    expect(projectsDefaultColor(B.colorPick - 1)).toBeNull();
    expect(projectsDefaultColor(B.colorPick)).toBe(PROJECTS_COLOR);
  });

  it("opens one picker at a time and sets each value as its option is picked", () => {
    expect(projectsSettingsPicker(B.durationTap - 1)).toBeNull();
    expect(projectsSettingsPicker(B.durationTap)).toBe("duration");
    expect(projectsSettingsPicker(B.durationPick)).toBeNull();
    expect(projectsSettingsPicker(B.pomodoroTap)).toBe("pomodoro");
    expect(projectsSettingsPicker(B.pomodoroPick)).toBeNull();
    expect(projectsDefaultMinutes(B.durationPick - 1)).toBeNull();
    expect(projectsDefaultMinutes(B.durationPick)).toBe(PROJECTS_DEFAULT_MINUTES);
    expect(projectsDefaultPreset(B.pomodoroPick - 1)).toBeNull();
    expect(projectsDefaultPreset(B.pomodoroPick)).toBe(PROJECTS_PRESET);
  });

  it("picks a playlist for each phase in turn", () => {
    for (const phase of PROJECTS_PHASES) {
      const { tap, pick } = PHASE_TAPS[phase];
      expect(projectsPlaylist(tap, phase)).toBeNull();
      expect(projectsSettingsPicker(tap)).toBe(phase);
      expect(projectsOptionHovered(pick - 1, phase)).toBe(true);
      expect(projectsSettingsPicker(pick)).toBeNull();
      expect(projectsPlaylist(pick, phase)).toBe(PROJECTS_PLAYLISTS[phase]);
    }
  });

  it("keeps the settings dirty from the first change until they are saved", () => {
    expect(projectsSettingsDirty(B.nameTap)).toBe(false);
    expect(projectsSettingsDirty(B.nameTypeStart)).toBe(true);
    expect(projectsSettingsDirty(B.settingsSaveTap - 1)).toBe(true);
    expect(projectsSettingsDirty(B.settingsSaveTap)).toBe(false);
  });

  it("gives way to the Calendar from the tap on its tab, once the settings are closed", () => {
    expect(B.calendarTap).toBeGreaterThan(B.settingsCloseTap);
    expect(projectsSettingsOpen(B.calendarTap - FILM_TAP_MS)).toBe(false);
    expect(projectsCalendarTabActive(B.calendarTap - 1)).toBe(false);
    expect(projectsCalendarShown(B.calendarTap)).toBe(0);
    expect(projectsListShown(B.calendarTap)).toBe(1);
    expect(projectsCalendarTabActive(B.calendarTap)).toBe(true);
    expect(projectsCalendarShown(B.calendarIn)).toBe(1);
    expect(projectsListShown(B.calendarIn)).toBe(0);
    expect(B.createStart - PROJECTS_CREATE_PRESS_MS).toBeGreaterThan(B.calendarIn);
  });

  it("drags the event out to its drawn length, then gives it the project's default duration the moment Novel is picked", () => {
    const drawn = PROJECTS_EVENT.drawnEnd - PROJECTS_EVENT.start;
    expect(projectsEventDrawnIn(B.createStart - 1)).toBe(false);
    expect(projectsEventMinutes(B.createStart)).toBe(0);
    expect(projectsEventMinutes(B.createEnd)).toBe(drawn);
    expect(projectsEventMinutes(B.projectPick - 1)).toBe(drawn);
    expect(projectsEventMinutes(B.projectPick)).toBe(PROJECTS_DEFAULT_MINUTES);
    expect(projectsEventMinutes(B.end)).toBe(PROJECTS_DEFAULT_MINUTES);
    expect(projectsEventCreating(B.eventSaveTap - 1)).toBe(true);
    expect(projectsEventCreating(B.eventSaveTap)).toBe(false);
    expect(projectsEventDrawnIn(B.end)).toBe(true);
  });

  it("plans the event's rail from the panel opening, with the project's Pomodoro once picked", () => {
    expect(projectsEventRail(B.panelOpen - 1)).toBeNull();
    expect(projectsEventRail(B.panelOpen)).toBe(PROJECTS_DEFAULT_RAIL);
    expect(projectsEventRail(B.projectPick)).toBe(PROJECTS_RAIL);
    expect(PROJECTS_RAIL.end - PROJECTS_RAIL.start).toBe(PROJECTS_DEFAULT_MINUTES);
  });

  it("opens the event panel on the drawn event, and fills it with every project default as Novel is picked", () => {
    const playlist = (key: string) => ({ icon: `icon-${key}`, name: key });
    expect(projectsPanelOpen(B.panelOpen - 1)).toBe(false);
    expect(projectsPanelOpen(B.panelOpen)).toBe(true);
    expect(projectsPanelOpen(B.eventSaveTap)).toBe(false);

    const before = projectsEventPanelFrame(B.projectPick - 1, NAME, playlist);
    expect(before.picked).toBe(false);
    expect(before.typed).toBe("");
    expect(before.preset).not.toBe(PROJECTS_PRESET);
    expect(before.music?.enabled).toBe(false);

    const after = projectsEventPanelFrame(B.projectPick, NAME, playlist);
    expect(after.picked).toBe(true);
    expect(after.typed).toBe(NAME);
    expect(after.preset).toBe(PROJECTS_PRESET);
    expect(after.music?.enabled).toBe(true);
    expect(after.music?.rows.map((row) => row.playlistName)).toEqual(PROJECTS_PHASES.map((phase) => PROJECTS_PLAYLISTS[phase]));
    expect(projectsEventPanelFrame(B.projectTap, NAME, playlist).pane).toBe("groups");
    expect(projectsEventPanelFrame(B.groupTap, NAME, playlist).pane).toBe("projects");
    expect(after.pane).toBeNull();
  });

  it("shows the event with every project default in its still frame, before Save", () => {
    const playlist = (key: string) => ({ icon: key, name: key });
    expect(PROJECTS_STILL).toBeLessThan(B.eventSaveTap - FILM_TAP_MS);
    expect(projectsPanelOpen(PROJECTS_STILL)).toBe(true);
    expect(projectsEventMinutes(PROJECTS_STILL)).toBe(PROJECTS_DEFAULT_MINUTES);
    const frame = projectsEventPanelFrame(PROJECTS_STILL, NAME, playlist);
    expect(frame.picked).toBe(true);
    expect(frame.music).toMatchObject({ enabled: true, expanded: 0 });
    expect(frame.sheetExpand).toBe(0);
    expect(projectsDefaultColor(PROJECTS_STILL)).toBe(PROJECTS_COLOR);
    expect(projectsDefaultPreset(PROJECTS_STILL)).toBe(PROJECTS_PRESET);
  });

  it("clicks with the desktop pointer on the beats the touches land on, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(PROJECTS_CURSOR)).toBe(true);
    const clicks = PROJECTS_CURSOR.filter((stop) => stop.press && !stop.follow);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      ["projects-settings", B.settingsTap],
      ["projects-name", B.nameTap],
      ["projects-color", B.colorTap],
      ["projects-color-option", B.colorPick],
      ["projects-duration", B.durationTap],
      ["projects-duration-option", B.durationPick],
      ["projects-pomodoro", B.pomodoroTap],
      ["projects-pomodoro-option", B.pomodoroPick],
      ...PROJECTS_PHASES.flatMap((phase) => [
        [`projects-${phase}`, PHASE_TAPS[phase].tap],
        [`projects-${phase}-option`, PHASE_TAPS[phase].pick],
      ]),
      ["projects-save", B.settingsSaveTap],
      ["projects-close", B.settingsCloseTap],
      [PROJECTS_CALENDAR_TAB_TARGET, B.calendarTap],
      ["panel-project", B.projectTap],
      ["panel-project-pick", B.projectPick],
      ["panel-save", B.eventSaveTap],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(PROJECTS_CURSOR, elapsed)).toBe(stop.target);
    }
  });

  it("holds the button down while it drags the event out, following its growing edge", () => {
    const drag = PROJECTS_CURSOR.find((stop) => stop.follow);
    expect(drag?.target).toBe("projects-drag");
    expect(drag?.press).toEqual({ start: B.createStart - PROJECTS_CREATE_PRESS_MS, end: B.createEnd });
    expect(drag?.depart).toBe(B.createStart);
    expect(drag?.arrive).toBe(B.createEnd);
    expect(welcomeCursorHovered(PROJECTS_CURSOR, B.createStart - PROJECTS_CREATE_PRESS_MS)).toBe("projects-drag");
  });

  it("hovers Personal to show its projects, as the desktop picker does, without clicking it", () => {
    const group = PROJECTS_CURSOR.find((stop) => stop.target === "panel-group");
    expect(group?.press).toBeUndefined();
    expect(group?.arrive).toBe(B.groupTap);
    expect(welcomeCursorHovered(PROJECTS_CURSOR, B.groupTap)).toBe("panel-group");
  });

  it("moves into the settings before they scroll, since a wheel scrolls what is under the pointer", () => {
    expect(welcomeCursorHovered(PROJECTS_CURSOR, B.nameScrollStart)).toBe("projects-settings-scroll");
    expect(PROJECTS_CURSOR.find((stop) => stop.target === "projects-settings-scroll")?.depart).toBeGreaterThanOrEqual(B.settingsTap);
  });

  it("reaches the event name under a text beam, and each picker only once the settings have scrolled to it", () => {
    expect(PROJECTS_CURSOR.find((stop) => stop.target === "projects-name")?.glyph).toBe("text");
    expect(PROJECTS_CURSOR.find((stop) => stop.target === "projects-name")?.depart).toBeGreaterThan(B.nameScrollStart);
    expect(PROJECTS_CURSOR.find((stop) => stop.target === "projects-color")?.depart).toBeGreaterThan(B.colorScrollStart);
    for (const phase of PROJECTS_PHASES) {
      expect(PROJECTS_CURSOR.find((stop) => stop.target === `projects-${phase}`)?.depart).toBeGreaterThan(B.focusScrollStart);
    }
  });

  describe("phone touch", () => {
    it("moves from place to place in order", () => {
      expect(welcomeCursorScriptOrdered(PROJECTS_TOUCH)).toBe(true);
    });

    it("drops out of view to the keyboard while the event name is typed and comes back up for the color", () => {
      expectTouchLeavesForTyping(PROJECTS_TOUCH, [{ start: B.nameTypeStart, end: B.nameTypeEnd }]);
    });

    it("taps the settings' controls on the pointer's beats, dragging the settings up to each one first, then opens the Calendar from the bottom bar", () => {
      const settings = PROJECTS_CURSOR.slice(0, PROJECTS_CURSOR.findIndex((stop) => stop.target === PROJECTS_CALENDAR_TAB_TARGET));
      const touchSettings = PROJECTS_TOUCH.slice(0, PROJECTS_TOUCH.findIndex((stop) => stop.target === PROJECTS_PHONE_CALENDAR_TARGET));
      const taps = (stops: typeof PROJECTS_TOUCH) => stops.filter((stop) => stop.press && !stop.holds).map((stop) => [stop.target, stop.press]);
      expect(taps(touchSettings)).toEqual(taps(settings));
      expectSwipes(PROJECTS_TOUCH, SETTINGS_SWIPES);
      for (const swipe of touchSettings.filter((stop) => stop.holds)) expect(swipe.target).toBe("projects-settings-scroll");
      const calendar = PROJECTS_TOUCH[touchSettings.length];
      expect(calendar.target).toBe(PROJECTS_PHONE_CALENDAR_TARGET);
      expect(calendar.press).toEqual({ start: B.calendarTap - FILM_TAP_MS, end: B.calendarTap });
    });

    it("draws the event with the same press and drag as the desktop pointer", () => {
      const drags = (script: typeof PROJECTS_TOUCH) => script.filter((stop) => stop.target === "projects-drag");
      expect(drags(PROJECTS_TOUCH)).toEqual(drags(PROJECTS_CURSOR));
    });

    it("taps each control of the event sheet on its beat, once the sheet has risen", () => {
      const taps = PROJECTS_TOUCH.filter((stop) => stop.target.startsWith("panel-") && stop.press && !stop.follow);
      expect(taps.map((stop) => [stop.target, stop.press?.end])).toEqual([
        ["panel-project", B.projectTap],
        ["panel-group", B.groupTap],
        ["panel-project-pick", B.projectPick],
        ["panel-save", B.eventSaveTap],
      ]);
      expect(taps[0].depart).toBeGreaterThanOrEqual(B.panelOpen + FILM_SHEET_RISE_MS);
    });

    it("presses exactly as the phone's taps and the settings' drags show, outside the drag that draws the event", () => {
      const swipes = expectSwipes(PROJECTS_TOUCH, SETTINGS_SWIPES);
      for (const elapsed of moments()) {
        if (elapsed >= B.createStart - PROJECTS_CREATE_PRESS_MS && elapsed <= B.createEnd) continue;
        const expected = Math.max(
          ...touchValues(elapsed),
          ...Object.values(projectsEventPanelFrame(elapsed, NAME, () => ({ icon: "music", name: "List" })).touches),
          ...swipes.map((press) => filmPress(elapsed, press.start, press.end)),
        );
        expect(welcomeCursorFrame(PROJECTS_TOUCH, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(expected);
      }
    });

    it("never drags the sheet's grabber or opens the Music section, saving the event from the sheet at its peek", () => {
      expect(PROJECTS_TOUCH.some((stop) => stop.target === "panel-grabber" || stop.target === "panel-music")).toBe(false);
      for (const elapsed of moments()) {
        const frame = projectsEventPanelFrame(elapsed, NAME, () => ({ icon: "music", name: "List" }));
        expect(frame.sheetExpand).toBe(0);
        expect(frame.music?.expanded).toBe(0);
        expect(frame.scroll).toBe(0);
      }
    });
  });
});
