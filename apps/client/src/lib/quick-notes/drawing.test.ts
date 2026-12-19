import { describe, expect, it } from "vitest";
import {
  DRAWING_CHUNK_KEYWORD,
  DRAWING_EXPORT_MAX_EDGE,
  DRAWING_EXPORT_MAX_PIXELS,
  DRAWING_EXPORT_WIDTH,
  DRAWING_HISTORY_LIMIT,
  DRAWING_MAX_HEIGHT,
  DRAWING_MAX_JSON_BYTES,
  DRAWING_MAX_STROKE_POINTS,
  DRAWING_MIN_SAVED_HEIGHT,
  DRAWING_WIDTH,
  appendDrawingPoint,
  clampDrawingMove,
  clampDrawingPoint,
  createDrawingHistory,
  drawingExportScale,
  drawingHistoryReducer,
  drawingPointInPolygon,
  drawingSavedHeight,
  drawingSegmentDistance,
  drawingStrokeAt,
  drawingStrokeCommands,
  drawingStrokesBounds,
  drawingStrokesInLasso,
  drawingStrokesTouched,
  encodeDrawingPng,
  grownDrawingHeight,
  moveDrawingStrokes,
  parseDrawingJson,
  pngCrc32,
  readDrawingPng,
  removeDrawingStrokes,
  serializeDrawing,
  traceDrawingPath,
  type Drawing,
  type DrawingPoint,
  type DrawingStroke,
} from "./drawing";

function stroke(id: string, points: [number, number][], overrides: Partial<DrawingStroke> = {}): DrawingStroke {
  return {
    id,
    brush: "pen",
    color: "#202124",
    size: 4,
    points: points.map(([x, y]) => ({ x, y })),
    ...overrides,
  };
}

function chunk(type: string, data: Uint8Array, crc?: number): Uint8Array {
  const typeBytes = new TextEncoder().encode(type);
  const bytes = new Uint8Array(12 + data.length);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, data.length);
  bytes.set(typeBytes, 4);
  bytes.set(data, 8);
  view.setUint32(8 + data.length, crc ?? pngCrc32(typeBytes, data));
  return bytes;
}

function concat(...parts: Uint8Array[]): Uint8Array {
  const output = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.length;
  }
  return output;
}

