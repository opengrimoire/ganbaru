import type { QuickNoteBackground } from "./types";

/** One flat shape of a background scene. Shapes are opaque, so a later shape hides the ones under it. */
export interface QuickNoteBackgroundShape {
  /** SVG path data in scene units. */
  d: string;
  /** Share of the scene's ink mixed into the note color to paint this shape, from 0 (the note color) upward. */
  tone: number;
  /** Line width in scene units; the path is filled when absent. */
  stroke?: number;
}

/** A background scene: its shapes from back to front and the square of it a picker tile shows. */
export interface QuickNoteBackgroundScene {
  shapes: readonly QuickNoteBackgroundShape[];
  /** Left, top, and side of the square a picker tile shows, in scene units. */
  focus: { x: number; y: number; size: number };
}

/**
 * Size of the box every scene is composed in. The box sits at the bottom right corner of a note,
 * and each scene keeps its mass in the lower half and toward the right, so the place where a
 * note's text starts stays flat color.
 */
export const QUICK_NOTE_BACKGROUND_VIEW = { width: 400, height: 300 } as const;

/**
 * Deepest tone a shape may have. The ink is chosen so that note text stays readable over this
 * much of it, which makes every shape safe to sit under text.
 */
export const QUICK_NOTE_BACKGROUND_MAX_DEPTH = 0.65;

/**
 * Left edge that ground and patterns reach, far past the box, so a note wider than the scene stays filled. A short
 * note shrinks the scene to a fraction of its width, so this reaches across a wide, single-line box such as the
 * composer above the notes.
 */
const FAR_LEFT = -6400;
const RIGHT = QUICK_NOTE_BACKGROUND_VIEW.width;
const BOTTOM = QUICK_NOTE_BACKGROUND_VIEW.height;

type Point = readonly [x: number, y: number];

function fixed(value: number): number {
  return Math.round(value * 10) / 10;
}

function radians(degrees: number): number {
  return degrees * Math.PI / 180;
}

/** An ellipse outline, drawn clockwise so it joins other clockwise outlines of the same shape. */
function ellipse(cx: number, cy: number, rx: number, ry: number, rotation = 0): string {
  const dx = rx * Math.cos(radians(rotation));
  const dy = rx * Math.sin(radians(rotation));
  const arc = `A${fixed(rx)} ${fixed(ry)} ${fixed(rotation)} 1 1`;
  return `M${fixed(cx - dx)} ${fixed(cy - dy)}${arc} ${fixed(cx + dx)} ${fixed(cy + dy)}${arc} ${fixed(cx - dx)} ${fixed(cy - dy)}Z`;
}

function circle(cx: number, cy: number, radius: number): string {
  return ellipse(cx, cy, radius, radius);
}

/** A rectangle outline, drawn clockwise. */
function rect(x: number, y: number, width: number, height: number): string {
  return `M${fixed(x)} ${fixed(y)}h${fixed(width)}v${fixed(height)}h${fixed(-width)}Z`;
}

/** A rectangle outline with rounded corners, drawn clockwise. */
function roundRect(x: number, y: number, width: number, height: number, radius: number): string {
  const r = fixed(Math.min(radius, width / 2, height / 2));
  const corner = (dx: number, dy: number): string => `a${r} ${r} 0 0 1 ${fixed(dx * r)} ${fixed(dy * r)}`;
  return `M${fixed(x + r)} ${fixed(y)}h${fixed(width - 2 * r)}${corner(1, 1)}v${fixed(height - 2 * r)}${corner(-1, 1)}h${fixed(-(width - 2 * r))}${corner(-1, -1)}v${fixed(-(height - 2 * r))}${corner(1, -1)}Z`;
}

/** A closed outline through the given corners. */
function polygon(points: readonly Point[]): string {
  return `M${points.map(([x, y]) => `${fixed(x)} ${fixed(y)}`).join("L")}Z`;
}

/** An open line through the given points, for stroked shapes. */
function polyline(points: readonly Point[]): string {
  return `M${points.map(([x, y]) => `${fixed(x)} ${fixed(y)}`).join("L")}`;
}

/** A pointed leaf from its base toward an angle in degrees, as wide as `width` at the middle. */
function leaf(x: number, y: number, angle: number, length: number, width: number): string {
  const cos = Math.cos(radians(angle));
  const sin = Math.sin(radians(angle));
  const tipX = x + length * cos;
  const tipY = y + length * sin;
  const midX = x + length * 0.45 * cos;
  const midY = y + length * 0.45 * sin;
  return `M${fixed(x)} ${fixed(y)}Q${fixed(midX - width * sin)} ${fixed(midY + width * cos)} ${fixed(tipX)} ${fixed(tipY)}Q${fixed(midX + width * sin)} ${fixed(midY - width * cos)} ${fixed(x)} ${fixed(y)}Z`;
}

/** A four-pointed star. */
function sparkle(cx: number, cy: number, radius: number): string {
  const r = fixed(radius);
  const k = fixed(radius * 0.16);
  return `M${fixed(cx)} ${fixed(cy - radius)}q${k} ${fixed(radius - radius * 0.16)} ${r} ${r}q${fixed(-(radius - radius * 0.16))} ${k} ${-r} ${r}q${-k} ${fixed(-(radius - radius * 0.16))} ${-r} ${-r}q${fixed(radius - radius * 0.16)} ${-k} ${r} ${-r}Z`;
}

/** A smooth line through the midpoints of consecutive guide points, from the first to the last. */
function smoothLine(points: readonly Point[]): string {
  let d = `M${fixed(points[0][0])} ${fixed(points[0][1])}`;
  for (let index = 1; index < points.length - 1; index++) {
    const [x, y] = points[index];
    const [nextX, nextY] = points[index + 1];
    const last = index === points.length - 2;
    d += `Q${fixed(x)} ${fixed(y)} ${fixed(last ? nextX : (x + nextX) / 2)} ${fixed(last ? nextY : (y + nextY) / 2)}`;
  }
  return d;
}

/**
 * The stretch of the line `smoothLine` draws through `points` that passes its points `from` to `to`,
 * cut where that line crosses the middle of the stretches on either side, so neighbouring spans meet exactly.
 */
function smoothLineSpan(points: readonly Point[], from: number, to: number): string {
  const middle = (index: number): Point => [(points[index][0] + points[index + 1][0]) / 2, (points[index][1] + points[index + 1][1]) / 2];
  return smoothLine([from === 0 ? points[0] : middle(from - 1), ...points.slice(from === 0 ? 1 : from, to + 1), middle(to)]);
}

/**
 * Guide points for ground that rolls on to the far left: `heights` repeat every `step` units left
 * of the given points, which shape the part inside the box.
 */
function rollingGuide(heights: readonly number[], step: number, inside: readonly Point[]): Point[] {
  const points: Point[] = [];
  const firstX = inside[0][0];
  const count = Math.ceil((firstX - FAR_LEFT) / step);
  for (let index = count; index >= 1; index--) {
    points.push([firstX - index * step, heights[index % heights.length]]);
  }
  return [...points, ...inside];
}

/** Ground filled from a smooth rolling top edge down to the bottom of the scene. */
function ground(heights: readonly number[], step: number, inside: readonly Point[]): string {
  return `${smoothLine(rollingGuide(heights, step, inside))}V${BOTTOM}H${fixed(FAR_LEFT - step)}Z`;
}

/** A level surface, such as a table or the sea, from `top` down across the whole width. */
function surface(top: number): string {
  return rect(FAR_LEFT, top, RIGHT - FAR_LEFT + 20, BOTTOM - top + 20);
}

/** Guide points of an even wave across the whole width, crests `step` apart around `base`. */
function waveGuide(base: number, amplitude: number, step: number, shift: number): Point[] {
  const points: Point[] = [];
  const count = Math.ceil((RIGHT - FAR_LEFT) / step) + 2;
  for (let index = count; index >= -2; index--) {
    points.push([RIGHT + shift - index * step, base + (index % 2 === 0 ? -amplitude : amplitude)]);
  }
  return points;
}

/** Ground with a straight-edged ridge line: peaks repeat to the far left of the given ones. */
function ridge(heights: readonly number[], step: number, inside: readonly Point[]): string {
  const points = rollingGuide(heights, step, inside);
  return `M${points.map(([x, y]) => `${fixed(x)} ${fixed(y)}`).join("L")}V${BOTTOM}H${fixed(points[0][0])}Z`;
}

/** An oval note head with its stem rising from the right side. */
function note(x: number, y: number, stem: number): string {
  return `${ellipse(x, y, 10, 7.2, -22)}${rect(x + 7.4, y - stem, 2.8, stem - 2)}`;
}

/** A balloon with its knot. */
function balloon(cx: number, cy: number, rx: number, ry: number): string {
  return `${ellipse(cx, cy, rx, ry)}M${fixed(cx - 4)} ${fixed(cy + ry + 5)}l4 -7l4 7Z`;
}

/** A cumulus cloud on a flat underside: `x` is its left end and `base` its underside. */
function cloud(x: number, base: number, width: number, mirrored: boolean): string {
  const unit = width / 100;
  const at = (offset: number): number => x + (mirrored ? 100 - offset : offset) * unit;
  return `${roundRect(x, base - 22 * unit, width, 22 * unit, 11 * unit)}${circle(at(28), base - 24 * unit, 17 * unit)}${circle(at(53), base - 34 * unit, 24 * unit)}${circle(at(77), base - 21 * unit, 15 * unit)}`;
}

/** Clouds of one depth: the given ones in the box, then the same row again every `period` units to the far left. */
function cloudLayer(inside: readonly (readonly [x: number, base: number, width: number])[], period: number): string {
  let d = "";
  for (let repeat = 0; RIGHT - repeat * period > FAR_LEFT; repeat++) {
    inside.forEach(([x, base, width], index) => {
      const drift = repeat === 0 ? 0 : (index + repeat) % 2 === 0 ? 12 : -10;
      d += cloud(x - repeat * period, base + drift, width * (repeat === 0 ? 1 : 0.88), (index + repeat) % 2 === 1);
    });
  }
  return d;
}

/** Leaves along a curved stem, alternating sides and shrinking toward the tip. */
function sprig(from: Point, bend: Point, to: Point, count: number, size: number): { stem: string; leaves: string } {
  let leaves = "";
  for (let index = 0; index <= count; index++) {
    const t = 0.16 + (index / count) * 0.84;
    const x = (1 - t) ** 2 * from[0] + 2 * (1 - t) * t * bend[0] + t ** 2 * to[0];
    const y = (1 - t) ** 2 * from[1] + 2 * (1 - t) * t * bend[1] + t ** 2 * to[1];
    const heading = Math.atan2(
      2 * (1 - t) * (bend[1] - from[1]) + 2 * t * (to[1] - bend[1]),
      2 * (1 - t) * (bend[0] - from[0]) + 2 * t * (to[0] - bend[0]),
    ) * 180 / Math.PI;
    const scale = size * (1 - t * 0.4);
    const turn = index === count ? 0 : index % 2 === 0 ? -48 : 48;
    leaves += leaf(x, y, heading + turn, scale, scale * 0.3);
  }
  return {
    stem: `M${fixed(from[0])} ${fixed(from[1])}Q${fixed(bend[0])} ${fixed(bend[1])} ${fixed(to[0])} ${fixed(to[1])}`,
    leaves,
  };
}

