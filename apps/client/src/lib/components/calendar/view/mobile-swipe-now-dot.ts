/**
 * Keeps the current-time dot of the mobile Calendar above the time gutter while the day columns
 * slide beneath it. The dot rides the left end of the visible part of today's line and shrinks
 * toward the line's thickness as today's column slides under the gutter, so it never pops in or
 * out at the gutter edge.
 */
import type { Attachment } from "svelte/attachments";
import type { CalendarSwipeSettleMotion } from "./mobile-swipe-pager.svelte";

export interface SwipeNowDotInput {
  /** Left and right edges of today's column where it is painted now. */
  columnLeft: number;
  columnRight: number;
  /** Vertical position of the current-time line. */
  lineY: number;
  /** Left and right edges of the day area the columns are seen through, beside the gutter. */
  areaLeft: number;
  areaRight: number;
  /** Vertical range in which the line can be seen. */
  viewTop: number;
  viewBottom: number;
  /** Diameter of the resting dot and thickness of the line. */
  dotSize: number;
  lineThickness: number;
}

export interface SwipeNowDotPlacement {
  /** Center of the dot. */
  x: number;
  y: number;
  /** Size relative to the resting dot. */
  scale: number;
}

/**
 * Places the dot for today's column, or returns null when no part of its line can be seen. Only
 * the part hidden under the gutter shrinks the dot; a column leaving past the far edge keeps its
 * dot whole, since the dot sits on the column's near edge.
 */
export function swipeNowDotPlacement(input: SwipeNowDotInput): SwipeNowDotPlacement | null {
  const width = input.columnRight - input.columnLeft;
  if (width <= 0 || input.dotSize <= 0) return null;
  if (input.lineY < input.viewTop || input.lineY > input.viewBottom) return null;
  const x = Math.max(input.columnLeft, input.areaLeft);
  if (x >= input.areaRight || input.columnRight <= input.areaLeft) return null;
  const shown = Math.min(1, (input.columnRight - x) / width);
  const minScale = Math.min(1, input.lineThickness / input.dotSize);
  return { x, y: input.lineY, scale: minScale + (1 - minScale) * shown };
}

/** Control points of a CSS `cubic-bezier()` timing function. */
export type CubicBezierPoints = readonly [number, number, number, number];

/** Progress of a CSS `cubic-bezier()` timing function at a fraction of its duration. */
export function cubicBezierProgress([x1, y1, x2, y2]: CubicBezierPoints, time: number): number {
  if (time <= 0) return 0;
  if (time >= 1) return 1;
  const curve = (a: number, b: number, s: number): number =>
    3 * a * s * (1 - s) ** 2 + 3 * b * s * s * (1 - s) + s ** 3;
  // The x curve rises monotonically for control points within [0, 1], so bisection finds its parameter.
  let low = 0;
  let high = 1;
  for (let step = 0; step < 32; step += 1) {
    const middle = (low + high) / 2;
    if (curve(x1, x2, middle) < time) low = middle;
    else high = middle;
  }
  return curve(y1, y2, (low + high) / 2);
}

/** One sampled moment of a settle: its fraction of the remaining glide, and the dot's placement then. */
export interface SwipeNowDotSettleFrame {
  offset: number;
  placement: SwipeNowDotPlacement | null;
}

/**
 * Samples where the dot goes during the rest of a settle, for an animation that runs off the main
 * thread like the slides' own transition. `now` is the dot's input measured `elapsed` milliseconds
 * into the glide; the column then moves by the glide's remaining offset along the settle curve.
 */
export function swipeNowDotSettleFrames(
  now: SwipeNowDotInput,
  motion: Pick<CalendarSwipeSettleMotion, "fromOffset" | "toOffset" | "duration">,
  easing: CubicBezierPoints,
  elapsed: number,
  steps: number,
): SwipeNowDotSettleFrame[] {
  const offsetAt = (time: number): number => {
    const fraction = motion.duration > 0 ? time / motion.duration : 1;
    return motion.fromOffset + (motion.toOffset - motion.fromOffset) * cubicBezierProgress(easing, fraction);
  };
  const start = Math.min(Math.max(0, elapsed), motion.duration);
  const startOffset = offsetAt(start);
  const count = Math.max(1, Math.round(steps));
  return Array.from({ length: count + 1 }, (_, index) => {
    const shift = offsetAt(start + ((motion.duration - start) * index) / count) - startOffset;
    return {
      offset: index / count,
      placement: swipeNowDotPlacement({ ...now, columnLeft: now.columnLeft + shift, columnRight: now.columnRight + shift }),
    };
  });
}

export interface SwipeNowDotOptions {
  /** Whether the day columns are sliding; the dot follows them only then. */
  active: () => boolean;
  /** The running settle, or null while the finger drives the columns. */
  settle: () => CalendarSwipeSettleMotion | null;
  /** Curve the settle glides along. */
  settleEasing: CubicBezierPoints;
  /** Element that holds every sliding view, live and neighbor. */
  track: () => HTMLElement | null;
  /** Day area at rest, measured when the swipe starts. */
  dayArea: () => DOMRect | null;
}

