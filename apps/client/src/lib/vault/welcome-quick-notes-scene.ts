/**
 * Timing for the welcome scene on Quick notes. It starts on the Calendar, whose Quick notes button opens the panel over
 * it, and the panel's notes already carry several tags, Trip among them. A note is tagged Trip from its tag picker,
 * which gives it the tag's color, another note is tagged Trip too, and the Trip chip
 * then filters the notes down to the ones tagged Trip. With a pointer, a note's actions show as the pointer rests on it
 * and its picker opens by its tag button. On a phone, a touch hold selects the note and brings up the selection bar at
 * the bottom, whose tag button opens the picker as a bottom sheet, and the tap on the Trip chip ends the selection. On
 * both, "Take a note" then opens the editor, a title and a body are typed, and the editor closes, leaving the new note
 * first among the Trip notes, since a note written while a tag is selected takes that tag. The panel then closes back
 * to the Calendar: by the Quick notes button again with a pointer, and by a swipe down on its grabber on a phone.
 */

import type { EventColor } from "$lib/calendar/types";
import type { QuickNoteBackground } from "$lib/quick-notes/types";
import { BOTTOM_SHEET_SETTLE_EASING, BOTTOM_SHEET_SETTLE_MS } from "$lib/mobile/bottom-sheet";
import { cubicBezierProgress } from "$lib/utils/cubic-bezier";
import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipes,
  WELCOME_CURSOR_HIDDEN_AFTER_MS,
  WELCOME_CURSOR_REST_MS,
  WELCOME_CURSOR_TRAVEL_MS,
  WELCOME_TOUCH_SWIPE_GRIP_MS,
  type WelcomeCursorScript,
  type WelcomeCursorStop,
  type WelcomeSwipeDrag,
} from "./welcome-cursor";
import { easeInOutCubic, FILM_TAP_MS, filmCaretOn, filmSpan, filmTyped } from "./welcome-film";

/** The scene's tags, all of which exist from the start. */
export type QuickNotesSceneTag = "trip" | "ideas" | "home" | "health";

/** The tags in the order the tag bar and the tag pickers list them, Trip first so it stays in view when the rest collapse. */
export const QUICK_NOTES_TAG_ORDER: readonly QuickNotesSceneTag[] = ["trip", "ideas", "home", "health"];

/** The colors a scene note can have besides the default one new notes start with. */
export type QuickNotesSceneTone = QuickNotesSceneTag | "accent";

/** The scene's notes, by the keys of their text. */
export type QuickNotesSceneNote =
  | "gift"
  | "passport"
  | "pitch"
  | "packing"
  | "dentist"
  | "hotel"
  | "plants"
  | "sintra"
  | "groceries"
  | "recipe"
  | "museum";

/** The items of the scene's checklist, by the keys of their text. */
export type QuickNotesSceneChecklistItem = "adapter" | "sunscreen" | "shoes";

/**
 * A note as the scene starts: its tag, its own color while it has none (the default color when null), its background
 * design, if any, and its checklist items, if any, after its body.
 */
export interface QuickNotesSceneCard {
  key: QuickNotesSceneNote;
  tag: QuickNotesSceneTag | null;
  tone: QuickNotesSceneTone | null;
  background?: QuickNoteBackground;
  checklist?: readonly { item: QuickNotesSceneChecklistItem; checked: boolean }[];
}

/** The notes in their order, which places the Trip notes apart, so the filter brings them together. */
export const QUICK_NOTES_CAST: readonly QuickNotesSceneCard[] = [
  { key: "gift", tag: null, tone: "accent", background: "confetti" },
  { key: "passport", tag: null, tone: null },
  { key: "pitch", tag: "ideas", tone: "ideas" },
  {
    key: "packing",
    tag: "trip",
    tone: "trip",
    checklist: [
      { item: "adapter", checked: true },
      { item: "sunscreen", checked: false },
      { item: "shoes", checked: false },
    ],
  },
  { key: "dentist", tag: "health", tone: "health" },
  { key: "hotel", tag: null, tone: null },
  { key: "plants", tag: "ideas", tone: "ideas" },
  { key: "sintra", tag: "trip", tone: "trip", background: "mountains" },
  { key: "groceries", tag: "home", tone: "home" },
  { key: "recipe", tag: null, tone: "accent" },
];

