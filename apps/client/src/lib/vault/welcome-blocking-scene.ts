/**
 * Timing for the welcome scene on blocking during Focus: a Calendar event with Focus runs while a laptop's browser and a
 * phone are in use. Bluedit is open in the browser before the event; once the event's Focus starts, the extension swaps
 * the open tab for its block page, and Y's address typed into it is blocked as well. Egogram opened on the phone
 * returns Home with a notification, each of the three times it is tried. When the event ends, Y's page comes back and
 * Egogram opens as usual.
 */

import {
  WELCOME_CURSOR_HIDDEN_AFTER_MS,
  WELCOME_CURSOR_TRAVEL_MS,
  cursorClick,
  cursorRest,
  cursorSwipes,
  welcomeSwipeDragged,
  welcomeSwipeDrags,
  type WelcomeCursorScript,
} from "./welcome-cursor";
import {
  BLOCKER_APP_HOSTS,
  BLOCKER_APP_OPEN_MS,
  BLOCKER_CURSOR_TARGETS,
  BLOCKER_FEED_SWIPE_ANCHOR,
  BLOCKER_PAGE_SCROLL_ANCHOR,
  BLOCKER_TOUCH_START_ANCHOR,
  blockerAppIconTarget,
  blockerAppOpen,
  blockerCaretOn,
  blockerNoticeShown,
  blockerPageIn,
  blockerPan,
  blockerSingleTab,
  blockerTyped,
  type BlockerApp,
  type BlockerBrowserFrame,
  type BlockerBrowserPage,
  type BlockerNotice,
  type BlockerPanMove,
  type BlockerPhoneApp,
} from "./welcome-blocker";
import {
  easeInOutCubic,
  filmDayRails,
  filmSpan,
  monotoneCurve,
  type FilmKeyframe,
  type FilmRail,
  type FilmSpan,
} from "./welcome-film";

/** The Calendar event with Focus, in minutes of the day, and the part of the day the scene's strip shows. */
export const BLOCKING_EVENT = { start: 10 * 60, end: 12 * 60 + 30 } as const;
export const BLOCKING_DAY_VIEW = { start: 9 * 60 + 40, end: 12 * 60 + 50 } as const;

/** The event's Focus rail, planned by the Calendar's own rhythm for the Creative preset. */
export const BLOCKING_RAIL: FilmRail = filmDayRails([{ ...BLOCKING_EVENT, preset: "creative" }])[0];

/** Moments of the scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const BLOCKING_BEATS = {
  /** Bluedit's feed scrolls in the browser before the event. */
  blueditScrollStart: 200,
  blueditScrollEnd: 2050,
  /** The event's Focus starts, and the open tab gives way to the block page. */
  focusStart: 2200,
  /** A tap on the address bar, Y's address is typed, and the page loads into its block page. */
  addressTap: 3000,
  yTypeStart: 3200,
  yTypeEnd: 3550,
  yLoadStart: 3700,
  yBlocked: 4000,
  /**
   * On a narrow canvas the camera moves to the phone, and the finger stays still until it has settled there; a tap then
   * opens Egogram, Android returns Home, and the block notification arrives, then leaves.
   */
  phonePan: 4700,
  egogramTap: 6640,
  egogramHome: 7340,
  egogramNotice: 7690,
  egogramNoticeOut: 8840,
  /** Egogram is opened again twice, and returns Home each time; the notification arrives again after the first. */
  retryTap: 9240,
  retryHome: 9790,
  retryNotice: 10140,
  retryAgainTap: 10740,
  retryAgainHome: 11290,
  retryNoticeOut: 12040,
  /**
   * On a narrow canvas the camera moves back to the browser, the event ends, so Y's page comes back, and once the camera
   * has settled the pointer moves onto the page and its feed scrolls.
   */
  browserPan: 12040,
  focusEnd: 12740,
  yScrollStart: 13460,
  yScrollEnd: 15060,
  /**
   * Once Y's feed has stopped, the camera moves back to the phone on a narrow canvas, and once it has settled there,
   * Egogram opens as usual.
   */
  phoneAgainPan: 15060,
  egogramAgainTap: 17000,
  end: 19200,
} as const;

const B = BLOCKING_BEATS;

/** The phone finger's one drag up Egogram's feed once it opens as usual after the event, pressing once the app has opened. */
export const BLOCKING_EGOGRAM_DRAGS = welcomeSwipeDrags(B.egogramAgainTap + BLOCKER_APP_OPEN_MS + 200, 1);

/** The frame shown as a still with reduced motion: both devices blocked during the event. */
export const BLOCKING_STILL = B.egogramNotice + 600;

