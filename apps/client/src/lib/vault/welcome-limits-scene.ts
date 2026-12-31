/**
 * Timing for the welcome scene on limits: the social media category's limit, with a daily and a weekly time, holds the Y
 * and Bluedit websites and Egogram's phone app, and counts time from both devices. Y's feed scrolls in a laptop's browser beside the inbox until Y's tab
 * is closed; then Egogram opened on a phone uses the rest of the day's budget, returns Home, and posts the limit
 * notification. Each time Egogram is opened again it returns Home at once, and back on the laptop, every site of the
 * limit typed into the browser opens the extension's block page instead.
 */

import { DEFAULT_CATEGORY_LIMIT_MINUTES, distractionsUsageServices, type DistractionsUsageService } from "$lib/distractions";
import { cursorClick, cursorRest, cursorSwipes, type WelcomeCursorScript, welcomeSwipeDragged, welcomeSwipeDrags } from "./welcome-cursor";
import {
  BLOCKER_APP_HOSTS,
  BLOCKER_APP_NAMES,
  BLOCKER_APP_OPEN_MS,
  BLOCKER_CURSOR_TARGETS,
  BLOCKER_FEED_SWIPE_ANCHOR,
  BLOCKER_PAGE_SCROLL_ANCHOR,
  BLOCKER_TOUCH_START_ANCHOR,
  blockerAppIconTarget,
  BLOCKER_MAIL,
  blockerAppOpen,
  blockerCaretOn,
  blockerNoticeShown,
  blockerPageIn,
  blockerPan,
  blockerTyped,
  type BlockerApp,
  type BlockerBrowserFrame,
  type BlockerBrowserPage,
  type BlockerNotice,
  type BlockerPanMove,
  type BlockerPhoneApp,
  type BlockerTab,
  type BlockerTabContent,
} from "./welcome-blocker";
import { easeInOutCubic, filmSpan } from "./welcome-film";

/** The limit's weekly time in minutes, the one the app proposes for a category. The week starts with nothing used. */
export const LIMITS_WEEK_MINUTES = DEFAULT_CATEGORY_LIMIT_MINUTES.week;

/** The limit's daily time, and how much of it each device uses, in minutes. */
export const LIMITS_BUDGET_MINUTES = 60;
export const LIMITS_BROWSER_MINUTES = 40;
export const LIMITS_PHONE_MINUTES = LIMITS_BUDGET_MINUTES - LIMITS_BROWSER_MINUTES;

/** Moments of the scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const LIMITS_BEATS = {
  /** Y's feed scrolls in the browser, using part of the budget. */
  browserUseStart: 400,
  browserUseEnd: 3400,
  /** A tap closes Y's tab, so the inbox shows. */
  yCloseTap: 3900,
  /**
   * On a narrow canvas the camera moves to the phone, and the finger stays still until it has settled there; a tap then
   * opens Egogram, which uses the rest of the budget.
   */
  phonePan: 4400,
  egogramTap: 6340,
  /** The budget runs out: Egogram returns Home and its notification arrives, then retracts. */
  limitReached: 10100,
  limitNotice: 10450,
  limitNoticeOut: 11700,
  /** Egogram is opened again twice, and returns Home each time; the notification arrives again after the first. */
  retryTap: 12100,
  retryHome: 12650,
  retryNotice: 13000,
  retryAgainTap: 13600,
  retryAgainHome: 14150,
  /**
   * On a narrow canvas the camera moves back to the browser, and the pointer stays still until it has settled there; a
   * tap then opens a new tab, Y's address is typed, and the page loads into the block page.
   */
  browserPan: 14600,
  newTabTap: 16540,
  yTypeStart: 16790,
  yTypeEnd: 17240,
  yLoadStart: 17390,
  yBlocked: 17690,
  /** A tap on the address bar, Bluedit's address is typed, and the page loads into its block page. */
  addressTap: 18640,
  blueditTypeStart: 18840,
  blueditTypeEnd: 19490,
  blueditLoadStart: 19640,
  blueditBlocked: 19940,
  end: 21840,
} as const;

const B = LIMITS_BEATS;

/** Where the camera points on a narrow canvas: the phone for Egogram, then the browser for the sites. */
export const LIMITS_PAN_MOVES: readonly BlockerPanMove[] = [
  { start: B.phonePan, to: 1 },
  { start: B.browserPan, to: 0 },
];