/** The notes the scene tags Trip, in the order it tags them. */
export const QUICK_NOTES_TAGGED_NOTES: readonly QuickNotesSceneNote[] = ["passport", "hotel"];

/**
 * The notes in a phone's order. Its two columns show little more than the first row above the selection bar, so the
 * notes it holds lead, and the notes tagged Trip from the start still glide up to them as the filter applies.
 */
export const QUICK_NOTES_MOBILE_CAST: readonly QuickNotesSceneCard[] = [
  ...QUICK_NOTES_CAST.filter((card) => QUICK_NOTES_TAGGED_NOTES.includes(card.key)),
  ...QUICK_NOTES_CAST.filter((card) => !QUICK_NOTES_TAGGED_NOTES.includes(card.key)),
];

/** The notes in their order on a phone or with a pointer. */
export function quickNotesSceneCast(mobile: boolean): readonly QuickNotesSceneCard[] {
  return mobile ? QUICK_NOTES_MOBILE_CAST : QUICK_NOTES_CAST;
}

/** The notes the Trip filter keeps, in their order: those tagged Trip from the start and those the scene tags. */
export function quickNotesFilteredNotes(mobile: boolean): readonly QuickNotesSceneNote[] {
  return quickNotesSceneCast(mobile)
    .filter((card) => card.tag === "trip" || QUICK_NOTES_TAGGED_NOTES.includes(card.key))
    .map((card) => card.key);
}

/** The note the scene writes while Trip is selected, which therefore takes the Trip tag and its color. */
export const QUICK_NOTES_NEW_NOTE: QuickNotesSceneCard = { key: "museum", tag: "trip", tone: "trip" };

/** The palette slots the scene prefers for each color, in order, so one taken by the default color has a fallback. */
const TONE_PREFERENCES: Readonly<Record<QuickNotesSceneTone, readonly EventColor[]>> = {
  ideas: [8, 7, 9],
  trip: [18, 19, 16],
  home: [12, 11, 13],
  health: [4, 1, 5],
  accent: [23, 24, 22],
};

/**
 * The scene's colors for a default note color: each tone takes its first preferred palette slot that no other tone
 * and not the default color use, as a new tag avoids the colors already in use.
 */
export function quickNotesSceneColors(defaultColor: EventColor): Readonly<Record<QuickNotesSceneTone, EventColor>> {
  const taken = new Set<EventColor>([defaultColor]);
  const pick = (tone: QuickNotesSceneTone): EventColor => {
    const preferred = TONE_PREFERENCES[tone];
    const color = preferred.find((slot) => !taken.has(slot)) ?? preferred[0];
    taken.add(color);
    return color;
  };
  const trip = pick("trip");
  const ideas = pick("ideas");
  const home = pick("home");
  const health = pick("health");
  return { trip, ideas, home, health, accent: pick("accent") };
}

/** Moments of the desktop scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const QUICK_NOTES_BEATS = {
  /** The title bar's Quick notes button opens the panel over the Calendar. */
  openTap: 900,
  /** The passport note's tag picker opens, and Trip is picked. */
  passportPickerTap: 2100,
  passportPick: 3000,
  /** The hotel note's tag picker opens, and Trip is picked. */
  hotelPickerTap: 4000,
  hotelPick: 4900,
  /** The Trip chip filters the notes down to the ones tagged Trip. */
  filterTap: 5900,
  /** "Take a note" opens the editor, the new note's title and body are typed, and Close closes it. */
  composerTap: 7200,
  titleTypeStart: 7600,
  titleTypeEnd: 8300,
  bodyTypeStart: 8500,
  bodyTypeEnd: 9700,
  closeTap: 10400,
  /** The Quick notes button closes the panel again, back to the Calendar. */
  panelCloseTap: 13200,
  end: 14400,
} as const;

/**
 * Moments of a phone's scene. A hold's beat is the moment the finger goes down; it selects the note once it has been
 * held for a long press, and lifts a little after.
 */