/** Foliage in three depths: branches reaching in from the bottom right corner over sprigs growing along the bottom edge. */
function foliage(): QuickNoteBackgroundShape[] {
  const layers = [{ stems: "", leaves: "" }, { stems: "", leaves: "" }, { stems: "", leaves: "" }];
  const add = (layer: number, part: { stem: string; leaves: string }): void => {
    layers[layer].stems += part.stem;
    layers[layer].leaves += part.leaves;
  };
  for (let index = 0; 150 - index * 92 > FAR_LEFT; index++) {
    const x = 150 - index * 92;
    const lean = index % 2 === 0 ? 1 : -1;
    const tip = 200 + (index % 3) * 16;
    add(index % 2, sprig([x, 310], [x - lean * 10, (310 + tip) / 2 + 10], [x + lean * 34, tip], 6, 40 + (index % 3) * 4));
  }
  add(0, sprig([412, 312], [392, 222], [338, 150], 6, 54));
  add(1, sprig([412, 312], [316, 262], [188, 222], 8, 58));
  add(2, sprig([412, 312], [356, 206], [232, 128], 9, 68));
  const tones = [0.08, 0.12, 0.17];
  return layers.flatMap((layer, index) => [
    { d: layer.leaves, tone: tones[index] },
    { d: layer.stems, tone: tones[index] + 0.06, stroke: 2.4 },
  ]);
}

type Roof = "flat" | "step" | "mast" | "pitch" | "tank";
type Glazing = "grid" | "bands" | "columns";

/** A building standing on the bottom edge. */
interface Building {
  left: number;
  width: number;
  height: number;
  roof: Roof;
  glazing: Glazing;
}

function buildingBody({ left, width, height, roof }: Building): string {
  const top = BOTTOM - height;
  const middle = left + width / 2;
  let d = rect(left, top, width, height + 4);
  if (roof === "step") {
    d += rect(left + width * 0.2, top - 12, width * 0.6, 14) + rect(middle - 1.2, top - 34, 2.4, 24);
  } else if (roof === "mast") {
    d += rect(left + width * 0.3 - 4, top - 6, 10.4, 8) + rect(left + width * 0.3, top - 26, 2.4, 22);
  } else if (roof === "pitch") {
    d += polygon([[left, top + 1], [middle, top - 14], [left + width, top + 1]]);
  } else if (roof === "tank") {
    const tank = left + width * 0.42;
    d += rect(tank, top - 14, 13, 9) + polygon([[tank - 1.5, top - 13], [tank + 6.5, top - 20], [tank + 14.5, top - 13]])
      + rect(tank + 1.5, top - 6, 1.8, 7) + rect(tank + 9.7, top - 6, 1.8, 7);
  }
  return d;
}

/** Windows of a building, laid out inside its own walls. */
function buildingWindows({ left, width, height, glazing }: Building): string {
  const top = BOTTOM - height + 9;
  const inset = 5;
  const span = width - inset * 2;
  let d = "";
  if (glazing === "bands") {
    for (let y = top; y < BOTTOM - 4; y += 10) d += rect(left + inset, y, span, 3.6);
  } else if (glazing === "columns") {
    const count = Math.max(1, Math.floor((span + 4.5) / 8.5));
    const start = left + (width - (count * 8.5 - 4.5)) / 2;
    for (let column = 0; column < count; column++) d += rect(start + column * 8.5, top, 4, height - 9);
  } else {
    const count = Math.max(1, Math.floor((span + 4) / 9.5));
    const start = left + (width - (count * 9.5 - 4)) / 2;
    for (let y = top; y < BOTTOM - 4; y += 12) {
      for (let column = 0; column < count; column++) d += rect(start + column * 9.5, y, 5.5, 7);
    }
  }
  return d;
}

/**
 * A street of buildings: the given ones in the box, then lower ones in a repeating order to the
 * far left, each as tall as `heights` says and no closer than `gap` to its neighbor.
 */
function street(inside: readonly Building[], widths: readonly number[], heights: readonly number[], gap: number): Building[] {
  const roofs: readonly Roof[] = ["flat", "pitch", "mast", "flat", "tank", "step"];
  const glazings: readonly Glazing[] = ["grid", "bands", "grid", "columns"];
  const buildings = [...inside];
  let right = Math.min(...inside.map((building) => building.left)) - gap;
  for (let index = 0; right > FAR_LEFT; index++) {
    const width = widths[index % widths.length];
    buildings.push({
      left: right - width,
      width,
      height: heights[index % heights.length],
      roof: roofs[index % roofs.length],
      glazing: glazings[index % glazings.length],
    });
    right -= width + gap;
  }
  return buildings;
}

const cityFront = street([
  { left: 356, width: 50, height: 166, roof: "mast", glazing: "bands" },
  { left: 318, width: 35, height: 128, roof: "flat", glazing: "grid" },
  { left: 268, width: 47, height: 194, roof: "step", glazing: "columns" },
  { left: 228, width: 37, height: 110, roof: "tank", glazing: "grid" },
  { left: 180, width: 45, height: 146, roof: "flat", glazing: "bands" },
  { left: 140, width: 37, height: 86, roof: "pitch", glazing: "grid" },
], [44, 35, 50, 37, 41], [72, 104, 60, 92, 78, 116, 66], 3);
const cityBack = street([
  { left: 372, width: 40, height: 206, roof: "flat", glazing: "grid" },
  { left: 326, width: 38, height: 156, roof: "step", glazing: "grid" },
  { left: 246, width: 30, height: 228, roof: "mast", glazing: "grid" },
  { left: 196, width: 42, height: 176, roof: "flat", glazing: "grid" },
  { left: 150, width: 34, height: 128, roof: "step", glazing: "grid" },
], [52, 38, 46, 34], [112, 146, 96, 130, 164, 104], 14);

/** A simple head and shoulders in profile standing on `base`, facing left (`facing` -1) or right (1). */
function profileHead(x: number, base: number, scale: number, facing: number): string {
  const p = (px: number, py: number): string => `${fixed(x - facing * px * scale)} ${fixed(base + py * scale)}`;
  return `M${p(-86, 0)}C${p(-82, -22)} ${p(-52, -30)} ${p(-30, -37)}C${p(-24, -39)} ${p(-22, -43)} ${p(-22, -48)}L${p(-22, -54)}L${p(-38, -54)}C${p(-47, -54)} ${p(-52, -59)} ${p(-52, -68)}L${p(-52, -88)}L${p(-58, -90.5)}C${p(-61.5, -92)} ${p(-62, -96)} ${p(-59.5, -99)}L${p(-52, -113)}C${p(-52, -150)} ${p(-30, -170)} ${p(2, -170)}C${p(34, -170)} ${p(56, -146)} ${p(56, -116)}C${p(56, -96)} ${p(48, -82)} ${p(32, -70)}L${p(32, -48)}C${p(32, -36)} ${p(84, -26)} ${p(92, 0)}Z`;
}

/** How many points a thread guide places per lap. */
const LAP_STEPS = 36;

/**
 * The points of a thread wound into a loose ball: `turns` uneven clockwise laps around a drifting
 * middle, ending at `radius` from `middle`, `end` radians clockwise from straight above it.
 */
function tangleGuide(middle: Point, radius: number, turns: number, end: number): Point[] {
  const points: Point[] = [];
  const steps = Math.round(turns * LAP_STEPS);
  for (let step = 0; step <= steps; step++) {
    const left = (steps - step) / LAP_STEPS;
    const angle = left * Math.PI * 2 - end;
    const reach = radius * (0.68 + 0.32 * Math.cos(left * 7.3));
    const drift = radius * 0.3 * Math.min(1, left);
    points.push([middle[0] - drift * Math.cos(left * 2.3) - reach * Math.sin(angle) * (0.86 + 0.14 * Math.cos(left * 3.1)), middle[1] + drift * Math.sin(left * 3.7) - reach * Math.cos(angle)]);
  }
  return points;
}

/** A repeatable source of numbers from 0 up to 1, so a thread with uneven curls is the same on every load. */
function seededRandom(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), state | 1);
    mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

/** How many points an unwinding thread places on its way out of the ball it leaves and on one curl, and how far apart once it runs flat. */
const UNWIND_SWELL_STEPS = 8;
const UNWIND_CURL_STEPS = 16;
const UNWIND_FLAT_SPACING = 6;

/** The radius of the first curl of an unwinding thread, and how far it travels over its first curl and over its last. */
const UNWIND_CURL = 10.5;
const UNWIND_FIRST_PITCH = 24;
const UNWIND_LAST_PITCH = 56;

/** The share of its way by which an unwinding thread runs flat, and how late its curls start to shrink (1 is evenly, more is later). */
const UNWIND_FLAT = 0.92;
const UNWIND_HOLD = 1.3;

/** How far a curl leans forward for its height, as handwriting does, and how much one curl may differ in size from the next. */
const UNWIND_LEAN = 0.25;
const UNWIND_UNEVEN = 0.12;

/** The shares of its way between which the curls of an unwinding thread lose their backward swing and open from loops into round waves. */
const UNWIND_OPEN_FROM = 0.36;
const UNWIND_OPEN_TO = 0.56;

/** How far an unwinding thread wanders from its lap at first, and the radians either side of the foot of a lap over which it moves out to the next. */
const UNWIND_WANDER = 2;
const UNWIND_STEP = 0.42;

/**
 * The points of a thread that leaves a ball around `middle` and circles it clockwise as a row of
 * curls that unwinds little by little: loops that shrink, open into waves, and flatten into a plain
 * line. It starts `inner` from the middle, `start` radians clockwise from straight above it, swells
 * onto its first lap over `swell` radians, and moves out to the next of `laps` (their radii) each
 * time it passes straight below the middle. `seed` picks the small differences between curls.
 */
function unwindingGuide(middle: Point, start: number, swell: number, inner: number, laps: readonly number[], seed: number): Point[] {
  const random = seededRandom(seed);
  const points: Point[] = [];
  const smooth = (ease: number): number => ease * ease * (3 - 2 * ease);
  const foot = (lap: number): number => Math.PI * (2 * lap + 1);
  const first = start + swell;
  const last = foot(laps.length - 1) - UNWIND_STEP;
  const calmAt = (angle: number): number => Math.min(1, (angle - first) / (last - first) / UNWIND_FLAT) ** UNWIND_HOLD;
  const baseAt = (angle: number): number => {
    let radius = laps[0] + UNWIND_WANDER * (1 - calmAt(Math.max(first, angle))) * (Math.sin(angle * 3.3) + 0.6 * Math.sin(angle * 7.1 + 1));
    for (let lap = 1; lap < laps.length; lap++) {
      radius += (laps[lap] - laps[lap - 1]) * smooth(Math.min(1, Math.max(0, (angle - foot(lap - 1) + UNWIND_STEP) / (2 * UNWIND_STEP))));
    }
    return radius;
  };
  const add = (angle: number, out: number, ahead: number): void => {
    const base = baseAt(angle);
    const turned = angle + ahead / base;
    points.push([middle[0] + (base + out) * Math.sin(turned), middle[1] - (base + out) * Math.cos(turned)]);
  };
  for (let step = 1; step <= UNWIND_SWELL_STEPS; step++) {
    const ease = step / UNWIND_SWELL_STEPS;
    const angle = start + swell * ease;
    add(angle, (inner - baseAt(angle)) * (1 - smooth(ease)), 0);
  }
  for (let angle = first; angle < last; ) {
    const calm = calmAt(angle);
    const way = (angle - first) / (last - first);
    const pitch = UNWIND_FIRST_PITCH + (UNWIND_LAST_PITCH - UNWIND_FIRST_PITCH) * Math.max(0, (way - UNWIND_OPEN_FROM) / (1 - UNWIND_OPEN_FROM));
    const radius = UNWIND_CURL * (1 - calm) * (1 - UNWIND_UNEVEN + 2 * UNWIND_UNEVEN * random());
    const closed = 1 - smooth(Math.min(1, Math.max(0, (way - UNWIND_OPEN_FROM) / (UNWIND_OPEN_TO - UNWIND_OPEN_FROM))));
    const swing = radius * closed;
    const span = pitch / baseAt(angle);
    const steps = calm < 1 ? UNWIND_CURL_STEPS : Math.ceil(pitch / UNWIND_FLAT_SPACING);
    for (let step = 1; step <= steps; step++) {
      const turn = (step / steps) * Math.PI * 2;
      const out = radius * (1 - Math.cos(turn));
      add(angle + (span * step) / steps, out, swing * Math.sin(turn) + UNWIND_LEAN * closed * out);
    }
    angle += span;
  }
  return points;
}

