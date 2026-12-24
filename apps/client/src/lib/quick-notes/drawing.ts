/**
 * Quick note drawings: the stroke model, smoothing, hit tests, undo history, and the PNG text chunk that carries the
 * editable strokes inside the drawing's image file.
 *
 * A drawing is stored as an ordinary Quick note PNG image, so sync, cards, and copies need nothing new. The strokes
 * travel in a `tEXt` chunk named {@link DRAWING_CHUNK_KEYWORD} whose JSON uses a fixed logical width, so a drawing
 * renders the same on every screen while its page grows downward.
 */

import type { QuickNoteImage } from "./types";

/** Logical width of every drawing page; stroke coordinates and sizes use these units. */
export const DRAWING_WIDTH = 1000;
/** Tallest page a drawing may grow to, in logical units, which keeps the exported PNG within image limits. */
export const DRAWING_MAX_HEIGHT = 10_000;
/** Version of the JSON the drawing chunk carries. */
export const DRAWING_FORMAT_VERSION = 1;
/** Keyword of the PNG text chunk that carries the strokes. */
export const DRAWING_CHUNK_KEYWORD = "ganbaru-drawing";
/** Largest stroke JSON a chunk may carry, in bytes. */
export const DRAWING_MAX_JSON_BYTES = 4 * 1024 * 1024;
export const DRAWING_MAX_STROKES = 5_000;
export const DRAWING_MAX_STROKE_POINTS = 20_000;
/** Points across every stroke of a drawing. */
export const DRAWING_MAX_POINTS = 200_000;
/** Widest stroke a chunk may carry, in logical units. */
export const DRAWING_MAX_STROKE_SIZE = 200;
/** Undo steps the editor keeps. */
export const DRAWING_HISTORY_LIMIT = 100;
/** Pixel width of an exported drawing before the area cap applies. */
export const DRAWING_EXPORT_WIDTH = 1600;
/** Largest exported canvas area, which every supported webview can allocate. */
export const DRAWING_EXPORT_MAX_PIXELS = 16_000_000;
/** Largest exported canvas edge. */
export const DRAWING_EXPORT_MAX_EDGE = 16_384;

export const DRAWING_BRUSHES = Object.freeze(["pen", "marker", "highlighter"] as const);
export type DrawingBrush = (typeof DRAWING_BRUSHES)[number];
/** The editor tools, in toolbar order. */
export const DRAWING_TOOLS = Object.freeze(["select", "eraser", "pen", "marker", "highlighter"] as const);
export type DrawingTool = (typeof DRAWING_TOOLS)[number];

/** Stroke widths each brush offers, thinnest first, in logical units. */
export const DRAWING_BRUSH_SIZES: Readonly<Record<DrawingBrush, readonly number[]>> = Object.freeze({
  pen: Object.freeze([2, 4, 7, 12, 20]),
  marker: Object.freeze([8, 14, 22, 32, 44]),
  highlighter: Object.freeze([18, 28, 40, 56, 76]),
});

/** Ink colors the brushes offer. */
export const DRAWING_COLORS = Object.freeze([
  "#202124",
  "#9aa0a6",
  "#ea4335",
  "#ff6d00",
  "#fbbc04",
  "#c0ca33",
  "#34a853",
  "#00897b",
  "#00b0ff",
  "#1a73e8",
  "#3949ab",
  "#8e24aa",
  "#e91e63",
  "#795548",
] as const);

/** Size and color each brush starts with. */
export const DRAWING_BRUSH_DEFAULTS: Readonly<Record<DrawingBrush, DrawingBrushStyle>> = Object.freeze({
  pen: Object.freeze({ size: 4, color: "#202124" }),
  marker: Object.freeze({ size: 14, color: "#00b0ff" }),
  highlighter: Object.freeze({ size: 40, color: "#fbbc04" }),
});

/** Opacity of highlighter ink, which the renderer multiplies onto the page. */
export const DRAWING_HIGHLIGHTER_OPACITY = 0.4;

export interface DrawingBrushStyle {
  size: number;
  /** Lowercase `#rrggbb`. */
  color: string;
}

export interface DrawingPoint {
  readonly x: number;
  readonly y: number;
}

export interface DrawingStroke {
  /** Editor-local identity; it is not stored in the chunk. */
  readonly id: string;
  readonly brush: DrawingBrush;
  readonly color: string;
  /** Stroke width in logical units. */
  readonly size: number;
  readonly points: readonly DrawingPoint[];
}