export const QUICK_NOTES_MOBILE_BEATS = {
  /** The top bar's Quick notes button slides the panel up over the Calendar. */
  openTap: 900,
  /** A hold selects the passport note, the selection bar's tag button opens the tag sheet, and Trip is picked. */
  passportHold: 1900,
  passportHoldLift: 2500,
  passportPickerTap: 3200,
  passportPick: 4000,
  /** A hold moves the selection to the hotel note, which is tagged Trip the same way. */
  hotelHold: 4700,
  hotelHoldLift: 5300,
  hotelPickerTap: 6000,
  hotelPick: 6800,
  /** The Trip chip filters the notes, and its tap, outside the selection bar, ends the selection. */
  filterTap: 7700,
  composerTap: 8900,
  titleTypeStart: 9640,
  titleTypeEnd: 10340,
  bodyTypeStart: 10540,
  bodyTypeEnd: 11740,
  closeTap: 12690,
  /** A finger presses on the sheet's grabber, drags the sheet down, and lets go, and the sheet slides away. */
  swipePress: 15200,
  swipeLift: 15600,
  end: 16900,
} as const;

/** The moments both shells share: opening the panel, tagging the two notes, the filter, and writing the new note. */
export interface QuickNotesSceneBeats {
  openTap: number;
  passportPickerTap: number;
  passportPick: number;
  hotelPickerTap: number;
  hotelPick: number;
  filterTap: number;
  composerTap: number;
  titleTypeStart: number;
  titleTypeEnd: number;
  bodyTypeStart: number;
  bodyTypeEnd: number;
  closeTap: number;
  end: number;
}

const B = QUICK_NOTES_BEATS;
const M = QUICK_NOTES_MOBILE_BEATS;

/** The shared moments of a phone's or a pointer's scene. */
export function quickNotesSceneBeats(mobile: boolean): QuickNotesSceneBeats {
  return mobile ? QUICK_NOTES_MOBILE_BEATS : B;
}

/** How long the last frame rests before the scene starts over. */
export const QUICK_NOTES_END_HOLD_MS = 900;

/** How long the editor takes to fade in as it opens and out as it closes. */
export const QUICK_NOTES_EDITOR_FADE_MS = 150;

/** How long the new note takes to fade into the first place as the Trip notes after it move along. */
export const QUICK_NOTES_INSERT_MS = 360;

/** How long a tagged note takes to change to its tag's color and make room for its badge. */
export const QUICK_NOTES_RECOLOR_MS = 260;

/** How long the notes the filter hides take to fade out, and how long the rest then take to glide into place. */
export const QUICK_NOTES_FILTER_FADE_MS = 200;
export const QUICK_NOTES_GLIDE_MS = 420;

/** How long a run of the scene lasts on a phone or with a pointer. */
export function quickNotesSceneEnd(mobile: boolean): number {
  return quickNotesSceneBeats(mobile).end;
}

/**
 * The frame shown as a still with reduced motion: the panel open, its notes filtered down to the Trip ones, the new
 * note first, once the pointer or finger has hidden after closing the editor.
 */
export function quickNotesSceneStill(mobile: boolean): number {
  const beats = quickNotesSceneBeats(mobile);
  return Math.max(beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS + QUICK_NOTES_INSERT_MS, beats.closeTap + WELCOME_CURSOR_HIDDEN_AFTER_MS);
}

/**
 * How far a phone's finger drags the sheet down by its grabber before it lets go, as a fraction of the sheet's height.
 * The drag speeds up as it goes, as a flick does, so the sheet is still moving fast when let go and the release closes
 * it rather than settling it back.
 */
export const QUICK_NOTES_SWIPE_REACH = 0.35;

/** The drag of a phone's swipe that closes the sheet: it grips the grabber, pulls the sheet down, and lets go. */
export const QUICK_NOTES_SWIPE_DRAG: WelcomeSwipeDrag = {
  press: { start: M.swipePress, end: M.swipeLift },
  move: { start: M.swipePress + WELCOME_TOUCH_SWIPE_GRIP_MS, end: M.swipeLift },
};

/** When the panel starts to close: on the Quick notes button's tap with a pointer, as the finger lets go on a phone. */
export function quickNotesPanelClose(mobile: boolean): number {
  return mobile ? M.swipeLift : B.panelCloseTap;
}

/**
 * How far a phone's sheet sits below its open place, as a fraction of its height, 1 while it is out of view: it slides
 * up from the bottom on the Quick notes button's tap, follows the finger down its swipe, and slides out once let go, as
 * the panel's sheet does, over the sheet's settle time and curve.
 */