/** When the phone's use of the budget starts, once the app has opened. */
const PHONE_USE_START = B.egogramTap + BLOCKER_APP_OPEN_MS;

/**
 * The phone finger's drags up Egogram's feed while the phone uses the budget, as a person reads a feed a stroke at a
 * time: two, the last lifting just before the limit runs out.
 */
export const LIMITS_EGOGRAM_DRAGS = welcomeSwipeDrags(PHONE_USE_START + 200, 2);

/** A site of the limit typed into the browser after it ran out: the tap that starts it, its typing, and its loading. */
interface SiteAttempt {
  app: BlockerApp;
  tap: number;
  typeStart: number;
  typeEnd: number;
  loadStart: number;
  blocked: number;
}

const SITE_ATTEMPTS: readonly SiteAttempt[] = [
  { app: "y", tap: B.newTabTap, typeStart: B.yTypeStart, typeEnd: B.yTypeEnd, loadStart: B.yLoadStart, blocked: B.yBlocked },
  {
    app: "bluedit",
    tap: B.addressTap,
    typeStart: B.blueditTypeStart,
    typeEnd: B.blueditTypeEnd,
    loadStart: B.blueditLoadStart,
    blocked: B.blueditBlocked,
  },
];

/** Where the camera points on a narrow canvas, from 0 (the browser) to 1 (the phone). */
export function limitsPan(elapsed: number): number {
  return blockerPan(elapsed, LIMITS_PAN_MOVES);
}

/** The limit's minutes used so far on each device; together they reach the budget exactly as the limit is reached. */
export function limitsUsage(elapsed: number): { browser: number; phone: number } {
  return {
    browser: LIMITS_BROWSER_MINUTES * filmSpan(elapsed, B.browserUseStart, B.browserUseEnd),
    phone: LIMITS_PHONE_MINUTES * filmSpan(elapsed, PHONE_USE_START, B.limitReached),
  };
}

/** The package that Egogram's time is recorded under, and the name its phone sent for it. */
const EGOGRAM_PACKAGE = "com.egogram.android";
const PHONE_APP_NAMES: ReadonlyMap<string, string> = new Map([[EGOGRAM_PACKAGE, BLOCKER_APP_NAMES.egogram]]);

/** What used the limit so far, grouped and ordered as Settings lists it: nothing before use, then each source once used. */
export function limitsServices(elapsed: number): DistractionsUsageService[] {
  const usage = limitsUsage(elapsed);
  return distractionsUsageServices(
    [
      { sourceType: "website", sourceKey: BLOCKER_APP_HOSTS.y, usedSeconds: usage.browser * 60 },
      { sourceType: "mobile-app", sourceKey: EGOGRAM_PACKAGE, usedSeconds: usage.phone * 60 },
    ],
    PHONE_APP_NAMES,
  );
}

/** The new tab's page and tab before `attempt` commits: empty for the first site, the last site's block page after. */
function beforeAttempt(index: number): { page: BlockerBrowserPage; tab: BlockerTabContent } {
  const previous = SITE_ATTEMPTS[index - 1];
  return previous ? { page: { kind: "block", app: previous.app, reason: "limit" }, tab: "blocked" } : { page: { kind: "blank" }, tab: "blank" };
}

/** The browser while a site of the limit is typed into it, loads, and is blocked. */
function attemptFrame(elapsed: number, index: number, attempt: SiteAttempt): Omit<BlockerBrowserFrame, "pageIn"> {
  const mail: BlockerTab = { content: "mail", active: false };
  const host = BLOCKER_APP_HOSTS[attempt.app];
  if (elapsed >= attempt.blocked) {
    return { tabs: [mail, { content: "blocked", active: true }], address: { kind: "extension" }, page: { kind: "block", app: attempt.app, reason: "limit" }, loading: 0 };
  }
  const before = beforeAttempt(index);
  const tabs: BlockerTab[] = [mail, { content: before.tab, active: true }];
  if (elapsed >= attempt.loadStart) {
    return { tabs, address: { kind: "host", host }, page: before.page, loading: filmSpan(elapsed, attempt.loadStart, attempt.blocked) };
  }
  const text = blockerTyped(host, attempt.typeStart, attempt.typeEnd, elapsed);
  const typing = elapsed >= attempt.typeStart && elapsed < attempt.typeEnd;
  return { tabs, address: { kind: "typed", text, caret: typing || blockerCaretOn(elapsed - attempt.tap) }, page: before.page, loading: 0 };
}

