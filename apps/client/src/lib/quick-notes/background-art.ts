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

const PATH_COMMAND = /([MLHVQCSTAZmlhvqcstaz])([^MLHVQCSTAZmlhvqcstaz]*)/g;
const PATH_NUMBER = /-?\d*\.?\d+/g;
/** How many numbers one segment of each path command takes. */
const SEGMENT_SIZE: Readonly<Record<string, number>> = { m: 2, l: 2, t: 2, h: 1, v: 1, q: 4, s: 4, c: 6, a: 7 };

/**
 * Path data drawn around its own origin, placed in the scene: scaled, turned clockwise by `angle`
 * degrees, then moved so its origin lands on the given point. An object is drawn upright once and
 * placed leaning wherever a scene needs it.
 */
function place(d: string, x: number, y: number, angle = 0, scale = 1): string {
  const cos = Math.cos(radians(angle)) * scale;
  const sin = Math.sin(radians(angle)) * scale;
  const turned = (px: number, py: number): string => `${fixed(px * cos - py * sin)} ${fixed(px * sin + py * cos)}`;
  const moved = (px: number, py: number): string => `${fixed(x + px * cos - py * sin)} ${fixed(y + px * sin + py * cos)}`;
  let currentX = 0;
  let currentY = 0;
  let startX = 0;
  let startY = 0;
  let placed = "";
  for (const [, command, body] of d.matchAll(PATH_COMMAND)) {
    const key = command.toLowerCase();
    const absolute = command !== key;
    if (key === "z") {
      placed += "Z";
      currentX = startX;
      currentY = startY;
      continue;
    }
    const numbers = (body.match(PATH_NUMBER) ?? []).map(Number);
    const size = SEGMENT_SIZE[key];
    const point = absolute ? moved : turned;
    for (let index = 0; index + size <= numbers.length; index += size) {
      const segment = numbers.slice(index, index + size);
      let endX = segment[size - 2];
      let endY = segment[size - 1];
      if (key === "h") {
        endX = segment[0];
        endY = absolute ? currentY : 0;
        placed += `${absolute ? "L" : "l"}${point(endX, endY)}`;
      } else if (key === "v") {
        endX = absolute ? currentX : 0;
        endY = segment[0];
        placed += `${absolute ? "L" : "l"}${point(endX, endY)}`;
      } else if (key === "a") {
        placed += `${command}${fixed(segment[0] * scale)} ${fixed(segment[1] * scale)} ${fixed(segment[2] + angle)} ${segment[3]} ${segment[4]} ${point(endX, endY)}`;
      } else {
        const pairs: string[] = [];
        for (let pair = 0; pair < size; pair += 2) pairs.push(point(segment[pair], segment[pair + 1]));
        const letter = key === "m" && index > 0 ? (absolute ? "L" : "l") : command;
        placed += `${letter}${pairs.join(" ")}`;
      }
      currentX = absolute ? endX : currentX + endX;
      currentY = absolute ? endY : currentY + endY;
      if (key === "m" && index === 0) {
        startX = currentX;
        startY = currentY;
      }
    }
  }
  return placed;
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

/** A lying book seen from its long side: cover, page block, and bands on the spine, which sits at the given end. */
function book(left: number, top: number, width: number, height: number, spine: "left" | "right"): { cover: string; pages: string; bands: string } {
  const pagesLeft = spine === "left" ? left + 14 : left;
  const bandX = spine === "left" ? left + 5 : left + width - 9;
  return {
    cover: roundRect(left, top, width, height, 3.5),
    pages: `${rect(pagesLeft, top + 4.5, width - 14, height - 9)}`,
    bands: `${rect(bandX, top, 4, height)}${rect(spine === "left" ? left + 26 : left + width - 34, top + height / 2 - 1.5, 8, 3)}`,
  };
}

const bookLow = book(226, 226, 152, 30, "left");
const bookMid = book(238, 200, 128, 26, "right");
const bookTop = book(230, 176, 138, 24, "left");

/** Orbits of an atom: one flat ellipse turned three ways. */
function orbits(cx: number, cy: number, rx: number, ry: number): string {
  return [0, 60, 120].map((turn) => ellipse(cx, cy, rx, ry, turn)).join("");
}

/** A test tube hanging from its lip at `top`, and the liquid in it from `level` down. */
function testTube(x: number, top: number, bottom: number, level: number): { glass: string; liquid: string } {
  const tube = (from: number): string => `M${x} ${from}V${bottom - 8}a8 8 0 0 0 16 0V${from}Z`;
  return { glass: `${tube(top)}${roundRect(x - 2.5, top - 3, 21, 5, 2.5)}`, liquid: tube(level) };
}

/** An apple of the given size standing on (x, y), without its stem. */
function apple(x: number, y: number, size: number): string {
  return `${circle(x - size * 0.45, y - size, size)}${circle(x + size * 0.45, y - size, size)}`;
}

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

const tubes = [testTube(160, 178, 242, 206), testTube(182, 178, 242, 218), testTube(204, 178, 242, 196)];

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

/** Half the width of the market bag in the groceries scene at its mouth and belly, and how far down its belly is. */
const BAG_MOUTH_REACH = 68;
const BAG_BELLY_REACH = 105;
const BAG_BELLY = 88;

/** The net bag of the groceries scene, which hangs from its mouth to a wide belly and settles on the table. */
const BAG: RoundVessel = {
  mouth: [260, 141],
  height: 134,
  tilt: 0.09,
  reachAt: (down) => down < BAG_BELLY
    ? eased(BAG_MOUTH_REACH, BAG_BELLY_REACH, down / BAG_BELLY)
    : BAG_BELLY_REACH * (1 - ((down - BAG_BELLY) / 48) ** 2.6) ** (1 / 2.6),
};

/** The tone of the bag where nothing in it shows, which also parts the groceries from each other. */
const BAG_TONE = 0.1;

/** How many meshes the net has from its front to its side, how far its strings turn on their way down, and their points. */
const NET_MESHES = 4;
const NET_TWIST = 1.2;
const NET_STRING_STEPS = 14;

/** The strings of the net over the visible side of the bag, which wind down it both ways. */
function netStrings(): string {
  const side = Math.PI / 2;
  const mesh = side / NET_MESHES;
  let strings = "";
  for (let start = -side - Math.floor(NET_TWIST / mesh) * mesh; start < side - mesh / 2; start += mesh) {
    const from = Math.max(0, (-side - start) / NET_TWIST);
    const to = Math.min(1, (side - start) / NET_TWIST);
    for (const winding of [-1, 1]) {
      strings += smoothLine(Array.from({ length: NET_STRING_STEPS + 1 }, (_, step) => {
        const way = from + (to - from) * step / NET_STRING_STEPS;
        return onVessel(BAG, winding * (start + NET_TWIST * way), BAG.height * way);
      }));
    }
  }
  return strings;
}

const APPLE: readonly Point[] = [
  [0, -20], [0, -20], [12, -27], [27, -20], [28, 2], [17, 24], [6, 26],
  [0, 23], [-6, 26], [-17, 24], [-28, 2], [-27, -20], [-12, -27],
];
const PEAR: readonly Point[] = [
  [0, -38], [10, -36], [13, -20], [17, -8], [28, 6], [27, 24], [12, 32],
  [-12, 32], [-27, 24], [-28, 6], [-17, -8], [-13, -20], [-10, -36],
];
const LEMON: readonly Point[] = [
  [-34, 0], [-28, -6], [-18, -20], [0, -25], [18, -20], [28, -6],
  [34, 0], [28, 6], [18, 20], [0, 25], [-18, 20], [-28, 6],
];
const ORANGE: readonly Point[] = [[0, -31], [22, -22], [31, 0], [22, 22], [0, 31], [-22, 22], [-31, 0], [-22, -22]];
const AUBERGINE: readonly Point[] = [
  [-8, -46], [8, -46], [17, -26], [25, 2], [26, 30], [12, 46], [-12, 46], [-26, 30], [-25, 2], [-17, -26],
];

/** The groceries inside the net bag from back to front. */
const GROCERIES: readonly (Placement & { outline: readonly Point[]; tone: number })[] = [
  { outline: LEMON, x: 209, y: 182, lean: -42, size: 0.92, tone: 0.15 },
  { outline: ORANGE, x: 312, y: 181, lean: 0, size: 0.88, tone: 0.17 },
  { outline: PEAR, x: 187, y: 226, lean: 10, size: 0.9, tone: 0.2 },
  { outline: PEAR, x: 333, y: 226, lean: -10, size: 0.9, tone: 0.15 },
  { outline: AUBERGINE, x: 260, y: 208, lean: 82, size: 0.98, tone: 0.23 },
  { outline: ORANGE, x: 225, y: 247, lean: 0, size: 0.82, tone: 0.16 },
  { outline: LEMON, x: 272, y: 252, lean: 10, size: 0.86, tone: 0.2 },
  { outline: ORANGE, x: 314, y: 249, lean: 0, size: 0.72, tone: 0.17 },
];

const bagRim = smoothLine(Array.from({ length: VESSEL_RING_STEPS + 1 }, (_, step) => onVessel(BAG, Math.PI * (step / VESSEL_RING_STEPS - 0.5), 1)));

/**
 * The see-through pot of the cooking scene. Its soup is a small sea: mushrooms drift in it like jellyfish on noodle
 * tentacles, carrots swim, herbs grow like seaweed, and pasta shells and peas lie on the bottom.
 */
const POT = { left: 142, right: 362, rim: 96, soup: 116, bottom: 250, corner: 34 } as const;

/** The inside of the pot from a height down to its bottom. */
function potBelow(top: number): string {
  const { left, right, bottom, corner } = POT;
  return `M${left} ${top}V${bottom - corner}Q${left} ${bottom} ${left + corner} ${bottom}H${right - corner}Q${right} ${bottom} ${right} ${bottom - corner}V${top}Z`;
}

/** A part of the pot's lid, drawn flat around the middle of its edge and placed resting on the left of the rim. */
function onLid(d: string): string {
  return place(d, 248, 73, -10);
}

const MUSHROOM_CAP: readonly Point[] = [[-34, 4], [-32, -12], [-18, -28], [0, -33], [18, -28], [32, -12], [34, 4], [22, 9], [0, 11], [-22, 9]];
const MUSHROOM_GILLS: readonly Point[] = [[-28, 5], [-14, 1], [0, 0], [14, 1], [28, 5], [14, 10], [0, 11], [-14, 10]];
const MUSHROOM_STEM: readonly Point[] = [[-9, 6], [9, 6], [8, 18], [11, 28], [0, 32], [-11, 28], [-8, 18]];

/** The noodles under a mushroom: where each hangs from, its length, and where in its wave it starts. */
const NOODLES = [
  { x: -23, length: 46, phase: 0 },
  { x: -13, length: 60, phase: 1 },
  { x: 13, length: 58, phase: 0.4 },
  { x: 23, length: 44, phase: 1.4 },
] as const;
const NOODLE_STEPS = 8;

/** A mushroom that drifts like a jellyfish, with its cap in the given tone. */
function jellyMushroom(placement: Placement, tone: number): QuickNoteBackgroundShape[] {
  const noodles = NOODLES.map(({ x, length, phase }) => smoothLine(placedPoints(
    placement,
    Array.from({ length: NOODLE_STEPS + 1 }, (_, step) => [x + 4.5 * Math.sin(step * 1.05 + phase), 8 + length * step / NOODLE_STEPS]),
  )));
  return [
    { d: noodles.join(""), tone: tone - 0.06, stroke: fixed(3 * Math.sqrt(placement.size)) },
    { d: polygon(placedOutline(placement, MUSHROOM_STEM)), tone: tone - 0.07 },
    { d: polygon(placedOutline(placement, MUSHROOM_CAP)), tone },
    { d: polygon(placedOutline(placement, MUSHROOM_GILLS)), tone: tone - 0.1 },
  ];
}

/** A carrot lying with its tip to the left, and the creases across it. */
const CARROT: readonly Point[] = [[-46, 1], [-30, -7], [-8, -12], [14, -14], [24, -9], [26, 0], [24, 9], [14, 14], [-8, 12], [-30, 8]];
const CARROT_CREASES: readonly (readonly Point[])[] = [[[-4, -11], [-2, -4]], [[9, 13], [7, 5]], [[14, -13], [12, -6]]];

/** A carrot that swims to the left like a fish, with its greens as the tail. */
function carrotFish(placement: Placement, tone: number): QuickNoteBackgroundShape[] {
  const { lean, size } = placement;
  const [[tailX, tailY], [eyeX, eyeY]] = placedPoints(placement, [[22, 0], [-24, -2]]);
  const green = (angle: number, length: number, width: number): string => leaf(tailX, tailY, angle + lean, length * size, width * size);
  return [
    { d: `${green(-38, 32, 11)}${green(38, 32, 11)}`, tone: tone - 0.045 },
    { d: green(0, 26, 10), tone: tone - 0.015 },
    { d: polygon(placedOutline(placement, CARROT)), tone },
    { d: CARROT_CREASES.map((crease) => polyline(placedPoints(placement, crease))).join(""), tone: tone + 0.08, stroke: fixed(2 * size) },
    { d: circle(eyeX, eyeY, 2 * size), tone: 0.04 },
  ];
}

const PASTA_SHELL: readonly Point[] = [[0, 9], [-6, 8], [-17, 2], [-18, -8], [-9, -15], [0, -17], [9, -15], [18, -8], [17, 2], [6, 8]];

/** A pasta shell lying on the bottom of the pot, with its ridges fanning out. */
function pastaShell(placement: Placement, tone: number): QuickNoteBackgroundShape[] {
  const ridges = [-11, -5.5, 0, 5.5, 11].map((x) => polyline(placedPoints(placement, [[x * 0.25, 5], [x, Math.abs(x) * 0.25 - 11]])));
  return [
    { d: polygon(placedOutline(placement, PASTA_SHELL)), tone },
    { d: ridges.join(""), tone: tone - 0.08, stroke: fixed(1.7 * placement.size) },
  ];
}

const potHerbs = [sprig([176, 249], [158, 200], [178, 138], 8, 19), sprig([334, 249], [354, 206], [336, 158], 7, 18)];

/** The flames under the pot, tall and short by turns. */
const flames = Array.from({ length: 8 }, (_, index) => (
  place("M0 0C-9 -3 -8 -10 0 -19C8 -10 9 -3 0 0Z", 189 + index * 18, 271, 0, index % 2 === 0 ? 1 : 0.8)
));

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
      { d: circle(214, 88, 17), tone: 0.09 },
      { d: cityBack.map(buildingBody).join(""), tone: 0.08 },
      { d: cityFront.filter((_, index) => index % 2 === 0).map(buildingBody).join(""), tone: 0.18 },
      { d: cityFront.filter((_, index) => index % 2 === 1).map(buildingBody).join(""), tone: 0.22 },
      { d: cityFront.map(buildingWindows).join(""), tone: 0.13 },
    ],
  },
  food: {
    focus: { x: 112, y: 6, size: 280 },
    shapes: [
      { d: surface(268), tone: 0.065 },
      { d: flames.join(""), tone: 0.16 },
      { d: roundRect(176, 267, 152, 7, 3), tone: 0.24 },
      { d: "M144 124H128Q118 124 118 134.5T128 145H144M360 124H376Q386 124 386 134.5T376 145H360", tone: 0.21, stroke: 7 },
      { d: potBelow(POT.rim), tone: 0.045 },
      { d: potBelow(POT.soup), tone: 0.105 },
      { d: ellipse(252, POT.soup, 110, 6), tone: 0.07 },
      { d: potHerbs.map((herb) => herb.stem).join(""), tone: 0.165, stroke: 2.4 },
      { d: potHerbs.map((herb) => herb.leaves).join(""), tone: 0.165 },
      ...jellyMushroom({ x: 221, y: 163, lean: -9, size: 1.08 }, 0.22),
      ...jellyMushroom({ x: 319, y: 145, lean: 12, size: 0.6 }, 0.205),
      ...carrotFish({ x: 297, y: 204, lean: 5, size: 0.88 }, 0.2),
      ...carrotFish({ x: 274, y: 169, lean: 3, size: 0.46 }, 0.17),
      ...pastaShell({ x: 250, y: 238, lean: -10, size: 1 }, 0.19),
      ...pastaShell({ x: 306, y: 241, lean: 14, size: 0.7 }, 0.165),
      { d: `${circle(216, 243, 4.5)}${circle(225, 244, 3.6)}${circle(281, 243, 4.6)}${circle(289, 244.5, 3.2)}`, tone: 0.17 },
      { d: `${circle(270, 146, 4.5)}${circle(277, 134, 3)}${circle(267, 130, 2.4)}${circle(194, 134, 3.4)}${circle(200, 125, 2.2)}${circle(348, 136, 3)}`, tone: 0.045 },
      { d: potBelow(POT.rim), tone: 0.19, stroke: 5 },
      { d: `M${POT.left - 4} ${POT.rim}H${POT.right + 4}`, tone: 0.24, stroke: 8 },
      { d: onLid("M-104 0C-96 -26 -52 -33 0 -33S96 -24 104 0Z"), tone: 0.12 },
      { d: onLid("M-108 0H108"), tone: 0.24, stroke: 7 },
      { d: onLid(`${ellipse(0, -43, 12, 8)}${rect(-6, -38, 12, 6)}`), tone: 0.24 },
    ],
  },
  groceries: {
    focus: { x: 134, y: 24, size: 260 },
    shapes: [
      { d: surface(248), tone: 0.065 },
      { d: ellipse(260, 276, 88, 7), tone: 0.11 },
      { d: "M196 143C196 66 228 34 260 34S324 66 324 143", tone: 0.12, stroke: 5 },
      { d: polyline([[230, 190], [180, 70]]), tone: 0.13, stroke: 30 },
      { d: "M178 87l13 -10M185.5 105l13 -10M193 123l13 -10", tone: 0.21, stroke: 3 },
      { d: `${leaf(298, 196, -84, 158, 20)}${leaf(300, 200, -40, 108, 19)}`, tone: 0.12 },
      { d: leaf(300, 198, -62, 148, 21), tone: 0.17 },
      { d: polygon(vesselRing(BAG)), tone: BAG_TONE },
      ...GROCERIES.map((item) => ({ d: polygon(placedOutline(item, item.outline)), tone: item.tone })).flatMap((item) => [
        { d: item.d, tone: BAG_TONE, stroke: 5 },
        item,
      ]),
      { d: polygon(placedOutline({ x: 256, y: 146, lean: 5, size: 1.12 }, APPLE)), tone: 0.21 },
      { d: "M257 122q0 -9 6 -13", tone: 0.26, stroke: 3 },
      { d: netStrings(), tone: 0.04, stroke: 2.4 },
      { d: bagRim, tone: 0.23, stroke: 6.5 },
      { d: "M192 143C192 84 224 58 260 58S328 84 328 143", tone: 0.23, stroke: 5 },
    ],
  },
  study: {
    focus: { x: 190, y: 92, size: 200 },
    shapes: [
      { d: surface(256), tone: 0.07 },
      { d: "M-132 250L-144 212L-114 190", tone: 0.25, stroke: 4 },
      { d: `${roundRect(-154, 250, 46, 6, 3)}${circle(-144, 212, 4.5)}`, tone: 0.25 },
      { d: polygon([[-126, 182], [-106, 170], [-84, 200], [-116, 206]]), tone: 0.18 },
      { d: "M-46 200a16 14 0 0 1 32 0", tone: 0.26, stroke: 4 },
      { d: roundRect(-64, 196, 68, 62, 20), tone: 0.17 },
      { d: `${roundRect(-52, 228, 44, 30, 8)}${rect(-64, 212, 68, 4)}`, tone: 0.25 },
      { d: rect(-36, 236, 12, 4), tone: 0.1 },
      { d: apple(36, 256, 13), tone: 0.2 },
      { d: "M36 233q1 -8 6 -11", tone: 0.31, stroke: 2.4 },
      { d: leaf(38, 226, -150, 13, 5), tone: 0.28 },
      { d: circle(98, 200, 29), tone: 0.1 },
      { d: "M78 186q8 -10 20 -6q6 6 -2 12q-4 10 -12 6q-8 -4 -6 -12ZM104 202q10 -6 18 2q0 12 -8 16q-8 -2 -10 -18Z", tone: 0.19 },
      { d: "M70 180A32 32 0 0 0 118 226M98 232v14", tone: 0.26, stroke: 3 },
      { d: roundRect(76, 246, 44, 10, 4), tone: 0.26 },
      { d: `${place(rect(-3.5, -52, 7, 52), 160, 216, -8)}${place(rect(-4, -62, 8, 62), 183, 216, 9)}${place(rect(-3, -42, 6, 42), 171, 216, 1)}`, tone: 0.12 },
      { d: `${place("M-3.5 -52L0 -62L3.5 -52Z", 160, 216, -8)}${place("M-4 -62L0 -73L4 -62Z", 183, 216, 9)}${place(roundRect(-3, -52, 6, 12, 3), 171, 216, 1)}`, tone: 0.24 },
      { d: "M150 212h44l-4 44h-36Z", tone: 0.17 },
      { d: rect(151.5, 224, 41, 6), tone: 0.25 },
      { d: `${bookLow.cover}`, tone: 0.2 },
      { d: `${bookMid.cover}`, tone: 0.14 },
      { d: `${bookTop.cover}`, tone: 0.25 },
      { d: `${bookLow.pages}${bookMid.pages}${bookTop.pages}`, tone: 0.06 },
      { d: `${bookLow.bands}${bookMid.bands}${bookTop.bands}`, tone: 0.32 },
      { d: "M268 156v16q30 12 60 0v-16l-30 10Z", tone: 0.24 },
      { d: polygon([[298, 132], [352, 149], [298, 166], [244, 149]]), tone: 0.31 },
      { d: "M298 149L338 156V176", tone: 0.4, stroke: 2 },
      { d: `${circle(298, 149, 3.4)}${roundRect(334.5, 174, 7, 13, 2)}`, tone: 0.4 },
    ],
  },
  science: {
    focus: { x: 184, y: 76, size: 204 },
    shapes: [
      { d: surface(256), tone: 0.07 },
      { d: `${circle(-44, 230, 22)}${rect(-50, 186, 12, 28)}${roundRect(-53, 182, 18, 6, 3)}M2 206h40v42q0 8 -8 8h-24q-8 0 -8 -8Z`, tone: 0.1 },
      { d: "M-65.2 236A22 22 0 0 0 -22.8 236ZM4 226h36v22q0 6 -6 6h-24q-6 0 -6 -6Z", tone: 0.21 },
      { d: "M34 250L48 188", tone: 0.27, stroke: 2.4 },
      { d: `${roundRect(-60, 250, 32, 6, 3)}`, tone: 0.28 },
      { d: "M4 214h8M4 222h5M4 230h8M4 238h5", tone: 0.28, stroke: 1.4 },
      { d: "M106 250C126 232 124 202 102 190", tone: 0.2, stroke: 8 },
      { d: `${place(roundRect(-6.5, -40, 13, 50, 3), 94, 212, -24)}${rect(70, 226, 36, 5)}`, tone: 0.26 },
      { d: `${place(roundRect(-8.5, -48, 17, 9, 3), 94, 212, -24)}${place(roundRect(-4, 10, 8, 6, 2), 94, 212, -24)}${roundRect(62, 248, 60, 8, 3)}`, tone: 0.31 },
      { d: orbits(192, 122, 40, 14), tone: 0.15, stroke: 2 },
      { d: `${circle(192, 122, 7)}${circle(232, 122, 3.6)}${circle(172, 87.4, 3.6)}${circle(172, 156.6, 3.6)}`, tone: 0.26 },
      { d: tubes.map((tube) => tube.glass).join(""), tone: 0.1 },
      { d: tubes.map((tube) => tube.liquid).join(""), tone: 0.21 },
      { d: `${roundRect(146, 196, 84, 7, 2)}${rect(150, 200, 5, 52)}${rect(221, 200, 5, 52)}${roundRect(144, 248, 88, 8, 3)}`, tone: 0.28 },
      { d: `M288 168L246 244Q241 256 254 256H346Q359 256 354 244L312 168V130H288Z${roundRect(283, 123, 34, 8, 4)}`, tone: 0.11 },
      { d: "M267 206L246 244Q241 256 254 256H346Q359 256 354 244L333 206Z", tone: 0.22 },
      { d: `${circle(284, 228, 5)}${circle(312, 238, 3.4)}${circle(300, 216, 2.6)}${circle(326, 222, 2.2)}`, tone: 0.11 },
      { d: `${circle(300, 106, 5.5)}${circle(311, 88, 4)}${circle(297, 74, 2.8)}`, tone: 0.16 },
    ],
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
