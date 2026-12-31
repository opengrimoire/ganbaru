import { describe, expect, it } from "vitest";
import { BLOCKER_CURSOR_TARGETS, blockerAppIconTarget } from "./welcome-blocker";
import { welcomeCursorFrame, welcomeCursorHovered } from "./welcome-cursor";
import { expectStillWhileOutOfView } from "./welcome-blocker.test-helpers";
import { expectPressesOnTaps } from "./welcome-cursor.test-helpers";
import {
  BLOCKING_BEATS,
  BLOCKING_CURSOR,
  BLOCKING_TOUCH,
  BLOCKING_DAY_VIEW,
  BLOCKING_EGOGRAM_DRAGS,
  BLOCKING_PAN_MOVES,
  BLOCKING_EVENT,
  BLOCKING_RAIL,
  BLOCKING_STILL,
  blockingBrowser,
  blockingBrowserPage,
  blockingClock,
  blockingFocusing,
  blockingNotice,
  blockingPan,
  blockingPhase,
  blockingPhoneApp,
  blockingPulse,
  blockingRailRecorded,
} from "./welcome-blocking-scene";
import { FILM_TAP_MS } from "./welcome-film";

const B = BLOCKING_BEATS;

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

describe("welcome blocking scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("walks the current time across the event within the strip", () => {
    let previous = -Infinity;
    for (const elapsed of moments()) {
      const clock = blockingClock(elapsed);
      expect(clock).toBeGreaterThanOrEqual(previous);
      expect(clock).toBeGreaterThan(BLOCKING_DAY_VIEW.start);
      expect(clock).toBeLessThan(BLOCKING_DAY_VIEW.end);
      previous = clock;
    }
    expect(blockingClock(0)).toBeLessThan(BLOCKING_EVENT.start);
    expect(blockingClock(B.focusStart)).toBe(BLOCKING_EVENT.start);
    expect(blockingClock(B.focusEnd)).toBe(BLOCKING_EVENT.end);
    expect(blockingClock(B.end)).toBeGreaterThan(BLOCKING_EVENT.end);
  });

  it("runs Focus exactly while the current time is inside the event", () => {
    for (const elapsed of moments()) {
      const clock = blockingClock(elapsed);
      expect(blockingFocusing(elapsed)).toBe(clock >= BLOCKING_EVENT.start && clock < BLOCKING_EVENT.end);
    }
  });

  it("leaves the site open before and after the event, and blocks it during", () => {
    expect(blockingBrowserPage(0)).toMatchObject({ kind: "feed", app: "bluedit" });
    expect(blockingBrowserPage(B.focusStart - 1).kind).toBe("feed");
    expect(blockingBrowserPage(B.focusStart)).toEqual({
      kind: "block",
      app: "bluedit",
      reason: "focus",
      phase: "focus",
      minutesLeft: BLOCKING_RAIL.focus[0].end - BLOCKING_RAIL.focus[0].start,
    });
    expect(blockingBrowserPage(B.focusEnd - 1)).toMatchObject({ kind: "block", app: "y", reason: "focus" });
    expect(blockingBrowserPage(B.focusEnd)).toMatchObject({ kind: "feed", app: "y" });
    expect(blockingBrowserPage(B.end).kind).toBe("feed");
  });

  it("blocks Y's address typed into the browser during the event", () => {
    expect(blockingBrowser(B.addressTap).address).toMatchObject({ kind: "typed", text: "" });
    const typed = blockingBrowser(B.yTypeEnd);
    expect(typed.address).toMatchObject({ kind: "typed", text: "y.com" });
    expect(typed.page).toMatchObject({ kind: "block", app: "bluedit" });
    expect(typed.tabs).toEqual([{ content: "blocked", active: true }]);
    const loading = blockingBrowser(B.yLoadStart + 100);
    expect(loading.address).toEqual({ kind: "host", host: "y.com" });
    expect(loading.loading).toBeGreaterThan(0);
    expect(loading.page).toMatchObject({ kind: "block", app: "bluedit" });
    const blocked = blockingBrowser(B.yBlocked);
    expect(blocked.page).toMatchObject({ kind: "block", app: "y", reason: "focus" });
    expect(blocked.address).toEqual({ kind: "extension" });
    expect(blocked.loading).toBe(0);
    expect(blockingFocusing(B.yBlocked)).toBe(true);
  });

  it("says the minutes left in the running focus or break, never in the whole event", () => {
    const longest = Math.max(...[...BLOCKING_RAIL.focus, ...BLOCKING_RAIL.breaks].map((span) => span.end - span.start));
    const phases = new Set<string>();
    for (const elapsed of moments()) {
      const page = blockingBrowserPage(elapsed);
      if (page.kind !== "block" || page.reason !== "focus") continue;
      const clock = blockingClock(elapsed);
      const spans = page.phase === "break" ? BLOCKING_RAIL.breaks : BLOCKING_RAIL.focus;
      expect(spans.some((span) => clock >= span.start && clock < span.end)).toBe(true);
      expect(page.minutesLeft).toBeGreaterThan(0);
      expect(page.minutesLeft).toBeLessThanOrEqual(longest);
      phases.add(page.phase);
    }
    expect([...phases].sort()).toEqual(["break", "focus"]);
  });

  it("sends Egogram Home during the event and lets it open after", () => {
    expect(blockingPhoneApp(B.egogramTap + 400)?.app).toBe("egogram");
    expect(blockingFocusing(B.egogramTap)).toBe(true);
    expect(blockingPhoneApp(B.egogramHome + 1000)).toBeNull();
    expect(blockingNotice(B.egogramNotice + 1000)).toEqual({ app: "egogram", reason: "focus", shown: 1 });
    for (const [tap, home] of [
      [B.retryTap, B.retryHome],
      [B.retryAgainTap, B.retryAgainHome],
    ] as const) {
      expect(blockingFocusing(home)).toBe(true);
      expect(blockingPhoneApp(tap - 1)).toBeNull();
      expect(blockingPhoneApp(tap + 300)).toMatchObject({ app: "egogram", dragged: 0 });
      expect(blockingPhoneApp(home + 400)).toBeNull();
    }
    expect(blockingNotice(B.retryNotice + 1000)?.shown).toBe(1);
    expect(blockingNotice(B.focusEnd)).toBeNull();
    expect(blockingFocusing(B.egogramAgainTap)).toBe(false);
    expect(blockingPhoneApp(B.end)).toMatchObject({ app: "egogram", open: 1 });
    expect(blockingNotice(B.end)).toBeNull();
  });

  it("fills the event's rail with focus as the current time crosses it, around its planned breaks", () => {
    expect(BLOCKING_RAIL).toMatchObject({ start: BLOCKING_EVENT.start, end: BLOCKING_EVENT.end });
    expect(BLOCKING_RAIL.breaks.length).toBeGreaterThan(0);
    expect(blockingRailRecorded(0)).toEqual([]);
    expect(blockingRailRecorded(B.focusStart)).toEqual([]);
    const now = blockingClock(B.retryAgainHome);
    expect(blockingRailRecorded(B.retryAgainHome)).toEqual([{ start: BLOCKING_EVENT.start, end: now }]);
    expect(blockingRailRecorded(B.end)).toEqual(BLOCKING_RAIL.focus);
    let previous = 0;
    for (const elapsed of moments()) {
      const recorded = blockingRailRecorded(elapsed);
      const minutes = recorded.reduce((sum, span) => sum + span.end - span.start, 0);
      expect(minutes).toBeGreaterThanOrEqual(previous);
      for (const span of recorded) {
        expect(BLOCKING_RAIL.breaks.some((pause) => span.start < pause.end && span.end > pause.start)).toBe(false);
      }
      previous = minutes;
    }
  });

  it("pulses the event only as its Focus starts", () => {
    expect(blockingPulse(B.focusStart - 1)).toBe(0);
    expect(blockingPulse(B.focusStart + 100)).toBeGreaterThan(0);
    for (const beat of [B.yBlocked, B.egogramHome, B.retryHome, B.retryAgainHome, B.focusEnd]) {
      expect(blockingPulse(beat + 100)).toBe(0);
    }
  });

  it("drains the Focus ring through each focus and break on its own", () => {
    expect(blockingPhase(B.focusStart - 1)).toBeNull();
    expect(blockingPhase(B.focusEnd)).toBeNull();
    const [first] = BLOCKING_RAIL.focus;
    expect(blockingPhase(B.focusStart)).toEqual({ kind: "focus", remainingSeconds: (first.end - first.start) * 60, totalSeconds: (first.end - first.start) * 60 });
    for (const elapsed of moments()) {
      const phase = blockingPhase(elapsed);
      expect(phase !== null).toBe(blockingFocusing(elapsed));
      if (!phase) continue;
      const spans = [...BLOCKING_RAIL.focus, ...BLOCKING_RAIL.breaks];
      expect(spans.some((span) => (span.end - span.start) * 60 === phase.totalSeconds)).toBe(true);
      expect(phase.remainingSeconds).toBeGreaterThan(0);
      expect(phase.remainingSeconds).toBeLessThanOrEqual(phase.totalSeconds);
    }
    const pause = BLOCKING_RAIL.breaks[0];
    const inBreak = moments(1).find((elapsed) => blockingClock(elapsed) >= pause.start && blockingClock(elapsed) < pause.end);
    expect(inBreak).toBeDefined();
    expect(blockingPhase(inBreak ?? 0)).toMatchObject({ kind: "break", totalSeconds: (pause.end - pause.start) * 60 });
  });

  it("keeps every animated value between 0 and 1", () => {
    for (const elapsed of moments()) {
      const browser = blockingBrowser(elapsed);
      const page = browser.page;
      expect(browser.tabs).toHaveLength(1);
      const values = [
        blockingPan(elapsed),
        blockingPulse(elapsed),
        browser.pageIn,
        browser.loading,
        page.kind === "feed" ? page.scroll : 0,
        blockingPhoneApp(elapsed)?.open ?? 0,
        blockingPhoneApp(elapsed)?.dragged ?? 0,
        blockingNotice(elapsed)?.shown ?? 0,
      ];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("shows both devices blocked in its still", () => {
    expect(BLOCKING_STILL).toBeLessThan(B.end);
    expect(blockingBrowserPage(BLOCKING_STILL)).toMatchObject({ kind: "block", reason: "focus" });
    expect(blockingBrowser(BLOCKING_STILL)).toMatchObject({ pageIn: 1, loading: 0, address: { kind: "extension" } });
    expect(blockingNotice(BLOCKING_STILL)?.shown).toBe(1);
    expect(blockingPhoneApp(BLOCKING_STILL)).toBeNull();
    expect(blockingPulse(BLOCKING_STILL)).toBe(0);
  });

  it("stops Y's feed before the phone opens Egogram again, so only one screen moves at a time", () => {
    expect(blockingBrowserPage(B.yScrollEnd)).toEqual(blockingBrowserPage(B.end));
    expect(blockingPan(B.yScrollEnd - 1)).toBe(0);
    expect(blockingPan(B.egogramAgainTap - FILM_TAP_MS)).toBe(1);
    expect(blockingPhoneApp(B.egogramAgainTap - FILM_TAP_MS)).toBeNull();
  });

  describe("pointer and touch", () => {
    it("keeps each device's pointer or touch still until the camera has settled on that device, so its whole glide shows", () => {
      expectStillWhileOutOfView(BLOCKING_CURSOR, BLOCKING_TOUCH, BLOCKING_PAN_MOVES);
    });

    it("clicks the browser's address bar on its tap under a text beam, and nothing else", () => {
      expectPressesOnTaps(BLOCKING_CURSOR, [B.addressTap], B.end);
      expect(BLOCKING_CURSOR.find((stop) => stop.press)).toMatchObject({ target: BLOCKER_CURSOR_TARGETS.address, glyph: "text" });
    });

    it("rests on the browser's page while each feed scrolls, leaving only once the scroll has stopped", () => {
      for (const [start, end] of [
        [B.blueditScrollStart, B.blueditScrollEnd],
        [B.yScrollStart, B.yScrollEnd],
      ] as const) {
        for (let elapsed = start; elapsed <= end; elapsed += 10) {
          expect(welcomeCursorHovered(BLOCKING_CURSOR, elapsed), `at ${elapsed}`).toBe(BLOCKER_CURSOR_TARGETS.page);
          expect(welcomeCursorFrame(BLOCKING_CURSOR, elapsed).shown, `at ${elapsed}`).toBe(1);
        }
      }
    });

    it("taps Egogram's icon on the phone on each of its taps, then drags its feed up once, one after another", () => {
      const drag = { content: BLOCKER_CURSOR_TARGETS.feed, drags: BLOCKING_EGOGRAM_DRAGS, scrolled: (elapsed: number) => blockingPhoneApp(elapsed)?.dragged ?? 0 };
      expectPressesOnTaps(BLOCKING_TOUCH, [B.egogramTap, B.retryTap, B.retryAgainTap, B.egogramAgainTap], B.end, [drag]);
      for (const stop of BLOCKING_TOUCH.filter((entry) => entry.press && !entry.holds)) expect(stop.target).toBe(blockerAppIconTarget("egogram"));
    });

    it("drags Egogram's feed after the event only once the app has opened, by one stroke that settles before the scene ends", () => {
      const feed = BLOCKING_TOUCH.at(-1);
      expect(feed).toMatchObject({ target: BLOCKER_CURSOR_TARGETS.feedClip, holds: BLOCKER_CURSOR_TARGETS.feed });
      expect(feed?.depart).toBeGreaterThanOrEqual(B.egogramAgainTap);
      expect(blockingPhoneApp(feed?.arrive ?? 0)).toMatchObject({ app: "egogram", open: 1, dragged: 0 });
      expect(blockingPhoneApp(feed?.press?.end ?? 0)?.dragged).toBe(1);
      expect(feed?.press?.end ?? Infinity).toBeLessThanOrEqual(B.end - 200);
      expect(welcomeCursorFrame(BLOCKING_TOUCH, B.end - 300).shown).toBe(1);
    });
  });
});
