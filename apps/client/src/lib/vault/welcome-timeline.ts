/**
 * A welcome scene's timeline as one layout plays it. A scene's beats lay out each of its scrolls as one drag of a
 * phone's finger. A layout may need more drags or longer ones, so the finger stays over what it scrolls while the
 * content moves exactly as far as the finger does, or no scroll at all, once what the scroll would bring into view
 * already shows. The timeline plays each scroll for as long as the layout needs and shifts every beat after it by the
 * difference, so the rest of the scene keeps its own pace. A scene's beats are its base time, and the time it plays at
 * is its real time.
 */

import {
  cursorSwipes,
  welcomeSwipeDrags,
  welcomeSwipeFit,
  welcomeSwipeFitDrags,
  welcomeSwipeProgress,
  type WelcomeCursorScript,
  type WelcomeCursorSpan,
  type WelcomeCursorStop,
  type WelcomeSwipeDrag,
  type WelcomeSwipeFit,
  type WelcomeSwipeRoom,
} from "./welcome-cursor";

/** A scroll in a scene's beats: its key, and its span from the press of its one drag to the drag's lift. */
export interface WelcomeTimelineScroll<Key extends string = string> {
  key: Key;
  span: WelcomeCursorSpan;
}

/**
 * How a layout plays one scroll: as the beats lay it out, with the drags a phone's finger needs for it, or not at all.
 * A swipe that needs no drag plays as no scroll. A stretch plays the beats of the scroll evenly over `length` instead,
 * with no drags, for a desktop wheel that turns slower than the finger drags.
 */
export type WelcomeScrollPlay =
  | { kind: "beats" }
  | { kind: "swipe"; fit: WelcomeSwipeFit }
  | { kind: "stretch"; length: number }
  | { kind: "skip" };

/** One scroll as a timeline plays it: its span in base time and in real time, and the finger's drags in real time. */
export interface WelcomeTimelineSlot<Key extends string = string> {
  key: Key;
  base: WelcomeCursorSpan;
  real: WelcomeCursorSpan;
  /** A phone's finger's drags of the scroll, in real time; none for a scroll the timeline skips or stretches. */
  drags: readonly WelcomeSwipeDrag[];
}

/** A scene's timeline: how long it plays, and its scrolls in order. */
export interface WelcomeTimeline<Key extends string = string> {
  end: number;
  slots: readonly WelcomeTimelineSlot<Key>[];
}

/**
 * The timeline of a scene whose beats end at `end` and lay out `scrolls`, in order and apart, each played as `plays`
 * says, or as the beats lay it out when it says nothing of it.
 */
export function welcomeTimeline<Key extends string>(
  end: number,
  scrolls: readonly WelcomeTimelineScroll<Key>[],
  plays: Partial<Record<Key, WelcomeScrollPlay>> = {},
): WelcomeTimeline<Key> {
  let shift = 0;
  const slots = scrolls.map(({ key, span }): WelcomeTimelineSlot<Key> => {
    const play = plays[key] ?? { kind: "beats" };
    const start = span.start + shift;
    const baseLength = span.end - span.start;
    let drags: WelcomeSwipeDrag[];
    if (play.kind === "skip" || play.kind === "stretch") drags = [];
    else if (play.kind === "swipe") drags = welcomeSwipeFitDrags(start, play.fit);
    else drags = welcomeSwipeDrags(start, 1);
    let length: number;
    if (play.kind === "beats") length = baseLength;
    else if (play.kind === "stretch") length = play.length;
    else length = (drags.at(-1)?.press.end ?? start) - start;
    shift += length - baseLength;
    return { key, base: { ...span }, real: { start, end: start + length }, drags };
  });
  return { end: end + shift, slots };
}

/** The moment of a scene's beats that `timeline` plays at `real`; within a scroll, its span in the beats passes evenly. */
export function welcomeTimelineBase(timeline: WelcomeTimeline, real: number): number {
  let shift = 0;
  for (const slot of timeline.slots) {
    if (real < slot.real.start) break;
    if (real < slot.real.end) {
      return slot.base.start + ((real - slot.real.start) * (slot.base.end - slot.base.start)) / (slot.real.end - slot.real.start);
    }
    shift = slot.real.end - slot.base.end;
  }
  return real - shift;
}

/**
 * When `timeline` plays the moment `base` of the scene's beats; within a scroll, evenly across the span it plays for,
 * and at its start for a scroll it skips.
 */
export function welcomeTimelineReal(timeline: WelcomeTimeline, base: number): number {
  let shift = 0;
  for (const slot of timeline.slots) {
    if (base < slot.base.start) break;
    if (base < slot.base.end) {
      return slot.real.start + ((base - slot.base.start) * (slot.real.end - slot.real.start)) / (slot.base.end - slot.base.start);
    }
    shift = slot.real.end - slot.base.end;
  }
  return base + shift;
}

/**
 * A pointer's script in real time, from `script` in the scene's beats. A phone finger's drag of one of the timeline's
 * scrolls becomes the drags the timeline plays it with, on the same place, and goes for a scroll it skips.
 */
export function welcomeTimelineScript(timeline: WelcomeTimeline, script: WelcomeCursorScript): WelcomeCursorScript {
  const real = (moment: number) => welcomeTimelineReal(timeline, moment);
  const span = (base: WelcomeCursorSpan): WelcomeCursorSpan => ({ start: real(base.start), end: real(base.end) });
  return script.flatMap((stop): WelcomeCursorStop[] => {
    const moved: WelcomeCursorStop = {
      ...stop,
      depart: real(stop.depart),
      arrive: real(stop.arrive),
      ...(stop.press ? { press: span(stop.press) } : {}),
      ...(stop.busy ? { busy: stop.busy.map(span) } : {}),
    };
    const { holds, press } = stop;
    const slot = holds !== undefined && press ? timeline.slots.find((entry) => entry.base.start === press.start) : undefined;
    if (!slot || holds === undefined) return [moved];
    const swipes = cursorSwipes(stop.target, holds, slot.drags, { anchor: stop.anchor, hides: stop.hides });
    return swipes.map((swipe, index) => (index === 0 ? { ...swipe, depart: moved.depart, arrive: moved.arrive } : swipe));
  });
}

/** The scroll of `timeline` named `key`, or undefined when it has none of that name. */
export function welcomeTimelineSlot<Key extends string>(timeline: WelcomeTimeline<Key>, key: Key): WelcomeTimelineSlot<Key> | undefined {
  return timeline.slots.find((slot) => slot.key === key);
}

/**
 * How far a phone's finger has swiped the scroll named `key` at `real`, from 0 to 1: the content moves only while one
 * of its drags moves it. A scroll the timeline skips has nowhere to go, so it counts as done from its place on.
 */
export function welcomeTimelineSwiped<Key extends string>(timeline: WelcomeTimeline<Key>, key: Key, real: number): number {
  const slot = welcomeTimelineSlot(timeline, key);
  if (!slot) return 0;
  if (slot.drags.length === 0) return real >= slot.real.start ? 1 : 0;
  return welcomeSwipeProgress(real, slot.drags);
}

/** How a layout plays a scroll a phone's finger swipes `distance` in `room`: with the drags that fit, or none when it needs none. */
export function welcomeSwipePlay(distance: number, room: WelcomeSwipeRoom): WelcomeScrollPlay {
  return { kind: "swipe", fit: welcomeSwipeFit(distance, room) };
}
