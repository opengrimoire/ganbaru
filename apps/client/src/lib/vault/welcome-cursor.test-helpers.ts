import { expect } from "vitest";
import {
  WELCOME_CURSOR_MIN_REST_MS,
  WELCOME_CURSOR_MIN_TRAVEL_MS,
  WELCOME_TOUCH_RISE_MIN_MS,
  WELCOME_TOUCH_TYPED_PAUSE_MS,
  WELCOME_TOUCH_TYPING_DELAY_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorOffscreen,
  welcomeCursorScriptOrdered,
  type WelcomeCursorScript,
  type WelcomeCursorSpan,
  type WelcomeSwipeDrag,
} from "./welcome-cursor";
import { FILM_TAP_MS, filmPress, filmTap } from "./welcome-film";

/** A span of a scene, in milliseconds of its elapsed time. */
export interface WelcomeTypingSpan {
  start: number;
  /** When the last keystroke the finger waits for ends, Enter included. */
  end: number;
}

/**
 * Checks that a phone script drops its touch to the keyboard for each typing span, in order: it leaves as the tap that
 * focuses the field lets go, is out of view for a moment before the typing starts, and hovers and presses nothing until
 * it comes back, stays below the drawing until the typing has ended and it has paused, glides back up for at least the
 * shortest rise, and rests on its next place before the next press goes down.
 */
export function expectTouchLeavesForTyping(script: WelcomeCursorScript, typing: readonly WelcomeTypingSpan[]): void {
  const keyboards = script.flatMap((stop, index) => (stop.below ? [index] : []));
  expect(keyboards).toHaveLength(typing.length);
  keyboards.forEach((index, order) => {
    const leave = script[index];
    const before = script[index - 1];
    const back = script[index + 1];
    const span = typing[order];
    expect(before?.press, `the tap before the keyboard at ${leave.depart}`).toBeDefined();
    expect(leave.depart).toBe(before.press?.end);
    expect(span.start, `the typing after the keyboard at ${leave.depart}`).toBeGreaterThanOrEqual(leave.arrive + WELCOME_TOUCH_TYPING_DELAY_MS);
    expect(back, `a place after the keyboard at ${leave.depart}`).toBeDefined();
    expect(back.depart).toBeGreaterThanOrEqual(leave.arrive);
    expect(back.depart, `the rise after the typing ending at ${span.end}`).toBeGreaterThanOrEqual(span.end + WELCOME_TOUCH_TYPED_PAUSE_MS);
    expect(back.arrive - back.depart, `the rise after the typing ending at ${span.end}`).toBeGreaterThanOrEqual(WELCOME_TOUCH_RISE_MIN_MS);
    const press = back.press ?? script[index + 2]?.press;
    expect(press, `a press after the rise at ${back.depart}`).toBeDefined();
    expect(press?.start ?? 0).toBeGreaterThanOrEqual(back.arrive + WELCOME_CURSOR_MIN_REST_MS);
    for (let elapsed = leave.depart; elapsed < back.arrive; elapsed += 10) {
      expect(welcomeCursorOffscreen(script, elapsed), `at ${elapsed}`).toBe(true);
    }
    for (let elapsed = leave.arrive; elapsed < back.depart; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ away: true, pressed: 0, shown: 1 });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBeNull();
    }
    expect(welcomeCursorOffscreen(script, back.arrive)).toBe(false);
  });
}

/**
 * Checks that a script presses exactly on `taps`, in order, and otherwise only for `swipes`: each tap's press ends as
 * its tap lands and lets go before the next goes down, the pointer has arrived on its place before the press and rests
 * on it through the press, no two presses overlap, and nothing is pressed at any other moment up to `end`.
 */