/** How long the event pulses as its Focus starts. */
const PULSE_MS = 520;

/** The current time against scene time, in minutes of the day: it reaches the event, slows through its first minutes, then hurries to its end. */
const CLOCK: readonly FilmKeyframe[] = [
  [0, 9 * 60 + 52],
  [B.focusStart, BLOCKING_EVENT.start],
  [B.retryAgainHome, BLOCKING_EVENT.start + 8],
  [B.focusEnd, BLOCKING_EVENT.end],
  [B.end, BLOCKING_EVENT.end + 8],
];

/**
 * Where the camera points on a narrow canvas: the phone for Egogram, the browser for the event's end, then the phone
 * again once Y's feed has stopped.
 */
export const BLOCKING_PAN_MOVES: readonly BlockerPanMove[] = [
  { start: B.phonePan, to: 1 },
  { start: B.browserPan, to: 0 },
  { start: B.phoneAgainPan, to: 1 },
];

/** The current time, in minutes of the day. */
export function blockingClock(elapsed: number): number {
  return monotoneCurve(CLOCK, elapsed);
}

/** Whether the event's Focus is running. */
export function blockingFocusing(elapsed: number): boolean {
  return elapsed >= B.focusStart && elapsed < B.focusEnd;
}

/**
 * The focus the rail has recorded, in minutes of the day: its focus spans up to the current time, as the Calendar
 * fills its rail while Focus runs, and all of them once the event ends.
 */
export function blockingRailRecorded(elapsed: number): FilmSpan[] {
  const now = Math.min(blockingClock(elapsed), BLOCKING_RAIL.end);
  return BLOCKING_RAIL.focus.filter((span) => span.start < now).map((span) => ({ start: span.start, end: Math.min(span.end, now) }));
}

/**
 * The Focus phase the current time is in, as the Focus ring drains it: whether it is a focus or a break, the seconds
 * left in it, and its whole length. Null outside the event's Focus.
 */
export function blockingPhase(
  elapsed: number,
): { kind: "focus" | "break"; remainingSeconds: number; totalSeconds: number } | null {
  if (!blockingFocusing(elapsed)) return null;
  const now = blockingClock(elapsed);
  const holdsNow = (span: FilmSpan): boolean => now >= span.start && now < span.end;
  const focus = BLOCKING_RAIL.focus.find(holdsNow);
  const phase = focus ?? BLOCKING_RAIL.breaks.find(holdsNow);
  if (!phase) return null;
  return {
    kind: focus ? "focus" : "break",
    remainingSeconds: (phase.end - now) * 60,
    totalSeconds: (phase.end - phase.start) * 60,
  };
}

/** How far the event has pulsed as its Focus starts and the open site is blocked, from 0 to 1; 0 when it is not pulsing. */
export function blockingPulse(elapsed: number): number {
  const progress = filmSpan(elapsed, B.focusStart, B.focusStart + PULSE_MS);
  return progress > 0 && progress < 1 ? progress : 0;
}

/** Where the camera points on a narrow canvas, from 0 (the browser) to 1 (the phone). */
export function blockingPan(elapsed: number): number {
  return blockerPan(elapsed, BLOCKING_PAN_MOVES);
}

/**
 * The extension's block page for `app` during the event, with the minutes left in the running focus or break, a started
 * one counted whole. Breaks block too, as they do by default.
 */
function focusBlock(elapsed: number, app: BlockerApp): BlockerBrowserPage {
  const phase = blockingPhase(elapsed);
  return {
    kind: "block",
    app,
    reason: "focus",
    phase: phase?.kind ?? "focus",
    minutesLeft: Math.ceil((phase?.remainingSeconds ?? 0) / 60),
  };
}

/**
 * What the browser's tab shows at this moment: Bluedit's feed scrolling before the event, its block page once Focus
 * starts, Y's block page once its address loads, and Y's feed scrolling after the event.
 */
export function blockingBrowserPage(elapsed: number): BlockerBrowserPage {
  if (elapsed < B.focusStart) return { kind: "feed", app: "bluedit", scroll: easeInOutCubic(filmSpan(elapsed, B.blueditScrollStart, B.blueditScrollEnd)) };
  if (elapsed >= B.focusEnd) return { kind: "feed", app: "y", scroll: 0.45 * easeInOutCubic(filmSpan(elapsed, B.yScrollStart, B.yScrollEnd)) };
  return focusBlock(elapsed, elapsed >= B.yBlocked ? "y" : "bluedit");
}

