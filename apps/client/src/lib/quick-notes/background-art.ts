import type { QuickNoteBackground } from "./types";

/** One shape of a background scene, painted in the scene's single ink color. */
export interface QuickNoteBackgroundShape {
  /** SVG path data in scene units. */
  d: string;
  /** Share of the ink this shape lays over what is under it, so overlapping shapes step deeper. */
  opacity: number;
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

/** Most ink one shape may lay down, so no single shape reads as a hard edge under text. */
export const QUICK_NOTE_BACKGROUND_MAX_SHAPE_OPACITY = 0.2;

/**
 * Most ink a scene lays over the note color at any point, counting every shape as if all of them
 * overlapped there. The ink is chosen so that note text stays readable over this much of it.
 */
export const QUICK_NOTE_BACKGROUND_MAX_DEPTH = 0.65;

/** Left edge that ground shapes reach, far past the box, so a note wider than the scene stays filled. */
const FAR_LEFT = -1600;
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

/** A four-pointed sparkle. */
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

/** A bank of cloud made of overlapping puffs along a base line, across the whole width. */
function cloudBank(base: number, radii: readonly number[], lift: readonly number[]): string {
  let d = `M${FAR_LEFT} ${base}H${RIGHT + 60}V${BOTTOM}H${FAR_LEFT}Z`;
  let x = RIGHT + 30;
  for (let index = 0; x > FAR_LEFT; index++) {
    const radius = radii[index % radii.length];
    d += circle(x, base - lift[index % lift.length], radius);
    x -= radius * 1.25;
  }
  return d;
}

/**
 * A row of buildings standing on the bottom edge from the right edge to the far left. Widths and
 * heights repeat, and heights shrink with distance from the right so the mass stays there.
 */
function skyline(widths: readonly number[], heights: readonly number[], gap: number): string {
  let d = "";
  let right = RIGHT + 6;
  for (let index = 0; right > FAR_LEFT; index++) {
    const width = widths[index % widths.length];
    const taper = Math.max(0.5, 1 - (RIGHT - right) / 1100);
    const height = heights[index % heights.length] * taper;
    d += rect(right - width, BOTTOM - height, width, height + 2);
    right -= width + gap;
  }
  return d;
}

/** Dots that shrink with distance from the bottom right corner until they vanish. */
function halftone(): string {
  const pitch = 22;
  const reach = 330;
  let d = "";
  for (let row = 0; row * pitch < BOTTOM + pitch; row++) {
    for (let column = 0; column * pitch < RIGHT + pitch; column++) {
      const x = RIGHT - 8 - column * pitch - (row % 2 === 0 ? 0 : pitch / 2);
      const y = BOTTOM - 8 - row * pitch;
      const radius = 6.4 * Math.max(0, 1 - Math.hypot(RIGHT - x, BOTTOM - y) / reach) ** 1.3;
      if (radius >= 0.8) d += circle(x, y, radius);
    }
  }
  return d;
}

/** Contour rings widening from a point past the bottom right corner. */
function contours(): string {
  let d = "";
  for (let index = 0; index < 7; index++) {
    const radius = 44 + index * 38;
    d += ellipse(376 - index * 7, 322 - index * 3, radius * 1.14, radius * 0.9, -16 - index * 1.5);
  }
  return d;
}

/** Leaves along a curved stem, alternating sides and shrinking toward the tip. */
function branch(from: Point, bend: Point, to: Point, count: number, size: number): { stem: string; leaves: string } {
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
    stem: `M${from[0]} ${from[1]}Q${bend[0]} ${bend[1]} ${to[0]} ${to[1]}`,
    leaves,
  };
}

const upperBranch = branch([404, 304], [352, 208], [236, 148], 8, 62);
const lowerBranch = branch([404, 304], [318, 262], [196, 268], 6, 50);

/** An oval note head with its stem rising from the right side. */
function note(x: number, y: number, stem: number): string {
  return `${ellipse(x, y, 10, 7.2, -22)}${rect(x + 7.4, y - stem, 2.8, stem - 2)}`;
}

/** A balloon with its knot. */
function balloon(cx: number, cy: number, rx: number, ry: number): string {
  return `${ellipse(cx, cy, rx, ry)}M${fixed(cx - 4)} ${fixed(cy + ry + 5)}l4 -7l4 7Z`;
}