/** Where the head of the mind scene stands, how large it is, the middle of its skull, and the size of the ball of thread inside it. */
const MIND_HEAD = { x: 232, base: 300, scale: 0.96 } as const;
const MIND_MIDDLE: Point = [MIND_HEAD.x + 2 * MIND_HEAD.scale, MIND_HEAD.base - 116 * MIND_HEAD.scale];
const MIND_BALL = 32;

/** Where the thread of the mind scene leaves its ball, in radians clockwise from straight above the middle of the skull. */
const MIND_EXIT = -1.4;

/** The radius of the soft disc behind the person in the mind scene. */
const MIND_HALO = 164;

/** The radii of the laps the thread of the mind scene makes around the person, and the seed its curls are picked from. */
const MIND_LAPS = [62, 98, 134] as const;
const MIND_SEED = 7;

/** The thread of the mind scene: a tangled ball inside the head that leaves through the forehead and circles the person in curls that unwind into a plain line. */
const mindTangle = tangleGuide(MIND_MIDDLE, MIND_BALL, 6.25, MIND_EXIT);
const mindThread = [...mindTangle, ...unwindingGuide(MIND_MIDDLE, MIND_EXIT, 0.45, MIND_BALL, MIND_LAPS, MIND_SEED)];

/** The last point of that thread drawn in front of the head, just past the skull's edge. */
const MIND_KNOT_END = mindTangle.length + UNWIND_SWELL_STEPS / 2;

/** The tangled ball of thread inside the head of the mind scene. */
const thoughtKnot = smoothLineSpan(mindThread, 0, MIND_KNOT_END);

/**
 * The rest of that thread, circling the person behind the head, in `pieces` of even length
 * whose tones run from `from` to `to` so the thread fades as it moves out.
 */
function thoughtTrail(pieces: number, from: number, to: number): QuickNoteBackgroundShape[] {
  const start = MIND_KNOT_END + 1;
  const count = mindThread.length - 1 - start;
  return Array.from({ length: pieces }, (_, piece) => ({
    d: smoothLineSpan(mindThread, start + Math.round((count * piece) / pieces), start - 1 + Math.round((count * (piece + 1)) / pieces)),
    tone: from + ((to - from) * piece) / (pieces - 1),
    stroke: 2.4,
  }));
}

/** The edges of the canvas in the art scene, whose painting continues what stands behind it. */
const CANVAS = { left: 136, top: 36, right: 276, bottom: 236 } as const;

/** How many points a curve takes when it becomes an outline that the canvas can crop. */
const OUTLINE_CURVE_STEPS = 8;
const OUTLINE_STALK_STEPS = 16;

/** A closed smooth outline guided by `points`. A guide point given twice makes a sharp corner. */
function roundedOutline(points: readonly Point[]): Point[] {
  return points.flatMap(([x, y], index) => {
    const [beforeX, beforeY] = points[(index + points.length - 1) % points.length];
    const [afterX, afterY] = points[(index + 1) % points.length];
    return Array.from({ length: OUTLINE_CURVE_STEPS }, (_, step): Point => {
      const way = step / OUTLINE_CURVE_STEPS;
      const before = (1 - way) ** 2 / 2;
      const after = way ** 2 / 2;
      const middle = 1 - before - after;
      return [beforeX * before + x * middle + afterX * after, beforeY * before + y * middle + afterY * after];
    });
  });
}

/** The outline of a stalk or blade that bends from one point to another, as wide as `widthAt` each share of its way. */
function stalkOutline(from: Point, bend: Point, to: Point, widthAt: (way: number) => number): Point[] {
  const left: Point[] = [];
  const right: Point[] = [];
  for (let step = 0; step <= OUTLINE_STALK_STEPS; step++) {
    const way = step / OUTLINE_STALK_STEPS;
    const at = (axis: 0 | 1): number => (1 - way) ** 2 * from[axis] + 2 * way * (1 - way) * bend[axis] + way ** 2 * to[axis];
    const slope = (axis: 0 | 1): number => (1 - way) * (bend[axis] - from[axis]) + way * (to[axis] - bend[axis]);
    const reach = widthAt(way) / 2 / Math.hypot(slope(0), slope(1));
    left.push([at(0) + slope(1) * reach, at(1) - slope(0) * reach]);
    right.push([at(0) - slope(1) * reach, at(1) + slope(0) * reach]);
  }
  return [...left, ...right.reverse()];
}

/** The part of an outline that lies on the canvas, cut along one edge of the canvas after another. */
function onCanvas(outline: readonly Point[]): Point[] {
  const edges = [[0, CANVAS.left, 1], [0, CANVAS.right, -1], [1, CANVAS.top, 1], [1, CANVAS.bottom, -1]] as const;
  return edges.reduce<Point[]>((kept, [axis, edge, inward]) => kept.flatMap((point, index) => {
    const next = kept[(index + 1) % kept.length];
    const depth = (point[axis] - edge) * inward;
    const nextDepth = (next[axis] - edge) * inward;
    const corners: Point[] = depth >= 0 ? [point] : [];
    if (depth >= 0 !== nextDepth >= 0) {
      const way = depth / (depth - nextDepth);
      corners.push([point[0] + (next[0] - point[0]) * way, point[1] + (next[1] - point[1]) * way]);
    }
    return corners;
  }), [...outline]);
}

/** A hollow, round object standing upright, such as a vase, seen from slightly above. */
interface RoundVessel {
  /** The middle of its mouth. */
  mouth: Point;
  height: number;
  /** How round its rings look, as a share of their width. */
  tilt: number;
  /** Half its width at a distance down from its mouth. */
  reachAt: (down: number) => number;
}

/** How many points a line around a vessel takes. */
const VESSEL_RING_STEPS = 48;

/** The value on the way from one number to another that starts and ends level. */
function eased(from: number, to: number, way: number): number {
  return from + (to - from) * (1 - Math.cos(Math.PI * way)) / 2;
}

/** A point on a vessel, `turn` radians around from its front and `down` from its mouth. */
function onVessel({ mouth: [x, y], tilt, reachAt }: RoundVessel, turn: number, down: number): Point {
  const reach = reachAt(down);
  return [x + reach * Math.sin(turn), y + down + reach * tilt * Math.cos(turn)];
}

/** A ring around the visible side of a vessel, or the whole vessel when it runs over its height. */
function vesselRing(vessel: RoundVessel, top = 0, bottom = vessel.height): Point[] {
  const steps = Array.from({ length: VESSEL_RING_STEPS + 1 }, (_, step) => step / VESSEL_RING_STEPS);
  const turn = (way: number): number => Math.PI * (way - 0.5);
  const down = (way: number): number => top + (bottom - top) * way;
  return [
    ...steps.map((way) => onVessel(vessel, turn(way), top)),
    ...steps.map((way) => onVessel(vessel, turn(1), down(way))),
    ...steps.map((way) => onVessel(vessel, turn(1 - way), bottom)),
    ...steps.map((way) => onVessel(vessel, turn(0), down(1 - way))),
  ];
}

/** Half the width of the vase at its lip, neck, belly, ankle, and foot, each at a distance down from its mouth. */
const VASE_PROFILE = [
  { down: 0, reach: 26 },
  { down: 21, reach: 17.5 },
  { down: 60, reach: 46 },
  { down: 101, reach: 21 },
  { down: 111, reach: 28 },
] as const;

/** The vase of the art scene. The canvas ends at the middle of the vase, so half of the bunch is painted. */
const VASE: RoundVessel = {
  mouth: [CANVAS.right, 154],
  height: 111,
  tilt: 0.17,
  reachAt: (down) => {
    const lower = Math.max(1, VASE_PROFILE.findIndex((ring) => ring.down >= down));
    const from = VASE_PROFILE[lower - 1];
    const to = VASE_PROFILE[lower];
    return eased(from.reach, to.reach, (down - from.down) / (to.down - from.down));
  },
};

/** A leaf painted on the belly of the vase, `turn` radians around from its front. */
function vaseLeaf(turn: number): Point[] {
  const guide: readonly Point[] = [[0, 49], [0, 49], [0.13, 57], [0.13, 63], [0, 70], [0, 70], [-0.13, 63], [-0.13, 57]];
  return roundedOutline(guide).map(([around, down]) => onVessel(VASE, turn + around, down));
}

/** A handle of the vase, from its neck to its shoulder, on the left (-1) or right (1). */
function vaseHandle(side: -1 | 1): Point[] {
  const [x, y] = VASE.mouth;
  return stalkOutline([x + side * 16, y + 17], [x + side * 62, y + 6], [x + side * 38, y + 54], () => 6);
}

/** Where an outline drawn upright around its own middle goes: that middle, how far it leans in degrees, and its size. */
interface Placement {
  x: number;
  y: number;
  lean: number;
  size: number;
}

/** Points drawn upright around their own middle, placed in the scene. */
function placedPoints({ x, y, lean, size }: Placement, upright: readonly Point[]): Point[] {
  const across = Math.cos(radians(lean)) * size;
  const down = Math.sin(radians(lean)) * size;
  return upright.map(([px, py]) => [x + px * across - py * down, y + px * down + py * across]);
}

/** A smooth outline guided by points drawn upright around their own middle, placed in the scene. */
function placedOutline(placement: Placement, upright: readonly Point[]): Point[] {
  return roundedOutline(placedPoints(placement, upright));
}

/** The flowers of the tulips in the vase. */
const TULIPS: readonly Placement[] = [
  { x: 176, y: 122, lean: -42, size: 1.3 },
  { x: 213, y: 77, lean: -21, size: 1.4 },
  { x: 268, y: 74, lean: -3, size: 1.44 },
  { x: 329, y: 77, lean: 20, size: 1.4 },
  { x: 368, y: 128, lean: 42, size: 1.28 },
];

/** A tulip in side view, with three petal tips. */
const TULIP_FLOWER: readonly Point[] = [
  [0, 14], [-10, 13], [-15, 2], [-13, -12], [-10, -20], [-10, -20], [-5, -13], [0, -22],
  [0, -22], [5, -13], [10, -20], [10, -20], [13, -12], [15, 2], [10, 13],
];
/** The front petal of a tulip, over the rest of the flower. */
const TULIP_PETAL: readonly Point[] = [[0, 14], [-8, 8], [-9, -4], [0, -20], [0, -20], [9, -4], [8, 8]];

/** Where stems and leaves start, hidden behind the lip of the vase. */
const STEM_ROOT: Point = [VASE.mouth[0], VASE.mouth[1] + 8];

/** The stem that carries a tulip up from the vase. */
function tulipStem({ x, y, lean, size }: Placement): Point[] {
  const [rootX, rootY] = STEM_ROOT;
  const base: Point = [x - Math.sin(radians(lean)) * 12 * size, y + Math.cos(radians(lean)) * 12 * size];
  return stalkOutline([rootX + (x - rootX) * 0.16, rootY], [rootX + (x - rootX) * 0.42, y + (rootY - y) * 0.62], base, () => 3.4);
}

/** A leaf of the tulips, from the vase out to its tip. */
function tulipLeaf(bend: Point, tip: Point): Point[] {
  return stalkOutline(STEM_ROOT, bend, tip, (way) => 19 * Math.sin(Math.PI * way ** 0.8));
}

