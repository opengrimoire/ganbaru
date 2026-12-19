/**
 * The pointer the welcome scenes draw: a mouse pointer on desktop, and a fingertip's soft circle on a phone, which
 * travels, rests, hides, and presses on the same terms. A scene lists the places the pointer goes, each a named element
 * of the drawing and the moments it leaves for it and reaches it, so the pointer's path and clicks are a pure function
 * of the scene's time, as the rest of the scene is. The drawing measures where each named element is, so the pointer
 * lands on it at whatever size the scene is drawn. A mouse scrolls what is under it with its wheel while it rests, but a
 * phone has no wheel, so where a person scrolls, the finger swipes the content instead.
 */

import { easeInOutSine, FILM_TAP_MS, filmPress, filmSpan } from "./welcome-film";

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
   * itself, and stays where it lifts. See {@link cursorSwipes}.
   */
  holds?: string;
  /** When the pointer is in use while it rests here, such as while it scrolls what is under it, so it does not hide then. */
  busy?: readonly WelcomeCursorSpan[];
  /**
   * Whether the pointer hides once it has rested idle after its last use here, for the last place of a scene that goes
   * on playing without it. Otherwise it stays after its last use and fades out with the rest of the scene.
   */
  hides?: boolean;
  /** Whether the pointer stays in sight while it rests here between uses, as a mouse left where the hand let go of it. */
  stays?: boolean;
  /**
   * Whether the pointer stays out of sight while it rests here until it fades in just before its next use, for a
   * starting place whose drawing waits for its turn while another drawing plays first. A place before it hides once
   * idle instead of fading back in, so the pointer moves here out of sight; it should arrive no sooner than
   * {@link WELCOME_CURSOR_HIDDEN_AFTER_MS} plus its travel after that place's last use.
   */
  unseen?: boolean;
  /**
   * Whether the place is below the drawing, out of view, rather than an element: a phone's finger goes there, straight
   * down from where it leaves, to type on its keyboard, which the scene does not draw. The drawing clips it, it hovers
   * nothing there, and it never fades there, so it glides back up into view for its next place.
   */
  below?: boolean;
  /**
   * Whether the place is an element of the screen around the drawing, such as a button of the steps above it, rather
   * than one inside. The pointer heads for the real element, and as below the drawing, the drawing clips it on the way,
   * it hovers nothing there, and it never fades there.
   */
  outside?: boolean;
}