export function quickNotesSheetOffset(elapsed: number): number {
  if (elapsed < M.openTap) return 1;
  if (elapsed < M.swipePress) return 1 - cubicBezierProgress(BOTTOM_SHEET_SETTLE_EASING, filmSpan(elapsed, M.openTap, M.openTap + BOTTOM_SHEET_SETTLE_MS));
  const { move } = QUICK_NOTES_SWIPE_DRAG;
  const dragged = filmSpan(elapsed, move.start, move.end);
  if (elapsed < move.end) return QUICK_NOTES_SWIPE_REACH * dragged * dragged;
  const out = cubicBezierProgress(BOTTOM_SHEET_SETTLE_EASING, filmSpan(elapsed, move.end, move.end + BOTTOM_SHEET_SETTLE_MS));
  return QUICK_NOTES_SWIPE_REACH + (1 - QUICK_NOTES_SWIPE_REACH) * out;
}

/** Whether the panel shows over the Calendar: from the Quick notes button's tap until it closes, or slides out of view on a phone. */
export function quickNotesPanelShown(elapsed: number, mobile: boolean): boolean {
  if (mobile) return quickNotesSheetOffset(elapsed) < 1;
  return elapsed >= B.openTap && elapsed < B.panelCloseTap;
}

/** The note whose tag picker is open, or null while none is: by its tag button with a pointer, as a bottom sheet on a phone. */
export function quickNotesPickerOpen(elapsed: number, mobile: boolean): QuickNotesSceneNote | null {
  const beats = quickNotesSceneBeats(mobile);
  if (elapsed >= beats.passportPickerTap && elapsed < beats.passportPick) return "passport";
  if (elapsed >= beats.hotelPickerTap && elapsed < beats.hotelPick) return "hotel";
  return null;
}

/** When a note the scene tags gets the Trip tag, or null for the other notes. */
function tripTaggedAt(key: QuickNotesSceneNote, mobile: boolean): number | null {
  const beats = quickNotesSceneBeats(mobile);
  if (key === "passport") return beats.passportPick;
  if (key === "hotel") return beats.hotelPick;
  return null;
}

/**
 * How far a note the scene tags has taken the Trip tag, from 0 to 1: it fades to the tag's color and makes room for its
 * badge. The other notes never take it.
 */
export function quickNotesTripProgress(key: QuickNotesSceneNote, elapsed: number, mobile: boolean): number {
  const taggedAt = tripTaggedAt(key, mobile);
  if (taggedAt === null) return 0;
  return easeInOutCubic(filmSpan(elapsed, taggedAt, taggedAt + QUICK_NOTES_RECOLOR_MS));
}

/** How long the selection bar takes to rise into place and to drop away, as the panel moves it. */
export const QUICK_NOTES_SELECTION_BAR_MS = 160;

/** A phone's touch selection: the selected note, if any, and how far the selection bar shows, from 0 to 1. */
export interface QuickNotesSceneSelection {
  note: QuickNotesSceneNote | null;
  bar: number;
}

/** When each of a phone's holds selects its note: once it has been held for a long press. */
const PASSPORT_SELECTED_AT = M.passportHold + TOUCH_LONG_PRESS_MS;
const HOTEL_SELECTED_AT = M.hotelHold + TOUCH_LONG_PRESS_MS;

/**
 * The touch selection at `elapsed`: the passport note from its hold, then the hotel note from its own, until the tap on
 * the Trip chip ends it and the bar drops away. A pointer selects nothing.
 */
export function quickNotesSelection(elapsed: number, mobile: boolean): QuickNotesSceneSelection {
  if (!mobile) return { note: null, bar: 0 };
  const shown = filmSpan(elapsed, PASSPORT_SELECTED_AT, PASSPORT_SELECTED_AT + QUICK_NOTES_SELECTION_BAR_MS);
  const bar = shown * (1 - filmSpan(elapsed, M.filterTap, M.filterTap + QUICK_NOTES_SELECTION_BAR_MS));
  if (elapsed < PASSPORT_SELECTED_AT || elapsed >= M.filterTap) return { note: null, bar };
  return { note: elapsed < HOTEL_SELECTED_AT ? "passport" : "hotel", bar };
}