const vaseInside = Array.from({ length: VESSEL_RING_STEPS }, (_, step) => onVessel(VASE, 2 * Math.PI * step / VESSEL_RING_STEPS, 0));
const vaseLeaves = Array.from({ length: 9 }, (_, index) => vaseLeaf((index - 4) * 0.36));

/** The still life of the art scene from back to front, with its tones behind the canvas and painted on it. */
const stillLife = [
  { outlines: [vaseHandle(-1), vaseHandle(1)], behind: 0.13, painted: 0.2 },
  { outlines: [vaseInside], behind: 0.17, painted: 0.27 },
  { outlines: [...TULIPS.map(tulipStem), tulipLeaf([238, 136], [210, 130]), tulipLeaf([314, 138], [338, 130])], behind: 0.085, painted: 0.155 },
  { outlines: [vesselRing(VASE)], behind: 0.13, painted: 0.2 },
  { outlines: [vesselRing(VASE, 0, 5), vesselRing(VASE, 42, 45), vesselRing(VASE, 74, 77), vesselRing(VASE, 102), ...vaseLeaves], behind: 0.17, painted: 0.26 },
  { outlines: TULIPS.map((tulip) => placedOutline(tulip, TULIP_FLOWER)), behind: 0.12, painted: 0.21 },
  { outlines: TULIPS.map((tulip) => placedOutline(tulip, TULIP_PETAL)), behind: 0.145, painted: 0.245 },
] as const;

/**
 * Cursive letters on a baseline at y = 0, as the width of the letter and the guide points of its line. A letter
 * starts where the one before it ends, so a word is one line of the pen.
 */
const CURSIVE_LETTERS: Readonly<Record<string, readonly [width: number, line: string]>> = {
  a: [14, "4,-9 10,-12 5,-13 1,-6 4,2 10,-6 11,-14 10,-2 13,1"],
  b: [13, "4,-9 9,-24 5,-29 3,-8 4,2 10,0 9,-12 8,-10 13,-10"],
  c: [11, "4,-8 10,-12 6,-14 1,-6 4,2 10,0"],
  d: [14, "4,-9 10,-12 5,-13 1,-6 4,2 10,-6 12,-27 11,-27 10,-2 14,1"],
  e: [10, "3,-3 9,-8 7,-14 2,-10 3,1 9,0"],
  f: [11, "4,-9 9,-24 5,-29 4,-8 4,12 8,14 7,1 12,-1"],
  g: [13, "4,-9 10,-12 5,-13 1,-6 4,2 10,-6 11,-14 10,2 8,14 3,14 6,4 13,-1"],
  h: [14, "4,-9 9,-24 5,-29 3,-10 3,1 3,1 6,-12 11,-14 10,-1 14,1"],
  i: [8, "4,-8 5,-13 4,-1 8,1"],
  l: [9, "4,-8 10,-24 5,-29 3,-12 4,1 9,0"],
  m: [19, "2,-11 4,-13 4,1 4,1 6,-12 10,-14 10,1 10,1 12,-12 16,-14 15,-1 19,1"],
  n: [13, "2,-11 4,-13 4,1 4,1 6,-12 11,-14 10,-1 13,1"],
  o: [13, "5,-9 9,-13 4,-14 1,-5 5,2 10,-4 8,-14 8,-11 13,-10"],
  p: [14, "3,-9 5,-15 4,0 3,15 3,15 5,-8 10,-14 12,-5 7,2 6,0 13,1"],
  r: [13, "3,-9 5,-15 7,-12 11,-13 9,-3 13,1"],
  s: [11, "3,-6 6,-15 6,-15 10,-5 6,2 1,-1 6,1 11,-1"],
  t: [9, "4,-10 6,-22 6,-22 4,-1 9,1"],
  u: [15, "3,-10 5,-13 4,0 9,2 11,-13 11,-13 11,-1 15,1"],
  v: [15, "3,-10 5,-13 6,0 8,1 12,-13 11,-12 15,-10"],
  w: [20, "3,-10 5,-13 4,0 8,1 10,-12 10,-12 10,0 14,1 17,-13 16,-12 20,-10"],
  y: [13, "3,-10 5,-13 4,0 9,1 11,-13 11,-13 10,0 8,14 3,14 6,4 13,-1"],
  C: [16, "13,-20 11,-28 1,-20 0,-1 8,3 15,-1"],
  I: [12, "-1,-17 4,-28 10,-26 7,-5 2,3 -3,-3"],
  S: [15, "13,-21 9,-29 2,-24 5,-15 12,-8 8,2 -1,0"],
};
/** The marks that the pen adds to a letter, or writes in place of one, after lifting. */
const CURSIVE_MARKS: Readonly<Record<string, readonly Point[]>> = {
  i: [[6.5, -19], [7, -19.6]],
  t: [[0.5, -15], [10, -16.5]],
  ",": [[3, -1], [1.5, 4]],
  ".": [[3, -0.5], [3.5, 0]],
};
const CURSIVE_MARK_WIDTH = 5;
const CURSIVE_SPACE = 11;
const CURSIVE_SLANT = 0.28;

/** The opening of Moby-Dick, whose narrator takes to the sea: the sea of the writing scene is made of it. */
const SEA_TEXT = "Call me Ishmael. Some years ago, never mind how long precisely, having little or no money in my purse, and nothing particular to interest me on shore, I thought I would sail about a little and see the watery part of the world.";

/** Lines of the pen for `text`, which starts at x = 0, and its width with the space after it. */
function cursive(text: string): { width: number; strokes: ChalkStroke[] } {
  const strokes: ChalkStroke[] = [];
  let width = 0;
  for (const word of text.split(" ")) {
    let line: Point[] = [[width, 0]];
    for (const sign of word) {
      const mark = CURSIVE_MARKS[sign]?.map(([x, y]): Point => [width + x, y]);
      if (mark) strokes.push({ points: mark, curved: false });
      const letter = CURSIVE_LETTERS[sign];
      if (!letter) {
        width += CURSIVE_MARK_WIDTH;
        continue;
      }
      const start = width;
      const points = letter[1].split(" ").map((point): Point => {
        const [x, y] = point.split(",").map(Number);
        return [start + x, y];
      });
      const capital = sign !== sign.toLowerCase();
      line = capital ? points : [...line, ...points];
      width += letter[0];
      // The last stroke of these capitals ends on the left, so the next letter starts a new line.
      if (sign === "I" || sign === "S") {
        strokes.push({ points: line, curved: true });
        line = [[width - 1, 0]];
      }
    }
    if (line.length > 1) strokes.push({ points: line, curved: true });
    width += CURSIVE_SPACE;
  }
  return { width, strokes };
}

/** A line of waves in the writing scene: its middle height, how high it swells, and where its crests are. */
interface Swell {
  level: number;
  height: number;
  length: number;
  shift: number;
}

const SEA_SWELLS = {
  far: { level: 187, height: 5, length: 72, shift: -90 },
  middle: { level: 215, height: 5.5, length: 78, shift: -112 },
  near: { level: 247, height: 6, length: 86, shift: -152 },
} as const satisfies Record<string, Swell>;
const SEA_STEP = 20;
/** How far left the sea carries words, which covers any note but a very wide single line. */
const SEA_WORDS_LEFT = -3000;

function swellAt({ level, height, length, shift }: Swell, x: number): number {
  const way = (x + shift) / length;
  return level - height * (Math.sin(way) + 0.35 * Math.sin(2.3 * way + 1));
}

/** The water under a line of waves, across the whole width. */
function seaWater(swell: Swell): string {
  const count = Math.ceil((RIGHT - FAR_LEFT) / SEA_STEP) + 2;
  const crest = Array.from({ length: count }, (_, index): Point => {
    const x = FAR_LEFT + index * SEA_STEP;
    return [x, swellAt(swell, x)];
  });
  return `${smoothLine(crest)}V${BOTTOM + 4}H${FAR_LEFT}Z`;
}

/** The same line as `smoothLine` in steps from point to point, which keeps the path of a long text short. */
function penLine(points: readonly Point[]): string {
  let [atX, atY] = points[0].map((value) => Math.round(value * 10));
  let path = `M${atX / 10} ${atY / 10}`;
  for (let index = 1; index < points.length - 1; index++) {
    const [x, y] = points[index];
    const [nextX, nextY] = points[index + 1];
    const last = index === points.length - 2;
    const endX = Math.round((last ? nextX : (x + nextX) / 2) * 10);
    const endY = Math.round((last ? nextY : (y + nextY) / 2) * 10);
    path += `q${[Math.round(x * 10) - atX, Math.round(y * 10) - atY, endX - atX, endY - atY].map((step) => step / 10).join(" ").replaceAll(" -", "-")}`;
    [atX, atY] = [endX, endY];
  }
  return path;
}

/** The text of the sea as it rides a line of waves `depth` under its crest, with the phrase `phrase` at `x`. */
function seaWords(swell: Swell, phrase: string, x: number, size: number, depth: number): string {
  const { width, strokes } = cursive(SEA_TEXT);
  const lead = cursive(SEA_TEXT.slice(0, SEA_TEXT.indexOf(phrase))).width - CURSIVE_SPACE;
  let path = "";
  for (let left = x - lead * size + width * size; left > SEA_WORDS_LEFT - width * size; left -= width * size) {
    for (const { points, curved } of strokes) {
      const start = left + points[0][0] * size;
      if (start > RIGHT + 10 || start < SEA_WORDS_LEFT) continue;
      const placed = points.map(([along, up]): Point => {
        const at = left + along * size;
        const slope = (swellAt(swell, at + 1) - swellAt(swell, at - 1)) / 2;
        const under = up * size + depth;
        return [at - up * CURSIVE_SLANT * size - under * slope, swellAt(swell, at) + under];
      });
      path += curved ? penLine(placed) : polyline(placed);
    }
  }
  return path;
}

/** The paper boat of the writing scene, folded from a written page, with its nose a little up. */
const PAPER_BOAT: Placement = { x: 264, y: 238, lean: -5, size: 1.04 };

function boatFold(...corners: Point[]): string {
  return polygon(placedPoints(PAPER_BOAT, corners));
}

/** The lines of writing on the folded page, each from its left to its right end. */
const boatWriting = ([
  [[-13, -60], [-4, -60]], [[-18, -51], [-4, -51]], [[-23, -42], [-4, -42]],
  [[-58, -27], [-9, -27]], [[-54, -18], [-9, -18]], [[-49, -9], [-20, -9]],
] as const).map((line) => polyline(placedPoints(PAPER_BOAT, line))).join("");

/** The cloth panels that hang under the roof of the food stall in the cooking scene. */
const STALL_CURTAINS = [151, 191, 231, 271, 311] as const;
/** The middles of the paper lanterns at both ends of the stall's roof. */
const STALL_LANTERNS = [125, 377] as const;
/** The middles of the stools in front of the stall. A cat waits for its food on the first one. */
const STALL_STOOLS = [192, 298] as const;

/** The legs of a stool, spread toward the ground. */
function stoolLegs(x: number): string {
  return [-1, 1].map((side) => polygon([[x + side * 13, 246], [x + side * 8, 246], [x + side * 13, 288], [x + side * 18, 288]])).join("");
}

/** The slats of the stall's roof, which fan out toward its eaves. */
const roofSlats = Array.from({ length: 9 }, (_, index) => {
  const way = (index + 1) / 10;
  return polyline([[144 + 214 * way, 42], [114 + 274 * way, 80]]);
}).join("");

/** The top of the shelf that the books of the study scene stand on. */
const SHELF_TOP = 287;
/** The tones that neighboring books take in turn. */
const BOOK_TONES = [0.17, 0.23, 0.14, 0.2] as const;

/** What decorates the spine of a book: stripes at both ends, a title plate, or a small emblem. */
type SpineMark = "plain" | "stripes" | "plate" | "emblem";