export interface Drawing {
  /** Page height in logical units; the width is always {@link DRAWING_WIDTH}. */
  readonly height: number;
  readonly strokes: readonly DrawingStroke[];
}

export interface DrawingBounds {
  readonly minX: number;
  readonly minY: number;
  readonly maxX: number;
  readonly maxY: number;
}

/** A path step that a canvas context or `Path2D` can trace. */
export type DrawingPathCommand =
  | { readonly kind: "move"; readonly x: number; readonly y: number }
  | { readonly kind: "line"; readonly x: number; readonly y: number }
  | { readonly kind: "quad"; readonly cx: number; readonly cy: number; readonly x: number; readonly y: number };

/** The part of a canvas context or `Path2D` that traces stroke paths. */
export interface DrawingPathTarget {
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  quadraticCurveTo(cpx: number, cpy: number, x: number, y: number): void;
}

/**
 * How the drawing editor closed: with nothing to change, with an empty page, with the drawing deleted, or with a saved
 * image that carries the drawing.
 */
export type DrawingEditorResult =
  | { readonly kind: "unchanged" }
  | { readonly kind: "empty" }
  | { readonly kind: "deleted" }
  | { readonly kind: "saved"; readonly image: QuickNoteImage; readonly drawing: Drawing };

/** Thrown when chunk data or a PNG does not have the expected shape. */
export class DrawingFormatError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "DrawingFormatError";
  }
}

const COLOR_PATTERN = /^#[0-9a-f]{6}$/u;

export function isDrawingBrush(value: unknown): value is DrawingBrush {
  return typeof value === "string" && (DRAWING_BRUSHES as readonly string[]).includes(value);
}

export function isDrawingColor(value: unknown): value is string {
  return typeof value === "string" && COLOR_PATTERN.test(value);
}

/** Opacity a brush paints with. */
export function drawingBrushOpacity(brush: DrawingBrush): number {
  return brush === "highlighter" ? DRAWING_HIGHLIGHTER_OPACITY : 1;
}

/** Rounds a coordinate to the one decimal the chunk stores. */
export function roundDrawingCoordinate(value: number): number {
  return Math.round(value * 10) / 10;
}

/** Keeps a point on the page. */
export function clampDrawingPoint(point: DrawingPoint, height: number): DrawingPoint {
  return {
    x: Math.min(DRAWING_WIDTH, Math.max(0, point.x)),
    y: Math.min(height, Math.max(0, point.y)),
  };
}

/**
 * Adds a sampled point to a stroke in progress, skipping points closer than `minDistance` to the last one so slow
 * pointers do not pile up points. The stroke stops growing at {@link DRAWING_MAX_STROKE_POINTS}.
 *
 * @returns The same array when the point was skipped, otherwise a new array.
 */
export function appendDrawingPoint(
  points: readonly DrawingPoint[],
  point: DrawingPoint,
  minDistance: number,
): readonly DrawingPoint[] {
  if (points.length >= DRAWING_MAX_STROKE_POINTS) return points;
  const rounded = { x: roundDrawingCoordinate(point.x), y: roundDrawingCoordinate(point.y) };
  const last = points.at(-1);
  if (last && Math.hypot(rounded.x - last.x, rounded.y - last.y) < minDistance) return points;
  return [...points, rounded];
}

/**
 * Smooth path through a stroke's points: quadratic curves whose control points are the samples and whose ends are the
 * midpoints between samples. A single point becomes a tiny segment that a round cap draws as a dot.
 */
export function drawingStrokeCommands(points: readonly DrawingPoint[]): DrawingPathCommand[] {
  const first = points[0];
  if (!first) return [];
  if (points.length === 1) {
    return [{ kind: "move", x: first.x, y: first.y }, { kind: "line", x: first.x + 0.01, y: first.y }];
  }
  if (points.length === 2) {
    const second = points[1] ?? first;
    return [{ kind: "move", x: first.x, y: first.y }, { kind: "line", x: second.x, y: second.y }];
  }
  const commands: DrawingPathCommand[] = [{ kind: "move", x: first.x, y: first.y }];
  for (let index = 1; index < points.length - 1; index += 1) {
    const control = points[index];
    const next = points[index + 1];
    if (!control || !next) continue;
    commands.push({ kind: "quad", cx: control.x, cy: control.y, x: (control.x + next.x) / 2, y: (control.y + next.y) / 2 });
  }
  const last = points.at(-1) ?? first;
  commands.push({ kind: "line", x: last.x, y: last.y });
  return commands;
}

