import { expect } from "vitest";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorOffscreen, type WelcomeCursorScript } from "./welcome-cursor";

/** A span of a scene, in milliseconds of its elapsed time. */
export interface WelcomeTypingSpan {
  start: number;
  end: number;
}

/**
 * Checks that a phone script drops its touch to the keyboard for each typing span, in order: it leaves as the tap that
 * focuses the field lets go, no later than the typing starts, is fully out of view and hovers and presses nothing until
 * it comes back, and is back on its next place before that place's press starts.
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
    expect(back.depart).toBeGreaterThan(leave.arrive);
    if (back.press) expect(back.arrive).toBeLessThanOrEqual(back.press.start);
    for (let elapsed = leave.depart; elapsed < back.arrive; elapsed += 10) {
      expect(welcomeCursorOffscreen(script, elapsed), `at ${elapsed}`).toBe(true);
    }
    for (let elapsed = leave.arrive; elapsed < Math.min(span.end, back.depart); elapsed += 10) {
      expect(welcomeCursorFrame(script, elapsed), `at ${elapsed}`).toMatchObject({ away: true, pressed: 0, shown: 1 });
      expect(welcomeCursorHovered(script, elapsed), `at ${elapsed}`).toBeNull();
    }
    expect(welcomeCursorOffscreen(script, back.arrive)).toBe(false);
  });
}