/** One place on the shelf: a book, which may lean to the right, a pile of lying books from the bottom up, or a gap. */
type ShelfItem =
  | { kind: "book"; width: number; height: number; mark: SpineMark; lean?: number }
  | { kind: "pile"; width: number; books: readonly { length: number; thickness: number; shift: number }[] }
  | { kind: "gap"; width: number };

/** The books in the box, from right to left. The owl sits on the pile. */
const SHELF_NEAR: readonly ShelfItem[] = [
  { kind: "book", width: 24, height: 118, mark: "stripes" },
  { kind: "book", width: 17, height: 96, mark: "plate" },
  { kind: "book", width: 28, height: 134, mark: "emblem" },
  { kind: "gap", width: 6 },
  {
    kind: "pile",
    width: 96,
    books: [
      { length: 92, thickness: 21, shift: 0 },
      { length: 80, thickness: 17, shift: 5 },
      { length: 86, thickness: 24, shift: -1 },
      { length: 72, thickness: 18, shift: 2 },
    ],
  },
  { kind: "gap", width: 6 },
  { kind: "book", width: 22, height: 104, mark: "stripes" },
  { kind: "book", width: 30, height: 122, mark: "plate" },
  { kind: "book", width: 16, height: 90, mark: "plain" },
  { kind: "book", width: 21, height: 108, mark: "stripes", lean: 13 },
  { kind: "gap", width: 3 },
  { kind: "book", width: 26, height: 84, mark: "emblem" },
  { kind: "book", width: 18, height: 98, mark: "plate" },
  { kind: "book", width: 24, height: 74, mark: "stripes" },
];

/** The lower books that repeat to the far left, from right to left. */
const SHELF_FAR: readonly ShelfItem[] = [
  { kind: "book", width: 17, height: 88, mark: "plain", lean: 15 },
  { kind: "gap", width: 2 },
  { kind: "book", width: 27, height: 92, mark: "plate" },
  { kind: "book", width: 19, height: 70, mark: "stripes" },
  { kind: "book", width: 23, height: 102, mark: "emblem" },
  { kind: "gap", width: 5 },
  {
    kind: "pile",
    width: 74,
    books: [
      { length: 72, thickness: 18, shift: 0 },
      { length: 60, thickness: 15, shift: 4 },
      { length: 66, thickness: 17, shift: 0 },
    ],
  },
  { kind: "gap", width: 5 },
  { kind: "book", width: 20, height: 82, mark: "stripes" },
  { kind: "book", width: 28, height: 98, mark: "plate" },
  { kind: "book", width: 17, height: 76, mark: "plain" },
  { kind: "book", width: 24, height: 90, mark: "stripes" },
];

/** Places a point of a spine, given by its distance across and up the spine, in the scene. */
type SpinePlace = (across: number, up: number) => string;

/** The outline of a spine, rounded at its upper end. */
function spineCover(at: SpinePlace, width: number, height: number): string {
  const corner = 3;
  return `M${at(0, 0)}L${at(0, height - corner)}Q${at(0, height)} ${at(corner, height)}L${at(width - corner, height)}Q${at(width, height)} ${at(width, height - corner)}L${at(width, 0)}Z`;
}

/** The decoration of a spine. */
function spineMark(at: SpinePlace, width: number, height: number, mark: SpineMark): string {
  const patch = (left: number, low: number, right: number, high: number): string =>
    `M${at(left, low)}L${at(right, low)}L${at(right, high)}L${at(left, high)}Z`;
  switch (mark) {
    case "plain":
      return "";
    case "stripes":
      return patch(0, height - 14, width, height - 11) + patch(0, height - 20, width, height - 17) + patch(0, 12, width, 15);
    case "plate":
      return patch(width * 0.24, height * 0.5, width * 0.76, height - 16);
    case "emblem":
      return patch(0, height - 13, width, height - 10) + patch(width * 0.32, 20, width * 0.68, 20 + width * 0.36) + patch(0, 9, width, 12);
  }
}

/** A shelf of books across the whole width: one shape for each tone, then the decoration of all spines. */
function bookShelf(): QuickNoteBackgroundShape[] {
  const covers = BOOK_TONES.map(() => "");
  let marks = "";
  let count = 0;
  let right = RIGHT + 8;
  const add = (at: SpinePlace, width: number, height: number, mark: SpineMark): void => {
    covers[count % covers.length] += spineCover(at, width, height);
    marks += spineMark(at, width, height, mark);
    count += 1;
  };
  const place = (item: ShelfItem): void => {
    if (item.kind === "pile") {
      let base = SHELF_TOP;
      for (const { length, thickness, shift } of item.books) {
        const left = right - (item.width + length) / 2 + shift;
        const floor = base;
        add((across, up) => `${fixed(left + up)} ${fixed(floor - across)}`, thickness - 1, length, "stripes");
        base -= thickness;
      }
    } else if (item.kind === "book") {
      const { width, height, mark, lean = 0 } = item;
      const sin = Math.sin(radians(lean));
      const cos = Math.cos(radians(lean));
      // The upper right corner of a leaning book touches its neighbor, and its lower right corner stands on the shelf.
      const left = right - height * sin - width * cos;
      add((across, up) => `${fixed(left + across * cos + up * sin)} ${fixed(SHELF_TOP - up * cos - (width - across) * sin)}`, width - 1.2, height, mark);
      right = left;
      return;
    }
    right -= item.width;
  };
  SHELF_NEAR.forEach(place);
  while (right > FAR_LEFT) SHELF_FAR.forEach(place);
  return [...covers.map((d, index) => ({ d, tone: BOOK_TONES[index] })), { d: marks, tone: 0.09 }];
}

/** One movement of the chalk, along a smooth line or from corner to corner. */
interface ChalkStroke {
  points: readonly Point[];
  curved: boolean;
}

/** Something written in chalk from x = 0 on a baseline at y = 0, and how far it reaches over and under that line. */
interface ChalkWriting {
  width: number;
  rise: number;
  drop: number;
  strokes: readonly ChalkStroke[];
}

/**
 * The handwriting of the science scene: the width of each sign and its strokes, separated by bars, with
 * capitals 20 units high. A tilde marks a curved stroke.
 */
const CHALK_SIGNS: Readonly<Record<string, readonly [width: number, strokes: string]>> = {
  "0": [9, "~5,-20 0,-12 1,-3 5,0 9,-5 9.5,-14 5,-20"],
  "1": [5, "0,-16 4,-20 4,0"],
  "2": [10, "~0,-16 4,-20 9,-17 7,-10 0,0 5,-0.5 10,0"],
  "=": [11, "0,-9.5 11,-10|0,-4.5 11,-5"],
  "+": [10, "0,-7 10,-7|5,-12 5,-2"],
  "-": [9, "0,-7 9,-7.5"],
  "≥": [10, "0,-15 10,-10.5 0,-6|0,-1.5 10,-1.5"],
  "(": [5, "~5,-22 0,-10 5,3"],
  ")": [5, "~0,-22 5,-10 0,3"],
  "∂": [9,"~1,-17 5,-20 9,-14 8,-4 4,0 0,-4 3,-10 9,-8"],
  "Δ": [14, "0,0 7,-20 14,0 0,0"],
  "Σ": [13, "13,-20 0,-20 7,-10 0,0 13,0"],
  "ħ": [8, "1,-20 0,0|~0,-7 4,-12 7.5,-10 8,0|-2,-14.5 7,-17"],
  "Ĥ": [12, "0,-20 0,0|12,-20 12,0|0,-10 12,-10|2,-23 6,-27 10,-23"],
  "ε": [8, "~8,-11 3,-12 1,-9 5,-6.5|~5,-6.5 0,-4 2,0 8,-1"],
  "θ": [9, "~4.5,-20 0,-11 1,-2 4.5,0 9,-8 8.5,-17 4.5,-20|0,-10 9,-10"],
  "λ": [10, "~0,-19 3,-18 6,-8 10,0|5,-11 0,0"],
  "σ": [12, "~12,-12 5,-12 0,-6 3,0 8,-3 8,-9 5,-12"],
  "ψ": [12, "~0,-12 1,-5 6,-2 11,-5 12,-12|6.5,-18 5.5,6"],
  "ω": [13, "~2,-12 0,-5 2,0 5,-1 6,-8 7,-1 10,0 12.5,-5 10,-12"],
  A: [12, "0,0 6,-20 12,0|2.5,-8 10,-8"],
  F: [11, "11,-20 1,-20 0,0|0.5,-10 9,-10"],
  G: [13, "~11,-17 6,-20 0,-12 2,-2 7,0 12,-4|7,-8 12.5,-8 12.5,0"],
  H: [12, "0,-20 0,0|12,-20 12,0|0,-10 12,-10"],
  K: [11, "0,-20 0,0|11,-20 0,-9|3,-11 11,0"],
  L: [10, "1,-20 0,0 10,0"],
  N: [12, "0,0 0,-20 12,0 12,-20"],
  O: [13, "~6,-20 0,-15 0,-5 6,0 13,-5 13,-15 6,-20"],
  S: [10, "~10,-17 5,-20 1,-16 5,-11 9,-6 5,0 0,-3"],
  W: [18, "0,-20 4,0 9,-14 13,0 18,-20"],
  c: [9, "~9,-10 5,-12 0.5,-7 2,-1 5,0 9,-2"],
  d: [9, "~8,-10 4,-12 0,-6 3,0 8,-5|9,-20 8.5,0"],
  e: [9, "~0.5,-6 8,-7 5,-12 1,-9 0.5,-3 4,0 9,-2"],
  f: [7, "~8,-19 5,-20 3,-16 2,5|-1,-11 7,-11"],
  g: [9, "~8,-10 4,-12 0,-7 3,-1 8,-5|~8.5,-12 8.5,2 5,7 0,5"],
  i: [3, "~0,-12 0,-3 2.5,0|0.2,-17 0.5,-16.6"],
  k: [8, "0,-20 0,0|8,-12 0,-5 8,0"],
  l: [3, "~1,-20 0.5,-4 3,0"],
  m: [14, "0,-12 0,0|~0,-7 3,-12 6,-11 6.5,0|~6.5,-7 10,-12 13,-11 13.5,0"],
  n: [8, "0,-12 0,0|~0,-7 4,-12 7.5,-10 8,0"],
  o: [8, "~4,-12 0,-7 1,-1 5,0 8,-6 4,-12"],
  p: [8, "0,-12 0,6|~0,-8 4,-12 8.5,-8 6,-1 0,-2"],
  r: [7, "0,-12 0,0|~0,-7 3,-11.5 7,-11.5"],
  s: [7, "~7,-10 3,-12 0.5,-9 4,-6 6.5,-3 3,0 0,-2"],
  t: [7, "~3,-18 2.5,-4 4,0 7,-1|-1,-12 7,-12.5"],
  v: [9, "0,-12 4,0 9,-12"],
  x: [9, "~0,-12 3,-9 6,-2 9,0|9,-12 0,0"],
};
const CHALK_GAP = 4;
/** How far the handwriting leans, and how far a sign strays from the baseline. */
const CHALK_LEAN = 0.1;
const CHALK_STRAY = 0.6;

function chalkLine(...points: Point[]): ChalkStroke {
  return { points, curved: false };
}

function chalkCurve(steps: number, at: (way: number) => Point): ChalkStroke {
  return { points: Array.from({ length: steps + 1 }, (_, step) => at(step / steps)), curved: true };
}

/** The open head of an arrow that arrives at `tip` from the direction of `from`. */
function chalkArrowHead(from: Point, tip: Point): ChalkStroke {
  const angle = Math.atan2(tip[1] - from[1], tip[0] - from[0]);
  const barb = (turn: number): Point => [tip[0] - 5 * Math.cos(angle + turn), tip[1] - 5 * Math.sin(angle + turn)];
  return chalkLine(barb(-0.5), tip, barb(0.5));
}