export function expectPressesOnTaps(
  script: WelcomeCursorScript,
  taps: readonly number[],
  end: number,
  swipes: readonly WelcomeSwipeExpectation[] = [],
): void {
  expect(welcomeCursorScriptOrdered(script)).toBe(true);
  const swiped = expectSwipes(script, swipes);
  const clicks = script.filter((stop) => stop.press && stop.holds === undefined);
  expect(clicks.map((stop) => stop.press?.end)).toEqual(taps);
  clicks.forEach((stop, index) => {
    const press = stop.press;
    if (!press) return;
    expect(press).toEqual({ start: taps[index] - FILM_TAP_MS, end: taps[index] });
    expect(stop.arrive).toBeLessThanOrEqual(press.start);
    for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) {
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe(stop.target);
    }
  });
  const presses = [...clicks.flatMap((stop) => (stop.press ? [stop.press] : [])), ...swiped].sort((a, b) => a.start - b.start);
  presses.forEach((press, index) => {
    if (index > 0) expect(press.start, `the press at ${press.start}`).toBeGreaterThanOrEqual(presses[index - 1].end);
  });
  for (let elapsed = 0; elapsed <= end; elapsed += 10) {
    const tapped = Math.max(0, ...taps.map((tap) => filmTap(elapsed, tap)), ...swiped.map((press) => filmPress(elapsed, press.start, press.end)));
    expect(welcomeCursorFrame(script, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(tapped);
  }
}

/**
 * A swipe a phone script is expected to make: the content it holds, its drags, and optionally how far the scene has
 * scrolled that content at a moment, from which the swipe checks the content moves only while the finger drags it.
 */
export interface WelcomeSwipeExpectation {
  content: string;
  drags: readonly WelcomeSwipeDrag[];
  scrolled?: (elapsed: number) => number;
}

/**
 * Checks that a phone script swipes each of `swipes`, in order, and makes no other swipe. Each drag is one place of the
 * script: the finger has arrived and rested on it before it presses, stays pressed holding the content for the whole of
 * the content's movement and a moment either side, and holds nothing once it lifts. Between the drags of one swipe it
 * lifts, travels back to the same place unpressed, and rests before it presses again. With `scrolled`, the content stays
 * still whenever the finger is lifted or holding still, and moves forward only while it drags. Returns the presses.
 */
export function expectSwipes(script: WelcomeCursorScript, swipes: readonly WelcomeSwipeExpectation[]): WelcomeCursorSpan[] {
  const stops = script.filter((stop) => stop.holds !== undefined);
  const drags = swipes.flatMap((swipe) => swipe.drags.map((drag, index) => ({ swipe, drag, first: index === 0 })));
  expect(stops.map((stop) => stop.holds)).toEqual(drags.map(({ swipe }) => swipe.content));
  const presses = stops.map((stop, index) => {
    const { swipe, drag, first } = drags[index];
    const at = `the drag of ${swipe.content} at ${drag.press.start}`;
    expect(stop.press, at).toEqual(drag.press);
    expect(drag.press.start, at).toBeLessThan(drag.move.start);
    expect(drag.press.end, at).toBeGreaterThan(drag.move.end);
    expect(stop.arrive + WELCOME_CURSOR_MIN_REST_MS, `the rest before ${at}`).toBeLessThanOrEqual(drag.press.start);
    if (!first) {
      const before = stops[index - 1];
      expect(stop.target, at).toBe(before.target);
      expect(stop.anchor, at).toEqual(before.anchor);
      expect(stop.depart, at).toBeGreaterThanOrEqual(before.press?.end ?? Infinity);
      expect(stop.arrive - stop.depart, `the return before ${at}`).toBeGreaterThanOrEqual(WELCOME_CURSOR_MIN_TRAVEL_MS);
      for (let elapsed = before.press?.end ?? 0; elapsed < drag.press.start; elapsed += 10) {
        expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ held: null, pressed: 0 });
      }
    }
    for (let elapsed = drag.press.start; elapsed < drag.press.end; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ held: swipe.content, shown: 1, away: false });
      if (elapsed >= drag.move.start && elapsed <= drag.move.end) expect(welcomeCursorFrame(script, elapsed).pressed, `at ${elapsed}`).toBe(1);
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe(stop.target);
    }
    expect(welcomeCursorFrame(script, drag.press.end).held).toBeNull();
    return drag.press;
  });
  for (const swipe of swipes) if (swipe.scrolled) expectScrollFollowsDrags(swipe.drags, swipe.scrolled);
  return presses;
}

/**
 * Checks that content scrolled by `drags` moves only while one of them drags it, and only forward: it stays still from
 * just before the first press through the grip, while each drag settles, while the finger is lifted between drags, and
 * after the last lifts, and moves each drag's share of the distance, or an equal part when the drags carry no shares.
 */
export function expectScrollFollowsDrags(drags: readonly WelcomeSwipeDrag[], scrolled: (elapsed: number) => number): void {
  const first = drags[0];
  const last = drags.at(-1);
  if (!first || !last) return;
  const step = 10;
  const moving = (elapsed: number) => drags.some((drag) => elapsed > drag.move.start && elapsed - step < drag.move.end);
  let previous = scrolled(first.press.start - step);
  for (let elapsed = first.press.start; elapsed <= last.press.end + 200; elapsed += step) {
    const now = scrolled(elapsed);
    if (moving(elapsed)) expect(now, `at ${elapsed}`).toBeGreaterThanOrEqual(previous);
    else expect(now, `at ${elapsed}`).toBeCloseTo(previous, 6);
    previous = now;
  }
  const start = scrolled(first.press.start);
  const steps = drags.map((drag) => scrolled(drag.press.end) - scrolled(drag.press.start));
  for (const [index, step] of steps.entries()) {
    expect(step).toBeGreaterThan(0);
    expect(step).toBeCloseTo((scrolled(last.press.end) - start) * (drags[index]?.share ?? 1 / drags.length), 6);
  }
}