const SIGNATURE = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const IHDR = chunk("IHDR", new Uint8Array([0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
const IDAT = chunk("IDAT", new Uint8Array([0x78, 0x9c, 0x63, 0x60, 0, 0, 0, 2, 0, 1]));
const IEND = chunk("IEND", new Uint8Array());

/** A small PNG made of real chunk framing; its pixel data does not need to decode. */
function png(...extra: Uint8Array[]): Uint8Array {
  return concat(SIGNATURE, IHDR, IDAT, ...extra, IEND);
}

function textChunk(keyword: string, text: string, crc?: number): Uint8Array {
  const encoder = new TextEncoder();
  return chunk("tEXt", concat(encoder.encode(keyword), new Uint8Array([0]), encoder.encode(text)), crc);
}

function chunkTypes(bytes: Uint8Array): string[] {
  const types: string[] = [];
  let offset = 8;
  const view = new DataView(bytes.buffer, bytes.byteOffset);
  while (offset < bytes.length) {
    const length = view.getUint32(offset);
    types.push(new TextDecoder().decode(bytes.subarray(offset + 4, offset + 8)));
    offset += 12 + length;
  }
  return types;
}

const sample: Drawing = {
  height: 1400,
  strokes: [
    stroke("a", [[10, 20], [30.25, 40.04], [55.5, 60]]),
    stroke("b", [[500, 700]], { brush: "highlighter", color: "#fbbc04", size: 40 }),
  ],
};

describe("drawing chunk", () => {
  it("round trips strokes through a PNG, rounding coordinates to one decimal", () => {
    const encoded = encodeDrawingPng(png(), sample);
    const read = readDrawingPng(encoded);
    expect(read.status).toBe("found");
    if (read.status !== "found") return;
    expect(read.drawing.height).toBe(1400);
    expect(read.drawing.strokes).toHaveLength(2);
    expect(read.drawing.strokes[0]?.points).toEqual([{ x: 10, y: 20 }, { x: 30.3, y: 40 }, { x: 55.5, y: 60 }]);
    expect(read.drawing.strokes[1]).toMatchObject({ brush: "highlighter", color: "#fbbc04", size: 40 });
    expect(new Set(read.drawing.strokes.map((item) => item.id)).size).toBe(2);
  });

  it("writes the chunk just before IEND and keeps the other chunks in order", () => {
    const encoded = encodeDrawingPng(png(textChunk("Software", "test")), sample);
    expect(chunkTypes(encoded)).toEqual(["IHDR", "IDAT", "tEXt", "tEXt", "IEND"]);
  });

  it("replaces an existing drawing chunk instead of adding a second one", () => {
    const first = encodeDrawingPng(png(), sample);
    const second = encodeDrawingPng(first, { height: 900, strokes: [] });
    expect(chunkTypes(second)).toEqual(["IHDR", "IDAT", "tEXt", "IEND"]);
    const read = readDrawingPng(second);
    expect(read.status === "found" && read.drawing.height).toBe(900);
  });

  it("reports a PNG without a drawing chunk, and bytes that are not a PNG, as missing", () => {
    expect(readDrawingPng(png(textChunk("Software", "x")))).toEqual({ status: "missing" });
    expect(readDrawingPng(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]))).toEqual({ status: "missing" });
    expect(readDrawingPng(new Uint8Array())).toEqual({ status: "missing" });
  });

  it("ignores a text chunk whose keyword only starts like the drawing keyword", () => {
    expect(readDrawingPng(png(textChunk(`${DRAWING_CHUNK_KEYWORD}-old`, "{}")))).toEqual({ status: "missing" });
  });

  it("rejects a drawing chunk whose CRC does not match", () => {
    const json = serializeDrawing(sample);
    const read = readDrawingPng(png(textChunk(DRAWING_CHUNK_KEYWORD, json, 0x12345678)));
    expect(read).toEqual({ status: "invalid", reason: "drawing chunk CRC does not match" });
  });

  it("rejects a corrupted chunk body even when the framing is intact", () => {
    const encoded = encodeDrawingPng(png(), sample);
    const corrupted = encoded.slice();
    // The last JSON byte sits before the drawing chunk's CRC and the 12-byte IEND chunk.
    const index = corrupted.length - IEND.length - 5;
    expect(corrupted[index]).toBe("}".charCodeAt(0));
    corrupted[index] = "]".charCodeAt(0);
    expect(readDrawingPng(corrupted).status).toBe("invalid");
  });

  it("rejects truncated files and files without IEND", () => {
    const encoded = encodeDrawingPng(png(), sample);
    expect(readDrawingPng(encoded.subarray(0, encoded.length - 20)).status).toBe("invalid");
    expect(readDrawingPng(concat(SIGNATURE, IHDR)).status).toBe("invalid");
    expect(() => encodeDrawingPng(concat(SIGNATURE, IHDR), sample)).toThrow();
  });

  it("rejects chunk text that is not JSON or is too large", () => {
    expect(readDrawingPng(png(textChunk(DRAWING_CHUNK_KEYWORD, "not json")))).toMatchObject({ status: "invalid" });
    expect(() => parseDrawingJson(" ".repeat(DRAWING_MAX_JSON_BYTES + 1))).toThrow(/too large/u);
  });

  it("matches the standard CRC-32 check value", () => {
    expect(pngCrc32(new TextEncoder().encode("123456789"))).toBe(0xcbf43926);
    expect(pngCrc32(new TextEncoder().encode("1234"), new TextEncoder().encode("56789"))).toBe(0xcbf43926);
  });
});

describe("parseDrawingJson", () => {
  const valid = { v: 1, w: DRAWING_WIDTH, h: 800, s: [{ t: "pen", c: "#202124", z: 4, p: [1, 2, 3, 4] }] };
  const withStroke = (changes: Record<string, unknown>) => JSON.stringify({ ...valid, s: [{ ...valid.s[0], ...changes }] });

  it("accepts the stored shape", () => {
    expect(parseDrawingJson(JSON.stringify(valid)).strokes[0]?.points).toEqual([{ x: 1, y: 2 }, { x: 3, y: 4 }]);
  });

  it.each([
    ["an unknown version", { ...valid, v: 2 }],
    ["another width", { ...valid, w: 500 }],
    ["a zero height", { ...valid, h: 0 }],
    ["a height past the limit", { ...valid, h: DRAWING_MAX_HEIGHT + 1 }],
    ["a string height", { ...valid, h: "800" }],
    ["strokes that are not an array", { ...valid, s: {} }],
    ["an array root", [valid]],
  ])("rejects %s", (_name, value) => {
    expect(() => parseDrawingJson(JSON.stringify(value))).toThrow();
  });

  it.each([
    ["an unknown brush", { t: "spray" }],
    ["an invalid color", { c: "red" }],
    ["an uppercase color", { c: "#FFFFFF" }],
    ["a zero size", { z: 0 }],
    ["an oversized stroke", { z: 500 }],
    ["an odd point list", { p: [1, 2, 3] }],
    ["an empty point list", { p: [] }],
    ["a non-numeric point", { p: [1, "2"] }],
    ["a point left of the page", { p: [-1, 2] }],
    ["a point below the page", { p: [1, 801] }],
  ])("rejects a stroke with %s", (_name, changes) => {
    expect(() => parseDrawingJson(withStroke(changes))).toThrow();
  });

  it("rejects a stroke with too many points", () => {
    const points = Array.from({ length: (DRAWING_MAX_STROKE_POINTS + 1) * 2 }, () => 1);
    expect(() => parseDrawingJson(withStroke({ p: points }))).toThrow(/too many points/u);
  });

  it("rejects non-finite numbers that a hand-written chunk could carry", () => {
    expect(() => parseDrawingJson(withStroke({ p: [1, 1e400] }))).toThrow();
  });
});

describe("stroke building", () => {
  it("skips points closer than the minimum distance and rounds the rest", () => {
    let points = appendDrawingPoint([], { x: 10.04, y: 10 }, 2);
    expect(points).toEqual([{ x: 10, y: 10 }]);
    const same = appendDrawingPoint(points, { x: 11, y: 10 }, 2);
    expect(same).toBe(points);
    points = appendDrawingPoint(points, { x: 13.26, y: 10 }, 2);
    expect(points.at(-1)).toEqual({ x: 13.3, y: 10 });
  });

  it("stops a stroke at its point limit", () => {
    const full = Array.from({ length: DRAWING_MAX_STROKE_POINTS }, (_, index) => ({ x: 0, y: index }));
    expect(appendDrawingPoint(full, { x: 500, y: 500 }, 0)).toBe(full);
  });

  it("keeps points on the page", () => {
    expect(clampDrawingPoint({ x: -5, y: 2000 }, 1200)).toEqual({ x: 0, y: 1200 });
  });

  it("smooths through midpoints and ends on the last sample", () => {
    const commands = drawingStrokeCommands([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }, { x: 20, y: 10 }]);
    expect(commands).toEqual([
      { kind: "move", x: 0, y: 0 },
      { kind: "quad", cx: 10, cy: 0, x: 10, y: 5 },
      { kind: "quad", cx: 10, cy: 10, x: 15, y: 10 },
      { kind: "line", x: 20, y: 10 },
    ]);
  });

  it("draws a single point as a tiny segment and two points as a line", () => {
    expect(drawingStrokeCommands([{ x: 5, y: 5 }])).toEqual([{ kind: "move", x: 5, y: 5 }, { kind: "line", x: 5.01, y: 5 }]);
    expect(drawingStrokeCommands([{ x: 0, y: 0 }, { x: 4, y: 4 }])).toHaveLength(2);
    expect(drawingStrokeCommands([])).toEqual([]);
  });

  it("traces commands onto a path target", () => {
    const calls: string[] = [];
    traceDrawingPath({
      moveTo: (x, y) => calls.push(`M${x},${y}`),
      lineTo: (x, y) => calls.push(`L${x},${y}`),
      quadraticCurveTo: (cx, cy, x, y) => calls.push(`Q${cx},${cy},${x},${y}`),
    }, drawingStrokeCommands([{ x: 0, y: 0 }, { x: 2, y: 0 }, { x: 2, y: 2 }]));
    expect(calls).toEqual(["M0,0", "Q2,0,2,1", "L2,2"]);
  });

  it("grows the page by half a screen once ink nears the bottom, up to the limit", () => {
    expect(grownDrawingHeight(1000, 500, 800)).toBe(1000);
    expect(grownDrawingHeight(1000, 850, 800)).toBe(1250);
    expect(grownDrawingHeight(DRAWING_MAX_HEIGHT, DRAWING_MAX_HEIGHT, 800)).toBe(DRAWING_MAX_HEIGHT);
    expect(grownDrawingHeight(1000, 990, 0)).toBe(1000);
  });
});

