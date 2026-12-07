/**
 * The pointer the welcome scenes draw: a mouse pointer on desktop, and a fingertip's soft circle on a phone, which
 * travels, rests, hides, and presses on the same terms. A scene lists the places the pointer goes, each a named element
 * of the drawing and the moments it leaves for it and reaches it, so the pointer's path and clicks are a pure function
 * of the scene's time, as the rest of the scene is. The drawing measures where each named element is, so the pointer
 * lands on it at whatever size the scene is drawn. A mouse scrolls what is under it with its wheel while it rests, but a
 * phone has no wheel, so where a person scrolls, the finger swipes the content instead.
 */

import { easeInOutCubic, FILM_TAP_MS, filmPress, filmSpan } from "./welcome-film";

/** The pointer's shapes: the arrow, the hand over a link-like control, and the text beam over a text field. */
export type WelcomeCursorGlyph = "arrow" | "pointer" | "text";

/** A span of scene time, in milliseconds from the scene's start. */
export interface WelcomeCursorSpan {
  start: number;
  end: number;
}

/** One place the pointer goes. */
export interface WelcomeCursorStop {
  /** The `data-cursor` name of the element the pointer goes to. */
  target: string;
  /** Where on the element it lands, as fractions of its width and height from its top left corner. */
  anchor?: readonly [x: number, y: number];
  /** When the pointer leaves the previous place for this one, and when it gets here. */
  depart: number;
  arrive: number;
  /** The pointer's shape while it rests here. */
  glyph?: WelcomeCursorGlyph;
  /**
   * When the button is held, such as a click's, or a drag's while the pointer follows the element it drags out. A
   * held button may start before `depart`, while the pointer still rests on the place before.
   */
  press?: WelcomeCursorSpan;
  /**
   * Whether the pointer stays on the element while it travels here and after, as when it drags the element's edge
   * out. Otherwise the pointer stays where it lands, and the drawing may scroll under it as it does under a mouse.
   */
  follow?: boolean;
  /**
   * The `data-cursor` name of the content a phone's finger holds while `press` is down, for a swipe that scrolls it:
   * the finger presses on its place, then moves with the content as it scrolls, keeping the same point of it under
   * itself, and stays where it lets go while the content may glide on. See {@link cursorSwipe}.
   */
  holds?: string;
  /** When the pointer is in use while it rests here, such as while it scrolls what is under it, so it does not hide then. */
  busy?: readonly WelcomeCursorSpan[];
  /**
   * Whether the pointer hides once it has rested idle after its last use here, for the last place of a scene that goes
   * on playing without it. Otherwise it stays after its last use and fades out with the rest of the scene.
   */
  hides?: boolean;
  /**
   * Whether the place is below the drawing, out of view, rather than an element: a phone's finger goes there, straight
   * down from where it leaves, to type on its keyboard, which the scene does not draw. The drawing clips it, it hovers
   * nothing there, and it never fades there, so it glides back up into view for its next place.
   */
  below?: boolean;
}

/** The places a scene's pointer goes, in order. The first is where it rests as the scene starts. */
export type WelcomeCursorScript = readonly WelcomeCursorStop[];

/** Where the pointer's hotspot is, in the drawing's logical pixels from its top left corner. */
export interface WelcomeCursorPoint {
  x: number;
  y: number;
}

/** The pointer at one moment: travelling from `from` to `to` by `progress`, with its shape and how far it is held. */
export interface WelcomeCursorFrame {
  from: WelcomeCursorStop | null;
  to: WelcomeCursorStop;
  /** How far along the path from `from` to `to` the pointer is, eased, from 0 to 1. */
  progress: number;
  glyph: WelcomeCursorGlyph;
  /** How far the button shows as held, from 0 to 1. */
  pressed: number;
  /** How far the pointer shows, from 0 to 1: it fades out while it rests idle between uses. */
  shown: number;
  /** Whether the pointer has hidden while resting idle, or has gone out of view below the drawing, so it hovers nothing. */
  away: boolean;
  /** The `data-cursor` name of the content a phone's finger holds and moves with at this moment, or null. */
  held: string | null;
}

/** The pointer's drawn size in logical pixels, and its smaller size in a drawn browser, whose page is drawn smaller. */
export const WELCOME_CURSOR_SIZE_PX = 20;
export const WELCOME_CURSOR_BROWSER_SIZE_PX = 17;