/** Traces path commands onto a canvas context or `Path2D`. */
export function traceDrawingPath(target: DrawingPathTarget, commands: readonly DrawingPathCommand[]): void {
  for (const command of commands) {
    if (command.kind === "move") target.moveTo(command.x, command.y);
    else if (command.kind === "line") target.lineTo(command.x, command.y);
    else target.quadraticCurveTo(command.cx, command.cy, command.x, command.y);
  }
}

/** Point bounds of the given strokes, grown by half of each stroke's width, or null when there are none. */
export function drawingStrokesBounds(strokes: readonly DrawingStroke[]): DrawingBounds | null {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const stroke of strokes) {
    const half = stroke.size / 2;
    for (const point of stroke.points) {
      minX = Math.min(minX, point.x - half);
      minY = Math.min(minY, point.y - half);
      maxX = Math.max(maxX, point.x + half);
      maxY = Math.max(maxY, point.y + half);
    }
  }
  return Number.isFinite(minX) ? { minX, minY, maxX, maxY } : null;
}

/** Lowest point any stroke reaches, ignoring stroke widths; 0 for an empty drawing. */
export function drawingContentBottom(strokes: readonly DrawingStroke[]): number {
  let bottom = 0;
  for (const stroke of strokes) for (const point of stroke.points) bottom = Math.max(bottom, point.y);
  return bottom;
}

/** Points across every stroke. */
export function drawingPointCount(strokes: readonly DrawingStroke[]): number {
  return strokes.reduce((total, stroke) => total + stroke.points.length, 0);
}

/**
 * Page height after ink reaches `contentBottom`: the page grows by half a screen once ink comes within a quarter screen
 * of its bottom edge, up to {@link DRAWING_MAX_HEIGHT}. It never shrinks.
 */
export function grownDrawingHeight(height: number, contentBottom: number, viewportHeight: number): number {
  const screen = Math.max(1, viewportHeight);
  if (contentBottom < height - screen / 4) return height;
  return Math.min(DRAWING_MAX_HEIGHT, Math.max(height, Math.ceil(contentBottom + screen / 2)));
}

function distanceToSegment(point: DrawingPoint, start: DrawingPoint, end: DrawingPoint): number {
  const dx = end.x - start.x;
  const dy = end.y - start.y;
  const lengthSquared = dx * dx + dy * dy;
  const ratio = lengthSquared === 0
    ? 0
    : Math.min(1, Math.max(0, ((point.x - start.x) * dx + (point.y - start.y) * dy) / lengthSquared));
  return Math.hypot(point.x - (start.x + ratio * dx), point.y - (start.y + ratio * dy));
}