/**
 * The browser at this moment: the inbox beside Y's tab until it is closed, then a new tab that each site of the limit
 * is typed into, one after another.
 */
export function limitsBrowser(elapsed: number): BlockerBrowserFrame {
  const pageIn = blockerPageIn(elapsed, [B.yCloseTap, B.newTabTap, ...SITE_ATTEMPTS.map((attempt) => attempt.blocked)]);
  if (elapsed < B.yCloseTap) {
    const scroll = easeInOutCubic(filmSpan(elapsed, B.browserUseStart, B.browserUseEnd));
    const tabs: BlockerTab[] = [
      { content: "mail", active: false },
      { content: "y", active: true },
    ];
    return { tabs, address: { kind: "host", host: BLOCKER_APP_HOSTS.y }, page: { kind: "feed", app: "y", scroll }, loading: 0, pageIn };
  }
  const index = SITE_ATTEMPTS.findLastIndex((attempt) => elapsed >= attempt.tap);
  const attempt = SITE_ATTEMPTS[index];
  if (!attempt) {
    return { tabs: [{ content: "mail", active: true }], address: { kind: "host", host: BLOCKER_MAIL.host }, page: { kind: "mail" }, loading: 0, pageIn };
  }
  return { ...attemptFrame(elapsed, index, attempt), pageIn };
}

/** The app open on the phone at this moment, or null on the home screen. */
export function limitsPhoneApp(elapsed: number): BlockerPhoneApp | null {
  const used = blockerAppOpen(elapsed, B.egogramTap, B.limitReached);
  if (used > 0) {
    return { app: "egogram", open: used, dragged: welcomeSwipeDragged(elapsed, LIMITS_EGOGRAM_DRAGS) };
  }
  const retried = Math.max(blockerAppOpen(elapsed, B.retryTap, B.retryHome), blockerAppOpen(elapsed, B.retryAgainTap, B.retryAgainHome));
  return retried > 0 ? { app: "egogram", open: retried, dragged: 0 } : null;
}

/** The phone's limit notification at this moment, or null. */
export function limitsNotice(elapsed: number): BlockerNotice | null {
  const shown = Math.max(blockerNoticeShown(elapsed, B.limitNotice, B.limitNoticeOut), blockerNoticeShown(elapsed, B.retryNotice));
  return shown > 0 ? { app: "egogram", reason: "limit", shown } : null;
}

/**
 * The browser's mouse pointer: it rests on Y's page while the feed scrolls under its wheel, closes Y's tab, and once
 * the limit has run out opens a new tab for Y's address, then clicks into the address bar to type Bluedit's. It
 * stays in sight while the phone plays.
 */
export const LIMITS_CURSOR: WelcomeCursorScript = [
  cursorRest(BLOCKER_CURSOR_TARGETS.page, 0, {
    anchor: BLOCKER_PAGE_SCROLL_ANCHOR,
    busy: [{ start: B.browserUseStart, end: B.browserUseEnd }],
    stays: true,
  }),
  cursorClick(BLOCKER_CURSOR_TARGETS.tabClose, B.yCloseTap, { after: B.browserUseEnd, stays: true }),
  cursorClick(BLOCKER_CURSOR_TARGETS.newTab, B.newTabTap, { stays: true }),
  cursorClick(BLOCKER_CURSOR_TARGETS.address, B.addressTap, { glyph: "text" }),
];

/**
 * The phone's touch: it waits below and right of Egogram's icon, moves onto it to tap it and drags its feed up twice
 * through the rest of the budget, then taps the icon again each time Egogram is opened after the limit.
 */
export const LIMITS_TOUCH: WelcomeCursorScript = [
  cursorRest(blockerAppIconTarget("egogram"), 0, { anchor: BLOCKER_TOUCH_START_ANCHOR, unseen: true }),
  cursorClick(blockerAppIconTarget("egogram"), B.egogramTap),
  ...cursorSwipes(BLOCKER_CURSOR_TARGETS.feedClip, BLOCKER_CURSOR_TARGETS.feed, LIMITS_EGOGRAM_DRAGS, {
    anchor: BLOCKER_FEED_SWIPE_ANCHOR,
    after: B.egogramTap,
  }),
  cursorClick(blockerAppIconTarget("egogram"), B.retryTap),
  cursorClick(blockerAppIconTarget("egogram"), B.retryAgainTap),
];
