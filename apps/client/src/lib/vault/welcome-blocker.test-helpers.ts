import { expect } from "vitest";
import { BLOCKER_PAN_MS, blockerPanSettled, type BlockerPanMove } from "./welcome-blocker";
import type { WelcomeCursorScript } from "./welcome-cursor";

/** A device of the blocker scenes, as the camera's pan names it: 0 for the browser, 1 for the phone. */
type BlockerDevice = BlockerPanMove["to"];

/**
 * The spans in which a narrow canvas does not show `device` settled in view: from once the camera has left it until it
 * has settled back on it. The camera starts on the browser.
 */
function outOfView(device: BlockerDevice, moves: readonly BlockerPanMove[]): { from: number; until: number }[] {
  const spans: { from: number; until: number }[] = [];
  let leftAt: number | null = device === 0 ? null : -Infinity;
  for (const move of moves) {
    if (move.to === device && leftAt !== null) {
      spans.push({ from: leftAt, until: blockerPanSettled(move) });
      leftAt = null;
    } else if (move.to !== device && leftAt === null) {
      leftAt = move.start + BLOCKER_PAN_MS;
    }
  }
  if (leftAt !== null) spans.push({ from: leftAt, until: Infinity });
  return spans;
}

/**
 * Checks that the browser's pointer and the phone's touch move only while a narrow canvas shows their device settled
 * in view, so each glide is seen whole rather than ending before the camera arrives: no seen place is travelled to,
 * and no content is dragged, from once the camera has left the device until it has settled back on it.
 */
export function expectStillWhileOutOfView(cursor: WelcomeCursorScript, touch: WelcomeCursorScript, moves: readonly BlockerPanMove[]): void {
  for (const [device, script] of [
    [0, cursor],
    [1, touch],
  ] as const) {
    for (const span of outOfView(device, moves)) {
      for (const stop of script) {
        if (stop.unseen) continue;
        const motions = [{ start: stop.depart, end: stop.arrive }, ...(stop.holds && stop.press ? [stop.press] : [])];
        for (const motion of motions) {
          const moves = motion.end > motion.start && motion.start < span.until && motion.end > span.from;
          expect(moves, `${stop.target} moves at ${motion.start} to ${motion.end} while out of view from ${span.from} to ${span.until}`).toBe(false);
        }
      }
    }
  }
}