describe("eraser hits", () => {
  const strokes = [
    stroke("left", [[100, 100], [100, 300]]),
    stroke("right", [[600, 100], [600, 300]], { size: 20 }),
    stroke("dot", [[800, 800]]),
  ];

  it("erases strokes the eraser path crosses even between sampled points", () => {
    expect(drawingStrokesTouched(strokes, { x: 50, y: 200 }, { x: 150, y: 200 }, 2)).toEqual(["left"]);
  });

  it("counts the stroke width toward the reach", () => {
    expect(drawingStrokesTouched(strokes, { x: 611, y: 50 }, { x: 611, y: 350 }, 2)).toEqual(["right"]);
    expect(drawingStrokesTouched(strokes, { x: 613, y: 50 }, { x: 613, y: 350 }, 2)).toEqual([]);
  });

  it("hits single-point strokes and a resting eraser", () => {
    expect(drawingStrokesTouched(strokes, { x: 805, y: 800 }, { x: 805, y: 800 }, 4)).toEqual(["dot"]);
    expect(drawingStrokesTouched(strokes, { x: 900, y: 900 }, { x: 900, y: 900 }, 4)).toEqual([]);
  });

  it("measures zero distance between crossing segments", () => {
    expect(drawingSegmentDistance({ x: 0, y: 0 }, { x: 10, y: 10 }, { x: 0, y: 10 }, { x: 10, y: 0 })).toBe(0);
    expect(drawingSegmentDistance({ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 0, y: 3 }, { x: 10, y: 3 })).toBe(3);
  });

  it("finds the topmost stroke under a tap", () => {
    const stacked = [stroke("below", [[0, 0], [100, 0]]), stroke("above", [[50, -10], [50, 10]])];
    expect(drawingStrokeAt(stacked, { x: 50, y: 0 }, 3)).toBe("above");
    expect(drawingStrokeAt(stacked, { x: 500, y: 500 }, 3)).toBeNull();
  });
});