function chalkArrow(from: Point, tip: Point): ChalkStroke[] {
  return [chalkLine(from, tip), chalkArrowHead(from, tip)];
}

/** A bent arrow from one thing on the board to what follows from it. */
function chalkLink(from: Point, bend: Point, tip: Point): ChalkStroke[] {
  return [{ points: [from, bend, tip], curved: true }, chalkArrowHead(bend, tip)];
}

function movedStrokes(strokes: readonly ChalkStroke[], x: number, y: number, scale = 1): ChalkStroke[] {
  return strokes.map(({ points, curved }) => ({ curved, points: points.map(([across, down]): Point => [x + across * scale, y + down * scale]) }));
}

/** Signs one after the other. */
function chalkSigns(text: string): ChalkWriting {
  const strokes: ChalkStroke[] = [];
  let width = -CHALK_GAP;
  let drop = 0;
  for (const sign of text) {
    if (sign === " ") {
      width += CHALK_GAP;
      continue;
    }
    const [signWidth, drawn] = CHALK_SIGNS[sign];
    const left = width + CHALK_GAP;
    const stray = Math.sin(left * 1.7 + sign.charCodeAt(0)) * CHALK_STRAY;
    for (const stroke of drawn.split("|")) {
      const curved = stroke.startsWith("~");
      const points = stroke.slice(curved ? 1 : 0).split(" ").map((point): Point => {
        const [x, y] = point.split(",").map(Number);
        drop = Math.max(drop, y);
        return [left + x - y * CHALK_LEAN, y + stray];
      });
      strokes.push({ points, curved });
    }
    width = left + signWidth;
  }
  return { width, rise: 20, drop, strokes };
}

function written(part: string | ChalkWriting): ChalkWriting {
  return typeof part === "string" ? chalkSigns(part) : part;
}

/** The parts of a formula on one line. */
function formula(...parts: (string | ChalkWriting)[]): ChalkWriting {
  return parts.map(written).reduce((line, part) => ({
    width: line.width + CHALK_GAP + part.width,
    rise: Math.max(line.rise, part.rise),
    drop: Math.max(line.drop, part.drop),
    strokes: [...line.strokes, ...movedStrokes(part.strokes, line.width + CHALK_GAP, 0)],
  }), { width: -CHALK_GAP, rise: 0, drop: 0, strokes: [] });
}

function raised(part: string | ChalkWriting): ChalkWriting {
  const { width, strokes } = written(part);
  return { width: width * 0.6 - 1, rise: 27, drop: 0, strokes: movedStrokes(strokes, 0, -14, 0.6) };
}

function lowered(part: string): ChalkWriting {
  const { width, strokes } = written(part);
  return { width: width * 0.55 - 1, rise: 0, drop: 5, strokes: movedStrokes(strokes, -1, 5, 0.55) };
}

function fraction(over: string | ChalkWriting, under: string | ChalkWriting): ChalkWriting {
  const scale = 0.85;
  const top = written(over);
  const bottom = written(under);
  const width = Math.max(top.width, bottom.width) * scale + 6;
  const base = bottom.rise * scale - 3;
  return {
    width,
    rise: 12 + (top.rise + top.drop) * scale,
    drop: base + bottom.drop * scale,
    strokes: [
      ...movedStrokes(top.strokes, (width - top.width * scale) / 2, -12 - top.drop * scale, scale),
      ...movedStrokes(bottom.strokes, (width - bottom.width * scale) / 2, base, scale),
      chalkLine([0, -7], [width, -8]),
    ],
  };
}

/** The angle of the pendulum with a dot for each time derivative. */
function angleRate(dots: readonly number[]): ChalkWriting {
  const angle = chalkSigns("θ");
  return { ...angle, rise: 26, strokes: [...angle.strokes, ...dots.map((x) => chalkLine([x, -26], [x + 0.4, -25.6]))] };
}

/** A label beside a sketch. */
function chalkLabel(text: string, x: number, y: number): ChalkStroke[] {
  return movedStrokes(chalkSigns(text).strokes, x, y, 0.58);
}

function chalkCircle([x, y]: Point, radius: number): ChalkStroke {
  return chalkCurve(10, (way) => [x + radius * Math.cos(2 * Math.PI * way), y + radius * Math.sin(2 * Math.PI * way)]);
}

/** A pendulum with its angle, its length, and its weight. */
const pendulumSketch: readonly ChalkStroke[] = [
  chalkLine([-26, 0], [26, 0]),
  ...[-22, -12, -2, 8, 18].map((x) => chalkLine([x, 0], [x + 6, -7])),
  chalkLine([0, 0], [38, 72]),
  chalkLine([0, 0], [0, 30]),
  chalkLine([0, 38], [0, 46]),
  chalkLine([0, 54], [0, 62]),
  chalkCircle([42.5, 79], 8),
  chalkCurve(4, (way) => [26 * Math.sin(way * 0.49), 26 * Math.cos(way * 0.49)]),
  ...chalkArrow([42.5, 89], [42.5, 112]),
  ...chalkLabel("θ", 4, 45),
  ...chalkLabel("L", 27, 34),
  ...chalkLabel("mg", 21, 112),
];

/** How far the pendulum still swings after a part of the plotted time. */
function swingReach(way: number): number {
  return 34 * Math.exp(-2.1 * way);
}

/** The plot of the swing of the pendulum as it dies out. */
const swingPlot: readonly ChalkStroke[] = [
  ...chalkArrow([0, 4], [0, -74]),
  ...chalkArrow([-6, -32], [146, -32]),
  chalkCurve(34, (way) => [136 * way, -32 - swingReach(way) * Math.cos(26 * way)]),
  ...Array.from({ length: 9 }, (_, index) => chalkLine(...[index / 9, index / 9 + 0.05].map((way): Point => [136 * way, -34 - swingReach(way)]))),
  ...chalkLabel("θ", 9, -70),
  ...chalkLabel("t", 140, -18),
];

/** A truss bridge on a fixed support and a rolling one, with the loads that it carries at its joints. */
const trussSketch: readonly ChalkStroke[] = [
  chalkLine([0, 0], [180, 0]),
  chalkLine([30, -34], [150, -34]),
  chalkLine([0, 0], [30, -34], [60, 0], [90, -34], [120, 0], [150, -34], [180, 0]),
  chalkLine([-7, 10], [0, 0], [7, 10], [-7, 10]),
  chalkCircle([180, 5], 4.5),
  chalkLine([171, 10], [189, 10]),
  ...[0, 180].flatMap((x) => [-9, -3, 3, 9].map((foot) => chalkLine([x + foot, 10], [x + foot - 4, 15]))),
  ...chalkArrow([90, -64], [90, -37]),
  ...chalkArrow([60, 4], [60, 24]),
  ...chalkArrow([120, 4], [120, 24]),
  ...chalkLabel("F", 96, -52),
];

/** The strain of a metal under growing stress: elastic, then yielding, hardening, and necking until it breaks. */
const stressPlot: readonly ChalkStroke[] = [
  ...chalkArrow([0, 3], [0, -62]),
  ...chalkArrow([-3, 0], [78, 0]),
  chalkLine([0, 0], [12, -34]),
  { points: [[12, -34], [15, -41], [20, -37], [27, -38], [40, -54], [54, -52], [62, -43]], curved: true },
  chalkLine([59.5, -45.5], [64.5, -40.5]),
  chalkLine([59.5, -40.5], [64.5, -45.5]),
  ...chalkLabel("σ", 5, -56),
  ...chalkLabel("ε", 72, 13),
];

/** A caffeine molecule as chemists draw it: carbon atoms are the bare corners, and line ends are methyl groups. */
const caffeineSketch: readonly ChalkStroke[] = [
  // The ring of six atoms, open where a nitrogen atom is written, then the ring of five.
  chalkLine([-10, -11.2], [0, -17], [14.7, -8.5], [14.7, 8.5], [4.7, 14.3]),
  chalkLine([-4.7, 14.3], [-14.7, 8.5], [-14.7, -3]),
  chalkLine([14.7, -8.5], [25.8, -12.1]),
  chalkLine([33.8, -9.6], [40.9, 0], [34, 9.4]),
  chalkLine([25.8, 12.1], [14.7, 8.5]),
  // The second line of each double bond.
  chalkLine([11.4, -6], [11.4, 6]),
  chalkLine([37, -0.4], [31.6, 7]),
  chalkLine([-1.6, -17], [-1.6, -28]),
  chalkLine([1.6, -17], [1.6, -28]),
  chalkLine([-13.9, 7.1], [-23.4, 12.6]),
  chalkLine([-15.5, 9.9], [-25, 15.4]),
  // The bonds to the three methyl groups.
  chalkLine([-19.5, -11.3], [-29.4, -17]),
  chalkLine([0, 23], [0, 34]),
  chalkLine([32.6, -19], [36.1, -30]),
  ...([["N", -14.7, -8.5], ["N", 0, 17], ["N", 30.9, -13.8], ["N", 30.9, 13.8], ["O", 0, -34], ["O", -29.4, 17]] as const)
    .flatMap(([atom, x, y]) => movedStrokes(chalkSigns(atom).strokes, x - 3.3, y + 4.2, 0.42)),
];

/** A tree of species. A bar ends each living branch, and the branches without one died out. */
const treeSketch: readonly ChalkStroke[] = [
  { points: [[0, 0], [-1, -14], [3, -30]], curved: true },
  { points: [[3, -30], [-6, -40], [-18, -48]], curved: true },
  { points: [[3, -30], [10, -42], [20, -48]], curved: true },
  { points: [[-18, -48], [-30, -53], [-39, -66]], curved: true },
  { points: [[-18, -48], [-20, -62], [-16, -80]], curved: true },
  { points: [[-18.5, -61], [-27, -68], [-29, -78]], curved: true },
  { points: [[20, -48], [16, -62], [6, -80]], curved: true },
  { points: [[20, -48], [28, -58], [27, -80]], curved: true },
  { points: [[26, -60], [36, -63], [42, -74]], curved: true },
  { points: [[0.5, -20], [12, -21], [24, -29]], curved: true },
  { points: [[-6, -40], [-5, -50], [-1, -56]], curved: true },
  ...([[-39, -66, 0.6], [-16, -80, 0.2], [-29, -78, 0.2], [6, -80, -0.5], [27, -80, 0], [42, -74, 0.5]] as const)
    .map(([x, y, turn]) => chalkLine([x - 4 * Math.cos(turn), y - 4 * Math.sin(turn)], [x + 4 * Math.cos(turn), y + 4 * Math.sin(turn)])),
];

/**
 * An orbit around a focus of its ellipse, with the equal areas that it sweeps in equal times. The sector
 * near the sun spans `2 * nearHalf`, which gives it the same area as the narrow sector far from the sun.
 */
const orbitSketch: readonly ChalkStroke[] = ((): ChalkStroke[] => {
  const reach = 58;
  const height = 34;
  const nearHalf = 1.07;
  const orbit = (angle: number): Point => [reach * Math.cos(angle), height * Math.sin(angle)];
  const sun: Point = [-Math.sqrt(reach ** 2 - height ** 2), 0];
  const planetAngle = -0.35;
  const planet = orbit(planetAngle);
  // The velocity is tangent to the orbit.
  const ahead: Point = [planet[0] + 0.85 * reach * Math.sin(planetAngle), planet[1] - 0.85 * height * Math.cos(planetAngle)];
  return [
    chalkCurve(20, (way) => orbit(2 * Math.PI * way)),
    chalkCircle(sun, 3.5),
    ...[planetAngle, 0.05, Math.PI - nearHalf, Math.PI + nearHalf].map((angle) => chalkLine(sun, orbit(angle))),
    ...chalkArrow(planet, ahead),
    ...chalkLabel("v", 46, -40),
    ...chalkLabel("r", 0, -12),
  ];
})();