/** Every background design, in the order the picker offers them. */
export const QUICK_NOTE_BACKGROUND_ART: Readonly<Record<QuickNoteBackground, QuickNoteBackgroundScene>> = Object.freeze({
  waves: {
    focus: { x: 190, y: 120, size: 180 },
    shapes: [
      { d: `${smoothLine(waveGuide(196, 15, 78, 0))}V${BOTTOM}H${FAR_LEFT - 200}Z`, opacity: 0.07 },
      { d: `${smoothLine(waveGuide(224, 13, 66, 26))}V${BOTTOM}H${FAR_LEFT - 200}Z`, opacity: 0.08 },
      { d: `${smoothLine(waveGuide(250, 11, 72, 8))}V${BOTTOM}H${FAR_LEFT - 200}Z`, opacity: 0.09 },
      { d: `${smoothLine(waveGuide(276, 9, 60, 40))}V${BOTTOM}H${FAR_LEFT - 200}Z`, opacity: 0.1 },
    ],
  },
  hills: {
    focus: { x: 205, y: 90, size: 190 },
    shapes: [
      { d: circle(316, 116, 22), opacity: 0.09 },
      { d: ground([214, 204, 220, 208], 150, [[60, 208], [150, 200], [230, 186], [310, 136], [390, 142], [450, 160]]), opacity: 0.08 },
      { d: ground([238, 228, 244, 232], 170, [[40, 236], [130, 230], [220, 224], [300, 188], [380, 194], [450, 206]]), opacity: 0.09 },
      { d: ground([262, 254, 266], 130, [[70, 258], [160, 254], [250, 250], [330, 230], [420, 238]]), opacity: 0.1 },
      { d: ground([284, 278, 288], 160, [[80, 280], [180, 282], [270, 276], [350, 264], [440, 268]]), opacity: 0.12 },
    ],
  },
  clouds: {
    focus: { x: 200, y: 110, size: 190 },
    shapes: [
      { d: `${circle(286, 132, 17)}${circle(310, 122, 24)}${circle(336, 134, 16)}${rect(286, 132, 50, 17)}${circle(286, 132, 17)}`, opacity: 0.07 },
      { d: cloudBank(232, [40, 54, 34, 60, 44, 32, 50], [0, 10, -4, 6, 14, 2]), opacity: 0.08 },
      { d: cloudBank(272, [34, 46, 30, 50, 38], [4, -2, 8, 0]), opacity: 0.1 },
    ],
  },
  dots: {
    focus: { x: 250, y: 150, size: 150 },
    shapes: [{ d: halftone(), opacity: 0.16 }],
  },
  contours: {
    focus: { x: 230, y: 130, size: 170 },
    shapes: [{ d: contours(), opacity: 0.2, stroke: 2 }],
  },
  leaves: {
    focus: { x: 220, y: 120, size: 180 },
    shapes: [
      { d: lowerBranch.leaves, opacity: 0.1 },
      { d: lowerBranch.stem, opacity: 0.12, stroke: 2.4 },
      { d: upperBranch.leaves, opacity: 0.13 },
      { d: upperBranch.stem, opacity: 0.14, stroke: 2.6 },
    ],
  },
  stars: {
    focus: { x: 210, y: 60, size: 180 },
    shapes: [
      { d: "M325 87.5A26 26 0 1 0 325 132.5A24 24 0 0 1 325 87.5Z", opacity: 0.15 },
      {
        d: `${sparkle(236, 100, 8)}${sparkle(372, 176, 7)}${sparkle(270, 178, 5.5)}${sparkle(176, 150, 5.5)}${circle(206, 66, 2)}${circle(350, 64, 2.4)}${circle(392, 118, 2)}${circle(232, 148, 1.8)}${circle(136, 196, 2)}${circle(318, 200, 2)}${circle(284, 72, 1.6)}`,
        opacity: 0.17,
      },
      { d: ground([246, 236, 250, 240], 180, [[40, 244], [140, 238], [240, 226], [330, 214], [450, 220]]), opacity: 0.09 },
      { d: ground([274, 266, 278], 150, [[60, 272], [170, 268], [280, 258], [370, 262], [450, 256]]), opacity: 0.11 },
    ],
  },
  mountains: {
    focus: { x: 200, y: 60, size: 200 },
    shapes: [
      { d: circle(214, 112, 20), opacity: 0.09 },
      { d: ridge([232, 206, 238, 216], 96, [[20, 232], [72, 196], [108, 216], [168, 162], [206, 196], [238, 178], [312, 96], [372, 156], [400, 140], [460, 200]]), opacity: 0.08 },
      { d: ridge([256, 236, 260, 242], 110, [[40, 256], [104, 222], [150, 242], [212, 204], [262, 238], [338, 176], [400, 222], [460, 240]]), opacity: 0.09 },
      { d: ground([278, 270, 282], 150, [[60, 276], [170, 272], [270, 264], [360, 256], [450, 262]]), opacity: 0.11 },
    ],
  },
  beach: {
    focus: { x: 200, y: 100, size: 200 },
    shapes: [
      { d: "M214 210A36 36 0 0 1 286 210Z", opacity: 0.1 },
      { d: rect(FAR_LEFT, 210, RIGHT - FAR_LEFT + 20, 100), opacity: 0.08 },
      { d: "M168 230q9 -5 18 0t18 0M232 244q9 -5 18 0t18 0M30 246q9 -5 18 0t18 0M118 258q9 -5 18 0t18 0M280 226q9 -5 18 0t18 0", opacity: 0.11, stroke: 2 },
      { d: "M96 210h44l-8 10h-28ZM117 205v-40l-22 40ZM121 205v-48l20 48Z", opacity: 0.13 },
      { d: ground([292, 288, 294], 200, [[0, 290], [110, 284], [220, 268], [320, 252], [450, 244]]), opacity: 0.12 },
      { d: "M352 262C356 226 350 190 334 158", opacity: 0.14, stroke: 7 },
      { d: `${leaf(334, 158, -170, 62, 15)}${leaf(334, 158, -128, 58, 15)}${leaf(334, 158, -72, 50, 14)}${leaf(334, 158, -24, 56, 15)}${leaf(334, 158, 22, 54, 14)}${leaf(334, 158, 160, 50, 13)}`, opacity: 0.13 },
    ],
  },
  city: {
    focus: { x: 200, y: 100, size: 200 },
    shapes: [
      { d: circle(232, 104, 16), opacity: 0.09 },
      { d: skyline([36, 28, 42, 30, 24, 38], [118, 168, 96, 142, 76, 128], 3), opacity: 0.08 },
      { d: `${rect(346, 150, 5, 7)}${rect(356, 150, 5, 7)}${rect(346, 166, 5, 7)}${rect(356, 182, 5, 7)}${rect(250, 172, 5, 7)}${rect(260, 172, 5, 7)}${rect(250, 188, 5, 7)}${rect(260, 204, 5, 7)}${rect(318, 196, 5, 7)}`, opacity: 0.1 },
      { d: skyline([46, 32, 40, 28, 50], [62, 92, 50, 78, 44], 2), opacity: 0.1 },
    ],
  },
  food: {
    focus: { x: 200, y: 84, size: 190 },
    shapes: [
      { d: rect(FAR_LEFT, 254, RIGHT - FAR_LEFT + 20, 60), opacity: 0.08 },
      { d: "M258 138c-8 -10 8 -18 0 -30M286 130c-8 -10 8 -18 0 -30M314 138c-8 -10 8 -18 0 -30", opacity: 0.1, stroke: 3 },
      { d: "M222 188C226 166 252 154 288 156S352 168 358 188Z", opacity: 0.1 },
      { d: "M302 174L376 100M316 180L388 112", opacity: 0.17, stroke: 4 },
      { d: "M212 188C212 234 248 252 290 252S368 234 368 188ZM262 250h56l-5 10h-46Z", opacity: 0.17 },
      { d: "M146 208h46l-5 46h-36Z", opacity: 0.13 },
    ],
  },
  groceries: {
    focus: { x: 190, y: 70, size: 200 },
    shapes: [
      { d: rect(FAR_LEFT, 254, RIGHT - FAR_LEFT + 20, 60), opacity: 0.08 },
      { d: "M268 168L246 96", opacity: 0.11, stroke: 20 },
      { d: `${leaf(304, 168, -112, 74, 20)}${leaf(310, 168, -78, 84, 22)}${leaf(318, 168, -50, 66, 18)}`, opacity: 0.12 },
      { d: "M344 168v-34a7 7 0 0 1 14 0v34Z", opacity: 0.11 },
      { d: "M236 160h132l8 96h-148Z", opacity: 0.16 },
      { d: "M236 160h132l2 20h-136Z", opacity: 0.07 },
      { d: `${circle(188, 234, 22)}${circle(152, 242, 15)}`, opacity: 0.12 },
      { d: "M188 214q2 -10 10 -14M152 228q1 -8 7 -10", opacity: 0.14, stroke: 2.4 },
    ],
  },
  music: {
    focus: { x: 210, y: 110, size: 180 },
    shapes: [
      {
        d: [0, 1, 2, 3, 4].map((line) => smoothLine(waveGuide(214 + line * 13, 9, 150, 30))).join(""),
        opacity: 0.11,
        stroke: 1.6,
      },
      { d: `${note(292, 232, 78)}${note(348, 214, 78)}M299.7 154l58.8 -18v14l-58.8 18Z`, opacity: 0.16 },
      { d: `${note(206, 250, 60)}M213.4 190c14 6 22 16 18 32c-2 -10 -8 -16 -18 -18Z`, opacity: 0.13 },
      { d: note(132, 238, 56), opacity: 0.11 },
    ],
  },
  confetti: {
    focus: { x: 200, y: 96, size: 200 },
    shapes: [
      { d: "M300 192q6 50 -8 112M352 220q-10 40 -22 84M262 230q14 36 22 74", opacity: 0.12, stroke: 1.6 },
      { d: balloon(262, 196, 24, 29), opacity: 0.1 },
      { d: balloon(300, 150, 30, 36), opacity: 0.13 },
      { d: balloon(352, 182, 26, 32), opacity: 0.16 },
      {
        d: `${circle(196, 132, 4)}${circle(384, 104, 3.4)}${circle(150, 244, 3.6)}${circle(222, 276, 3)}M232 88l9 5l-4 7l-9 -5ZM172 196l8 -6l5 6l-8 6ZM366 262l9 4l-3 7l-9 -4ZM116 280l8 -5l4 6l-8 5Z`,
        opacity: 0.13,
      },
      { d: "M206 226q8 -8 16 0M340 76q8 -8 16 0M96 216q8 -8 16 0M388 222q6 8 0 16", opacity: 0.13, stroke: 2.4 },
    ],
  },
});
