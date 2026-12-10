import { describe, expect, it } from "vitest";
import { expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import { PALETTE_SIZE } from "$lib/calendar/types";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorScriptOrdered } from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { BOTTOM_SHEET_SETTLE_MS, bottomSheetHeights, settleBottomSheet } from "$lib/mobile/bottom-sheet";
import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
import {
  QUICK_NOTES_BEATS,
  QUICK_NOTES_CAST,
  QUICK_NOTES_CURSOR,
  QUICK_NOTES_EDITOR_FADE_MS,
  QUICK_NOTES_FILTER_FADE_MS,
  QUICK_NOTES_GLIDE_MS,
  QUICK_NOTES_INSERT_MS,
  QUICK_NOTES_MOBILE_BEATS,
  QUICK_NOTES_MOBILE_CAST,
  QUICK_NOTES_NEW_NOTE,
  QUICK_NOTES_RECOLOR_MS,
  QUICK_NOTES_SELECTION_BAR_MS,
  QUICK_NOTES_SWIPE_DRAG,
  QUICK_NOTES_SWIPE_REACH,
  QUICK_NOTES_TAG_ORDER,
  QUICK_NOTES_TAGGED_NOTES,
  QUICK_NOTES_TOUCH,
  quickNotesEditor,
  quickNotesFilter,
  quickNotesFiltered,
  quickNotesFilteredNotes,
  quickNotesInserted,
  quickNotesPanelClose,
  quickNotesPanelShown,
  quickNotesPickerOpen,
  quickNotesSceneBeats,
  quickNotesSceneCast,
  quickNotesSceneColors,
  quickNotesSceneEnd,
  quickNotesSceneStill,
  quickNotesSelection,
  quickNotesSheetOffset,
  quickNotesTripProgress,
} from "./welcome-quick-notes-scene";

