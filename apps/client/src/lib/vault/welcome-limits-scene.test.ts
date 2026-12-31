import { describe, expect, it } from "vitest";
import { DISTRACTIONS_SOURCE_COLOR_ORDER, distractionsUsageServiceSlots } from "$lib/distractions";
import { BLOCKER_CURSOR_TARGETS, blockerAppIconTarget } from "./welcome-blocker";
import { welcomeCursorFrame, welcomeCursorHovered } from "./welcome-cursor";
import { expectStillWhileOutOfView } from "./welcome-blocker.test-helpers";
import { expectPressesOnTaps } from "./welcome-cursor.test-helpers";
import {
  LIMITS_BEATS,
  LIMITS_BROWSER_MINUTES,
  LIMITS_BUDGET_MINUTES,
  LIMITS_EGOGRAM_DRAGS,
  LIMITS_PAN_MOVES,
  LIMITS_CURSOR,
  LIMITS_PHONE_MINUTES,
  LIMITS_TOUCH,
  LIMITS_WEEK_MINUTES,
  limitsBrowser,
  limitsNotice,
  limitsPan,
  limitsPhoneApp,
  limitsServices,
  limitsUsage,
} from "./welcome-limits-scene";

const B = LIMITS_BEATS;

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

describe("welcome limits scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("starts with Y open beside the inbox and nothing used", () => {
    const browser = limitsBrowser(0);
    expect(browser.page).toEqual({ kind: "feed", app: "y", scroll: 0 });
    expect(browser.tabs.map((tab) => [tab.content, tab.active])).toEqual([
      ["mail", false],
      ["y", true],
    ]);
    expect(browser.address).toEqual({ kind: "host", host: "y.com" });
    expect(limitsUsage(0)).toEqual({ browser: 0, phone: 0 });
    expect(limitsPhoneApp(0)).toBeNull();
    expect(limitsNotice(0)).toBeNull();
    expect(limitsPan(0)).toBe(0);
  });

  it("fills one budget from Y in the browser, then Egogram on the phone, reaching it exactly as the limit is reached", () => {
    expect(LIMITS_BROWSER_MINUTES + LIMITS_PHONE_MINUTES).toBe(LIMITS_BUDGET_MINUTES);
    expect(limitsUsage(B.browserUseEnd)).toEqual({ browser: LIMITS_BROWSER_MINUTES, phone: 0 });
    expect(limitsUsage(B.limitReached)).toEqual({ browser: LIMITS_BROWSER_MINUTES, phone: LIMITS_PHONE_MINUTES });
    let previous = 0;
    for (const elapsed of moments()) {
      const usage = limitsUsage(elapsed);
      const total = usage.browser + usage.phone;
      expect(total).toBeGreaterThanOrEqual(previous);
      if (elapsed < B.limitReached) expect(total).toBeLessThan(LIMITS_BUDGET_MINUTES);
      if (usage.browser > 0 && usage.browser < LIMITS_BROWSER_MINUTES) expect(limitsBrowser(elapsed).page.kind).toBe("feed");
      if (usage.phone > 0 && elapsed < B.limitReached) expect(limitsPhoneApp(elapsed)?.app).toBe("egogram");
      previous = total;
    }
  });

  it("names a source only once it has usage, the most used first", () => {
    const labels = (elapsed: number): string[] => limitsServices(elapsed).map((service) => service.label);
    expect(labels(0)).toEqual([]);
    expect(labels(B.browserUseStart)).toEqual([]);
    expect(labels(B.browserUseStart + 100)).toEqual(["y.com"]);
    expect(labels(B.egogramTap)).toEqual(["y.com"]);
    expect(labels(B.limitReached)).toEqual(["y.com", "Egogram"]);
    for (const elapsed of moments()) {
      const usage = limitsUsage(elapsed);
      expect(labels(elapsed)).toEqual([...(usage.browser > 0 ? ["y.com"] : []), ...(usage.phone > 0 ? ["Egogram"] : [])]);
    }
  });

  it("keeps Y's color when Egogram joins the limit", () => {
    const palette = DISTRACTIONS_SOURCE_COLOR_ORDER.length;
    const keys = limitsServices(B.limitReached).map((service) => service.key);
    expect(keys).toHaveLength(2);
    expect(distractionsUsageServiceSlots(keys, palette).get(keys[0])).toBe(distractionsUsageServiceSlots([keys[0]], palette).get(keys[0]));
  });

  it("leaves most of the week when the day runs out", () => {
    expect(LIMITS_WEEK_MINUTES).toBeGreaterThan(LIMITS_BUDGET_MINUTES);
  });

  it("closes Y's tab back to the inbox before Egogram opens on the phone", () => {
    const closed = limitsBrowser(B.yCloseTap);
    expect(closed.tabs).toEqual([{ content: "mail", active: true }]);
    expect(closed.page).toEqual({ kind: "mail" });
    expect(closed.address).toEqual({ kind: "host", host: "qnail.com" });
    expect(B.yCloseTap).toBeLessThan(B.egogramTap);
    for (const elapsed of moments()) {
      if (limitsPhoneApp(elapsed)) expect(limitsBrowser(elapsed).tabs.some((tab) => tab.content === "y")).toBe(false);
    }
  });

  it("sends Egogram Home with the limit notification once the budget runs out", () => {
    expect(limitsPhoneApp(B.limitReached - 1)?.app).toBe("egogram");
    expect(limitsPhoneApp(B.limitReached + 1000)).toBeNull();
    expect(limitsNotice(B.limitNotice - 1)).toBeNull();
    expect(limitsNotice(B.limitNotice + 1000)).toEqual({ app: "egogram", reason: "limit", shown: 1 });
  });

  it("sends Egogram Home again each time it is opened after the limit, without using more of the budget", () => {
    for (const [tap, home] of [
      [B.retryTap, B.retryHome],
      [B.retryAgainTap, B.retryAgainHome],
    ] as const) {
      expect(limitsPhoneApp(tap - 1)).toBeNull();
      expect(limitsPhoneApp(tap + 300)).toMatchObject({ app: "egogram", dragged: 0 });
      expect(limitsPhoneApp(home + 400)).toBeNull();
      expect(limitsUsage(home + 400)).toEqual(limitsUsage(B.limitReached));
    }
    expect(limitsNotice(B.retryTap - 1)).toBeNull();
    expect(limitsNotice(B.retryNotice + 1000)?.shown).toBe(1);
    expect(limitsNotice(B.retryAgainHome + 400)?.shown).toBe(1);
  });

  it("types each site of the limit into the browser after it ran out, and loads its block page", () => {
    expect(B.newTabTap).toBeGreaterThan(B.retryAgainHome);
    expect(limitsBrowser(B.newTabTap).address).toMatchObject({ kind: "typed", text: "" });
    expect(limitsBrowser(B.yTypeStart + (B.yTypeEnd - B.yTypeStart) / 2).address).toMatchObject({ kind: "typed", text: "y." });
    expect(limitsBrowser(B.yTypeEnd).address).toMatchObject({ kind: "typed", text: "y.com" });
    const loading = limitsBrowser(B.yLoadStart + 100);
    expect(loading.page.kind).toBe("blank");
    expect(loading.loading).toBeGreaterThan(0);
    const blocked = limitsBrowser(B.yBlocked);
    expect(blocked.page).toEqual({ kind: "block", app: "y", reason: "limit" });
    expect(blocked.address).toEqual({ kind: "extension" });
    expect(blocked.tabs.map((tab) => [tab.content, tab.active])).toEqual([
      ["mail", false],
      ["blocked", true],
    ]);

    const typing = limitsBrowser(B.blueditTypeEnd);
    expect(typing.address).toMatchObject({ kind: "typed", text: "bluedit.com" });
    expect(typing.page).toEqual({ kind: "block", app: "y", reason: "limit" });
    expect(limitsBrowser(B.blueditLoadStart + 100).page).toEqual({ kind: "block", app: "y", reason: "limit" });
    expect(limitsBrowser(B.blueditBlocked).page).toEqual({ kind: "block", app: "bluedit", reason: "limit" });
    expect(limitsBrowser(B.blueditBlocked).tabs).toHaveLength(2);
  });

  it("keeps a single active tab and every animated value between 0 and 1", () => {
    for (const elapsed of moments()) {
      const browser = limitsBrowser(elapsed);
      expect(browser.tabs.filter((tab) => tab.active)).toHaveLength(1);
      const values = [
        limitsPan(elapsed),
        browser.pageIn,
        browser.loading,
        browser.page.kind === "feed" ? browser.page.scroll : 0,
        limitsPhoneApp(elapsed)?.open ?? 0,
        (limitsPhoneApp(elapsed)?.dragged ?? 0) / LIMITS_EGOGRAM_DRAGS.length,
        limitsNotice(elapsed)?.shown ?? 0,
      ];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("ends on both devices blocked, as the reduced-motion still", () => {
    const browser = limitsBrowser(B.end);
    expect(browser.page).toEqual({ kind: "block", app: "bluedit", reason: "limit" });
    expect(browser.pageIn).toBe(1);
    expect(browser.loading).toBe(0);
    expect(limitsNotice(B.end)?.shown).toBe(1);
    expect(limitsPhoneApp(B.end)).toBeNull();
    expect(limitsPan(B.end)).toBe(0);
  });

  describe("pointer and touch", () => {
    it("keeps each device's pointer or touch still until the camera has settled on that device, so its whole glide shows", () => {
      expectStillWhileOutOfView(LIMITS_CURSOR, LIMITS_TOUCH, LIMITS_PAN_MOVES);
    });

    it("closes Y's tab, opens a new tab, and clicks into the address bar on their taps, one after another", () => {
      expectPressesOnTaps(LIMITS_CURSOR, [B.yCloseTap, B.newTabTap, B.addressTap], B.end);
      expect(LIMITS_CURSOR.filter((stop) => stop.press).map((stop) => [stop.target, stop.glyph])).toEqual([
        [BLOCKER_CURSOR_TARGETS.tabClose, undefined],
        [BLOCKER_CURSOR_TARGETS.newTab, undefined],
        [BLOCKER_CURSOR_TARGETS.address, "text"],
      ]);
    });

    it("rests on Y's page while its feed scrolls, and leaves for the tab only once it has stopped", () => {
      for (let elapsed = B.browserUseStart; elapsed <= B.browserUseEnd; elapsed += 10) {
        expect(welcomeCursorHovered(LIMITS_CURSOR, elapsed), `at ${elapsed}`).toBe(BLOCKER_CURSOR_TARGETS.page);
        expect(welcomeCursorFrame(LIMITS_CURSOR, elapsed).shown, `at ${elapsed}`).toBe(1);
      }
      expect(LIMITS_CURSOR[1].depart).toBeGreaterThanOrEqual(B.browserUseEnd);
    });

    it("taps Egogram's icon on the phone on each of its taps, and drags its feed between them, one after another", () => {
      const swipe = { content: BLOCKER_CURSOR_TARGETS.feed, drags: LIMITS_EGOGRAM_DRAGS, scrolled: (elapsed: number) => limitsPhoneApp(elapsed)?.dragged ?? 0 };
      expectPressesOnTaps(LIMITS_TOUCH, [B.egogramTap, B.retryTap, B.retryAgainTap], B.end, [swipe]);
      for (const stop of LIMITS_TOUCH.filter((entry) => entry.press && !entry.holds)) expect(stop.target).toBe(blockerAppIconTarget("egogram"));
    });

    it("drags Egogram's feed a stroke at a time while it uses the rest of the budget, once the app has opened", () => {
      const drags = LIMITS_TOUCH.filter((stop) => stop.holds);
      expect(drags).toHaveLength(LIMITS_EGOGRAM_DRAGS.length);
      expect(drags[0].depart).toBeGreaterThanOrEqual(B.egogramTap);
      expect(limitsPhoneApp(drags[0].arrive)).toMatchObject({ app: "egogram", open: 1, dragged: 0 });
      expect(LIMITS_EGOGRAM_DRAGS.at(-1)?.press.end).toBeLessThan(B.limitReached);
      for (let elapsed = drags[0].arrive; elapsed < B.limitReached; elapsed += 10) {
        expect([BLOCKER_CURSOR_TARGETS.feedClip, null], `at ${elapsed}`).toContain(welcomeCursorHovered(LIMITS_TOUCH, elapsed));
        expect(welcomeCursorFrame(LIMITS_TOUCH, elapsed).shown, `at ${elapsed}`).toBe(1);
      }
      LIMITS_EGOGRAM_DRAGS.forEach((drag, index) => {
        expect(limitsPhoneApp(drag.press.end)?.dragged).toBeCloseTo(index + 1);
      });
    });
  });
});