/** When the Trip chip's tap lands. */
export function quickNotesFilterTap(mobile: boolean): number {
  return quickNotesSceneBeats(mobile).filterTap;
}

/** Whether the Trip chip is selected rather than All. */
export function quickNotesFiltered(elapsed: number, mobile: boolean): boolean {
  return elapsed >= quickNotesFilterTap(mobile);
}

/** How far the filter has gone, each from 0 to 1: the hidden notes fade out, then the Trip notes glide into place. */
export interface QuickNotesSceneFilter {
  fade: number;
  glide: number;
}

/** The filter at `elapsed`. */
export function quickNotesFilter(elapsed: number, mobile: boolean): QuickNotesSceneFilter {
  const tap = quickNotesFilterTap(mobile);
  const glideStart = tap + QUICK_NOTES_FILTER_FADE_MS;
  return {
    fade: filmSpan(elapsed, tap, glideStart),
    glide: easeInOutCubic(filmSpan(elapsed, glideStart, glideStart + QUICK_NOTES_GLIDE_MS)),
  };
}

/** Which field of the editor has the caret. */
export type QuickNotesSceneField = "title" | "body";

/** The editor writing the new note. */
export interface QuickNotesSceneEditor {
  /** How far the editor shows, from 0 to 1. */
  opacity: number;
  /** As much of the title and the body as has been typed. */
  title: string;
  body: string;
  /** The field with the caret, which moves to the body as its typing starts. */
  field: QuickNotesSceneField;
  /** Whether the caret shows, steady while its field is typed into and blinking after. */
  caretOn: boolean;
}

/**
 * The editor at `elapsed`, with `title` and `body` typed into it, or null while it is closed: it opens as the composer's
 * tap lands and fades out as the tap on its Close, or on a phone's back arrow, lands.
 */
export function quickNotesEditor(elapsed: number, mobile: boolean, title: string, body: string): QuickNotesSceneEditor | null {
  const beats = quickNotesSceneBeats(mobile);
  const closed = beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS;
  if (elapsed < beats.composerTap || elapsed >= closed) return null;
  const opacity = elapsed < beats.closeTap
    ? filmSpan(elapsed, beats.composerTap, beats.composerTap + QUICK_NOTES_EDITOR_FADE_MS)
    : 1 - filmSpan(elapsed, beats.closeTap, closed);
  const field: QuickNotesSceneField = elapsed < beats.bodyTypeStart ? "title" : "body";
  return {
    opacity,
    title: filmTyped(elapsed, title, beats.titleTypeStart, beats.titleTypeEnd),
    body: filmTyped(elapsed, body, beats.bodyTypeStart, beats.bodyTypeEnd),
    field,
    caretOn: filmCaretOn(elapsed, field === "title" ? beats.titleTypeEnd : beats.bodyTypeEnd),
  };
}

/** How far the new note has taken the first place among the Trip notes, from 0 to 1, once the editor has faded out. */
export function quickNotesInserted(elapsed: number, mobile: boolean): number {
  const start = quickNotesSceneBeats(mobile).closeTap + QUICK_NOTES_EDITOR_FADE_MS;
  return easeInOutCubic(filmSpan(elapsed, start, start + QUICK_NOTES_INSERT_MS));
}

/** How long the pointer or finger stays hidden after the still frame before it comes back to close the panel. */
const QUICK_NOTES_STILL_AWAY_MS = 1000;

/** The `data-cursor` names of the Calendar the scene starts and ends on, and of a phone's sheet grabber. */
export const QUICK_NOTES_CALENDAR_TARGET = "quick-notes-calendar";
export const QUICK_NOTES_SHEET_GRIP_TARGET = "quick-notes-sheet-grip";

/** The `data-cursor` names of the Quick notes button in the desktop title bar and in a phone's top bar. */
export const QUICK_NOTES_TITLE_BUTTON_TARGET = "quick-notes-title-button";
export const QUICK_NOTES_PHONE_BUTTON_TARGET = "phone-quick-notes";

/** Where the pointer rests on the Calendar, as fractions of the day's width and height. */
const CALENDAR_REST_ANCHOR = [0.6, 0.45] as const;