/** The width of the working on the board, which repeats to the far left. */
const BOARD_WIDTH = 820;

/** Writing on the board: where its baseline starts, its size, and its tilt in radians. */
interface BoardPlace {
  strokes: readonly ChalkStroke[];
  x: number;
  y: number;
  size?: number;
  tilt?: number;
}

/** The chalk of some places on the board as one path, repeated across the whole width. */
function chalkPath(places: readonly BoardPlace[]): string {
  let d = "";
  for (const { strokes, x, y, size = 1, tilt = 0 } of places) {
    const cos = Math.cos(tilt) * size;
    const sin = Math.sin(tilt) * size;
    for (let left = x; left > FAR_LEFT; left -= BOARD_WIDTH) {
      for (const { points, curved } of strokes) {
        const placed = points.map(([across, down]): Point => [left + across * cos - down * sin, y + across * sin + down * cos]);
        d += curved ? smoothLine(placed) : polyline(placed);
      }
    }
  }
  return d;
}

/**
 * The working of many sciences on a blackboard, fainter toward the top. Each arrow is a true relation, and
 * nothing stands alone:
 *
 * - A pendulum gives its equation of motion, the solution, and its plot.
 * - The Schrödinger equation explains the bonds of a molecule.
 * - The entropy of a gas has the same form as the entropy of information.
 * - The Fourier series is behind the uncertainty of position and momentum.
 * - A population that outgrows its resources drives the evolution of species.
 * - Gravity gives the orbit of a planet.
 * - The load in a bridge gives the stress in its bars, and stress strains the material until it breaks.
 */
function blackboard(): QuickNoteBackgroundShape[] {
  const fresh: BoardPlace[] = [
    { strokes: pendulumSketch, x: 172, y: 158, size: 0.98 },
    { strokes: chalkLink([205, 176], [226, 160], [248, 176]), x: 0, y: 0 },
    { strokes: formula(angleRate([3.5, 9.5]), "+2λ", angleRate([6.5]), "+", fraction("g", "L"), "θ=0").strokes, x: 255, y: 189, size: 0.88, tilt: -0.03 },
    { strokes: swingPlot, x: 244, y: 282, size: 1.02 },
    { strokes: formula("iħ", fraction("∂ψ", "∂t"), "=Ĥψ").strokes, x: 4, y: 272, size: 1.08, tilt: -0.03 },
    { strokes: treeSketch, x: -52, y: 288, size: 1.05 },
    { strokes: orbitSketch, x: -168, y: 250, size: 0.95, tilt: -0.12 },
    { strokes: trussSketch, x: -410, y: 264, size: 0.95 },
  ];
  const older: BoardPlace[] = [
    { strokes: chalkLink([384, 178], [398, 156], [382, 134]), x: 0, y: 0 },
    { strokes: formula("θ=Ae", raised("-λt"), "cosωt").strokes, x: 246, y: 130, size: 0.85, tilt: -0.03 },
    { strokes: chalkLink([122, 238], [136, 222], [116, 206]), x: 0, y: 0 },
    { strokes: caffeineSketch, x: 66, y: 180, size: 1.1 },
    { strokes: formula(fraction("dN", "dt"), "=rN(1-", fraction("N", "K"), ")").strokes, x: -108, y: 162, size: 0.74, tilt: -0.02 },
    { strokes: chalkLink([-62, 178], [-68, 188], [-59, 198]), x: 0, y: 0 },
    { strokes: formula("F=G", fraction(formula("m", lowered("1"), "m", lowered("2")), formula("r", raised("2")))).strokes, x: -228, y: 166, size: 0.86, tilt: -0.02 },
    { strokes: chalkLink([-190, 180], [-202, 192], [-194, 208]), x: 0, y: 0 },
    { strokes: formula("σ=", fraction("F", "A")).strokes, x: -404, y: 176, size: 0.95, tilt: -0.02 },
    { strokes: chalkLink([-398, 232], [-408, 214], [-396, 196]), x: 0, y: 0 },
    { strokes: chalkLink([-352, 170], [-340, 158], [-326, 164]), x: 0, y: 0 },
    { strokes: stressPlot, x: -314, y: 188 },
  ];
  const fading: BoardPlace[] = [
    { strokes: chalkSigns("S=k log W").strokes, x: 150, y: 88, size: 0.85, tilt: -0.02 },
    { strokes: chalkLink([242, 80], [256, 72], [270, 79]), x: 0, y: 0 },
    { strokes: chalkSigns("H=-Σp log p").strokes, x: 276, y: 84, size: 0.85, tilt: -0.02 },
    { strokes: formula("f(x)=Σc", lowered("n"), "e", raised("inx")).strokes, x: -150, y: 108, size: 0.85, tilt: -0.02 },
    { strokes: chalkLink([-26, 100], [-12, 92], [2, 100]), x: 0, y: 0 },
    { strokes: formula("ΔxΔp≥", fraction("ħ", "2")).strokes, x: 12, y: 110, size: 0.85, tilt: 0.02 },
  ];
  return [
    { d: chalkPath(fading), tone: 0.12, stroke: 1.8 },
    { d: chalkPath(older), tone: 0.17, stroke: 1.9 },
    { d: chalkPath(fresh), tone: 0.22, stroke: 2 },
  ];
}