function orientation(a: DrawingPoint, b: DrawingPoint, c: DrawingPoint): number {
  return (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
}

function segmentsCross(a: DrawingPoint, b: DrawingPoint, c: DrawingPoint, d: DrawingPoint): boolean {
  const first = orientation(a, b, c);
  const second = orientation(a, b, d);
  const third = orientation(c, d, a);
  const fourth = orientation(c, d, b);
  return ((first > 0 && second < 0) || (first < 0 && second > 0))
    && ((third > 0 && fourth < 0) || (third < 0 && fourth > 0));
}

/** Shortest distance between two segments. */
export function drawingSegmentDistance(
  a: DrawingPoint,
  b: DrawingPoint,
  c: DrawingPoint,
  d: DrawingPoint,
): number {
  if (segmentsCross(a, b, c, d)) return 0;
  return Math.min(
    distanceToSegment(a, c, d),
    distanceToSegment(b, c, d),
    distanceToSegment(c, a, b),
    distanceToSegment(d, a, b),
  );
}

/** Whether a stroke's ink comes within `radius` of the segment from `from` to `to`. */
export function drawingStrokeTouchesSegment(
  stroke: DrawingStroke,
  from: DrawingPoint,
  to: DrawingPoint,
  radius: number,
): boolean {
  const reach = radius + stroke.size / 2;
  const first = stroke.points[0];
  if (!first) return false;
  if (stroke.points.length === 1) return distanceToSegment(first, from, to) <= reach;
  for (let index = 1; index < stroke.points.length; index += 1) {
    const start = stroke.points[index - 1];
    const end = stroke.points[index];
    if (start && end && drawingSegmentDistance(start, end, from, to) <= reach) return true;
  }
  return false;
}

/** Ids of the strokes an eraser moving from `from` to `to` with `radius` touches, in drawing order. */
export function drawingStrokesTouched(
  strokes: readonly DrawingStroke[],
  from: DrawingPoint,
  to: DrawingPoint,
  radius: number,
): string[] {
  return strokes.filter((stroke) => drawingStrokeTouchesSegment(stroke, from, to, radius)).map((stroke) => stroke.id);
}

/** Topmost stroke under a point within `radius`, or null. */
export function drawingStrokeAt(strokes: readonly DrawingStroke[], point: DrawingPoint, radius: number): string | null {
  for (let index = strokes.length - 1; index >= 0; index -= 1) {
    const stroke = strokes[index];
    if (stroke && drawingStrokeTouchesSegment(stroke, point, point, radius)) return stroke.id;
  }
  return null;
}

/** Even-odd test of whether a point lies inside a polygon. */
export function drawingPointInPolygon(point: DrawingPoint, polygon: readonly DrawingPoint[]): boolean {
  let inside = false;
  for (let index = 0, previous = polygon.length - 1; index < polygon.length; previous = index, index += 1) {
    const current = polygon[index];
    const before = polygon[previous];
    if (!current || !before) continue;
    if ((current.y > point.y) !== (before.y > point.y)
      && point.x < ((before.x - current.x) * (point.y - current.y)) / (before.y - current.y) + current.x) {
      inside = !inside;
    }
  }
  return inside;
}

/**
 * Ids of the strokes a lasso loop selects: whole strokes with at least half of their points inside the loop. A loop
 * with fewer than three points selects nothing.
 */
export function drawingStrokesInLasso(strokes: readonly DrawingStroke[], lasso: readonly DrawingPoint[]): string[] {
  if (lasso.length < 3) return [];
  return strokes
    .filter((stroke) => {
      if (stroke.points.length === 0) return false;
      const inside = stroke.points.filter((point) => drawingPointInPolygon(point, lasso)).length;
      return inside * 2 >= stroke.points.length;
    })
    .map((stroke) => stroke.id);
}

/** Strokes without the given ids. */
export function removeDrawingStrokes(strokes: readonly DrawingStroke[], ids: ReadonlySet<string>): DrawingStroke[] {
  return strokes.filter((stroke) => !ids.has(stroke.id));
}

/**
 * Limits a move of `bounds` so it stays within the page width and below its top; it may reach down to
 * {@link DRAWING_MAX_HEIGHT}, which grows the page.
 */
export function clampDrawingMove(bounds: DrawingBounds, dx: number, dy: number): DrawingPoint {
  const pointLeft = Math.max(0, bounds.minX);
  const pointRight = Math.min(DRAWING_WIDTH, bounds.maxX);
  const pointTop = Math.max(0, bounds.minY);
  const pointBottom = Math.min(DRAWING_MAX_HEIGHT, bounds.maxY);
  return {
    x: Math.min(DRAWING_WIDTH - pointRight, Math.max(-pointLeft, dx)),
    y: Math.min(DRAWING_MAX_HEIGHT - pointBottom, Math.max(-pointTop, dy)),
  };
}

/** Moves the strokes with the given ids, keeping every point on the page. */
export function moveDrawingStrokes(
  strokes: readonly DrawingStroke[],
  ids: ReadonlySet<string>,
  dx: number,
  dy: number,
): DrawingStroke[] {
  if (dx === 0 && dy === 0) return [...strokes];
  return strokes.map((stroke) => ids.has(stroke.id)
    ? {
      ...stroke,
      points: stroke.points.map((point) => ({
        x: roundDrawingCoordinate(Math.min(DRAWING_WIDTH, Math.max(0, point.x + dx))),
        y: roundDrawingCoordinate(Math.min(DRAWING_MAX_HEIGHT, Math.max(0, point.y + dy))),
      })),
    }
    : stroke);
}

/** Blank space kept below the lowest ink of a saved drawing, in logical units. */
export const DRAWING_SAVED_MARGIN = 40;
/** Shortest saved page, which keeps a small sketch from becoming a thin strip. */
export const DRAWING_MIN_SAVED_HEIGHT = 500;

/**
 * Height a drawing is saved with: its ink plus a margin, so the image holds no long blank tail, at least
 * {@link DRAWING_MIN_SAVED_HEIGHT} and at most the page height.
 */
export function drawingSavedHeight(strokes: readonly DrawingStroke[], height: number): number {
  const bottom = Math.max(drawingContentBottom(strokes), drawingStrokesBounds(strokes)?.maxY ?? 0);
  const wanted = Math.max(DRAWING_MIN_SAVED_HEIGHT, Math.ceil(bottom + DRAWING_SAVED_MARGIN));
  return Math.max(1, Math.min(Math.ceil(height), wanted, DRAWING_MAX_HEIGHT));
}

/** Device pixels per logical unit for an exported drawing, within the export width, edge, and area caps. */
export function drawingExportScale(height: number): number {
  const widthScale = DRAWING_EXPORT_WIDTH / DRAWING_WIDTH;
  const edgeScale = DRAWING_EXPORT_MAX_EDGE / Math.max(1, height);
  const areaScale = Math.sqrt(DRAWING_EXPORT_MAX_PIXELS / (DRAWING_WIDTH * Math.max(1, height)));
  return Math.min(widthScale, edgeScale, areaScale);
}

// Undo history.

export interface DrawingHistory {
  readonly present: readonly DrawingStroke[];
  readonly past: readonly (readonly DrawingStroke[])[];
  readonly future: readonly (readonly DrawingStroke[])[];
}

export type DrawingHistoryAction =
  | { readonly type: "commit"; readonly strokes: readonly DrawingStroke[] }
  | { readonly type: "undo" }
  | { readonly type: "redo" };

export function createDrawingHistory(strokes: readonly DrawingStroke[]): DrawingHistory {
  return { present: strokes, past: [], future: [] };
}

/** Applies an edit, undo, or redo. A commit of the present strokes or a step with nothing to step to changes nothing. */
export function drawingHistoryReducer(state: DrawingHistory, action: DrawingHistoryAction): DrawingHistory {
  if (action.type === "commit") {
    if (action.strokes === state.present) return state;
    return {
      present: action.strokes,
      past: [...state.past, state.present].slice(-DRAWING_HISTORY_LIMIT),
      future: [],
    };
  }
  if (action.type === "undo") {
    const previous = state.past.at(-1);
    if (!previous) return state;
    return { present: previous, past: state.past.slice(0, -1), future: [state.present, ...state.future] };
  }
  const [next, ...rest] = state.future;
  if (!next) return state;
  return { present: next, past: [...state.past, state.present], future: rest };
}

// Chunk JSON.

interface StoredStroke {
  t: DrawingBrush;
  c: string;
  z: number;
  /** Flat `x, y` pairs. */
  p: number[];
}

interface StoredDrawing {
  v: number;
  w: number;
  h: number;
  s: StoredStroke[];
}

/** Compact chunk JSON for a drawing. */
export function serializeDrawing(drawing: Drawing): string {
  const stored: StoredDrawing = {
    v: DRAWING_FORMAT_VERSION,
    w: DRAWING_WIDTH,
    h: Math.round(drawing.height),
    s: drawing.strokes.map((stroke) => ({
      t: stroke.brush,
      c: stroke.color,
      z: roundDrawingCoordinate(stroke.size),
      p: stroke.points.flatMap((point) => [roundDrawingCoordinate(point.x), roundDrawingCoordinate(point.y)]),
    })),
  };
  return JSON.stringify(stored);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function finiteNumber(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new DrawingFormatError(`${label} must be a finite number`);
  return value;
}

function parseStroke(value: unknown, index: number, height: number): DrawingStroke {
  const label = `stroke ${index}`;
  if (!isRecord(value)) throw new DrawingFormatError(`${label} must be an object`);
  if (!isDrawingBrush(value.t)) throw new DrawingFormatError(`${label} has an unknown brush`);
  if (!isDrawingColor(value.c)) throw new DrawingFormatError(`${label} has an invalid color`);
  const size = finiteNumber(value.z, `${label} size`);
  if (size <= 0 || size > DRAWING_MAX_STROKE_SIZE) throw new DrawingFormatError(`${label} size is out of range`);
  if (!Array.isArray(value.p)) throw new DrawingFormatError(`${label} points must be an array`);
  const flat: unknown[] = value.p;
  if (flat.length === 0 || flat.length % 2 !== 0) throw new DrawingFormatError(`${label} points must be x and y pairs`);
  if (flat.length / 2 > DRAWING_MAX_STROKE_POINTS) throw new DrawingFormatError(`${label} has too many points`);
  const points: DrawingPoint[] = [];
  for (let offset = 0; offset < flat.length; offset += 2) {
    const x = finiteNumber(flat[offset], `${label} x`);
    const y = finiteNumber(flat[offset + 1], `${label} y`);
    if (x < 0 || x > DRAWING_WIDTH || y < 0 || y > height) throw new DrawingFormatError(`${label} leaves the page`);
    points.push({ x, y });
  }
  return { id: `stroke-${index}`, brush: value.t, color: value.c, size, points };
}

/**
 * Validates untrusted chunk JSON into a drawing. Stroke ids are assigned in drawing order.
 *
 * @throws {DrawingFormatError} When the text is not drawing JSON of the supported version and limits.
 */
export function parseDrawingJson(text: string): Drawing {
  if (text.length > DRAWING_MAX_JSON_BYTES) throw new DrawingFormatError("drawing data is too large");
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    throw new DrawingFormatError("drawing data is not JSON");
  }
  if (!isRecord(value)) throw new DrawingFormatError("drawing data must be an object");
  if (value.v !== DRAWING_FORMAT_VERSION) throw new DrawingFormatError("drawing version is not supported");
  if (value.w !== DRAWING_WIDTH) throw new DrawingFormatError("drawing width is not supported");
  const height = finiteNumber(value.h, "drawing height");
  if (height < 1 || height > DRAWING_MAX_HEIGHT) throw new DrawingFormatError("drawing height is out of range");
  if (!Array.isArray(value.s)) throw new DrawingFormatError("drawing strokes must be an array");
  const stored: unknown[] = value.s;
  if (stored.length > DRAWING_MAX_STROKES) throw new DrawingFormatError("drawing has too many strokes");
  const strokes = stored.map((stroke, index) => parseStroke(stroke, index, height));
  if (drawingPointCount(strokes) > DRAWING_MAX_POINTS) throw new DrawingFormatError("drawing has too many points");
  return { height, strokes };
}

// PNG chunks.

const PNG_SIGNATURE = Object.freeze([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let index = 0; index < 256; index += 1) {
    let value = index;
    for (let bit = 0; bit < 8; bit += 1) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
    table[index] = value >>> 0;
  }
  return table;
})();