/** The browser at this moment: one tab, with Y's address typed into it and loading while Bluedit's block page shows. */
export function blockingBrowser(elapsed: number): BlockerBrowserFrame {
  const page = blockingBrowserPage(elapsed);
  const frame = blockerSingleTab(page, blockerPageIn(elapsed, [B.focusStart, B.yBlocked, B.focusEnd]));
  if (elapsed < B.addressTap || elapsed >= B.yBlocked) return frame;
  const host = BLOCKER_APP_HOSTS.y;
  if (elapsed >= B.yLoadStart) return { ...frame, address: { kind: "host", host }, loading: filmSpan(elapsed, B.yLoadStart, B.yBlocked) };
  const typing = elapsed >= B.yTypeStart && elapsed < B.yTypeEnd;
  const text = blockerTyped(host, B.yTypeStart, B.yTypeEnd, elapsed);
  return { ...frame, address: { kind: "typed", text, caret: typing || blockerCaretOn(elapsed - B.addressTap) } };
}

/** The app open on the phone at this moment, or null on the home screen. */
export function blockingPhoneApp(elapsed: number): BlockerPhoneApp | null {
  const blocked = Math.max(
    blockerAppOpen(elapsed, B.egogramTap, B.egogramHome),
    blockerAppOpen(elapsed, B.retryTap, B.retryHome),
    blockerAppOpen(elapsed, B.retryAgainTap, B.retryAgainHome),
  );
  if (blocked > 0) return { app: "egogram", open: blocked, dragged: 0 };
  const open = blockerAppOpen(elapsed, B.egogramAgainTap);
  if (open > 0) {
    return { app: "egogram", open, dragged: welcomeSwipeDragged(elapsed, BLOCKING_EGOGRAM_DRAGS) };
  }
  return null;
}

/** The phone's block notification at this moment, or null. */
export function blockingNotice(elapsed: number): BlockerNotice | null {
  const shown = Math.max(blockerNoticeShown(elapsed, B.egogramNotice, B.egogramNoticeOut), blockerNoticeShown(elapsed, B.retryNotice, B.retryNoticeOut));
  return shown > 0 ? { app: "egogram", reason: "focus", shown } : null;
}

/**
 * The browser's mouse pointer: it rests on Bluedit's page while the feed scrolls under its wheel, clicks into the
 * address bar to type Y's address, and once the event ends comes back to Y's page and rests there while it scrolls. It
 * stays in sight while the phone plays.
 */
export const BLOCKING_CURSOR: WelcomeCursorScript = [
  cursorRest(BLOCKER_CURSOR_TARGETS.page, 0, {
    anchor: BLOCKER_PAGE_SCROLL_ANCHOR,
    busy: [{ start: B.blueditScrollStart, end: B.blueditScrollEnd }],
    stays: true,
  }),
  cursorClick(BLOCKER_CURSOR_TARGETS.address, B.addressTap, { glyph: "text", after: B.blueditScrollEnd, stays: true }),
  cursorRest(BLOCKER_CURSOR_TARGETS.page, B.yScrollStart, { anchor: BLOCKER_PAGE_SCROLL_ANCHOR, busy: [{ start: B.yScrollStart, end: B.yScrollEnd }] }),
];

/**
 * The phone's touch: it waits unseen below and right of Egogram's icon and moves onto it to tap it each time it is
 * opened during the event. It then hides, comes back from the same spot to open Egogram as usual once the event ends,
 * and drags its feed up once, holding it still before it lifts.
 */
export const BLOCKING_TOUCH: WelcomeCursorScript = [
  cursorRest(blockerAppIconTarget("egogram"), 0, { anchor: BLOCKER_TOUCH_START_ANCHOR, unseen: true }),
  ...[B.egogramTap, B.retryTap, B.retryAgainTap].map((tap) => cursorClick(blockerAppIconTarget("egogram"), tap)),
  cursorRest(blockerAppIconTarget("egogram"), B.retryAgainTap + WELCOME_CURSOR_HIDDEN_AFTER_MS + WELCOME_CURSOR_TRAVEL_MS, {
    anchor: BLOCKER_TOUCH_START_ANCHOR,
    unseen: true,
  }),
  cursorClick(blockerAppIconTarget("egogram"), B.egogramAgainTap),
  ...cursorSwipes(BLOCKER_CURSOR_TARGETS.feedClip, BLOCKER_CURSOR_TARGETS.feed, BLOCKING_EGOGRAM_DRAGS, {
    anchor: BLOCKER_FEED_SWIPE_ANCHOR,
    after: B.egogramAgainTap,
  }),
];