/** Selectors of the current-time marks a day column paints. */
const NOW_LINE = "[data-now-line]";
const NOW_DOT = "[data-now-dot]";
const NOW_BAR = "[data-now-bar]";
const SCROLL_VIEW = "[data-calendar-scroll]";

/** Samples per settle animation; enough that the shrink near the gutter stays smooth. */
const SETTLE_FRAME_STEPS = 24;

/** Measures today's line where it is painted now, or returns null when no part of it can be seen. */
function measureInputs(track: HTMLElement, area: DOMRect): SwipeNowDotInput[] {
  const inputs: SwipeNowDotInput[] = [];
  for (const line of track.querySelectorAll<HTMLElement>(NOW_LINE)) {
    const dot = line.querySelector<HTMLElement>(NOW_DOT);
    const bar = line.querySelector<HTMLElement>(NOW_BAR);
    const view = line.closest<HTMLElement>(SCROLL_VIEW);
    if (!dot || !bar || !view) continue;
    const column = line.getBoundingClientRect();
    const viewBox = view.getBoundingClientRect();
    inputs.push({
      columnLeft: column.left,
      columnRight: column.right,
      lineY: column.top,
      areaLeft: area.left,
      areaRight: area.right,
      viewTop: viewBox.top,
      viewBottom: viewBox.bottom,
      dotSize: dot.offsetWidth,
      lineThickness: bar.getBoundingClientRect().height,
    });
  }
  return inputs;
}

/** Transform that puts the dot at a placement; the dot must be displayed, so its size and offset parent can be measured. */
function dotTransform(dot: HTMLElement, track: HTMLElement, placement: SwipeNowDotPlacement): string {
  const origin = dot.offsetParent?.getBoundingClientRect() ?? track.getBoundingClientRect();
  const radius = dot.offsetWidth / 2;
  return `translate3d(${placement.x - origin.left - radius}px, ${placement.y - origin.top - radius}px, 0) scale(${placement.scale})`;
}

/**
 * Attachment for the floating dot. While the finger drives the columns it follows today's line
 * every frame. A settle runs on the compositor, so the dot's glide is handed to it as well, sampled
 * from the same curve, and a busy main thread cannot leave the dot behind the columns. The dots
 * painted by the columns are hidden meanwhile, and the floating dot ends the swipe at the same place
 * and size as the one that returns, so the swap is not seen.
 */
export function swipeNowDot(options: SwipeNowDotOptions): Attachment<HTMLElement> {
  return (dot) => {
    dot.style.display = "none";
    const track = options.track();
    const area = options.dayArea();
    if (!options.active() || !track || !area) return;
    const motion = options.settle();
    if (motion) return glide(dot, track, area, motion, options.settleEasing);
    let frame = 0;
    const place = (): void => {
      const placement = measureInputs(track, area)
        .map(swipeNowDotPlacement)
        .find((candidate) => candidate !== null);
      if (placement) {
        dot.style.display = "";
        dot.style.transform = dotTransform(dot, track, placement);
      } else {
        dot.style.display = "none";
      }
      frame = requestAnimationFrame(place);
    };
    place();
    return () => {
      cancelAnimationFrame(frame);
      dot.style.display = "none";
    };
  };
}

/** Animates the dot through the rest of a settle, off the main thread like the slides' transition. */
function glide(
  dot: HTMLElement,
  track: HTMLElement,
  area: DOMRect,
  motion: CalendarSwipeSettleMotion,
  easing: CubicBezierPoints,
): () => void {
  const elapsed = performance.now() - motion.startedAt;
  const remaining = motion.duration - elapsed;
  // Today's line that shows at some point of the glide, which may still be out of sight now.
  const frames = measureInputs(track, area)
    .map((input) => swipeNowDotSettleFrames(input, motion, easing, elapsed, SETTLE_FRAME_STEPS))
    .find((candidate) => candidate.some((frame) => frame.placement !== null));
  if (!frames || remaining <= 0 || typeof dot.animate !== "function") {
    const placement = frames?.at(-1)?.placement;
    if (placement) {
      dot.style.display = "";
      dot.style.transform = dotTransform(dot, track, placement);
    }
    return () => {
      dot.style.display = "none";
    };
  }
  // The dot shows before its transforms are built, since a hidden dot has no size or offset parent.
  dot.style.display = "";
  let lastTransform = "";
  const keyframes = frames.map((frame) => {
    if (frame.placement) lastTransform = dotTransform(dot, track, frame.placement);
    return { offset: frame.offset, transform: lastTransform, opacity: frame.placement ? 1 : 0 };
  });
  // A frame before the first visible one keeps the first visible transform, so the dot does not slide in from nowhere.
  const firstVisible = keyframes.find((keyframe) => keyframe.transform !== "")?.transform ?? "";
  for (const keyframe of keyframes) if (keyframe.transform === "") keyframe.transform = firstVisible;
  const animation = dot.animate(keyframes, { duration: remaining, easing: "linear", fill: "forwards" });
  return () => {
    animation.cancel();
    dot.style.display = "none";
  };
}
