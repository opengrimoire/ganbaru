import { describe, expect, it } from "vitest";
import {
  cursorClick,
  cursorRest,
  cursorSwipes,
  WELCOME_TOUCH_DRAG_MS,
  WELCOME_TOUCH_DRAG_PX,
  WELCOME_TOUCH_SWIPE_MARGIN_PX,
  welcomeCursorFrame,
  welcomeCursorScriptOrdered,
  welcomeSwipeDrags,
  welcomeSwipeFit,
  welcomeSwipeLength,
  welcomeSwipeRoom,
  type WelcomeCursorScript,
  type WelcomeSwipeRoom,
} from "./welcome-cursor";
import {
  welcomeSwipePlay,
  welcomeTimeline,
  welcomeTimelineBase,
  welcomeTimelineReal,
  welcomeTimelineScript,
  welcomeTimelineSlot,
  welcomeTimelineSwiped,
  type WelcomeTimeline,
  type WelcomeTimelineScroll,
} from "./welcome-timeline";

/** Two scrolls of a scene that ends at 10000, each one drag long in its beats. */
const FIRST = welcomeSwipeDrags(2000, 1)[0].press;
const SECOND = welcomeSwipeDrags(6000, 1)[0].press;
const SCROLLS: readonly WelcomeTimelineScroll<"first" | "second">[] = [
  { key: "first", span: FIRST },
  { key: "second", span: SECOND },
];
const END = 10000;

/**
 * Where a phone's finger is along what it scrolls at `real`, while it holds the content: it presses at its anchor and
 * moves exactly as far as the content does since its press, as the drawn finger follows the content it holds.
 */
function fingerAt(timeline: WelcomeTimeline, key: string, real: number, room: WelcomeSwipeRoom, distance: number): number | null {
  const slot = timeline.slots.find((entry) => entry.key === key);
  const drag = slot?.drags.find((entry) => real >= entry.press.start && real <= entry.press.end);
  if (!slot || !drag) return null;
  const offset = (moment: number) => distance * welcomeTimelineSwiped(timeline, key, moment);
  const travel = offset(real) - offset(drag.press.start);
  return room.anchor * room.extent + (room.forward ? -travel : travel);
}

describe("welcome swipe fit", () => {
  const rooms: WelcomeSwipeRoom[] = [
    { extent: 520, anchor: 0.85, forward: true },
    { extent: 520, anchor: 0.15, forward: false },
    { extent: 300, anchor: 0.75, forward: true },
    { extent: 300, anchor: 0.75, forward: false },
    { extent: 180, anchor: 0.85, forward: true },
  ];

  it("splits a distance into as few drags as keep the finger inside the margins, full strokes first", () => {
    for (const room of rooms) {
      const reach = welcomeSwipeRoom(room);
      for (const distance of [1, 40, reach - 1, reach, reach + 1, reach + 0.5 * reach, 2 * reach, 2 * reach + 5, 900]) {
        const steps = welcomeSwipeFit(distance, room).strokes.map((stroke) => stroke.step);
        const label = `${distance} in ${room.extent}`;
        expect(steps.reduce((sum, step) => sum + step, 0), label).toBeCloseTo(distance);
        expect(steps.length, label).toBe(Math.ceil(distance / reach - 1e-9));
        for (const step of steps) expect(step, label).toBeLessThanOrEqual(reach + 1e-6);
        const last = steps.at(-1) ?? 0;
        if (steps.length > 1) {
          expect(new Set(steps.slice(0, -1)).size, label).toBe(1);
          expect(steps[0], label).toBeGreaterThanOrEqual(last - 1e-6);
          expect(last, label).toBeGreaterThanOrEqual(reach / 3 - 1e-6);
        }
      }
    }
  });

  it("makes the longest stroke the room allows before a shorter one finishes the scroll", () => {
    const room = { extent: 520, anchor: 0.85, forward: true };
    const reach = welcomeSwipeRoom(room);
    expect(welcomeSwipeFit(1.5 * reach, room).strokes.map((stroke) => stroke.step)).toEqual([reach, 0.5 * reach]);
    const steps = welcomeSwipeFit(reach + 10, room).strokes.map((stroke) => stroke.step);
    expect(steps[1]).toBeCloseTo(reach / 3);
    expect(steps[0]).toBeCloseTo(reach + 10 - reach / 3);
  });

  it("keeps the pressed point and every point of each stroke inside the margins", () => {
    for (const room of rooms) {
      const start = room.anchor * room.extent;
      for (const { step } of welcomeSwipeFit(1000, room).strokes) {
        const end = room.forward ? start - step : start + step;
        for (const point of [start, end]) {
          expect(point).toBeGreaterThanOrEqual(WELCOME_TOUCH_SWIPE_MARGIN_PX - 1e-6);
          expect(point).toBeLessThanOrEqual(room.extent - WELCOME_TOUCH_SWIPE_MARGIN_PX + 1e-6);
        }
      }
    }
  });

  it("keeps the calm pace: a short stroke takes the usual time, a long one takes longer, never faster", () => {
    const room = { extent: 2000, anchor: 0.9, forward: true };
    const moveMs = (distance: number) => welcomeSwipeFit(distance, room).strokes[0]?.moveMs;
    expect(moveMs(80)).toBe(WELCOME_TOUCH_DRAG_MS);
    expect(moveMs(WELCOME_TOUCH_DRAG_PX)).toBe(WELCOME_TOUCH_DRAG_MS);
    expect(moveMs(2 * WELCOME_TOUCH_DRAG_PX)).toBe(2 * WELCOME_TOUCH_DRAG_MS);
    for (const distance of [10, 200, 320, 500, 1200, 4000]) {
      for (const stroke of welcomeSwipeFit(distance, room).strokes) {
        expect(stroke.step / stroke.moveMs).toBeLessThanOrEqual(WELCOME_TOUCH_DRAG_PX / WELCOME_TOUCH_DRAG_MS + 1e-3);
      }
    }
  });

  it("needs no drag for no distance", () => {
    expect(welcomeSwipeFit(0, rooms[0]).strokes).toEqual([]);
    expect(welcomeSwipeFit(-5, rooms[0]).strokes).toEqual([]);
  });
});