/** How the scenes draw the pointer: a mouse pointer, or a fingertip's circle on a phone. */
export type WelcomeCursorKind = "pointer" | "touch";

/** The fingertip circle's drawn diameter in logical pixels. */
export const WELCOME_TOUCH_SIZE_PX = 24;

/** How the fingertip circle draws at one moment: its scale, and its fill and ring as fractions of the foreground. */
export interface WelcomeTouchLook {
  scale: number;
  fill: number;
  ring: number;
  /** The ring's width in logical pixels. */
  ringWidth: number;
}

/**
 * How the fingertip circle draws while it is held `pressed`, from 0 to 1: a press reads as the finger pressing deeper,
 * so the circle shrinks a little while its fill darkens and its ring strengthens.
 */
export function welcomeTouchLook(pressed: number): WelcomeTouchLook {
  const amount = Math.min(1, Math.max(0, pressed));
  return { scale: 1 - 0.16 * amount, fill: 0.14 + 0.24 * amount, ring: 0.3 + 0.3 * amount, ringWidth: 1.5 + amount };
}

/** How long the pointer takes to reach the next place by default. */
export const WELCOME_CURSOR_TRAVEL_MS = 520;

/** How long the pointer rests on a control before its click by default, as a person aims before clicking. */
export const WELCOME_CURSOR_REST_MS = 260;

/** The shortest travel a click allows when it has to wait for its control, so the pointer never jumps. */
export const WELCOME_CURSOR_MIN_TRAVEL_MS = 200;

/** The shortest rest a late click keeps on its control before the button goes down, so the press never lands mid-move. */
export const WELCOME_CURSOR_MIN_REST_MS = 100;

/** How long before a scroll ends the pointer may leave for the control it brings into view, chasing it as it settles. */
export const WELCOME_CURSOR_SCROLL_OVERLAP_MS = 350;

/**
 * How long the pointer rests after its last move or click before it hides, when nothing needs it for a while, as a
 * system pointer left alone does. It shows again in place just before it next moves.
 */
export const WELCOME_CURSOR_IDLE_MS = 600;

/** How long the pointer takes to fade out as it hides, and back in as it shows. */
export const WELCOME_CURSOR_FADE_MS = 250;

/** The shortest time the pointer stays hidden, so it never blinks out and straight back in. */
const WELCOME_CURSOR_AWAY_MIN_MS = 600;

/** How far along a path the pointer takes the next place's shape, or still keeps the last one's, as it crosses edges. */
const GLYPH_EDGE = 0.9;

/** Options for {@link cursorClick}. */
export interface WelcomeCursorClickOptions {
  anchor?: readonly [x: number, y: number];
  glyph?: WelcomeCursorGlyph;
  /** How long the pointer rests on the control before the button goes down. */
  rest?: number;
  /** How long the pointer travels to the control. */
  travel?: number;
  /** The earliest the pointer may leave for the control, such as once a scroll that brings the control into view ends. */
  after?: number;
  /**
   * The shortest travel the pointer keeps when it has to wait to leave until `after`, so it glides rather than darts.
   * {@link WELCOME_CURSOR_MIN_TRAVEL_MS} by default; see {@link cursorRise} for a phone's finger coming back up.
   */
  minTravel?: number;
  /** When the pointer is in use while it rests on the place, such as while it scrolls what is under it. */
  busy?: readonly WelcomeCursorSpan[];
  /** Whether the pointer hides once it has rested idle after the click, when the scene goes on playing without it. */
  hides?: boolean;
}

/**
 * A click on `target` landing at `tap`, as the scenes time their taps: the button is down for the tap's length and
 * comes up as the tap lands, after the pointer has travelled to the control and rested on it.
 */
export function cursorClick(target: string, tap: number, options: WelcomeCursorClickOptions = {}): WelcomeCursorStop {
  const {
    anchor,
    glyph,
    rest = WELCOME_CURSOR_REST_MS,
    travel = WELCOME_CURSOR_TRAVEL_MS,
    after,
    minTravel = WELCOME_CURSOR_MIN_TRAVEL_MS,
    busy,
    hides,
  } = options;
  const pressStart = tap - FILM_TAP_MS;
  const { depart, arrive } = cursorApproach(pressStart, { rest, travel, after, minTravel });
  return { target, anchor, glyph, depart, arrive, press: { start: pressStart, end: tap }, busy, hides };
}

