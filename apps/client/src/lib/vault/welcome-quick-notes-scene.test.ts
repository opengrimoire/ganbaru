import { describe, expect, it, vi } from "vitest";
import { expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import { PALETTE_SIZE } from "$lib/calendar/types";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { BOTTOM_SHEET_SETTLE_MS, bottomSheetHeights, settleBottomSheet } from "$lib/mobile/bottom-sheet";
import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
import { QUICK_NOTE_DEFAULT_TAGS } from "$lib/quick-notes/default-tags";
import { QUICK_NOTE_CARD_IMAGE_LIMIT, quickNoteCardImagePreview } from "$lib/quick-notes/image-layout";
import {
  QUICK_NOTES_BEATS,
  QUICK_NOTES_CAST,
  QUICK_NOTES_CURSOR,
  QUICK_NOTES_DRAWING,
  QUICK_NOTES_DRAWING_HEIGHT,
  QUICK_NOTES_DRAWING_MS,
  QUICK_NOTES_DRAWING_STROKE_SPANS,
  QUICK_NOTES_DRAWING_WIDTH,
  QUICK_NOTES_EDITOR_FADE_MS,
  QUICK_NOTES_INSERT_MS,
  QUICK_NOTES_MOBILE_BEATS,
  QUICK_NOTES_FILTER_MS,
  QUICK_NOTES_FILTER_TAG,
  QUICK_NOTES_FILTER_TARGET,
  QUICK_NOTES_FILTERED_NOTES,
  QUICK_NOTES_IDEA_NOTE,
  QUICK_NOTES_IDEA_TAG,
  QUICK_NOTES_JOURNAL_NOTE,
  QUICK_NOTES_OTHER_NOTES,
  QUICK_NOTES_PEN_TARGET,
  QUICK_NOTES_PIN_GLIDE_MS,
  QUICK_NOTES_PINNED_NOTE,
  QUICK_NOTES_RECOLOR_MS,
  QUICK_NOTES_RECORDED_MS,
  QUICK_NOTES_RECORDING_MS,
  QUICK_NOTES_REFERENCE_PHOTOS,
  QUICK_NOTES_SELECTION_BAR_MS,
  QUICK_NOTES_SWIPE_DRAG,
  QUICK_NOTES_SWIPE_REACH,
  QUICK_NOTES_TAG_ORDER,
  QUICK_NOTES_TOUCH,
  quickNotesDrawing,
  quickNotesDrawingInk,
  quickNotesEditor,
  quickNotesInserted,
  quickNotesFiltered,
  quickNotesJournalInserted,
  quickNotesOverlay,
  quickNotesPanelClose,
  quickNotesPanelShown,
  quickNotesPinned,
  quickNotesRecorder,
  quickNotesSceneBeats,
  quickNotesSceneColors,
  quickNotesSceneEnd,
  quickNotesSceneStill,
  quickNotesSelection,
  quickNotesSheetOffset,
} from "./welcome-quick-notes-scene";

// Load test-only Node APIs without introducing Node globals into the browser type environment.
const { readFileSync } = await vi.importActual<{ readFileSync: (path: string) => Uint8Array }>("node:fs");
const { fileURLToPath, URL: NodeUrl } = await vi.importActual<{
  URL: typeof URL;
  fileURLToPath: (url: string) => string;
}>("node:url");

/** The bytes of the references note's photo `number`, counted from 1. */
function referencePhoto(number: number): Uint8Array {
  return readFileSync(fileURLToPath(new NodeUrl(`../../../static/welcome/flowers/flower-${number}.webp`, import.meta.url).href));
}

/** The ASCII text of `bytes` from `start` to `end`. */
function ascii(bytes: Uint8Array, start: number, end: number): string {
  return String.fromCharCode(...bytes.subarray(start, end));
}

const B = QUICK_NOTES_BEATS;
const M = QUICK_NOTES_MOBILE_BEATS;
const TEXTS = { ideaBody: "Plant basil on the balcony", journalTitle: "2026-12-09" };

/** Every step of a scene, for properties that must hold throughout. */
function moments(end: number, step = 10): number[] {
  return Array.from({ length: Math.floor(end / step) + 1 }, (_, index) => index * step);
}

describe("welcome quick notes scene", () => {
  it("keeps its beats in order", () => {
    for (const beats of [Object.values(B), Object.values(M)]) {
      expect(beats).toEqual([...beats].sort((a, b) => a - b));
    }
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const mobile of [false, true]) {
      for (const elapsed of moments(quickNotesSceneEnd(mobile))) {
        const values = [
          quickNotesPinned(elapsed, mobile),
          quickNotesSelection(elapsed, mobile).bar,
          quickNotesInserted(elapsed, mobile),
          quickNotesFiltered(elapsed, mobile),
          quickNotesJournalInserted(elapsed, mobile),
        ];
        const editor = quickNotesEditor(elapsed, mobile, TEXTS);
        if (editor) values.push(editor.opacity, editor.tagged);
        const drawing = quickNotesDrawing(elapsed, mobile);
        if (drawing) values.push(drawing.opacity, drawing.progress);
        const recorder = quickNotesRecorder(elapsed, mobile);
        if (recorder) values.push(recorder.opacity, recorder.level);
        for (const value of values) {
          expect(value).toBeGreaterThanOrEqual(0);
          expect(value).toBeLessThanOrEqual(1);
        }
      }
    }
  });

  it("shows every tag on some note or the new idea, with untagged notes and journal entries dated before today", () => {
    const defaults = QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.key);
    expect(QUICK_NOTES_TAG_ORDER.slice(0, defaults.length)).toEqual(defaults);
    expect(QUICK_NOTES_TAG_ORDER).toContain("references");
    expect(new Set(QUICK_NOTES_TAG_ORDER).size).toBe(QUICK_NOTES_TAG_ORDER.length);
    for (const tag of QUICK_NOTES_TAG_ORDER) {
      expect(tag === QUICK_NOTES_IDEA_TAG || QUICK_NOTES_CAST.some((card) => card.tag === tag)).toBe(true);
    }
    expect(QUICK_NOTES_CAST.some((card) => card.tag === null)).toBe(true);
    const dated = QUICK_NOTES_CAST.filter((card) => card.daysAgo !== undefined);
    expect(dated.every((card) => card.tag === QUICK_NOTES_FILTER_TAG)).toBe(true);
    expect(dated.map((card) => card.daysAgo)).toEqual([1, 3]);
    expect(new Set(QUICK_NOTES_CAST.map((card) => card.key)).size).toBe(QUICK_NOTES_CAST.length);
  });

  it("gives the references note more photos than a card previews, each sized as its file and stripped of metadata", () => {
    const photoNotes = QUICK_NOTES_CAST.filter((card) => card.photos);
    expect(photoNotes.map((card) => [card.tag, card.titled])).toEqual([["references", true]]);
    expect(QUICK_NOTES_REFERENCE_PHOTOS.length).toBeGreaterThan(QUICK_NOTE_CARD_IMAGE_LIMIT);
    expect(quickNoteCardImagePreview(QUICK_NOTES_REFERENCE_PHOTOS).hidden).toBe(QUICK_NOTES_REFERENCE_PHOTOS.length - QUICK_NOTE_CARD_IMAGE_LIMIT);
    QUICK_NOTES_REFERENCE_PHOTOS.forEach((size, index) => {
      const bytes = referencePhoto(index + 1);
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      expect(ascii(bytes, 0, 4)).toBe("RIFF");
      expect(ascii(bytes, 8, 12)).toBe("WEBP");
      // A simple lossy file holds only its frame: EXIF and XMP need the extended format's VP8X chunk.
      expect(ascii(bytes, 12, 16)).toBe("VP8 ");
      expect(view.getUint32(16, true) + 20 + (view.getUint32(16, true) % 2)).toBe(bytes.byteLength);
      expect([view.getUint16(26, true) & 0x3fff, view.getUint16(28, true) & 0x3fff]).toEqual([size.width, size.height]);
    });
  });

  it("gives the References tag a color of its own, apart from the other tags and the accent", () => {
    for (const defaultColor of [0, 8, 14, 23, 26]) {
      const { tags, accent } = quickNotesSceneColors(defaultColor);
      const others = QUICK_NOTES_TAG_ORDER.filter((tag) => tag !== "references").map((tag) => tags[tag]);
      expect(others).not.toContain(tags.references);
      expect(accent).not.toBe(tags.references);
    }
  });

  it("filters down to the journal entries, which leaves out the pinned list, in their order", () => {
    expect(QUICK_NOTES_FILTER_TAG).toBe("journal");
    expect(QUICK_NOTES_IDEA_TAG).toBe("ideas");
    expect(QUICK_NOTES_FILTERED_NOTES).toEqual(QUICK_NOTES_CAST.filter((card) => card.tag === QUICK_NOTES_FILTER_TAG).map((card) => card.key));
    expect(QUICK_NOTES_FILTERED_NOTES.length).toBeGreaterThan(1);
    expect(QUICK_NOTES_FILTERED_NOTES).not.toContain(QUICK_NOTES_PINNED_NOTE);
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesFiltered(beats.filterTap, mobile)).toBe(0);
      expect(quickNotesFiltered(beats.filterTap + QUICK_NOTES_FILTER_MS / 2, mobile)).toBeGreaterThan(0);
      expect(quickNotesFiltered(beats.filterTap + QUICK_NOTES_FILTER_MS, mobile)).toBe(1);
      expect(quickNotesFiltered(beats.end, mobile)).toBe(1);
      expect(beats.filterTap).toBeGreaterThanOrEqual(beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS + QUICK_NOTES_INSERT_MS);
      expect(beats.filterTap + QUICK_NOTES_FILTER_MS).toBeLessThan(beats.journalComposerTap);
    }
  });

  it("pins a note further down, whose move to the top shows, and keeps the rest in their order under it", () => {
    const keys = QUICK_NOTES_CAST.map((card) => card.key);
    expect(keys.indexOf(QUICK_NOTES_PINNED_NOTE)).toBeGreaterThan(0);
    expect(QUICK_NOTES_OTHER_NOTES).toEqual(keys.filter((key) => key !== QUICK_NOTES_PINNED_NOTE));
    expect(QUICK_NOTES_CAST.find((card) => card.key === QUICK_NOTES_PINNED_NOTE)?.checklist?.length).toBeGreaterThan(0);
  });

  it("keeps the accent apart from the default note color and every tag color", () => {
    for (let defaultColor = 0; defaultColor < PALETTE_SIZE; defaultColor += 1) {
      const { tags, accent } = quickNotesSceneColors(defaultColor);
      expect(accent).not.toBe(defaultColor);
      expect(Object.values(tags)).not.toContain(accent);
      expect(accent).toBeGreaterThanOrEqual(0);
      expect(accent).toBeLessThan(PALETTE_SIZE);
      for (const tag of QUICK_NOTE_DEFAULT_TAGS) expect(tags[tag.key]).toBe(tag.color);
    }
  });

  it("glides the pinned note into place from the tap on Pin", () => {
    for (const mobile of [false, true]) {
      const { pinTap } = quickNotesSceneBeats(mobile);
      expect(quickNotesPinned(pinTap, mobile)).toBe(0);
      expect(quickNotesPinned(pinTap + QUICK_NOTES_PIN_GLIDE_MS / 2, mobile)).toBeGreaterThan(0);
      expect(quickNotesPinned(pinTap + QUICK_NOTES_PIN_GLIDE_MS, mobile)).toBe(1);
      expect(pinTap + QUICK_NOTES_PIN_GLIDE_MS).toBeLessThan(quickNotesSceneBeats(mobile).composerTap);
    }
  });

  it("selects the held note on a phone once the hold is long enough, keeps it through Pin, and ends it on Take a note", () => {
    const selectedAt = M.pinHold + TOUCH_LONG_PRESS_MS;
    expect(selectedAt).toBeLessThan(M.pinHoldLift);
    expect(quickNotesSelection(selectedAt - 1, true)).toEqual({ note: null, bar: 0 });
    expect(quickNotesSelection(selectedAt + QUICK_NOTES_SELECTION_BAR_MS, true)).toEqual({ note: QUICK_NOTES_PINNED_NOTE, bar: 1 });
    expect(quickNotesSelection(M.pinTap + 10, true).note).toBe(QUICK_NOTES_PINNED_NOTE);
    expect(quickNotesSelection(M.composerTap, true).note).toBeNull();
    expect(quickNotesSelection(M.composerTap + QUICK_NOTES_SELECTION_BAR_MS, true).bar).toBe(0);
    for (const elapsed of moments(B.end)) expect(quickNotesSelection(elapsed, false)).toEqual({ note: null, bar: 0 });
  });

  it("opens the editor's overlays one at a time, each from its tap to the tap that closes it", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesOverlay(beats.tagTap - 1, mobile)).toBeNull();
      expect(quickNotesOverlay(beats.tagTap, mobile)).toBe("tags");
      expect(quickNotesOverlay(beats.tagPick, mobile)).not.toBe("tags");
      expect(quickNotesOverlay(beats.drawTap, mobile)).toBe("drawing");
      expect(quickNotesOverlay(beats.doneTap + QUICK_NOTES_EDITOR_FADE_MS - 1, mobile)).toBe("drawing");
      expect(quickNotesOverlay(beats.recordTap, mobile)).toBe("recorder");
      expect(quickNotesOverlay(beats.stopTap + QUICK_NOTES_EDITOR_FADE_MS - 1, mobile)).toBe("recorder");
      expect(quickNotesOverlay(beats.stopTap + QUICK_NOTES_EDITOR_FADE_MS, mobile)).toBeNull();
      expect(quickNotesOverlay(beats.closeTap, mobile)).toBeNull();
      expect(beats.doneTap + QUICK_NOTES_EDITOR_FADE_MS).toBeLessThanOrEqual(mobile ? M.recordAddTap : B.recordTap);
    }
    expect(quickNotesOverlay(M.drawAddTap, true)).toBe("add");
    expect(quickNotesOverlay(M.recordAddTap, true)).toBe("add");
    expect(quickNotesOverlay(M.recordTap, true)).toBe("recorder");
    for (const elapsed of moments(B.end)) expect(quickNotesOverlay(elapsed, false)).not.toBe("add");
  });

  it("draws the strokes one after another at the drawing's pace, lifting the pen between them", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(beats.strokeEnd - beats.strokeStart).toBe(QUICK_NOTES_DRAWING_MS);
      expect(quickNotesDrawing(beats.strokeStart, mobile)?.progress).toBe(0);
      expect(quickNotesDrawing(beats.strokeEnd, mobile)?.progress).toBe(1);
    }
    expect(QUICK_NOTES_DRAWING_STROKE_SPANS).toHaveLength(QUICK_NOTES_DRAWING.length);
    expect(QUICK_NOTES_DRAWING_STROKE_SPANS[0]?.start).toBe(0);
    expect(QUICK_NOTES_DRAWING_STROKE_SPANS.at(-1)?.end).toBe(1);
    for (const [index, span] of QUICK_NOTES_DRAWING_STROKE_SPANS.entries()) {
      expect(span.end).toBeGreaterThan(span.start);
      const next = QUICK_NOTES_DRAWING_STROKE_SPANS[index + 1];
      if (next) expect(next.start).toBeGreaterThan(span.end);
    }
    const done = quickNotesDrawingInk(1);
    expect(done.strokes).toEqual(QUICK_NOTES_DRAWING.map((stroke) => [...stroke]));
    expect(done.tip).toEqual(QUICK_NOTES_DRAWING.at(-1)?.at(-1));
    expect(quickNotesDrawingInk(0).strokes).toEqual([[QUICK_NOTES_DRAWING[0]?.[0]]]);
    let previous = 0;
    for (let step = 0; step <= 200; step += 1) {
      const ink = quickNotesDrawingInk(step / 200);
      const count = ink.strokes.reduce((sum, stroke) => sum + stroke.length, 0);
      expect(count).toBeGreaterThanOrEqual(previous);
      previous = count;
      for (const [x, y] of [...ink.strokes.flat(), ink.tip]) {
        expect(x).toBeGreaterThanOrEqual(0);
        expect(x).toBeLessThanOrEqual(QUICK_NOTES_DRAWING_WIDTH);
        expect(y).toBeGreaterThanOrEqual(0);
        expect(y).toBeLessThanOrEqual(QUICK_NOTES_DRAWING_HEIGHT);
      }
    }
  });

  it("lifts the pen from one stroke's end straight to the next one's start without inking", () => {
    const [first, second] = QUICK_NOTES_DRAWING_STROKE_SPANS;
    if (!first || !second) throw new Error("The sketch has fewer than two strokes");
    const lifted = quickNotesDrawingInk((first.end + second.start) / 2);
    expect(lifted.strokes).toHaveLength(1);
    const from = QUICK_NOTES_DRAWING[0]?.at(-1);
    const to = QUICK_NOTES_DRAWING[1]?.[0];
    if (!from || !to) throw new Error("The sketch's first strokes are empty");
    expect(lifted.tip[0]).toBeCloseTo((from[0] + to[0]) / 2, 5);
    expect(lifted.tip[1]).toBeCloseTo((from[1] + to[1]) / 2, 5);
  });

  it("draws by hand rather than with a ruler: no stroke is a perfectly straight run of points", () => {
    for (const stroke of QUICK_NOTES_DRAWING) {
      const start = stroke[0];
      const end = stroke.at(-1);
      if (!start || !end || stroke.length < 3) continue;
      const length = Math.hypot(end[0] - start[0], end[1] - start[1]);
      const farthest = Math.max(
        ...stroke.map(([x, y]) => (length === 0 ? Math.hypot(x - start[0], y - start[1]) : Math.abs((end[0] - start[0]) * (start[1] - y) - (start[0] - x) * (end[1] - start[1])) / length)),
      );
      expect(farthest).toBeGreaterThan(0.1);
    }
  });

  it("lifts the pen clearly off the page between strokes, for longer before a new part of the sketch", () => {
    for (const [index, span] of QUICK_NOTES_DRAWING_STROKE_SPANS.entries()) {
      const next = QUICK_NOTES_DRAWING_STROKE_SPANS[index + 1];
      if (next) expect((next.start - span.end) * QUICK_NOTES_DRAWING_MS).toBeGreaterThanOrEqual(250);
    }
    const lifts = QUICK_NOTES_DRAWING_STROKE_SPANS.slice(1).map((span, index) => Math.round((span.start - (QUICK_NOTES_DRAWING_STROKE_SPANS[index]?.end ?? 0)) * QUICK_NOTES_DRAWING_MS));
    expect(new Set(lifts).size).toBeGreaterThan(lifts.length / 2);
  });

  it("starts each stroke slowly and speeds up, as a hand sets off", () => {
    const [first] = QUICK_NOTES_DRAWING_STROKE_SPANS;
    const stroke = QUICK_NOTES_DRAWING[0];
    if (!first || !stroke) throw new Error("The sketch has no strokes");
    const inked = (fraction: number) => {
      const points = quickNotesDrawingInk(first.start + fraction * (first.end - first.start)).strokes[0] ?? [];
      return points.reduce((length, point, index) => {
        const previous = points[index - 1];
        return previous ? length + Math.hypot(point[0] - previous[0], point[1] - previous[1]) : length;
      }, 0);
    };
    const whole = inked(1);
    expect(inked(0.1)).toBeLessThan(whole * 0.05);
    expect(inked(0.6) - inked(0.4)).toBeGreaterThan(whole * 0.3);
    expect(whole - inked(0.9)).toBeLessThan(whole * 0.05);
  });

  it("draws the frame in two strokes whose corners do not quite meet", () => {
    const [top, bottom] = QUICK_NOTES_DRAWING;
    const gap = (a: readonly number[] | undefined, b: readonly number[] | undefined) => (a && b ? Math.hypot((a[0] ?? 0) - (b[0] ?? 0), (a[1] ?? 0) - (b[1] ?? 0)) : 0);
    expect(gap(top?.[0], bottom?.[0])).toBeGreaterThan(1);
    expect(gap(top?.at(-1), bottom?.at(-1))).toBeGreaterThan(1);
  });

  it("records today's journal entry from the recorder's tap until its stop, and keeps the recording on it", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(beats.stopTap - beats.recordTap).toBe(QUICK_NOTES_RECORDING_MS);
      expect(beats.recordTap).toBeGreaterThan(beats.journalComposerTap);
      expect(quickNotesRecorder(beats.recordTap, mobile)?.recordedMs).toBe(0);
      expect(quickNotesRecorder(beats.stopTap, mobile)?.recordedMs).toBe(QUICK_NOTES_RECORDED_MS);
      expect(QUICK_NOTES_RECORDED_MS).toBeGreaterThan(60_000);
      expect(QUICK_NOTES_RECORDED_MS).toBeLessThan(90_000);
      expect(quickNotesRecorder(beats.stopTap, mobile)?.level).toBe(0);
      expect(quickNotesEditor(beats.stopTap - 1, mobile, TEXTS)?.recorded).toBe(false);
      expect(quickNotesEditor(beats.stopTap, mobile, TEXTS)?.recorded).toBe(true);
      expect(quickNotesEditor(beats.stopTap, mobile, TEXTS)?.note).toBe(QUICK_NOTES_JOURNAL_NOTE);
    }
  });

  it("opens the editor on Take a note for the idea, types its body, tags it, and draws, then closes", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesEditor(beats.composerTap - 1, mobile, TEXTS)).toBeNull();
      const opened = quickNotesEditor(beats.composerTap, mobile, TEXTS);
      expect(opened?.note).toBe(QUICK_NOTES_IDEA_NOTE);
      expect(opened?.body).toBe("");
      expect(opened?.bodyCaret).toBe(true);
      expect(quickNotesEditor(beats.bodyTypeEnd, mobile, TEXTS)?.body).toBe(TEXTS.ideaBody);
      expect(quickNotesEditor(beats.tagPick, mobile, TEXTS)?.tagged).toBe(0);
      expect(quickNotesEditor(beats.tagPick + QUICK_NOTES_RECOLOR_MS, mobile, TEXTS)?.tagged).toBe(1);
      expect(quickNotesEditor(beats.doneTap - 1, mobile, TEXTS)?.drawn).toBe(false);
      expect(quickNotesEditor(beats.doneTap, mobile, TEXTS)?.drawn).toBe(true);
      expect(quickNotesEditor(beats.closeTap, mobile, TEXTS)?.recorded).toBe(false);
      expect(quickNotesEditor(beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS, mobile, TEXTS)).toBeNull();
      expect(quickNotesEditor(beats.tagTap, mobile, TEXTS)?.bodyCaret).toBe(false);
      const frames = moments(beats.tagTap - beats.bodyTypeEnd).map((offset) => quickNotesEditor(beats.bodyTypeEnd + offset, mobile, TEXTS));
      expect(frames.some((frame) => frame?.bodyCaret === false)).toBe(true);
      expect(frames.some((frame) => frame?.bodyCaret === true)).toBe(true);
      expect(frames.every((frame) => frame?.titleCaret === false)).toBe(true);
    }
  });

  it("opens today's journal entry already in the Journal tag, moves the caret to the title, and types the date there", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesEditor(beats.journalComposerTap - 1, mobile, TEXTS)).toBeNull();
      const opened = quickNotesEditor(beats.journalComposerTap, mobile, TEXTS);
      expect(opened?.note).toBe(QUICK_NOTES_JOURNAL_NOTE);
      expect(opened?.tagged).toBe(1);
      expect(opened?.bodyCaret).toBe(true);
      expect(opened?.titleCaret).toBe(false);
      const tapped = quickNotesEditor(beats.titleTap, mobile, TEXTS);
      expect(tapped?.bodyCaret).toBe(false);
      expect(tapped?.titleCaret).toBe(true);
      expect(quickNotesEditor(beats.titleTypeStart, mobile, TEXTS)?.title).toBe("");
      const typed = quickNotesEditor(beats.titleTypeEnd, mobile, TEXTS);
      expect(typed?.title).toBe(TEXTS.journalTitle);
      expect(typed?.body).toBe("");
      expect(typed?.drawn).toBe(false);
      expect(quickNotesEditor(beats.recordTap, mobile, TEXTS)?.titleCaret).toBe(false);
      expect(quickNotesEditor(beats.journalCloseTap + QUICK_NOTES_EDITOR_FADE_MS, mobile, TEXTS)).toBeNull();
    }
  });

  it("inserts each new note only once its editor has faded out, and settles before the scene ends", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      for (const [inserted, close] of [
        [quickNotesInserted, beats.closeTap],
        [quickNotesJournalInserted, beats.journalCloseTap],
      ] as const) {
        const start = close + QUICK_NOTES_EDITOR_FADE_MS;
        expect(inserted(start, mobile)).toBe(0);
        expect(inserted(start + QUICK_NOTES_INSERT_MS, mobile)).toBe(1);
        expect(start + QUICK_NOTES_INSERT_MS).toBeLessThan(beats.end);
      }
      expect(quickNotesJournalInserted(beats.journalComposerTap, mobile)).toBe(0);
    }
  });

  it("shows the journal entries with today's first, every overlay closed, and no touch in its still frames", () => {
    for (const mobile of [false, true]) {
      const still = quickNotesSceneStill(mobile);
      expect(quickNotesFiltered(still, mobile)).toBe(1);
      expect(quickNotesJournalInserted(still, mobile)).toBe(1);
      expect(quickNotesOverlay(still, mobile)).toBeNull();
      expect(quickNotesEditor(still, mobile, TEXTS)).toBeNull();
      expect(quickNotesSelection(still, mobile)).toEqual({ note: null, bar: 0 });
      expect(quickNotesPanelShown(still, mobile)).toBe(true);
      if (mobile) expect(quickNotesSheetOffset(still)).toBe(0);
      expect(still).toBeLessThan(quickNotesPanelClose(mobile));
      expect(welcomeCursorFrame(mobile ? QUICK_NOTES_TOUCH : QUICK_NOTES_CURSOR, still).shown).toBe(0);
    }
  });

  it("starts and ends on the Calendar, with the panel open from the Quick notes button's tap until it closes", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesPanelShown(0, mobile)).toBe(false);
      expect(quickNotesPanelShown(beats.openTap - 1, mobile)).toBe(false);
      expect(quickNotesPanelShown(beats.openTap + BOTTOM_SHEET_SETTLE_MS, mobile)).toBe(true);
      expect(quickNotesPanelShown(beats.recordTap, mobile)).toBe(true);
      expect(quickNotesPanelShown(quickNotesPanelClose(mobile) - 1, mobile)).toBe(true);
      expect(quickNotesPanelShown(beats.end, mobile)).toBe(false);
    }
    expect(quickNotesPanelShown(B.panelCloseTap, false)).toBe(false);
  });

  it("slides a phone's sheet up on the tap, follows the swipe down, and slides it out once let go, before the scene ends", () => {
    expect(quickNotesSheetOffset(M.openTap)).toBe(1);
    expect(quickNotesSheetOffset(M.openTap + BOTTOM_SHEET_SETTLE_MS / 2)).toBeGreaterThan(0);
    expect(quickNotesSheetOffset(M.openTap + BOTTOM_SHEET_SETTLE_MS / 2)).toBeLessThan(1);
    expect(quickNotesSheetOffset(M.openTap + BOTTOM_SHEET_SETTLE_MS)).toBe(0);
    expect(quickNotesSheetOffset(QUICK_NOTES_SWIPE_DRAG.move.start)).toBe(0);
    expect(quickNotesSheetOffset(QUICK_NOTES_SWIPE_DRAG.move.end)).toBeCloseTo(QUICK_NOTES_SWIPE_REACH);
    expect(QUICK_NOTES_SWIPE_DRAG.press.end).toBe(M.swipeLift);
    const sheet = 1000;
    const lift = QUICK_NOTES_SWIPE_DRAG.move.end;
    const velocity = ((quickNotesSheetOffset(lift - 10) - quickNotesSheetOffset(lift)) * sheet) / 10;
    const released = (1 - quickNotesSheetOffset(lift)) * sheet;
    expect(settleBottomSheet(released, velocity, bottomSheetHeights(sheet, 0, sheet), "close")).toBe("close");
    expect(settleBottomSheet(released, 0, bottomSheetHeights(sheet, 0, sheet), "close")).not.toBe("close");
    expect(QUICK_NOTES_SWIPE_DRAG.move.end + BOTTOM_SHEET_SETTLE_MS).toBeLessThan(M.end);
    const closing = moments(M.end - M.swipePress).map((offset) => quickNotesSheetOffset(M.swipePress + offset));
    expect(closing).toEqual([...closing].sort((a, b) => a - b));
    for (const offset of closing) {
      expect(offset).toBeGreaterThanOrEqual(0);
      expect(offset).toBeLessThanOrEqual(1);
    }
    expect(closing.at(-1)).toBe(1);
  });

  it("clicks with the desktop pointer on each beat, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(QUICK_NOTES_CURSOR)).toBe(true);
    const clicks = QUICK_NOTES_CURSOR.filter((stop) => stop.press && !stop.follow);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      ["quick-notes-title-button", B.openTap],
      [`quick-notes-pin-${QUICK_NOTES_PINNED_NOTE}`, B.pinTap],
      ["quick-notes-composer", B.composerTap],
      ["quick-notes-editor-tag", B.tagTap],
      ["quick-notes-option-ideas", B.tagPick],
      ["quick-notes-editor-draw", B.drawTap],
      ["quick-notes-drawing-done", B.doneTap],
      ["quick-notes-editor-close", B.closeTap],
      [QUICK_NOTES_FILTER_TARGET, B.filterTap],
      ["quick-notes-composer", B.journalComposerTap],
      ["quick-notes-editor-title", B.titleTap],
      ["quick-notes-editor-record", B.recordTap],
      ["quick-notes-recorder-stop", B.stopTap],
      ["quick-notes-editor-close", B.journalCloseTap],
      ["quick-notes-title-button", B.panelCloseTap],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(QUICK_NOTES_CURSOR, elapsed)).toBe(stop.target);
    }
    expect(QUICK_NOTES_CURSOR.find((stop) => stop.target === "quick-notes-editor-tag")?.depart).toBeGreaterThanOrEqual(B.bodyTypeEnd);
    expect(QUICK_NOTES_CURSOR.find((stop) => stop.target === "quick-notes-editor-record")?.depart).toBeGreaterThanOrEqual(B.titleTypeEnd);
  });

  it("holds and taps with the phone's touch on each phone beat, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(QUICK_NOTES_TOUCH)).toBe(true);
    const presses = QUICK_NOTES_TOUCH.filter((stop) => stop.press && !stop.follow);
    expect(presses.map((stop) => [stop.target, stop.press?.start, stop.press?.end])).toEqual([
      ["phone-quick-notes", M.openTap - FILM_TAP_MS, M.openTap],
      [`quick-notes-card-${QUICK_NOTES_PINNED_NOTE}`, M.pinHold, M.pinHoldLift],
      ["quick-notes-selection-pin", M.pinTap - FILM_TAP_MS, M.pinTap],
      ["quick-notes-composer", M.composerTap - FILM_TAP_MS, M.composerTap],
      ["quick-notes-editor-tag", M.tagTap - FILM_TAP_MS, M.tagTap],
      ["quick-notes-option-ideas", M.tagPick - FILM_TAP_MS, M.tagPick],
      ["quick-notes-editor-add", M.drawAddTap - FILM_TAP_MS, M.drawAddTap],
      ["quick-notes-add-drawing", M.drawTap - FILM_TAP_MS, M.drawTap],
      ["quick-notes-drawing-done", M.doneTap - FILM_TAP_MS, M.doneTap],
      ["quick-notes-editor-close", M.closeTap - FILM_TAP_MS, M.closeTap],
      [QUICK_NOTES_FILTER_TARGET, M.filterTap - FILM_TAP_MS, M.filterTap],
      ["quick-notes-composer", M.journalComposerTap - FILM_TAP_MS, M.journalComposerTap],
      ["quick-notes-editor-title", M.titleTap - FILM_TAP_MS, M.titleTap],
      ["quick-notes-editor-add", M.recordAddTap - FILM_TAP_MS, M.recordAddTap],
      ["quick-notes-add-recording", M.recordTap - FILM_TAP_MS, M.recordTap],
      ["quick-notes-recorder-stop", M.stopTap - FILM_TAP_MS, M.stopTap],
      ["quick-notes-editor-close", M.journalCloseTap - FILM_TAP_MS, M.journalCloseTap],
      ["quick-notes-sheet-grip", M.swipePress, M.swipeLift],
    ]);
    for (const stop of presses) {
      const press = stop.press;
      if (!press) continue;
      expect(stop.arrive).toBeLessThanOrEqual(press.start);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(QUICK_NOTES_TOUCH, elapsed)).toBe(stop.target);
      const middle = (press.start + press.end) / 2;
      expect(welcomeCursorFrame(QUICK_NOTES_TOUCH, middle).pressed, `${stop.target} at ${middle}`).toBeGreaterThan(0);
    }
    expectTouchLeavesForTyping(QUICK_NOTES_TOUCH, [
      { start: M.bodyTypeStart, end: M.bodyTypeEnd },
      { start: M.titleTypeStart, end: M.titleTypeEnd },
    ]);
  });

  it("presses the pen down for each stroke, lifts it between them, and follows its tip until the sketch is drawn", () => {
    for (const [script, beats] of [
      [QUICK_NOTES_CURSOR, B],
      [QUICK_NOTES_TOUCH, M],
    ] as const) {
      const pens = script.filter((stop) => stop.target === QUICK_NOTES_PEN_TARGET && stop.follow);
      expect(pens).toHaveLength(QUICK_NOTES_DRAWING.length);
      expect(pens[0]?.press?.start).toBeLessThan(beats.strokeStart);
      expect(pens[0]?.press?.start).toBeGreaterThan(beats.drawTap);
      expect(pens.at(-1)?.press?.end).toBe(beats.strokeEnd);
      const at = (fraction: number) => beats.strokeStart + fraction * QUICK_NOTES_DRAWING_MS;
      for (const span of QUICK_NOTES_DRAWING_STROKE_SPANS) {
        const middle = at((span.start + span.end) / 2);
        expect(welcomeCursorFrame(script, middle).pressed, `pen down at ${middle}`).toBeGreaterThan(0);
      }
      for (const [index, span] of QUICK_NOTES_DRAWING_STROKE_SPANS.entries()) {
        const next = QUICK_NOTES_DRAWING_STROKE_SPANS[index + 1];
        if (next) expect(welcomeCursorFrame(script, at((span.end + next.start) / 2)).pressed).toBe(0);
      }
      for (let elapsed = beats.strokeStart; elapsed < beats.strokeEnd; elapsed += 50) {
        expect(welcomeCursorHovered(script, elapsed)).toBe(QUICK_NOTES_PEN_TARGET);
      }
    }
  });
});