describe("welcome timeline", () => {
  it("plays every scroll as its beats lay it out unless told otherwise", () => {
    const timeline = welcomeTimeline(END, SCROLLS);
    expect(timeline.end).toBe(END);
    for (const moment of [0, 1500, FIRST.start + 300, 4000, SECOND.end + 10, END]) {
      expect(welcomeTimelineBase(timeline, moment)).toBeCloseTo(moment);
      expect(welcomeTimelineReal(timeline, moment)).toBeCloseTo(moment);
    }
  });

  it("lengthens a scroll that needs more drags and shifts every beat after it by the difference", () => {
    const fit = { strokes: Array.from({ length: 3 }, () => ({ step: 100, moveMs: WELCOME_TOUCH_DRAG_MS })) };
    const timeline = welcomeTimeline(END, SCROLLS, { first: { kind: "swipe", fit } });
    const extra = welcomeSwipeLength(3) - welcomeSwipeLength(1);
    expect(timeline.end).toBe(END + extra);
    const first = welcomeTimelineSlot(timeline, "first");
    expect(first?.drags).toHaveLength(3);
    expect(first?.real).toEqual({ start: FIRST.start, end: FIRST.start + welcomeSwipeLength(3) });
    expect(welcomeTimelineSlot(timeline, "second")?.real).toEqual({ start: SECOND.start + extra, end: SECOND.end + extra });
    expect(welcomeTimelineBase(timeline, 1500)).toBe(1500);
    expect(welcomeTimelineBase(timeline, 4000 + extra)).toBe(4000);
    expect(welcomeTimelineReal(timeline, 4000)).toBe(4000 + extra);
  });

  it("maps moments both ways, evenly within a scroll", () => {
    const timeline = welcomeTimeline(END, SCROLLS, {
      first: welcomeSwipePlay(700, { extent: 400, anchor: 0.85, forward: true }),
      second: { kind: "skip" },
    });
    for (let base = 0; base <= END; base += 37) {
      const real = welcomeTimelineReal(timeline, base);
      if (base >= SECOND.start && base < SECOND.end) continue;
      expect(welcomeTimelineBase(timeline, real), `at ${base}`).toBeCloseTo(base);
    }
    for (let real = 1; real <= timeline.end; real += 37) {
      expect(welcomeTimelineBase(timeline, real)).toBeGreaterThanOrEqual(welcomeTimelineBase(timeline, real - 1));
    }
  });

  it("skips a scroll whose target already shows, removing its time", () => {
    const timeline = welcomeTimeline(END, SCROLLS, { second: { kind: "skip" } });
    const length = SECOND.end - SECOND.start;
    expect(timeline.end).toBe(END - length);
    const second = welcomeTimelineSlot(timeline, "second");
    expect(second?.drags).toEqual([]);
    expect(second?.real).toEqual({ start: SECOND.start, end: SECOND.start });
    expect(welcomeTimelineSwiped(timeline, "second", SECOND.start - 1)).toBe(0);
    expect(welcomeTimelineSwiped(timeline, "second", SECOND.start)).toBe(1);
    expect(welcomeTimelineBase(timeline, SECOND.start + 100)).toBe(SECOND.end + 100);
  });

  it("plays a swipe that needs no drag as no scroll", () => {
    const timeline = welcomeTimeline(END, SCROLLS, { first: welcomeSwipePlay(0, { extent: 400, anchor: 0.85, forward: true }) });
    expect(welcomeTimelineSlot(timeline, "first")?.drags).toEqual([]);
    expect(timeline.end).toBe(END - (FIRST.end - FIRST.start));
  });

  it("keeps the finger inside what it scrolls while the content moves exactly as far as the finger", () => {
    const cases: { distance: number; room: WelcomeSwipeRoom }[] = [
      { distance: 900, room: { extent: 420, anchor: 0.85, forward: true } },
      { distance: 900, room: { extent: 420, anchor: 0.15, forward: false } },
      { distance: 260, room: { extent: 320, anchor: 0.75, forward: true } },
      { distance: 120, room: { extent: 320, anchor: 0.75, forward: false } },
    ];
    for (const { distance, room } of cases) {
      const timeline = welcomeTimeline(END, SCROLLS, { first: welcomeSwipePlay(distance, room) });
      const slot = welcomeTimelineSlot(timeline, "first");
      expect(slot?.drags.length).toBe(welcomeSwipeFit(distance, room).strokes.length);
      let moved = 0;
      let previous = 0;
      for (let real = slot?.real.start ?? 0; real <= (slot?.real.end ?? 0); real += 5) {
        const offset = distance * welcomeTimelineSwiped(timeline, "first", real);
        const finger = fingerAt(timeline, "first", real, room, distance);
        if (finger !== null) {
          expect(finger, `${distance} at ${real}`).toBeGreaterThanOrEqual(WELCOME_TOUCH_SWIPE_MARGIN_PX - 1e-6);
          expect(finger, `${distance} at ${real}`).toBeLessThanOrEqual(room.extent - WELCOME_TOUCH_SWIPE_MARGIN_PX + 1e-6);
          moved += Math.abs(finger - (fingerAt(timeline, "first", Math.max(slot?.real.start ?? 0, real - 5), room, distance) ?? finger));
        } else {
          expect(offset, `${distance} at ${real}`).toBeCloseTo(previous);
        }
        previous = offset;
      }
      expect(distance * welcomeTimelineSwiped(timeline, "first", slot?.real.end ?? 0)).toBeCloseTo(distance);
      expect(moved).toBeCloseTo(distance, 0);
    }
  });
});