/**
 * When the pointer leaves for a place and reaches it, to rest there for `rest` before a press goes down at
 * `pressStart`. A late start shortens the rest before the travel, so the pointer still glides rather than darts.
 */
function cursorApproach(
  pressStart: number,
  { rest, travel, after, minTravel }: { rest: number; travel: number; after?: number; minTravel: number },
): { depart: number; arrive: number } {
  const available = pressStart - (after ?? -Infinity);
  const rested = Math.min(rest, Math.max(WELCOME_CURSOR_MIN_REST_MS, available - travel));
  const travelled = Math.max(minTravel, Math.min(travel, available - rested));
  const arrive = Math.min(pressStart, Math.max(pressStart - rested, pressStart - available + travelled));
  return { depart: arrive - travelled, arrive };
}

/** How long a phone's finger is down on content before the content moves with it, as a thumb settles before it drags. */
export const WELCOME_TOUCH_SWIPE_GRIP_MS = 100;

/**
 * How far through a flick's scroll the finger lets go, as a fraction of the scroll's time: halfway, as the eased scroll
 * moves fastest, so the content glides on from the finger's speed and settles by itself.
 */
export const WELCOME_TOUCH_FLICK_RELEASE = 0.5;

/** A phone finger's swipe: a place it presses on, and the content it holds while pressed. */
export type WelcomeSwipeStop = WelcomeCursorStop & Required<Pick<WelcomeCursorStop, "press" | "holds">>;

/** Options for {@link cursorSwipe}. */
export interface WelcomeSwipeOptions extends Pick<WelcomeCursorClickOptions, "anchor" | "rest" | "travel" | "after" | "minTravel" | "hides"> {
  /**
   * Whether the finger flicks the content: it drags it for the first part of the scroll and lets go as it moves fastest,
   * while the content glides on, as for a scroll longer than a thumb drags or one that reads as momentum. Otherwise it
   * drags the content the whole way and lets go as it stops.
   */
  flick?: boolean;
}

/**
 * A phone's finger swiping `content`, the `data-cursor` name of what a person scrolls, through `scroll`, the span the
 * scene scrolls it over. The finger travels to its place on `target`, a part of the drawing that stays put while the
 * content scrolls in it, rests there as before a tap, and presses just before the content moves. It then holds the
 * content, moving with it, which is a finger's way to scroll: up to scroll down, and left to scroll right. Place it where
 * the drag stays in view, such as low on a list that scrolls down. A drag lets go as the scroll ends; a flick lets go
 * partway and the content glides on. The press looks as a tap's does.
 */
export function cursorSwipe(target: string, content: string, scroll: WelcomeCursorSpan, options: WelcomeSwipeOptions = {}): WelcomeSwipeStop {
  const { anchor, rest = WELCOME_CURSOR_REST_MS, travel = WELCOME_CURSOR_TRAVEL_MS, after, minTravel = WELCOME_CURSOR_MIN_TRAVEL_MS, hides, flick } = options;
  const pressStart = scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS;
  const release = flick ? scroll.start + (scroll.end - scroll.start) * WELCOME_TOUCH_FLICK_RELEASE : scroll.end;
  const { depart, arrive } = cursorApproach(pressStart, { rest, travel, after, minTravel });
  return { target, anchor, depart, arrive, press: { start: pressStart, end: release }, holds: content, hides };
}

/**
 * A phone's finger swiping `content` once for each of `scrolls`, in order, from the same place on `target`: after each
 * swipe lets go, it glides back to its place for the next one. See {@link cursorSwipe}.
 */
export function cursorSwipes(
  target: string,
  content: string,
  scrolls: readonly WelcomeCursorSpan[],
  options: WelcomeSwipeOptions = {},
): WelcomeSwipeStop[] {
  const stops: WelcomeSwipeStop[] = [];
  for (const scroll of scrolls) {
    const after = stops.at(-1)?.press.end ?? options.after;
    stops.push(cursorSwipe(target, content, scroll, { ...options, after }));
  }
  return stops;
}

/**
 * Splits `span` into `count` swipes of equal length with `gap` between each one's end and the next one's start, for a
 * scroll a person makes in steps, such as a feed read a flick at a time.
 */