/** CRC-32 as PNG chunks use it, over one or more byte ranges in order. */
export function pngCrc32(...parts: readonly Uint8Array[]): number {
  let crc = 0xffffffff;
  for (const part of parts) {
    for (const byte of part) crc = (CRC_TABLE[(crc ^ byte) & 0xff] ?? 0) ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

interface PngChunk {
  readonly type: string;
  /** Offset of the chunk's length field. */
  readonly start: number;
  /** Offset just past the chunk's CRC. */
  readonly end: number;
  readonly data: Uint8Array;
  readonly crcValid: boolean;
}

function readUint32(bytes: Uint8Array, offset: number): number {
  return new DataView(bytes.buffer, bytes.byteOffset + offset, 4).getUint32(0);
}

function asciiOf(bytes: Uint8Array): string {
  let text = "";
  for (const byte of bytes) text += String.fromCharCode(byte);
  return text;
}

function asciiBytes(text: string): Uint8Array {
  const bytes = new Uint8Array(text.length);
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    if (code > 0x7e || (code < 0x20 && code !== 0x0a)) throw new DrawingFormatError("drawing text must be printable ASCII");
    bytes[index] = code;
  }
  return bytes;
}

/**
 * Splits a PNG into chunks through IEND.
 *
 * @throws {DrawingFormatError} When the signature is missing or a chunk runs past the end of the file.
 */
function pngChunks(bytes: Uint8Array): PngChunk[] {
  if (bytes.length < PNG_SIGNATURE.length || PNG_SIGNATURE.some((byte, index) => bytes[index] !== byte)) {
    throw new DrawingFormatError("not a PNG file");
  }
  const chunks: PngChunk[] = [];
  let offset = PNG_SIGNATURE.length;
  while (offset < bytes.length) {
    if (offset + 12 > bytes.length) throw new DrawingFormatError("PNG chunk header is truncated");
    const length = readUint32(bytes, offset);
    const dataStart = offset + 8;
    const dataEnd = dataStart + length;
    if (length > 0x7fffffff || dataEnd + 4 > bytes.length) throw new DrawingFormatError("PNG chunk is truncated");
    const typeBytes = bytes.subarray(offset + 4, dataStart);
    const data = bytes.subarray(dataStart, dataEnd);
    const crcValid = pngCrc32(typeBytes, data) === readUint32(bytes, dataEnd);
    const type = asciiOf(typeBytes);
    chunks.push({ type, start: offset, end: dataEnd + 4, data, crcValid });
    offset = dataEnd + 4;
    if (type === "IEND") return chunks;
  }
  throw new DrawingFormatError("PNG has no IEND chunk");
}

const KEYWORD_BYTES = asciiBytes(DRAWING_CHUNK_KEYWORD);

/** Whether a `tEXt` chunk's data starts with the drawing keyword. */
function isDrawingText(chunk: PngChunk): boolean {
  if (chunk.type !== "tEXt" || chunk.data.length <= KEYWORD_BYTES.length) return false;
  if (chunk.data[KEYWORD_BYTES.length] !== 0) return false;
  return KEYWORD_BYTES.every((byte, index) => chunk.data[index] === byte);
}

function chunkBytes(type: string, data: Uint8Array): Uint8Array {
  const typeBytes = asciiBytes(type);
  const chunk = new Uint8Array(12 + data.length);
  const view = new DataView(chunk.buffer);
  view.setUint32(0, data.length);
  chunk.set(typeBytes, 4);
  chunk.set(data, 8);
  view.setUint32(8 + data.length, pngCrc32(typeBytes, data));
  return chunk;
}

/**
 * Writes a drawing's strokes into a PNG as a `tEXt` chunk before IEND, replacing a drawing chunk the PNG already has.
 *
 * @throws {DrawingFormatError} When the PNG is malformed or the stroke JSON exceeds {@link DRAWING_MAX_JSON_BYTES}.
 */
export function encodeDrawingPng(png: Uint8Array, drawing: Drawing): Uint8Array<ArrayBuffer> {
  const json = serializeDrawing(drawing);
  if (json.length > DRAWING_MAX_JSON_BYTES) throw new DrawingFormatError("drawing data is too large");
  const text = asciiBytes(json);
  const data = new Uint8Array(KEYWORD_BYTES.length + 1 + text.length);
  data.set(KEYWORD_BYTES, 0);
  data.set(text, KEYWORD_BYTES.length + 1);
  const drawingChunk = chunkBytes("tEXt", data);
  const parts: Uint8Array[] = [png.subarray(0, PNG_SIGNATURE.length)];
  for (const chunk of pngChunks(png)) {
    if (isDrawingText(chunk)) continue;
    if (chunk.type === "IEND") parts.push(drawingChunk);
    parts.push(png.subarray(chunk.start, chunk.end));
  }
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const output = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.length;
  }
  return output;
}