describe("lasso selection", () => {
  const square: DrawingPoint[] = [{ x: 0, y: 0 }, { x: 200, y: 0 }, { x: 200, y: 200 }, { x: 0, y: 200 }];

  it("tests points against a free-form loop", () => {
    expect(drawingPointInPolygon({ x: 100, y: 100 }, square)).toBe(true);
    expect(drawingPointInPolygon({ x: 300, y: 100 }, square)).toBe(false);
    const concave = [{ x: 0, y: 0 }, { x: 100, y: 0 }, { x: 50, y: 50 }, { x: 100, y: 100 }, { x: 0, y: 100 }];
    expect(drawingPointInPolygon({ x: 90, y: 50 }, concave)).toBe(false);
    expect(drawingPointInPolygon({ x: 20, y: 50 }, concave)).toBe(true);
  });

  it("selects whole strokes with most of their points inside the loop", () => {
    const strokes = [
      stroke("inside", [[10, 10], [50, 50]]),
      stroke("half", [[150, 150], [250, 250]]),
      stroke("mostly-out", [[150, 150], [250, 250], [300, 300]]),
      stroke("outside", [[400, 400]]),
    ];
    expect(drawingStrokesInLasso(strokes, square)).toEqual(["inside", "half"]);
  });

  it("selects nothing with a loop of fewer than three points", () => {
    expect(drawingStrokesInLasso([stroke("a", [[1, 1]])], square.slice(0, 2))).toEqual([]);
  });
});

describe("moving and removing strokes", () => {
  const strokes = [stroke("a", [[100, 100], [200, 150]], { size: 10 }), stroke("b", [[500, 500]])];

  it("measures bounds including half the stroke width", () => {
    expect(drawingStrokesBounds(strokes.slice(0, 1))).toEqual({ minX: 95, minY: 95, maxX: 205, maxY: 155 });
    expect(drawingStrokesBounds([])).toBeNull();
  });

  it("moves only the selected strokes and keeps the others identical", () => {
    const moved = moveDrawingStrokes(strokes, new Set(["a"]), 10.04, -20);
    expect(moved[0]?.points).toEqual([{ x: 110, y: 80 }, { x: 210, y: 130 }]);
    expect(moved[0]?.id).toBe("a");
    expect(moved[1]).toBe(strokes[1]);
  });

  it("limits a move to the page edges and the tallest page", () => {
    const bounds = { minX: 95, minY: 95, maxX: 205, maxY: 155 };
    expect(clampDrawingMove(bounds, -500, -500)).toEqual({ x: -95, y: -95 });
    expect(clampDrawingMove(bounds, 2000, 20)).toEqual({ x: DRAWING_WIDTH - 205, y: 20 });
    expect(clampDrawingMove(bounds, 0, DRAWING_MAX_HEIGHT * 2)).toEqual({ x: 0, y: DRAWING_MAX_HEIGHT - 155 });
  });

  it("removes strokes by id", () => {
    expect(removeDrawingStrokes(strokes, new Set(["a"])).map((item) => item.id)).toEqual(["b"]);
  });
});