export function welcomeSwipeSpans(span: WelcomeCursorSpan, count: number, gap: number): WelcomeCursorSpan[] {
  const length = (span.end - span.start - gap * (count - 1)) / count;
  return Array.from({ length: count }, (_, index) => {
    const start = span.start + index * (length + gap);
    return { start, end: start + length };
  });
}

/**
 * How far content scrolled by `swipes`, one after another, has gone, from 0 to 1: each moves it an equal share on its
 * own eased glide, and it rests between them.
 */
export function welcomeSwipedScroll(elapsed: number, swipes: readonly WelcomeCursorSpan[]): number {
  if (swipes.length === 0) return 0;
  return swipes.reduce((sum, swipe) => sum + easeInOutCubic(filmSpan(elapsed, swipe.start, swipe.end)), 0) / swipes.length;
}

/**
 * A place the pointer moves to and rests on without clicking, such as a control it hovers or a neutral spot. When it may
 * leave only `after` a moment, its travel shortens to fit, but not below its shortest travel.
 */
export function cursorRest(target: string, arrive: number, options: Omit<WelcomeCursorClickOptions, "rest"> = {}): WelcomeCursorStop {
  const { anchor, glyph, travel = WELCOME_CURSOR_TRAVEL_MS, after, minTravel = WELCOME_CURSOR_MIN_TRAVEL_MS, busy, hides } = options;
  const depart = Math.max(0, arrive - travel, Math.min(after ?? -Infinity, arrive - minTravel));
  return { target, anchor, glyph, depart, arrive, busy, hides };
}

/** The `data-cursor` name of a phone's keyboard below the drawing, which no element carries; see {@link cursorKeyboard}. */
export const WELCOME_CURSOR_KEYBOARD_TARGET = "keyboard";

/** How long a phone's finger takes to drop out of view to its keyboard by default. */
export const WELCOME_TOUCH_KEYBOARD_TRAVEL_MS = 440;

/** How long a phone's finger stays on its keyboard once the typing it waits for has finished, before it comes back up. */
export const WELCOME_TOUCH_TYPED_PAUSE_MS = 250;

/** The shortest glide a phone's finger takes back up from its keyboard, so it rises into view rather than darts. */
export const WELCOME_TOUCH_RISE_MIN_MS = 300;

/** A phone's finger on its keyboard below the drawing; see {@link cursorKeyboard}. */
export interface WelcomeKeyboardStop extends WelcomeCursorStop {
  below: true;
  /** The earliest the finger comes back up: once the typing it waits for has finished and it has paused there. */
  rises: number;
}

/**
 * A phone's finger leaving for its keyboard below the drawing at `leave`, as the tap that focuses a field lets go, to
 * stay out of view while the scene types until `typed`, the end of the last keystroke it waits for. It rises no earlier
 * than a short pause after that; the next place takes {@link cursorRise} to come back up from there.
 */
export function cursorKeyboard(leave: number, typed: number): WelcomeKeyboardStop {
  const travel = Math.max(WELCOME_CURSOR_MIN_TRAVEL_MS, Math.min(WELCOME_TOUCH_KEYBOARD_TRAVEL_MS, typed - leave));
  const arrive = leave + travel;
  const rises = Math.max(arrive, typed + WELCOME_TOUCH_TYPED_PAUSE_MS);
  return { target: WELCOME_CURSOR_KEYBOARD_TARGET, depart: leave, arrive, below: true, rises };
}

/**
 * The options for the place a phone's finger comes back up to from `keyboard`: it leaves once the typing has finished
 * and it has paused, and glides up for at least {@link WELCOME_TOUCH_RISE_MIN_MS}. A click then rests on its control as
 * other clicks do; its tap should land late enough to leave room for that. When the place also waits for something
 * else, such as a scroll bringing it into view, the finger leaves no earlier than `after` either.
 */
export function cursorRise(keyboard: WelcomeKeyboardStop, after = -Infinity): Required<Pick<WelcomeCursorClickOptions, "after" | "minTravel">> {
  return { after: Math.max(keyboard.rises, after), minTravel: WELCOME_TOUCH_RISE_MIN_MS };
}

