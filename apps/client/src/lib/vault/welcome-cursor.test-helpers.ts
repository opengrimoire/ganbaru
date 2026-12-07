import { expect } from "vitest";
import {
  WELCOME_CURSOR_MIN_REST_MS,
  WELCOME_TOUCH_RISE_MIN_MS,
  WELCOME_TOUCH_TYPED_PAUSE_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorOffscreen,
  welcomeCursorScriptOrdered,
  type WelcomeCursorScript,
} from "./welcome-cursor";
import { FILM_TAP_MS, filmTap } from "./welcome-film";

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
 * Checks that a script presses exactly on `taps`, in order: each press ends as its tap lands and lets go before the next
 * goes down, the pointer has arrived on its place before the press and rests on it through the press, and nothing is
 * pressed at any other moment up to `end`.
 */
export function expectPressesOnTaps(script: WelcomeCursorScript, taps: readonly number[], end: number): void {
  expect(welcomeCursorScriptOrdered(script)).toBe(true);
  const clicks = script.filter((stop) => stop.press);
  expect(clicks.map((stop) => stop.press?.end)).toEqual(taps);
  clicks.forEach((stop, index) => {
    const press = stop.press;
    if (!press) return;
    expect(press).toEqual({ start: taps[index] - FILM_TAP_MS, end: taps[index] });
    if (index > 0) expect(press.start).toBeGreaterThanOrEqual(taps[index - 1]);
    expect(stop.arrive).toBeLessThanOrEqual(press.start);
    for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) {
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBe(stop.target);
    }
  });
  for (let elapsed = 0; elapsed <= end; elapsed += 10) {
    const tapped = Math.max(0, ...taps.map((tap) => filmTap(elapsed, tap)));
    expect(welcomeCursorFrame(script, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(tapped);
  }
}