/** What a PNG holds: no drawing chunk, a drawing chunk that cannot be used, or a drawing. */
export type DrawingPngRead =
  | { readonly status: "missing" }
  | { readonly status: "invalid"; readonly reason: string }
  | { readonly status: "found"; readonly drawing: Drawing };

/** Reads the drawing a PNG carries, validating the chunk CRC and its JSON. Bytes that are not a PNG hold none. */
export function readDrawingPng(bytes: Uint8Array): DrawingPngRead {
  let chunks: PngChunk[];
  try {
    chunks = pngChunks(bytes);
  } catch (error: unknown) {
    if (error instanceof DrawingFormatError && error.message === "not a PNG file") return { status: "missing" };
    return { status: "invalid", reason: error instanceof Error ? error.message : "PNG could not be read" };
  }
  const chunk = chunks.find(isDrawingText);
  if (!chunk) return { status: "missing" };
  if (!chunk.crcValid) return { status: "invalid", reason: "drawing chunk CRC does not match" };
  const text = chunk.data.subarray(KEYWORD_BYTES.length + 1);
  if (text.length > DRAWING_MAX_JSON_BYTES) return { status: "invalid", reason: "drawing data is too large" };
  try {
    return { status: "found", drawing: parseDrawingJson(asciiOf(text)) };
  } catch (error: unknown) {
    return { status: "invalid", reason: error instanceof Error ? error.message : "drawing data is invalid" };
  }
}