describe("drawing history", () => {
  const first = [stroke("a", [[1, 1]])];
  const second = [...first, stroke("b", [[2, 2]])];

  it("undoes and redoes commits", () => {
    let history = createDrawingHistory([]);
    history = drawingHistoryReducer(history, { type: "commit", strokes: first });
    history = drawingHistoryReducer(history, { type: "commit", strokes: second });
    history = drawingHistoryReducer(history, { type: "undo" });
    expect(history.present).toBe(first);
    history = drawingHistoryReducer(history, { type: "undo" });
    expect(history.present).toEqual([]);
    history = drawingHistoryReducer(history, { type: "redo" });
    expect(history.present).toBe(first);
    expect(history.future).toEqual([second]);
  });

  it("returns to the opening strokes by reference after undoing every edit", () => {
    const initial = createDrawingHistory(first);
    let history = drawingHistoryReducer(initial, { type: "commit", strokes: second });
    history = drawingHistoryReducer(history, { type: "undo" });
    expect(history.present).toBe(initial.present);
  });

  it("drops redo steps on a new commit", () => {
    let history = drawingHistoryReducer(createDrawingHistory([]), { type: "commit", strokes: first });
    history = drawingHistoryReducer(history, { type: "undo" });
    history = drawingHistoryReducer(history, { type: "commit", strokes: second });
    expect(history.future).toEqual([]);
    expect(drawingHistoryReducer(history, { type: "redo" })).toBe(history);
  });

  it("ignores steps with nothing to step to and commits of the present strokes", () => {
    const history = createDrawingHistory(first);
    expect(drawingHistoryReducer(history, { type: "undo" })).toBe(history);
    expect(drawingHistoryReducer(history, { type: "redo" })).toBe(history);
    expect(drawingHistoryReducer(history, { type: "commit", strokes: history.present })).toBe(history);
  });

  it("keeps a bounded number of undo steps", () => {
    let history = createDrawingHistory([]);
    for (let index = 0; index < DRAWING_HISTORY_LIMIT + 10; index += 1) {
      history = drawingHistoryReducer(history, { type: "commit", strokes: [stroke(String(index), [[1, 1]])] });
    }
    expect(history.past).toHaveLength(DRAWING_HISTORY_LIMIT);
  });
});

describe("drawingSavedHeight", () => {
  it("trims the blank tail below the ink and keeps a margin", () => {
    expect(drawingSavedHeight([stroke("a", [[10, 900]], { size: 10 })], 3000)).toBe(945);
  });

  it("keeps small sketches at the shortest saved height and never exceeds the page", () => {
    expect(drawingSavedHeight([stroke("a", [[10, 20]])], 3000)).toBe(DRAWING_MIN_SAVED_HEIGHT);
    expect(drawingSavedHeight([], 3000)).toBe(DRAWING_MIN_SAVED_HEIGHT);
    expect(drawingSavedHeight([stroke("a", [[10, 395]])], 400)).toBe(400);
  });
});

describe("drawingExportScale", () => {
  it("exports at the full width for ordinary pages", () => {
    expect(drawingExportScale(1500)).toBe(DRAWING_EXPORT_WIDTH / DRAWING_WIDTH);
  });

  it("scales tall pages down within the area and edge caps", () => {
    const scale = drawingExportScale(DRAWING_MAX_HEIGHT);
    expect(DRAWING_WIDTH * scale * DRAWING_MAX_HEIGHT * scale).toBeLessThanOrEqual(DRAWING_EXPORT_MAX_PIXELS + 1);
    expect(DRAWING_MAX_HEIGHT * scale).toBeLessThanOrEqual(DRAWING_EXPORT_MAX_EDGE);
  });
});