describe("welcome timeline script", () => {
  const drags = welcomeSwipeDrags(FIRST.start, 1);
  const base: WelcomeCursorScript = [
    cursorRest("start", 0),
    cursorClick("open", 1200),
    ...cursorSwipes("list", "list-content", drags, { anchor: [0.5, 0.85], after: 1200 }),
    cursorClick("save", 5000, { after: FIRST.end }),
    cursorClick("close", 8000),
  ];

  it("swipes with the drags the timeline plays, on the same place, and shifts what follows", () => {
    const timeline = welcomeTimeline(END, SCROLLS, { first: welcomeSwipePlay(500, { extent: 300, anchor: 0.85, forward: true }) });
    const slot = welcomeTimelineSlot(timeline, "first");
    const script = welcomeTimelineScript(timeline, base);
    const swipes = script.filter((stop) => stop.holds);
    expect(swipes).toHaveLength(slot?.drags.length ?? 0);
    expect(swipes.length).toBeGreaterThan(1);
    swipes.forEach((stop, index) => {
      expect(stop).toMatchObject({ target: "list", holds: "list-content", anchor: [0.5, 0.85], press: slot?.drags[index].press });
    });
    expect(swipes[0].depart).toBe(base[2].depart);
    const shift = (slot?.real.end ?? 0) - FIRST.end;
    expect(script.find((stop) => stop.target === "save")?.press).toEqual({ start: (base[3].press?.start ?? 0) + shift, end: (base[3].press?.end ?? 0) + shift });
    expect(welcomeCursorScriptOrdered(script)).toBe(true);
    for (const drag of slot?.drags ?? []) {
      expect(welcomeCursorFrame(script, (drag.move.start + drag.move.end) / 2)).toMatchObject({ held: "list-content", pressed: 1 });
    }
  });

  it("drops the swipe of a scroll it skips", () => {
    const timeline = welcomeTimeline(END, SCROLLS, { first: { kind: "skip" } });
    const script = welcomeTimelineScript(timeline, base);
    expect(script.some((stop) => stop.holds)).toBe(false);
    expect(welcomeCursorScriptOrdered(script)).toBe(true);
    expect(script.at(-1)?.press?.start).toBe((base.at(-1)?.press?.start ?? 0) - (FIRST.end - FIRST.start));
  });

  it("leaves a script as it is with the beats' timeline", () => {
    expect(welcomeTimelineScript(welcomeTimeline(END, SCROLLS), base)).toEqual(base);
  });
});