/** Whether a place is out of the drawing's view, below it or on the screen around it. */
function outOfView(stop: WelcomeCursorStop): boolean {
  return stop.below === true || stop.outside === true;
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
  /** Whether the pointer has hidden while resting idle, or has gone out of the drawing's view, so it hovers nothing. */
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

/**
 * How the fingertip circle draws at one moment: its scale, its fill and ring as fractions of the foreground, and the edge
 * around the ring as a fraction of the background.
 */
export interface WelcomeTouchLook {
  scale: number;
  fill: number;
  ring: number;
  /** The ring's width in logical pixels. */
  ringWidth: number;
  edge: number;
  /** The edge's width in logical pixels, outside the ring. */
  edgeWidth: number;
}

/**
 * How the fingertip circle draws while it is held `pressed`, from 0 to 1: a press reads as the finger pressing deeper,
 * so the circle shrinks a little while its fill darkens and its ring strengthens. The edge takes the background's color,
 * which outlines the circle over a primary control, such as a + button, whose fill is the foreground's own color.
 */
export function welcomeTouchLook(pressed: number): WelcomeTouchLook {
  const amount = Math.min(1, Math.max(0, pressed));
  return { scale: 1 - 0.16 * amount, fill: 0.14 + 0.24 * amount, ring: 0.3 + 0.3 * amount, ringWidth: 1.5 + amount, edge: 0.45 + 0.3 * amount, edgeWidth: 1.5 + 0.5 * amount };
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

/** How long after its last use a pointer that hides is fully out of sight. */
export const WELCOME_CURSOR_HIDDEN_AFTER_MS = WELCOME_CURSOR_IDLE_MS + WELCOME_CURSOR_FADE_MS;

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
  /** Whether the pointer stays in sight while it rests on the place between uses rather than hiding when idle. */
  stays?: boolean;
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
    stays,
  } = options;
  const pressStart = tap - FILM_TAP_MS;
  const { depart, arrive } = cursorApproach(pressStart, { rest, travel, after, minTravel });
  return { target, anchor, glyph, depart, arrive, press: { start: pressStart, end: tap }, busy, hides, stays };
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
export const WELCOME_TOUCH_SWIPE_GRIP_MS = 120;

/**
 * How long one drag of a phone's finger moves the content, at a calm pace, as a person scrolls while checking whether
 * they reached the right place. The content moves only while the finger is down, by as far as the finger moves.
 */
export const WELCOME_TOUCH_DRAG_MS = 900;

/** How long the finger stays down and still once a drag stops, before it lifts, so the content never glides on. */
export const WELCOME_TOUCH_SWIPE_SETTLE_MS = 250;

/** How long the lifted finger takes to travel back to where its drags start, between the drags of a longer scroll. */
export const WELCOME_TOUCH_SWIPE_RETURN_MS = 450;

/** How long the finger rests at its place between the drags of a longer scroll before it presses again. */
export const WELCOME_TOUCH_SWIPE_PAUSE_MS = 150;

/**
 * How far one drag of a phone's finger reaches, as a fraction of the visible height of the content it scrolls, or of
 * its width for a sideways scroll: a long, comfortable thumb stroke from near one edge. Content free to scroll, such as
 * a feed, moves this far for each drag; a scroll to a place moves at least this far when the place allows it.
 */
export const WELCOME_TOUCH_SWIPE_REACH = 0.6;

/** One drag of a phone's finger: when it is down, and within that, when the content moves with it. */
export interface WelcomeSwipeDrag {
  press: WelcomeCursorSpan;
  move: WelcomeCursorSpan;
  /** The part of its scroll's distance this drag moves, from 0 to 1. Drags without one move equal parts. */
  share?: number;
}

/**
 * The drags a phone's finger makes for one scroll, the first pressing down at `start`: each grips the content, drags it
 * for `moveMs`, holds still, and lifts. Between drags, the finger travels back to where it started and pauses before it
 * presses again. Prefer fewer drags; use more only for a scroll longer than one stroke fits; see {@link welcomeSwipeFit}.
 */
export function welcomeSwipeDrags(start: number, count: number, moveMs = WELCOME_TOUCH_DRAG_MS): WelcomeSwipeDrag[] {
  return swipeDragsFrom(start, Array.from({ length: count }, () => ({ moveMs })));
}

/** The drags of a scroll as `fit` strokes it, the first pressing down at `start`, each moving its stroke's part; see {@link welcomeSwipeDrags}. */
export function welcomeSwipeFitDrags(start: number, fit: WelcomeSwipeFit): WelcomeSwipeDrag[] {
  const total = fit.strokes.reduce((sum, stroke) => sum + stroke.step, 0);
  return swipeDragsFrom(
    start,
    fit.strokes.map((stroke) => ({ moveMs: stroke.moveMs, share: total > 0 ? stroke.step / total : 0 })),
  );
}

/** Drags one after another from `start`, each moving for its `moveMs` and carrying its `share` when it has one. */
function swipeDragsFrom(start: number, strokes: readonly { moveMs: number; share?: number }[]): WelcomeSwipeDrag[] {
  const drags: WelcomeSwipeDrag[] = [];
  let pressStart = start;
  for (const { moveMs, share } of strokes) {
    const moveStart = pressStart + WELCOME_TOUCH_SWIPE_GRIP_MS;
    const moveEnd = moveStart + moveMs;
    const pressEnd = moveEnd + WELCOME_TOUCH_SWIPE_SETTLE_MS;
    const drag: WelcomeSwipeDrag = { press: { start: pressStart, end: pressEnd }, move: { start: moveStart, end: moveEnd } };
    drags.push(share === undefined ? drag : { ...drag, share });
    pressStart = pressEnd + WELCOME_TOUCH_SWIPE_RETURN_MS + WELCOME_TOUCH_SWIPE_PAUSE_MS;
  }
  return drags;
}

/** How long `count` drags of `moveMs` each take, from the first press to the last lift; see {@link welcomeSwipeDrags}. */
export function welcomeSwipeLength(count: number, moveMs = WELCOME_TOUCH_DRAG_MS): number {
  if (count <= 0) return 0;
  const drag = WELCOME_TOUCH_SWIPE_GRIP_MS + moveMs + WELCOME_TOUCH_SWIPE_SETTLE_MS;
  return count * drag + (count - 1) * (WELCOME_TOUCH_SWIPE_RETURN_MS + WELCOME_TOUCH_SWIPE_PAUSE_MS);
}

/**
 * The longest stroke one drag covers in {@link WELCOME_TOUCH_DRAG_MS}, in logical pixels. A longer stroke takes longer
 * at the same pace, and a shorter one keeps that time, so no drag moves faster than this pace.
 */
export const WELCOME_TOUCH_DRAG_PX = 320;

/**
 * How far a phone's finger keeps from the edges of what it scrolls, in logical pixels: its radius and a little room, so
 * the whole fingertip stays over the content it drags.
 */
export const WELCOME_TOUCH_SWIPE_MARGIN_PX = WELCOME_TOUCH_SIZE_PX / 2 + 8;

/** One drag's stroke: how far it moves the content and the finger with it, in logical pixels, and for how long. */
export interface WelcomeSwipeStroke {
  step: number;
  moveMs: number;
}

/** How a phone's finger scrolls content a distance: the strokes of its drags, in order. */
export interface WelcomeSwipeFit {
  strokes: readonly WelcomeSwipeStroke[];
}

/**
 * The shortest last stroke of a scroll that takes several, as a fraction of the room one stroke has, so the stroke that
 * finishes the scroll still reads as a swipe rather than a nudge.
 */
const WELCOME_TOUCH_SWIPE_LAST_MIN = 1 / 3;

/** Where a phone's finger presses to swipe, and the room it has: what it scrolls and where it presses on it. */
export interface WelcomeSwipeRoom {
  /** The visible length of what the finger scrolls along the scroll's direction, in logical pixels. */
  extent: number;
  /** Where along that length the finger presses, as a fraction from its start. */
  anchor: number;
  /**
   * Whether the scroll goes forward, down or right, so the finger drags toward the start edge, up or left. Otherwise it
   * drags toward the end edge.
   */
  forward: boolean;
}

/**
 * How far one drag reaches from where the finger presses before it would come within {@link WELCOME_TOUCH_SWIPE_MARGIN_PX}
 * of the edge it drags toward, and at least a pixel.
 */
export function welcomeSwipeRoom({ extent, anchor, forward }: WelcomeSwipeRoom): number {
  const start = anchor * extent;
  return Math.max(1, forward ? start - WELCOME_TOUCH_SWIPE_MARGIN_PX : extent - WELCOME_TOUCH_SWIPE_MARGIN_PX - start);
}

/**
 * How a phone's finger scrolls content by `distance` in `room`: as few drags as keep the finger within the room's
 * margins, since the content moves exactly as far as the finger does. As a person does, every drag but the last makes
 * the longest stroke the room allows, and the last covers what is left, never shorter than
 * {@link WELCOME_TOUCH_SWIPE_LAST_MIN} of the room, which the strokes before it give up evenly. Each moves for
 * {@link WELCOME_TOUCH_DRAG_MS}, or longer when its stroke is longer than {@link WELCOME_TOUCH_DRAG_PX}. No distance
 * needs no drag.
 */
export function welcomeSwipeFit(distance: number, room: WelcomeSwipeRoom): WelcomeSwipeFit {
  if (!(distance > 0)) return { strokes: [] };
  const reach = welcomeSwipeRoom(room);
  const count = Math.max(1, Math.ceil(distance / reach - 1e-9));
  const last = count === 1 ? distance : Math.max(distance - (count - 1) * reach, reach * WELCOME_TOUCH_SWIPE_LAST_MIN);
  const full = count === 1 ? 0 : (distance - last) / (count - 1);
  const steps = Array.from({ length: count }, (_, index) => (index === count - 1 ? last : full));
  return { strokes: steps.map((step) => ({ step, moveMs: swipeStrokeMs(step) })) };
}

/** How long a stroke of `step` pixels moves: {@link WELCOME_TOUCH_DRAG_MS}, or longer at the same pace past {@link WELCOME_TOUCH_DRAG_PX}. */
function swipeStrokeMs(step: number): number {
  return Math.max(WELCOME_TOUCH_DRAG_MS, Math.round((WELCOME_TOUCH_DRAG_MS * step) / WELCOME_TOUCH_DRAG_PX));
}

/**
 * How many drags of `drags` have moved the content at `elapsed`, counting the one under way by how far it has gone:
 * from 0 to the number of drags. Each drag moves it the same distance on a gentle ease, so the content stays still
 * whenever the finger is lifted.
 */
export function welcomeSwipeDragged(elapsed: number, drags: readonly WelcomeSwipeDrag[]): number {
  return drags.reduce((sum, drag) => sum + easeInOutSine(filmSpan(elapsed, drag.move.start, drag.move.end)), 0);
}

/**
 * How far content scrolled by `drags` has gone at `elapsed`, from 0 to 1: each drag moves its share of the distance on
 * the same gentle ease as {@link welcomeSwipeDragged}, or an equal part when it has no share.
 */
export function welcomeSwipeProgress(elapsed: number, drags: readonly WelcomeSwipeDrag[]): number {
  return drags.reduce((sum, drag) => sum + (drag.share ?? 1 / drags.length) * easeInOutSine(filmSpan(elapsed, drag.move.start, drag.move.end)), 0);
}

/**
 * Where a phone's finger leaves content it scrolls from `from` to bring something into view anywhere from `low` to
 * `high`: at least {@link WELCOME_TOUCH_SWIPE_REACH} of `extent`, the content's visible length, further on when the
 * range allows, as a person's stroke goes further than the least a scroll needs.
 */
export function welcomeSwipeReach(range: { low: number; high: number }, from: number, extent: number): number {
  return Math.min(Math.max(range.low, range.high), Math.max(range.low, from + WELCOME_TOUCH_SWIPE_REACH * extent));
}

/**
 * The span a mouse wheel scrolls over for a scroll that a phone's finger makes with `drags`, on a desktop drawing of the
 * same scene: it starts as the finger's first drag starts moving the content and lasts `length`, so both platforms
 * share the scene's beats while the wheel keeps its own quicker pace.
 */
export function welcomeWheelSpan(drags: readonly WelcomeSwipeDrag[], length: number): WelcomeCursorSpan {
  const start = drags[0]?.move.start ?? 0;
  return { start, end: start + length };
}

/** A phone finger's drag: a place it presses on, and the content it holds while pressed. */
export type WelcomeSwipeStop = WelcomeCursorStop & Required<Pick<WelcomeCursorStop, "press" | "holds">>;

/** Options for {@link cursorSwipes}. */
export type WelcomeSwipeOptions = Pick<WelcomeCursorClickOptions, "anchor" | "rest" | "travel" | "after" | "minTravel" | "hides">;

/**
 * A phone's finger swiping `content`, the `data-cursor` name of what a person scrolls, with `drags` from
 * {@link welcomeSwipeDrags}. The finger travels to its place on `target`, a part of the drawing that stays put while the
 * content scrolls in it, rests there as before a tap, and presses. It then holds the content, moving with it, which is a
 * finger's way to scroll: up to scroll down, and left to scroll right. Place it near the edge the drag leaves from, such
 * as low on a list that scrolls down, so the stroke is long and stays in view. After each drag lifts, it travels back to
 * its place for the next one. The press looks as a tap's does.
 */
export function cursorSwipes(target: string, content: string, drags: readonly WelcomeSwipeDrag[], options: WelcomeSwipeOptions = {}): WelcomeSwipeStop[] {
  const { anchor, rest = WELCOME_CURSOR_REST_MS, travel = WELCOME_CURSOR_TRAVEL_MS, minTravel = WELCOME_CURSOR_MIN_TRAVEL_MS, hides } = options;
  return drags.map((drag, index) => {
    const approach =
      index === 0
        ? cursorApproach(drag.press.start, { rest, travel, after: options.after, minTravel })
        : cursorApproach(drag.press.start, {
            rest: WELCOME_TOUCH_SWIPE_PAUSE_MS,
            travel: WELCOME_TOUCH_SWIPE_RETURN_MS,
            after: drags[index - 1].press.end,
            minTravel: WELCOME_CURSOR_MIN_TRAVEL_MS,
          });
    return { target, anchor, ...approach, press: { ...drag.press }, holds: content, hides };
  });
}

/**
 * A place the pointer moves to and rests on without clicking, such as a control it hovers or a neutral spot. When it may
 * leave only `after` a moment, its travel shortens to fit, but not below its shortest travel.
 */
export function cursorRest(
  target: string,
  arrive: number,
  options: Omit<WelcomeCursorClickOptions, "rest"> & Pick<WelcomeCursorStop, "unseen"> = {},
): WelcomeCursorStop {
  const {
    anchor,
    glyph,
    travel = WELCOME_CURSOR_TRAVEL_MS,
    after,
    minTravel = WELCOME_CURSOR_MIN_TRAVEL_MS,
    busy,
    hides,
    stays,
    unseen,
  } = options;
  const depart = Math.max(0, arrive - travel, Math.min(after ?? -Infinity, arrive - minTravel));
  return { target, anchor, glyph, depart, arrive, busy, hides, stays, unseen };
}

/** The `data-cursor` name of a phone's keyboard below the drawing, which no element carries; see {@link cursorKeyboard}. */
export const WELCOME_CURSOR_KEYBOARD_TARGET = "keyboard";

/** How long a phone's finger takes to drop out of view to its keyboard by default. */
export const WELCOME_TOUCH_KEYBOARD_TRAVEL_MS = 440;

/**
 * How long a phone's finger has been out of view on its keyboard before the typing starts, as a person's first keystroke
 * comes a moment after their finger reaches the keys.
 */
export const WELCOME_TOUCH_TYPING_DELAY_MS = 300;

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
 * stay out of view while the scene types until `typed`, the end of the last keystroke it waits for. The scene's first
 * keystroke should come {@link WELCOME_TOUCH_TYPING_DELAY_MS} after the finger is out of view. It rises no earlier
 * than a short pause after `typed`; the next place takes {@link cursorRise} to come back up from there.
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
  const progress = from === null ? 1 : easeInOutSine(filmSpan(elapsed, to.depart, to.arrive));
  let glyph: WelcomeCursorGlyph = "arrow";
  if (progress >= GLYPH_EDGE) glyph = to.glyph ?? "arrow";
  else if (from !== null && progress <= 1 - GLYPH_EDGE) glyph = from.glyph ?? "arrow";
  const pressed = Math.max(0, ...script.map((stop) => (stop.press ? filmPress(elapsed, stop.press.start, stop.press.end) : 0)));
  const next = script[index + 1];
  const shown = next?.unseen
    ? welcomeCursorPresent({ ...to, hides: true }, Infinity, elapsed)
    : welcomeCursorPresent(to, next?.depart ?? Infinity, elapsed);
  const held = to.holds !== undefined && to.press && elapsed >= to.press.start && elapsed < to.press.end ? to.holds : null;
  return { from, to, progress, glyph, pressed, shown, away: shown === 0 || (outOfView(to) && progress >= GLYPH_EDGE), held };
}