/**
 * The desktop pointer's path through the scene: it rests on the Calendar and clicks the title bar's Quick notes button,
 * moves onto the passport note, whose actions show under it, opens its tag picker and picks Trip, does the same for the
 * hotel note, clicks the Trip chip, then clicks "Take a note" and, once the new note is typed, the editor's Close. It
 * then clicks the Quick notes button again to close the panel and comes back to rest on the Calendar.
 */
export const QUICK_NOTES_CURSOR: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.openTap, { after: 0 }),
  cursorClick("quick-notes-tag-passport", B.passportPickerTap, { after: B.openTap }),
  cursorClick("quick-notes-option-trip", B.passportPick, { after: B.passportPickerTap }),
  cursorClick("quick-notes-tag-hotel", B.hotelPickerTap, { after: B.passportPick }),
  cursorClick("quick-notes-option-trip", B.hotelPick, { after: B.hotelPickerTap }),
  cursorClick("quick-notes-chip-trip", B.filterTap, { after: B.hotelPick }),
  cursorClick("quick-notes-composer", B.composerTap, { after: B.filterTap, stays: true }),
  cursorClick("quick-notes-editor-close", B.closeTap, { after: B.bodyTypeEnd }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.panelCloseTap, { after: quickNotesSceneStill(false) + QUICK_NOTES_STILL_AWAY_MS }),
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, B.panelCloseTap + WELCOME_CURSOR_REST_MS + WELCOME_CURSOR_TRAVEL_MS, {
    after: B.panelCloseTap + WELCOME_CURSOR_REST_MS,
    anchor: CALENDAR_REST_ANCHOR,
  }),
];

/** The phone finger's way down to the keyboard once "Take a note" opens the editor, until it comes back up for the back arrow. */
const QUICK_NOTES_KEYBOARD = cursorKeyboard(M.composerTap, M.bodyTypeEnd);

/**
 * A phone's touch hold on a note, going down at `start` and lifting at `lift`, placed as a tap landing a tap's length
 * after it goes down and then held.
 */
function touchHold(key: QuickNotesSceneNote, start: number, lift: number, after?: number): WelcomeCursorStop {
  return { ...cursorClick(`quick-notes-card-${key}`, start + FILM_TAP_MS, { after }), press: { start, end: lift } };
}

/**
 * The phone's touch through its scene, at the phone's beats: it rests on the Calendar, taps the top bar's Quick notes
 * button, holds the passport note to select it, taps the selection bar's tag button and Trip in the tag sheet, does the
 * same for the hotel note, taps the Trip chip, then "Take a note", drops out of view to the keyboard while the new note
 * is typed, and comes back up to tap the back arrow at the top of the editor. It then swipes the sheet down by its
 * grabber, moving with the sheet until it lets go, and hides as the sheet slides away.
 */
export const QUICK_NOTES_TOUCH: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_PHONE_BUTTON_TARGET, M.openTap, { after: 0 }),
  touchHold("passport", M.passportHold, M.passportHoldLift, M.openTap + BOTTOM_SHEET_SETTLE_MS),
  cursorClick("quick-notes-selection-tag", M.passportPickerTap, { after: M.passportHoldLift }),
  cursorClick("quick-notes-option-trip", M.passportPick, { after: M.passportPickerTap }),
  touchHold("hotel", M.hotelHold, M.hotelHoldLift, M.passportPick),
  cursorClick("quick-notes-selection-tag", M.hotelPickerTap, { after: M.hotelHoldLift }),
  cursorClick("quick-notes-option-trip", M.hotelPick, { after: M.hotelPickerTap }),
  cursorClick("quick-notes-chip-trip", M.filterTap, { after: M.hotelPick }),
  cursorClick("quick-notes-composer", M.composerTap, { after: M.filterTap, anchor: [0.3, 0.5] }),
  QUICK_NOTES_KEYBOARD,
  cursorClick("quick-notes-editor-close", M.closeTap, cursorRise(QUICK_NOTES_KEYBOARD)),
  ...cursorSwipes(QUICK_NOTES_SHEET_GRIP_TARGET, "quick-notes-panel", [QUICK_NOTES_SWIPE_DRAG], {
    after: quickNotesSceneStill(true) + QUICK_NOTES_STILL_AWAY_MS,
    hides: true,
  }),
];