const B = QUICK_NOTES_BEATS;
const M = QUICK_NOTES_MOBILE_BEATS;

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
        const filter = quickNotesFilter(elapsed, mobile);
        const selection = quickNotesSelection(elapsed, mobile);
        const values = [filter.fade, filter.glide, selection.bar, quickNotesInserted(elapsed, mobile)];
        const editor = quickNotesEditor(elapsed, mobile, "Title", "Body");
        if (editor) values.push(editor.opacity);
        for (const key of QUICK_NOTES_TAGGED_NOTES) values.push(quickNotesTripProgress(key, elapsed, mobile));
        for (const value of values) {
          expect(value).toBeGreaterThanOrEqual(0);
          expect(value).toBeLessThanOrEqual(1);
        }
      }
    }
  });

  it("starts with notes already tagged Trip, and the notes it tags untagged and apart", () => {
    const keys = QUICK_NOTES_CAST.map((card) => card.key);
    expect(QUICK_NOTES_CAST.some((card) => card.tag === "trip")).toBe(true);
    for (const key of QUICK_NOTES_TAGGED_NOTES) {
      expect(QUICK_NOTES_CAST.find((card) => card.key === key)?.tag).toBeNull();
    }
    const [first, second] = QUICK_NOTES_TAGGED_NOTES.map((key) => keys.indexOf(key));
    expect(keys.indexOf("gift")).toBeLessThan(first);
    expect(second - first).toBeGreaterThan(1);
  });

  it("leads its tags with Trip and shows every tag on some note from the start", () => {
    expect(QUICK_NOTES_TAG_ORDER[0]).toBe("trip");
    expect(new Set(QUICK_NOTES_TAG_ORDER).size).toBe(QUICK_NOTES_TAG_ORDER.length);
    expect(QUICK_NOTES_TAG_ORDER.length).toBeGreaterThan(2);
    for (const tag of QUICK_NOTES_TAG_ORDER) {
      expect(QUICK_NOTES_CAST.some((card) => card.tag === tag)).toBe(true);
    }
    for (const card of QUICK_NOTES_CAST) {
      if (card.tag !== null) expect(card.tone).toBe(card.tag);
    }
  });

  it("filters down to the notes tagged Trip from the start and the ones it tags, in their order", () => {
    for (const mobile of [false, true]) {
      const cast = quickNotesSceneCast(mobile);
      const filtered = quickNotesFilteredNotes(mobile);
      const expected = cast.filter((card) => card.tag === "trip" || QUICK_NOTES_TAGGED_NOTES.includes(card.key)).map((card) => card.key);
      expect(filtered).toEqual(expected);
      for (const key of QUICK_NOTES_TAGGED_NOTES) expect(filtered).toContain(key);
      expect(filtered.length).toBeLessThan(cast.length);
    }
  });

  it("leads a phone's notes with the ones it holds, so both sit in the first row of its two columns", () => {
    expect(QUICK_NOTES_MOBILE_CAST.slice(0, QUICK_NOTES_TAGGED_NOTES.length).map((card) => card.key)).toEqual(QUICK_NOTES_TAGGED_NOTES);
    expect([...QUICK_NOTES_MOBILE_CAST].sort((a, b) => a.key.localeCompare(b.key))).toEqual([...QUICK_NOTES_CAST].sort((a, b) => a.key.localeCompare(b.key)));
    expect(quickNotesSceneCast(false)).toBe(QUICK_NOTES_CAST);
  });

  it("gives each tone its own palette slot, never the default note color", () => {
    for (let defaultColor = 0; defaultColor < PALETTE_SIZE; defaultColor += 1) {
      const colors = Object.values(quickNotesSceneColors(defaultColor));
      expect(colors).not.toContain(defaultColor);
      expect(new Set(colors).size).toBe(colors.length);
      for (const color of colors) {
        expect(color).toBeGreaterThanOrEqual(0);
        expect(color).toBeLessThan(PALETTE_SIZE);
      }
    }
  });

  it("tags each note as Trip is picked from its picker, which then closes", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      const picks = [
        { key: "passport", open: beats.passportPickerTap, pick: beats.passportPick },
        { key: "hotel", open: beats.hotelPickerTap, pick: beats.hotelPick },
      ] as const;
      for (const { key, open, pick } of picks) {
        expect(quickNotesPickerOpen(open - 1, mobile)).toBeNull();
        expect(quickNotesPickerOpen(open, mobile)).toBe(key);
        expect(quickNotesPickerOpen(pick - 1, mobile)).toBe(key);
        expect(quickNotesPickerOpen(pick, mobile)).toBeNull();
        expect(quickNotesTripProgress(key, 0, mobile)).toBe(0);
        expect(quickNotesTripProgress(key, pick, mobile)).toBe(0);
        expect(quickNotesTripProgress(key, pick + QUICK_NOTES_RECOLOR_MS, mobile)).toBe(1);
      }
      expect(quickNotesTripProgress("gift", beats.end, mobile)).toBe(0);
      expect(quickNotesTripProgress("packing", beats.end, mobile)).toBe(0);
      expect(beats.passportPick + QUICK_NOTES_RECOLOR_MS).toBeLessThanOrEqual(beats.hotelPickerTap);
      expect(beats.hotelPick + QUICK_NOTES_RECOLOR_MS).toBeLessThanOrEqual(beats.filterTap);
    }
  });

  it("selects each note on a phone once its hold lasts a long press, with the bar up until the Trip chip's tap", () => {
    const passportSelected = M.passportHold + TOUCH_LONG_PRESS_MS;
    const hotelSelected = M.hotelHold + TOUCH_LONG_PRESS_MS;
    expect(quickNotesSelection(passportSelected - 1, true)).toEqual({ note: null, bar: 0 });
    expect(quickNotesSelection(passportSelected, true)).toEqual({ note: "passport", bar: 0 });
    expect(quickNotesSelection(passportSelected + QUICK_NOTES_SELECTION_BAR_MS, true)).toEqual({ note: "passport", bar: 1 });
    expect(quickNotesSelection(hotelSelected - 1, true).note).toBe("passport");
    expect(quickNotesSelection(hotelSelected, true)).toEqual({ note: "hotel", bar: 1 });
    expect(quickNotesSelection(M.filterTap - 1, true)).toEqual({ note: "hotel", bar: 1 });
    expect(quickNotesSelection(M.filterTap + QUICK_NOTES_SELECTION_BAR_MS / 2, true).note).toBeNull();
    expect(quickNotesSelection(M.filterTap + QUICK_NOTES_SELECTION_BAR_MS / 2, true).bar).toBeCloseTo(0.5);
    expect(quickNotesSelection(M.filterTap + QUICK_NOTES_SELECTION_BAR_MS, true)).toEqual({ note: null, bar: 0 });
    // Each hold selects its note before it lifts, and the bar is up before its tag button is tapped.
    expect(passportSelected).toBeLessThan(M.passportHoldLift);
    expect(hotelSelected).toBeLessThan(M.hotelHoldLift);
    expect(passportSelected + QUICK_NOTES_SELECTION_BAR_MS).toBeLessThanOrEqual(M.passportPickerTap - FILM_TAP_MS);
    for (const elapsed of moments(B.end)) expect(quickNotesSelection(elapsed, false)).toEqual({ note: null, bar: 0 });
  });

  it("fades the other notes out before the tagged ones glide together, and settles before the scene ends", () => {
    for (const mobile of [false, true]) {
      const tap = mobile ? M.filterTap : B.filterTap;
      expect(quickNotesFiltered(tap - 1, mobile)).toBe(false);
      expect(quickNotesFiltered(tap, mobile)).toBe(true);
      expect(quickNotesFilter(tap, mobile)).toEqual({ fade: 0, glide: 0 });
      expect(quickNotesFilter(tap + QUICK_NOTES_FILTER_FADE_MS, mobile)).toEqual({ fade: 1, glide: 0 });
      const settled = tap + QUICK_NOTES_FILTER_FADE_MS + QUICK_NOTES_GLIDE_MS;
      expect(quickNotesFilter(settled, mobile)).toEqual({ fade: 1, glide: 1 });
      expect(settled).toBeLessThan(quickNotesSceneBeats(mobile).composerTap);
    }
  });

  it("writes a new note of its own that the Trip filter keeps", () => {
    expect(QUICK_NOTES_CAST.map((card) => card.key)).not.toContain(QUICK_NOTES_NEW_NOTE.key);
    expect(QUICK_NOTES_NEW_NOTE.tag).toBe("trip");
    expect(QUICK_NOTES_NEW_NOTE.tone).toBe("trip");
  });

  it("opens the editor on the composer's tap, types the title then the body, and closes it on Close's tap", () => {
    const title = "Museum tickets";
    const body = "Book the tile museum for Saturday.";
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      expect(quickNotesEditor(beats.composerTap - 1, mobile, title, body)).toBeNull();
      expect(quickNotesEditor(beats.composerTap, mobile, title, body)).toMatchObject({ opacity: 0, title: "", body: "", field: "title", caretOn: true });
      expect(quickNotesEditor(beats.composerTap + QUICK_NOTES_EDITOR_FADE_MS, mobile, title, body)?.opacity).toBe(1);
      expect(beats.composerTap + QUICK_NOTES_EDITOR_FADE_MS).toBeLessThanOrEqual(beats.titleTypeStart);
      const titleTyping = quickNotesEditor((beats.titleTypeStart + beats.titleTypeEnd) / 2, mobile, title, body);
      expect(title.startsWith(titleTyping?.title ?? "")).toBe(true);
      expect(titleTyping?.title.length).toBeGreaterThan(0);
      expect(titleTyping?.title.length).toBeLessThan(title.length);
      expect(quickNotesEditor(beats.bodyTypeStart - 1, mobile, title, body)).toMatchObject({ title, body: "", field: "title" });
      expect(quickNotesEditor(beats.bodyTypeStart, mobile, title, body)).toMatchObject({ field: "body", caretOn: true });
      expect(quickNotesEditor(beats.bodyTypeEnd, mobile, title, body)).toMatchObject({ title, body, field: "body" });
      expect(quickNotesEditor(beats.closeTap, mobile, title, body)?.opacity).toBe(1);
      expect(quickNotesEditor(beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS / 2, mobile, title, body)?.opacity).toBeCloseTo(0.5);
      expect(quickNotesEditor(beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS, mobile, title, body)).toBeNull();
    }
  });

  it("blinks the caret once its field's typing ends", () => {
    const beats = quickNotesSceneBeats(false);
    const frames = moments(beats.closeTap - beats.bodyTypeEnd).map((offset) => quickNotesEditor(beats.bodyTypeEnd + offset, false, "Title", "Body"));
    expect(frames.some((frame) => frame?.caretOn === false)).toBe(true);
    expect(frames.some((frame) => frame?.caretOn === true)).toBe(true);
  });

  it("inserts the new note only once the editor has faded out, and settles before the scene ends", () => {
    for (const mobile of [false, true]) {
      const beats = quickNotesSceneBeats(mobile);
      const start = beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS;
      expect(quickNotesInserted(start, mobile)).toBe(0);
      expect(quickNotesInserted(start + QUICK_NOTES_INSERT_MS, mobile)).toBe(1);
      expect(start + QUICK_NOTES_INSERT_MS).toBeLessThan(beats.end);
    }
  });

  it("shows the filtered notes with the new one, every picker and the editor closed and no touch, in its still frames", () => {
    for (const mobile of [false, true]) {
      const still = quickNotesSceneStill(mobile);
      expect(quickNotesFilter(still, mobile)).toEqual({ fade: 1, glide: 1 });
      expect(quickNotesPickerOpen(still, mobile)).toBeNull();
      for (const key of QUICK_NOTES_TAGGED_NOTES) expect(quickNotesTripProgress(key, still, mobile)).toBe(1);
      expect(quickNotesEditor(still, mobile, "Title", "Body")).toBeNull();
      expect(quickNotesInserted(still, mobile)).toBe(1);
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
      expect(quickNotesPanelShown(beats.passportPickerTap, mobile)).toBe(true);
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
    const clicks = QUICK_NOTES_CURSOR.filter((stop) => stop.press);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      ["quick-notes-title-button", B.openTap],
      ["quick-notes-tag-passport", B.passportPickerTap],
      ["quick-notes-option-trip", B.passportPick],
      ["quick-notes-tag-hotel", B.hotelPickerTap],
      ["quick-notes-option-trip", B.hotelPick],
      ["quick-notes-chip-trip", B.filterTap],
      ["quick-notes-composer", B.composerTap],
      ["quick-notes-editor-close", B.closeTap],
      ["quick-notes-title-button", B.panelCloseTap],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(QUICK_NOTES_CURSOR, elapsed)).toBe(stop.target);
    }
    expect(QUICK_NOTES_CURSOR.find((stop) => stop.target === "quick-notes-tag-hotel")?.depart).toBeGreaterThanOrEqual(B.passportPick);
    expect(QUICK_NOTES_CURSOR.find((stop) => stop.target === "quick-notes-editor-close")?.depart).toBeGreaterThanOrEqual(B.bodyTypeEnd);
  });

  it("holds and taps with the phone's touch on each phone beat, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(QUICK_NOTES_TOUCH)).toBe(true);
    const presses = QUICK_NOTES_TOUCH.filter((stop) => stop.press);
    expect(presses.map((stop) => [stop.target, stop.press?.start, stop.press?.end])).toEqual([
      ["phone-quick-notes", M.openTap - FILM_TAP_MS, M.openTap],
      ["quick-notes-card-passport", M.passportHold, M.passportHoldLift],
      ["quick-notes-selection-tag", M.passportPickerTap - FILM_TAP_MS, M.passportPickerTap],
      ["quick-notes-option-trip", M.passportPick - FILM_TAP_MS, M.passportPick],
      ["quick-notes-card-hotel", M.hotelHold, M.hotelHoldLift],
      ["quick-notes-selection-tag", M.hotelPickerTap - FILM_TAP_MS, M.hotelPickerTap],
      ["quick-notes-option-trip", M.hotelPick - FILM_TAP_MS, M.hotelPick],
      ["quick-notes-chip-trip", M.filterTap - FILM_TAP_MS, M.filterTap],
      ["quick-notes-composer", M.composerTap - FILM_TAP_MS, M.composerTap],
      ["quick-notes-editor-close", M.closeTap - FILM_TAP_MS, M.closeTap],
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
    expect(QUICK_NOTES_TOUCH.find((stop) => stop.target === "quick-notes-card-hotel")?.depart).toBeGreaterThanOrEqual(M.passportPick);
    expect(QUICK_NOTES_TOUCH.find((stop) => stop.target === "quick-notes-composer")?.depart).toBeGreaterThanOrEqual(M.filterTap);
    expectTouchLeavesForTyping(QUICK_NOTES_TOUCH, [{ start: M.titleTypeStart, end: M.bodyTypeEnd }]);
  });
});