export const QUICK_NOTE_BACKGROUND_ART: Readonly<Record<QuickNoteBackground, QuickNoteBackgroundScene>> = Object.freeze({
  clouds: {
    focus: { x: 196, y: 104, size: 196 },
    shapes: [
      { d: cloudLayer([[330, 128, 62], [196, 156, 78]], 372), tone: 0.07 },
      { d: cloudLayer([[262, 206, 116], [112, 228, 96]], 344), tone: 0.11 },
      { d: cloudLayer([[300, 280, 138], [176, 290, 110], [28, 276, 122]], 418), tone: 0.16 },
    ],
  },
  leaves: {
    focus: { x: 204, y: 104, size: 196 },
    shapes: foliage(),
  },
  stars: {
    focus: { x: 210, y: 60, size: 180 },
    shapes: [
      { d: "M325 87.5A26 26 0 1 0 325 132.5A24 24 0 0 1 325 87.5Z", tone: 0.15 },
      {
        d: `${sparkle(236, 100, 9)}${sparkle(372, 176, 8)}${sparkle(270, 178, 7)}${sparkle(176, 150, 7)}${sparkle(206, 66, 6)}${sparkle(350, 64, 6.5)}${sparkle(392, 118, 6)}${sparkle(232, 148, 5.5)}${sparkle(136, 196, 6)}${sparkle(318, 200, 6)}${sparkle(284, 72, 5.5)}`,
        tone: 0.17,
      },
      { d: ground([246, 236, 250, 240], 180, [[40, 244], [140, 238], [240, 226], [330, 214], [450, 220]]), tone: 0.09 },
      { d: ground([274, 266, 278], 150, [[60, 272], [170, 268], [280, 258], [370, 262], [450, 256]]), tone: 0.19 },
    ],
  },
  mountains: {
    focus: { x: 200, y: 60, size: 200 },
    shapes: [
      { d: circle(214, 112, 20), tone: 0.09 },
      { d: ridge([232, 206, 238, 216], 96, [[20, 232], [72, 196], [108, 216], [168, 162], [206, 196], [238, 178], [312, 96], [372, 156], [400, 140], [460, 200]]), tone: 0.08 },
      { d: ridge([256, 236, 260, 242], 110, [[40, 256], [104, 222], [150, 242], [212, 204], [262, 238], [338, 176], [400, 222], [460, 240]]), tone: 0.16 },
      { d: ground([278, 270, 282], 150, [[60, 276], [170, 272], [270, 264], [360, 256], [450, 262]]), tone: 0.25 },
    ],
  },
  beach: {
    focus: { x: 200, y: 100, size: 200 },
    shapes: [
      { d: "M214 210A36 36 0 0 1 286 210Z", tone: 0.1 },
      { d: surface(210), tone: 0.08 },
      { d: "M117 205v-40l-22 40ZM121 205v-48l20 48Z", tone: 0.13 },
      { d: "M96 210h44l-8 10h-28Z", tone: 0.2 },
      { d: ground([292, 288, 294], 200, [[0, 290], [110, 284], [220, 268], [320, 252], [450, 244]]), tone: 0.19 },
      { d: `${leaf(334, 158, -170, 62, 15)}${leaf(334, 158, -72, 50, 14)}${leaf(334, 158, 22, 54, 14)}`, tone: 0.14 },
      { d: "M352 262C356 226 350 190 334 158", tone: 0.26, stroke: 7 },
      { d: `${leaf(334, 158, -128, 58, 15)}${leaf(334, 158, -24, 56, 15)}${leaf(334, 158, 160, 50, 13)}`, tone: 0.21 },
    ],
  },
  city: {
    focus: { x: 196, y: 96, size: 204 },
    shapes: [
      { d: cityBack.map(buildingBody).join(""), tone: 0.08 },
      { d: cityFront.filter((_, index) => index % 2 === 0).map(buildingBody).join(""), tone: 0.18 },
      { d: cityFront.filter((_, index) => index % 2 === 1).map(buildingBody).join(""), tone: 0.22 },
      { d: cityFront.map(buildingWindows).join(""), tone: 0.13 },
    ],
  },
  food: {
    focus: { x: 118, y: 32, size: 262 },
    shapes: [
      { d: surface(276), tone: 0.065 },
      { d: rect(144, 84, 214, 122), tone: 0.09 },
      { d: smoothLine([[322, 150], [317, 141], [324, 131], [318, 121], [322, 111]]) + smoothLine([[338, 150], [333, 141], [340, 131], [334, 121], [338, 111]]), tone: 0.04, stroke: 7 },
      // The cat chef, with a round belly under its scarf.
      { d: "M190 206C186 182 206 164 249 164S312 182 308 206Z", tone: 0.155 },
      { d: "M218 206C216 188 228 178 249 178S282 188 280 206Z", tone: 0.09 },
      { d: "M219 170Q249 188 279 170L280 177Q266 186 254 187L260 198H238L244 187Q232 186 218 177Z", tone: 0.24 },
      { d: "M210 158C208 150 213 143 216 138C215 133 216 128 218 123Q220 120 223 122L235 131Q249 127 263 131L275 122Q278 120 280 123C282 128 283 133 282 138C285 143 290 150 288 158C286 173 268 179 249 179S212 173 210 158Z", tone: 0.14 },
      { d: "M221 135L221 128L229 133ZM277 135L277 128L269 133Z", tone: 0.21 },
      { d: "M241 153Q235.5 146.5 230 153M268 153Q262.5 146.5 257 153", tone: 0.3, stroke: 2.6 },
      { d: "M245.5 158H252.5L249 162Z", tone: 0.3 },
      { d: "M241.5 164Q245.5 169 249 164Q252.5 169 256.5 164", tone: 0.26, stroke: 2 },
      { d: "M219 159L207 157M219 164L208 167M279 159L291 157M279 164L290 167", tone: 0.21, stroke: 1.6 },
      { d: ellipse(227, 161, 5, 3) + ellipse(271, 161, 5, 3), tone: 0.195 },
      { d: "M236 128C225 125 225 111 237 111C240 101 258 101 261 111C273 111 273 125 262 128Z", tone: 0.01 },
      { d: "M236 126Q249 122 262 126V133Q249 129 236 133Z", tone: 0.2 },
      // The tall stock pot, with noodle baskets hanging in it by their handles.
      { d: "M322 152L318 128M336 152L340 128", tone: 0.24, stroke: 3.4 },
      { d: roundRect(311, 156, 37, 50, 4), tone: 0.19 },
      { d: roundRect(308, 150, 43, 7, 3), tone: 0.25 },
      { d: "M313 178H346", tone: 0.15, stroke: 2.4 },
      // A bowl of ramen: seaweed, noodles, half an egg, and a slice of fish cake, with chopsticks over the rim.
      { d: polygon([[297, 158], [309, 160], [307, 184], [295, 184]]) + polygon([[310, 162], [320, 166], [314, 186], [306, 184]]), tone: 0.32 },
      { d: ellipse(294, 182, 29, 7), tone: 0.27 },
      { d: ellipse(294, 182, 25.5, 5), tone: 0.13 },
      { d: "M271 182Q276 175 281 181Q286 174 291 181Q295 176 299 182Q290 187 283 186.5Q274 186 271 182Z", tone: 0.04 },
      { d: ellipse(286, 177, 8, 6), tone: 0.03 },
      { d: ellipse(286, 177.5, 4.4, 3.4), tone: 0.2 },
      { d: circle(302, 178, 6.5), tone: 0.03 },
      { d: "M302 178C303 176 305 177.5 304.5 179.5C303.5 182 299 181.5 298.5 178C298.5 174.5 302 173 304.5 174", tone: 0.24, stroke: 1.5 },
      { d: "M265 183C272 191 316 191 323 183C322 194 315 201 306 203V206H282V203C273 201 266 194 265 183Z", tone: 0.27 },
      { d: "M270 194C281 199 307 199 318 194", tone: 0.12, stroke: 2.4 },
      // The stall.
      { d: rect(144, 84, 7, 192) + rect(351, 84, 7, 192), tone: 0.2 },
      { d: rect(144, 214, 214, 62), tone: 0.12 },
      { d: [180, 216, 251, 286, 322].map((x) => `M${x} 215V276`).join(""), tone: 0.155, stroke: 2 },
      { d: roundRect(132, 204, 238, 11, 4), tone: 0.21 },
      { d: STALL_CURTAINS.map((x) => `M${x + 1} 86H${x + 39}V105Q${x + 20} 110 ${x + 1} 105Z`).join(""), tone: 0.15 },
      { d: STALL_CURTAINS.map((x) => circle(x + 20, 96, 5.5)).join(""), tone: 0.06 },
      { d: "M144 40H358C366 58 376 72 388 80V86H114V80C126 72 136 58 144 40Z", tone: 0.18 },
      { d: roofSlats, tone: 0.14, stroke: 2 },
      { d: roundRect(136, 35, 230, 8, 4) + roundRect(108, 80, 286, 8, 3), tone: 0.24 },
      { d: STALL_LANTERNS.map((x) => `M${x} 88V104`).join(""), tone: 0.2, stroke: 2 },
      { d: STALL_LANTERNS.map((x) => ellipse(x, 122, 14, 18)).join(""), tone: 0.1 },
      { d: STALL_LANTERNS.flatMap((x) => [114, 122, 130].map((y) => `M${x - 12} ${y}Q${x} ${y + 3} ${x + 12} ${y}`)).join(""), tone: 0.16, stroke: 1.8 },
      { d: STALL_LANTERNS.map((x) => roundRect(x - 7, 102, 14, 5, 2) + roundRect(x - 7, 137, 14, 5, 2)).join(""), tone: 0.24 },
      // The stools and the waiting cat.
      { d: STALL_STOOLS.map((x) => `M${x - 15} 270H${x + 15}`).join(""), tone: 0.24, stroke: 4 },
      { d: STALL_STOOLS.map(stoolLegs).join(""), tone: 0.24 },
      { d: STALL_STOOLS.map((x) => roundRect(x - 24, 240, 48, 8, 4)).join(""), tone: 0.24 },
      { d: "M192 184C208 186 217 210 215 241H169C167 210 176 186 192 184Z", tone: 0.31 },
      { d: "M172 186C171 178 172 170 174 162Q175 160 177 162L185 170Q192 168 199 170L207 162Q209 160 210 162C212 170 213 178 212 186C209 200 175 200 172 186Z", tone: 0.31 },
      { d: "M208 237C223 239 226 250 221 260C217 268 221 275 228 272", tone: 0.31, stroke: 6 },
    ],
  },
  writing: {
    focus: { x: 160, y: 96, size: 204 },
    shapes: [
      { d: seaWater(SEA_SWELLS.far), tone: 0.035 },
      { d: seaWords(SEA_SWELLS.far, "nothing particular", 20, 0.58, 18), tone: 0.12, stroke: 1.2 },
      { d: seaWater(SEA_SWELLS.middle), tone: 0.065 },
      { d: seaWords(SEA_SWELLS.middle, "I thought I would", 0, 0.68, 20.5), tone: 0.16, stroke: 1.4 },
      // The boat: its sail, then its hull, each with a side in the shade.
      { d: boatFold([-34, -34], [0, -92], [34, -34]), tone: 0.13 },
      { d: boatFold([0, -92], [34, -34], [0, -34]), tone: 0.19 },
      { d: boatFold([-84, -46], [-34, -34], [0, -40], [34, -34], [84, -46], [54, 14], [-54, 14]), tone: 0.16 },
      { d: boatFold([0, -40], [34, -34], [84, -46], [54, 14], [0, 14]), tone: 0.225 },
      { d: boatWriting, tone: 0.27, stroke: 1.3 },
      { d: seaWater(SEA_SWELLS.near), tone: 0.1 },
      { d: seaWords(SEA_SWELLS.near, "Call me Ishmael", 14, 0.9, 27.5), tone: 0.23, stroke: 1.7 },
    ],
  },
  study: {
    focus: { x: 176, y: 88, size: 212 },
    shapes: [
      ...bookShelf(),
      { d: surface(SHELF_TOP), tone: 0.2 },
      // The owl on the pile, with its wings at rest.
      { d: "M253.3 207C239.6 185.5 243 156.3 255 140.8C251.6 133 250.7 125.3 251.6 117.6C259.3 121.9 266.2 125.3 273.1 126.2Q286 122.7 298.9 126.2C305.8 125.3 312.7 121.9 320.4 117.6C321.3 125.3 320.4 133 317 140.8C329 156.3 332.4 185.5 318.7 207Z", tone: 0.2 },
      { d: "M261.9 207C253.3 185.5 263.6 166.6 286 166.6S318.7 185.5 310.1 207Z", tone: 0.1 },
      { d: [[275.7, 174], [286, 174], [296.3, 174], [270.5, 180.5], [280.8, 180.5], [291.2, 180.5], [301.5, 180.5]].map(([x, y]) => `M${fixed(x - 3.9)} ${y}Q${x} ${fixed(y + 4.3)} ${fixed(x + 3.9)} ${y}`).join(""), tone: 0.18, stroke: 1.9 },
      { d: "M253.3 156.3C241.3 168.3 239.6 190.7 250.7 207C261.9 199.3 264.5 175.2 253.3 156.3ZM318.7 156.3C330.7 168.3 332.4 190.7 321.3 207C310.1 199.3 307.5 175.2 318.7 156.3Z", tone: 0.26 },
      { d: ellipse(271.4, 146.8, 15.5, 16.3) + ellipse(300.6, 146.8, 15.5, 16.3), tone: 0.09 },
      { d: circle(271.4, 147.7, 11.2) + circle(300.6, 147.7, 11.2), tone: 0.33, stroke: 2.4 },
      { d: "M282.6 145.1Q286 142.5 289.4 145.1M266.2 148.5Q271.4 153.7 276.6 148.5M295.4 148.5Q300.6 153.7 305.8 148.5", tone: 0.33, stroke: 2.4 },
      { d: "M281.7 155.4H290.3L286 164Z", tone: 0.32 },
      // The open book in front of it.
      { d: "M286 188.5C277.4 182.4 265.4 181.6 255 184.2V207H317V184.2C306.6 181.6 294.6 182.4 286 188.5Z", tone: 0.31 },
      { d: "M286 189.5V205.5", tone: 0.18, stroke: 1.9 },
    ],
  },
  science: {
    focus: { x: 222, y: 134, size: 166 },
    shapes: blackboard(),
  },
  art: {
    focus: { x: 122, y: 14, size: 272 },
    shapes: [
      { d: surface(246), tone: 0.075 },
      ...stillLife.map(({ outlines, behind }) => ({ d: outlines.map(polygon).join(""), tone: behind })),
      { d: "M178 240L160 304M234 240L252 304", tone: 0.23, stroke: 5.5 },
      { d: `${rect(203, 12, 6, BOTTOM)}${roundRect(195, 27, 22, 9, 2.5)}`, tone: 0.23 },
      { d: rect(CANVAS.left - 2.5, CANVAS.top - 2.5, CANVAS.right - CANVAS.left + 5, CANVAS.bottom - CANVAS.top + 5), tone: 0.01 },
      { d: rect(CANVAS.left, CANVAS.top, CANVAS.right - CANVAS.left, CANVAS.bottom - CANVAS.top), tone: 0.045 },
      ...stillLife.map(({ outlines, painted }) => ({
        d: outlines.map(onCanvas).filter((outline) => outline.length > 0).map(polygon).join(""),
        tone: painted,
      })),
      { d: roundRect(CANVAS.left + 4, CANVAS.bottom + 2.5, CANVAS.right - CANVAS.left - 8, 7.5, 2.5), tone: 0.23 },
    ],
  },
  mind: {
    focus: { x: 122, y: 76, size: 224 },
    shapes: [
      { d: circle(MIND_MIDDLE[0], MIND_MIDDLE[1], MIND_HALO), tone: 0.05 },
      ...thoughtTrail(24, 0.33, 0.15),
      { d: profileHead(MIND_HEAD.x, MIND_HEAD.base, MIND_HEAD.scale, -1), tone: 0.19 },
      { d: thoughtKnot, tone: 0.33, stroke: 2.4 },
    ],
  },
  music: {
    focus: { x: 210, y: 110, size: 180 },
    shapes: [
      {
        d: [0, 1, 2, 3, 4].map((line) => smoothLine(waveGuide(214 + line * 13, 9, 150, 30))).join(""),
        tone: 0.11,
        stroke: 1.6,
      },
      { d: `${note(292, 232, 78)}${note(348, 214, 78)}M299.7 154l58.8 -18v14l-58.8 18Z`, tone: 0.2 },
      { d: `${note(206, 250, 60)}M213.4 190c14 6 22 16 18 32c-2 -10 -8 -16 -18 -18Z`, tone: 0.17 },
      { d: note(132, 238, 56), tone: 0.15 },
    ],
  },
  confetti: {
    focus: { x: 200, y: 96, size: 200 },
    shapes: [
      { d: "M300 192q6 50 -8 112M352 220q-10 40 -22 84M262 230q14 36 22 74", tone: 0.12, stroke: 1.6 },
      { d: balloon(262, 196, 24, 29), tone: 0.1 },
      { d: balloon(300, 150, 30, 36), tone: 0.13 },
      { d: balloon(352, 182, 26, 32), tone: 0.16 },
      {
        d: `${circle(196, 132, 4)}${circle(384, 104, 3.4)}${circle(150, 244, 3.6)}${circle(222, 276, 3)}M232 88l9 5l-4 7l-9 -5ZM172 196l8 -6l5 6l-8 6ZM366 262l9 4l-3 7l-9 -4ZM116 280l8 -5l4 6l-8 5Z`,
        tone: 0.13,
      },
      { d: "M206 226q8 -8 16 0M340 76q8 -8 16 0M96 216q8 -8 16 0M388 222q6 8 0 16", tone: 0.13, stroke: 2.4 },
    ],
  },
});
