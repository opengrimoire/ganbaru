import { expect } from "vitest";
import {
  WELCOME_CURSOR_MIN_REST_MS,
  WELCOME_TOUCH_RISE_MIN_MS,
  WELCOME_TOUCH_FLICK_RELEASE,
  WELCOME_TOUCH_SWIPE_GRIP_MS,
  WELCOME_TOUCH_TYPED_PAUSE_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorOffscreen,
  welcomeCursorScriptOrdered,
  type WelcomeCursorScript,
  type WelcomeCursorSpan,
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
 * focuses the field lets go, no later than the typing starts, is fully out of view and hovers and presses nothing until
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
    expect(leave.depart).toBeLessThanOrEqual(span.start);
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

/** A swipe a phone script is expected to make: the content it holds, the span the scene scrolls it over, and whether it flicks. */
export interface WelcomeSwipeExpectation {
  content: string;
  scroll: WelcomeCursorSpan;
  flick?: boolean;
}

/**
 * Checks that a phone script swipes each of `swipes`, in order, and makes no other swipe: the finger has arrived and
 * rested on its place before it presses, presses just before the content moves, holds that content while pressed and
 * nothing at any other moment of the press, and lets go as the scroll ends, or partway for a flick. Returns the presses.
 */
export function expectSwipes(script: WelcomeCursorScript, swipes: readonly WelcomeSwipeExpectation[]): WelcomeCursorSpan[] {
  const stops = script.filter((stop) => stop.holds !== undefined);
  expect(stops.map((stop) => stop.holds)).toEqual(swipes.map((swipe) => swipe.content));
  return stops.map((stop, index) => {
    const { scroll, flick, content } = swipes[index];
    const release = flick ? scroll.start + (scroll.end - scroll.start) * WELCOME_TOUCH_FLICK_RELEASE : scroll.end;
    expect(stop.press, `the swipe of ${content} at ${scroll.start}`).toEqual({ start: scroll.start - WELCOME_TOUCH_SWIPE_GRIP_MS, end: release });
    const press = stop.press ?? scroll;
    expect(stop.arrive + WELCOME_CURSOR_MIN_REST_MS, `the rest before the swipe at ${scroll.start}`).toBeLessThanOrEqual(press.start);
    for (let elapsed = press.start; elapsed < press.end - 60; elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ held: content, shown: 1, away: false });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe(stop.target);
    }
    expect(welcomeCursorFrame(script, press.end).held).toBeNull();
    return press;
  });
}