/** The pointer at `elapsed`. */
export function welcomeCursorFrame(script: WelcomeCursorScript, elapsed: number): WelcomeCursorFrame {
  let index = 0;
  while (index + 1 < script.length && elapsed >= script[index + 1].depart) index += 1;
  const to = script[index];
  const from = index > 0 ? script[index - 1] : null;
  const progress = from === null ? 1 : easeInOutCubic(filmSpan(elapsed, to.depart, to.arrive));
  let glyph: WelcomeCursorGlyph = "arrow";
  if (progress >= GLYPH_EDGE) glyph = to.glyph ?? "arrow";
  else if (from !== null && progress <= 1 - GLYPH_EDGE) glyph = from.glyph ?? "arrow";
  const pressed = Math.max(0, ...script.map((stop) => (stop.press ? filmPress(elapsed, stop.press.start, stop.press.end) : 0)));
  const shown = welcomeCursorPresent(to, script[index + 1]?.depart ?? Infinity, elapsed);
  const held = to.holds !== undefined && to.press && elapsed >= to.press.start && elapsed < to.press.end ? to.holds : null;
  return { from, to, progress, glyph, pressed, shown, away: shown === 0 || (to.below === true && progress >= GLYPH_EDGE), held };
}

/**
 * How far the pointer shows while it is at `stop` until it leaves at `leave`, from 0 to 1. When a wait between its
 * moves, clicks, and other uses is long enough, it fades out once it has rested idle and fades back in just before it
 * is next used. After its last use it stays, so it fades out with the rest of the scene as the scene starts over,
 * unless its place says it hides. Below the drawing it never fades, as it is out of view there.
 */
function welcomeCursorPresent(stop: WelcomeCursorStop, leave: number, elapsed: number): number {
  if (stop.below) return 1;
  const uses: WelcomeCursorSpan[] = [{ start: stop.depart, end: stop.arrive }, ...(stop.press ? [stop.press] : []), ...(stop.busy ?? [])];
  const idleFrom = Math.max(...uses.filter((use) => use.start <= elapsed).map((use) => use.end));
  const nextUse = Math.min(leave, ...uses.filter((use) => use.start > elapsed).map((use) => use.start));
  if (
    elapsed < idleFrom ||
    (nextUse === Infinity && !stop.hides) ||
    nextUse - idleFrom < WELCOME_CURSOR_IDLE_MS + 2 * WELCOME_CURSOR_FADE_MS + WELCOME_CURSOR_AWAY_MIN_MS
  ) {
    return 1;
  }
  const returns = nextUse - WELCOME_CURSOR_FADE_MS;
  if (elapsed >= returns) return filmSpan(elapsed, returns, nextUse);
  const hides = idleFrom + WELCOME_CURSOR_IDLE_MS;
  return 1 - filmSpan(elapsed, hides, hides + WELCOME_CURSOR_FADE_MS);
}

/** Whether the pointer rests on `target` at `elapsed`: it has reached it and not yet left, as a hover sees it. */
export function welcomeCursorOn(script: WelcomeCursorScript, elapsed: number, target: string): boolean {
  return welcomeCursorHovered(script, elapsed) === target;
}

/** Whether the pointer at `elapsed` is below the drawing, or on its way down there or back up from it. */
export function welcomeCursorOffscreen(script: WelcomeCursorScript, elapsed: number): boolean {
  const { from, to, progress } = welcomeCursorFrame(script, elapsed);
  return to.below === true || (from?.below === true && progress < 1);
}

/**
 * Whether a script's places come one after another: each arrives after it leaves, and leaves only once the last one
 * has arrived and its press has let go.
 */
export function welcomeCursorScriptOrdered(script: WelcomeCursorScript): boolean {
  return script.every((stop, index) => {
    if (stop.arrive < stop.depart) return false;
    if (stop.press && stop.press.end < stop.press.start) return false;
    if (index === 0) return true;
    const last = script[index - 1];
    return stop.depart >= last.arrive && stop.depart >= (last.press?.end ?? last.arrive);
  });
}

/** The `data-cursor` name of the place the pointer rests on at `elapsed`, as a hover sees it, or null while it travels, has hidden, or is below the drawing. */
export function welcomeCursorHovered(script: WelcomeCursorScript, elapsed: number): string | null {
  const { from, to, progress, away } = welcomeCursorFrame(script, elapsed);
  if (away) return null;
  if (progress >= GLYPH_EDGE) return to.target;
  return from !== null && !from.below && progress <= 1 - GLYPH_EDGE ? from.target : null;
}
