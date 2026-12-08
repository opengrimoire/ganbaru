/**
 * Timing for the welcome scene on Quick notes, where the notes already carry several tags, Trip among them. A note is
 * tagged Trip from its tag picker, which gives it the tag's color, another note is tagged Trip too, and the Trip chip
 * then filters the notes down to the ones tagged Trip. With a pointer, a note's actions show as the pointer rests on it
 * and its picker opens by its tag button. On a phone, a touch hold selects the note and brings up the selection bar at
 * the bottom, whose tag button opens the picker as a bottom sheet, and the tap on the Trip chip ends the selection. On
 * both, "Take a note" then opens the editor, a title and a body are typed, and the editor closes, leaving the new note
 * first among the Trip notes, since a note written while a tag is selected takes that tag.
 */

import type { EventColor } from "$lib/calendar/types";
import type { QuickNoteBackground } from "$lib/quick-notes/types";
import { TOUCH_LONG_PRESS_MS } from "$lib/utils/touch-hold";
import { cursorClick, cursorKeyboard, cursorRest, cursorRise, type WelcomeCursorScript, type WelcomeCursorStop } from "./welcome-cursor";
import { easeInOutCubic, FILM_TAP_MS, filmCaretOn, filmSpan, filmTyped } from "./welcome-film";
import { PROJECTS_CURSOR_REST_ANCHOR } from "./welcome-projects-scene";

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
  /** The passport note's tag picker opens, and Trip is picked. */
  passportPickerTap: 1100,
  passportPick: 2000,
  /** The hotel note's tag picker opens, and Trip is picked. */
  hotelPickerTap: 3000,
  hotelPick: 3900,
  /** The Trip chip filters the notes down to the ones tagged Trip. */
  filterTap: 4900,
  /** "Take a note" opens the editor, the new note's title and body are typed, and Close closes it. */
  composerTap: 6200,
  titleTypeStart: 6600,
  titleTypeEnd: 7300,
  bodyTypeStart: 7500,
  bodyTypeEnd: 8700,
  closeTap: 9400,
  end: 10800,
} as const;

/**
 * Moments of a phone's scene. A hold's beat is the moment the finger goes down; it selects the note once it has been
 * held for a long press, and lifts a little after.
 */
export const QUICK_NOTES_MOBILE_BEATS = {
  /** A hold selects the passport note, the selection bar's tag button opens the tag sheet, and Trip is picked. */
  passportHold: 900,
  passportHoldLift: 1500,
  passportPickerTap: 2200,
  passportPick: 3000,
  /** A hold moves the selection to the hotel note, which is tagged Trip the same way. */
  hotelHold: 3700,
  hotelHoldLift: 4300,
  hotelPickerTap: 5000,
  hotelPick: 5800,
  /** The Trip chip filters the notes, and its tap, outside the selection bar, ends the selection. */
  filterTap: 6700,
  composerTap: 7900,
  titleTypeStart: 8640,
  titleTypeEnd: 9340,
  bodyTypeStart: 9540,
  bodyTypeEnd: 10740,
  closeTap: 11690,
  end: 13090,
} as const;

/** The moments both shells share: tagging the two notes, the filter, and writing the new note. */
export interface QuickNotesSceneBeats {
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

/** The frame shown as a still with reduced motion: the notes filtered down to the ones tagged Trip, the new note first. */
export function quickNotesSceneStill(mobile: boolean): number {
  return quickNotesSceneEnd(mobile);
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


/**
 * The desktop pointer's path through the scene: it moves onto the passport note, whose actions show under it, opens
 * its tag picker and picks Trip, does the same for the hotel note, clicks the Trip chip, then clicks "Take a note" and,
 * once the new note is typed, the editor's Close.
 */
export const QUICK_NOTES_CURSOR: WelcomeCursorScript = [
  cursorRest("quick-notes-panel", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  cursorClick("quick-notes-tag-passport", B.passportPickerTap),
  cursorClick("quick-notes-option-trip", B.passportPick, { after: B.passportPickerTap }),
  cursorClick("quick-notes-tag-hotel", B.hotelPickerTap, { after: B.passportPick }),
  cursorClick("quick-notes-option-trip", B.hotelPick, { after: B.hotelPickerTap }),
  cursorClick("quick-notes-chip-trip", B.filterTap, { after: B.hotelPick }),
  cursorClick("quick-notes-composer", B.composerTap, { after: B.filterTap, stays: true }),
  cursorClick("quick-notes-editor-close", B.closeTap, { after: B.bodyTypeEnd }),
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
 * The phone's touch through its scene, at the phone's beats: it rests on the panel, holds the passport note to select
 * it, taps the selection bar's tag button and Trip in the tag sheet, does the same for the hotel note, taps the Trip
 * chip, then "Take a note", drops out of view to the keyboard while the new note is typed, and comes back up to tap the
 * back arrow at the top of the editor.
 */
export const QUICK_NOTES_TOUCH: WelcomeCursorScript = [
  cursorRest("quick-notes-panel", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  touchHold("passport", M.passportHold, M.passportHoldLift),
  cursorClick("quick-notes-selection-tag", M.passportPickerTap, { after: M.passportHoldLift }),
  cursorClick("quick-notes-option-trip", M.passportPick, { after: M.passportPickerTap }),
  touchHold("hotel", M.hotelHold, M.hotelHoldLift, M.passportPick),
  cursorClick("quick-notes-selection-tag", M.hotelPickerTap, { after: M.hotelHoldLift }),
  cursorClick("quick-notes-option-trip", M.hotelPick, { after: M.hotelPickerTap }),
  cursorClick("quick-notes-chip-trip", M.filterTap, { after: M.hotelPick }),
  cursorClick("quick-notes-composer", M.composerTap, { after: M.filterTap, anchor: [0.3, 0.5] }),
  QUICK_NOTES_KEYBOARD,
  cursorClick("quick-notes-editor-close", M.closeTap, cursorRise(QUICK_NOTES_KEYBOARD)),
];