/**
 * How far the pointer shows while it is at `stop` until it leaves at `leave`, from 0 to 1. When a wait between its
 * moves, clicks, and other uses is long enough, it fades out once it has rested idle and fades back in just before it
 * is next used. After its last use it stays, so it fades out with the rest of the scene as the scene starts over,
 * unless its place says it hides. Where its place says it stays, it never hides between uses. A place it waits on
 * unseen keeps it hidden until it fades in for its next use. Out of the drawing's view it never fades.
 */
function welcomeCursorPresent(stop: WelcomeCursorStop, leave: number, elapsed: number): number {
  if (outOfView(stop)) return 1;
  const uses: WelcomeCursorSpan[] = [{ start: stop.depart, end: stop.arrive }, ...(stop.press ? [stop.press] : []), ...(stop.busy ?? [])];
  const idleFrom = Math.max(...uses.filter((use) => use.start <= elapsed).map((use) => use.end));
  const nextUse = Math.min(leave, ...uses.filter((use) => use.start > elapsed).map((use) => use.start));
  if (stop.unseen) return nextUse === Infinity ? 0 : filmSpan(elapsed, nextUse - WELCOME_CURSOR_FADE_MS, nextUse);
  if (
    elapsed < idleFrom ||
    (stop.stays === true && nextUse !== Infinity) ||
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

/** The `data-cursor` name of the place the pointer rests on at `elapsed`, as a hover sees it, or null while it travels, has hidden, or is out of the drawing's view. */
export function welcomeCursorHovered(script: WelcomeCursorScript, elapsed: number): string | null {
  const { from, to, progress, away } = welcomeCursorFrame(script, elapsed);
  if (away) return null;
  if (progress >= GLYPH_EDGE) return to.target;
  return from !== null && !outOfView(from) && progress <= 1 - GLYPH_EDGE ? from.target : null;
}
