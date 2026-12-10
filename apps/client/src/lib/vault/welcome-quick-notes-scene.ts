/**
 * Timing for the welcome scene on Quick notes. It starts on the Calendar, whose Quick notes button opens the panel over
 * it, and the panel's notes already carry the default tags Ideas, Quotes, and Journal. The grocery list is pinned and
 * moves under a Pinned heading above the others, from the Pin action of its card with a pointer, and on a phone from the
 * selection bar that a touch hold on it brings up. "Take a note" then opens the editor, where the new note
 * is typed straight into its body and tagged Ideas from the editor's tag picker. A sketch is drawn on it in the drawing
 * editor and a short voice recording added from the recorder: with a pointer from the editor's toolbar, and on a phone
 * from the add sheet of its bottom toolbar. Once the editor closes, the new note takes the first place among the
 * others. The panel then closes back to the Calendar: by the Quick notes button again with a pointer, and by a swipe
 * down on its grabber on a phone.
 */

import type { EventColor } from "$lib/calendar/types";
import { QUICK_NOTE_DEFAULT_TAGS, type QuickNoteDefaultTag, type QuickNoteDefaultTagKey } from "$lib/quick-notes/default-tags";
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

/** The scene's tags: the default tags a new vault starts with. */
export type QuickNotesSceneTag = QuickNoteDefaultTagKey;

/** The tags in the order the tag bar and the tag pickers list them, as a new vault creates them. */
export const QUICK_NOTES_TAG_ORDER: readonly QuickNotesSceneTag[] = QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.key);

/** The default tag named `key`, with its color and background. */
export function quickNotesSceneTag(key: QuickNotesSceneTag): QuickNoteDefaultTag {
  const tag = QUICK_NOTE_DEFAULT_TAGS.find((candidate) => candidate.key === key);
  if (!tag) throw new Error(`Unknown default Quick notes tag: ${key}`);
  return tag;
}

/** The scene's notes, by the keys of their text. */
export type QuickNotesSceneNote = "seneca" | "bakery" | "journal" | "groceries" | "dentist" | "aristotle";

/** The note the scene writes, by the key of its text. */
export type QuickNotesSceneNewNote = "herbs";

/** The items of the scene's checklist, by the keys of their text. */
export type QuickNotesSceneChecklistItem = "oatMilk" | "coffee" | "lemons";

/**
 * A note as the scene starts: its tag, if any, which gives it the tag's color and background; for an untagged note,
 * whether it has the accent color rather than the default one; whether its title is today's date, as a journal entry's
 * is; and its checklist items, if any, after its body. Every other note has only a body, as notes start in the body.
 */
export interface QuickNotesSceneCard {
  key: QuickNotesSceneNote;
  tag: QuickNotesSceneTag | null;
  accent?: boolean;
  dated?: boolean;
  checklist?: readonly { item: QuickNotesSceneChecklistItem; checked: boolean }[];
}

/** The notes in their order, the groceries list among them, so pinning it visibly moves it to the top. */
export const QUICK_NOTES_CAST: readonly QuickNotesSceneCard[] = [
  { key: "seneca", tag: "quotes" },
  { key: "bakery", tag: "ideas" },
  { key: "journal", tag: "journal", dated: true },
  {
    key: "groceries",
    tag: null,
    checklist: [
      { item: "oatMilk", checked: false },
      { item: "coffee", checked: false },
      { item: "lemons", checked: true },
    ],
  },
  { key: "dentist", tag: null, accent: true },
  { key: "aristotle", tag: "quotes" },
];

/** The note the scene pins. */
export const QUICK_NOTES_PINNED_NOTE: QuickNotesSceneNote = "groceries";

/** The notes under the Others heading once the pinned note leaves them, in their order. */
export const QUICK_NOTES_OTHER_NOTES: readonly QuickNotesSceneNote[] = QUICK_NOTES_CAST
  .map((card) => card.key)
  .filter((key) => key !== QUICK_NOTES_PINNED_NOTE);

/** The note the scene writes, and the tag it gives it from the editor's tag picker. */
export const QUICK_NOTES_NEW_NOTE: QuickNotesSceneNewNote = "herbs";
export const QUICK_NOTES_NEW_NOTE_TAG: QuickNotesSceneTag = "ideas";

/** The palette slots the accent color prefers, in order, so one taken by the default color or a tag has a fallback. */
const ACCENT_PREFERENCES: readonly EventColor[] = [12, 11, 13, 4, 1, 18];

/** The scene's colors: each tag's own, and the accent, which avoids the default color and every tag color. */
export interface QuickNotesSceneColors {
  tags: Readonly<Record<QuickNotesSceneTag, EventColor>>;
  accent: EventColor;
}

/** The scene's colors for a default note color. */
export function quickNotesSceneColors(defaultColor: EventColor): QuickNotesSceneColors {
  const tags = Object.fromEntries(QUICK_NOTE_DEFAULT_TAGS.map((tag) => [tag.key, tag.color])) as Record<QuickNotesSceneTag, EventColor>;
  const taken = new Set<EventColor>([defaultColor, ...Object.values(tags)]);
  const accent = ACCENT_PREFERENCES.find((slot) => !taken.has(slot)) ?? ACCENT_PREFERENCES[0];
  return { tags, accent };
}

/** Moments of the desktop scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const QUICK_NOTES_BEATS = {
  /** The title bar's Quick notes button opens the panel over the Calendar. */
  openTap: 900,
  /** The groceries card's Pin action pins it. */
  pinTap: 2400,
  /** "Take a note" opens the editor, and the body is typed. */
  composerTap: 3700,
  bodyTypeStart: 4100,
  bodyTypeEnd: 5700,
  /** The editor's Tag button opens its tag picker, and Ideas is picked. */
  tagTap: 6400,
  tagPick: 7200,
  /** The editor's drawing button opens the drawing editor, a sketch is drawn, and the back arrow brings it into the note. */
  drawTap: 8000,
  strokeStart: 8800,
  strokeEnd: 10600,
  doneTap: 11300,
  /** The editor's recording button opens the recorder, which records until its microphone button stops it. */
  recordTap: 12100,
  stopTap: 15100,
  /** The editor's Close closes the note. */
  closeTap: 15900,
  /** The Quick notes button closes the panel again, back to the Calendar. */
  panelCloseTap: 18700,
  end: 19900,
} as const;

/**
 * Moments of a phone's scene. A hold's beat is the moment the finger goes down; it selects the note once it has been
 * held for a long press, and lifts a little after.
 */
export const QUICK_NOTES_MOBILE_BEATS = {
  /** The top bar's Quick notes button slides the panel up over the Calendar. */
  openTap: 900,
  /** A hold selects the groceries note, and the selection bar's Pin pins it. */
  pinHold: 1900,
  pinHoldLift: 2500,
  pinTap: 3200,
  /** "Take a note", outside the notes and the bar, ends the selection and opens the editor, and the body is typed. */
  composerTap: 4300,
  bodyTypeStart: 5040,
  bodyTypeEnd: 6540,
  /** The editor's Tag button opens the tag sheet, and Ideas is picked. */
  tagTap: 7500,
  tagPick: 8300,
  /** The bottom toolbar's add button opens the add sheet, whose drawing option opens the drawing editor. */
  drawAddTap: 9100,
  drawTap: 9900,
  strokeStart: 10700,
  strokeEnd: 12500,
  doneTap: 13200,
  /** The add sheet opens again, and its recording option opens the recorder. */
  recordAddTap: 14000,
  recordTap: 14800,
  stopTap: 17800,
  closeTap: 18600,
  /** A finger presses on the sheet's grabber, drags the sheet down, and lets go, and the sheet slides away. */
  swipePress: 21100,
  swipeLift: 21500,
  end: 22800,
} as const;

/** The moments both shells share: opening the panel, pinning, and writing the new note with its sketch and recording. */
export interface QuickNotesSceneBeats {
  openTap: number;
  pinTap: number;
  composerTap: number;
  bodyTypeStart: number;
  bodyTypeEnd: number;
  tagTap: number;
  tagPick: number;
  drawTap: number;
  strokeStart: number;
  strokeEnd: number;
  doneTap: number;
  recordTap: number;
  stopTap: number;
  closeTap: number;
  end: number;
}

const B = QUICK_NOTES_BEATS;
const M = QUICK_NOTES_MOBILE_BEATS;

/** The shared moments of a phone's or a pointer's scene. */
export function quickNotesSceneBeats(mobile: boolean): QuickNotesSceneBeats {
  return mobile ? M : B;
}

/** How long the last frame rests before the scene starts over. */
export const QUICK_NOTES_END_HOLD_MS = 900;

/** How long the editor, the drawing editor, and the recorder take to fade in as they open and out as they close. */
export const QUICK_NOTES_EDITOR_FADE_MS = 150;

/** How long the new note takes to fade into the first place among the others as the notes after it move along. */
export const QUICK_NOTES_INSERT_MS = 360;

/** How long the new note takes to change to its tag's color once the tag is picked. */
export const QUICK_NOTES_RECOLOR_MS = 260;

/** How long the notes take to glide into their places under the Pinned and Others headings, as the headings fade in. */
export const QUICK_NOTES_PIN_GLIDE_MS = 420;

/** How long the voice recording lasts: from the recorder's opening to the tap that stops it, the same on both shells. */
export const QUICK_NOTES_RECORDING_MS = B.stopTap - B.recordTap;

/** How long a run of the scene lasts on a phone or with a pointer. */
export function quickNotesSceneEnd(mobile: boolean): number {
  return quickNotesSceneBeats(mobile).end;
}

/**
 * The frame shown as a still with reduced motion: the panel open with the groceries list pinned and the new note first
 * among the others, once the pointer or finger has hidden after closing the editor.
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

/**
 * How far the pinned note has moved under the Pinned heading and the rest under Others, from 0 to 1, as the headings
 * fade in, from the tap on Pin.
 */
export function quickNotesPinned(elapsed: number, mobile: boolean): number {
  const tap = quickNotesSceneBeats(mobile).pinTap;
  return easeInOutCubic(filmSpan(elapsed, tap, tap + QUICK_NOTES_PIN_GLIDE_MS));
}

/** How long the selection bar takes to rise into place and to drop away, as the panel moves it. */
export const QUICK_NOTES_SELECTION_BAR_MS = 160;

/** A phone's touch selection: the selected note, if any, and how far the selection bar shows, from 0 to 1. */
export interface QuickNotesSceneSelection {
  note: QuickNotesSceneNote | null;
  bar: number;
}

/** When a phone's hold selects the groceries note: once it has been held for a long press. */
const PIN_SELECTED_AT = M.pinHold + TOUCH_LONG_PRESS_MS;

/**
 * The touch selection at `elapsed`: the groceries note from its hold, which pinning keeps, until the tap on "Take a
 * note", outside the notes and the bar, ends it and the bar drops away. A pointer selects nothing.
 */
export function quickNotesSelection(elapsed: number, mobile: boolean): QuickNotesSceneSelection {
  if (!mobile) return { note: null, bar: 0 };
  const shown = filmSpan(elapsed, PIN_SELECTED_AT, PIN_SELECTED_AT + QUICK_NOTES_SELECTION_BAR_MS);
  const bar = shown * (1 - filmSpan(elapsed, M.composerTap, M.composerTap + QUICK_NOTES_SELECTION_BAR_MS));
  if (elapsed < PIN_SELECTED_AT || elapsed >= M.composerTap) return { note: null, bar };
  return { note: QUICK_NOTES_PINNED_NOTE, bar };
}

/** Which of the editor's overlays is open: its tag picker, a phone's add sheet, the drawing editor, or the recorder. */
export type QuickNotesSceneOverlay = "tags" | "add" | "drawing" | "recorder";

/**
 * The editor's overlay open at `elapsed`, or null while none is. The tag picker, a pointer's by the editor's Tag button
 * and a phone's as a bottom sheet, and a phone's add sheet open as their taps land and close as their option is picked.
 * The drawing editor and the recorder stay open until the taps that close them, and fade out after.
 */
export function quickNotesOverlay(elapsed: number, mobile: boolean): QuickNotesSceneOverlay | null {
  const beats = quickNotesSceneBeats(mobile);
  if (elapsed >= beats.tagTap && elapsed < beats.tagPick) return "tags";
  if (mobile && ((elapsed >= M.drawAddTap && elapsed < M.drawTap) || (elapsed >= M.recordAddTap && elapsed < M.recordTap))) return "add";
  if (elapsed >= beats.drawTap && elapsed < beats.doneTap + QUICK_NOTES_EDITOR_FADE_MS) return "drawing";
  if (elapsed >= beats.recordTap && elapsed < beats.stopTap + QUICK_NOTES_EDITOR_FADE_MS) return "recorder";
  return null;
}

/** How far an overlay that opens at `open` and closes at `close` shows, from 0 to 1, fading in and out. */
function overlayOpacity(elapsed: number, open: number, close: number): number {
  if (elapsed < close) return filmSpan(elapsed, open, open + QUICK_NOTES_EDITOR_FADE_MS);
  return 1 - filmSpan(elapsed, close, close + QUICK_NOTES_EDITOR_FADE_MS);
}

/** The width and height of the drawing page, in the units of its points. */
export const QUICK_NOTES_DRAWING_WIDTH = 100;
export const QUICK_NOTES_DRAWING_HEIGHT = 75;

/** A point on the drawing page. */
export type QuickNotesDrawingPoint = readonly [x: number, y: number];

/** How many points each part of the sketch is sampled at. */
const DRAWING_SAMPLES = 24;

/** The straight piece of a stem from `from` to `to`, sampled evenly. */
function stemPiece(from: QuickNotesDrawingPoint, to: QuickNotesDrawingPoint): QuickNotesDrawingPoint[] {
  return Array.from({ length: DRAWING_SAMPLES }, (_, index) => {
    const step = (index + 1) / DRAWING_SAMPLES;
    return [from[0] + (to[0] - from[0]) * step, from[1] + (to[1] - from[1]) * step] as const;
  });
}

/**
 * A leaf drawn in one loop from `base` out to `tip` along one side and back along the other, each side bowing out by
 * `width` from the line between them.
 */
function leafLoop(base: QuickNotesDrawingPoint, tip: QuickNotesDrawingPoint, width: number): QuickNotesDrawingPoint[] {
  const dx = tip[0] - base[0];
  const dy = tip[1] - base[1];
  const length = Math.hypot(dx, dy);
  const normal = [-dy / length, dx / length] as const;
  const side = (step: number, sign: number): QuickNotesDrawingPoint => {
    const bow = sign * width * Math.sin(Math.PI * step);
    return [base[0] + dx * step + normal[0] * bow, base[1] + dy * step + normal[1] * bow];
  };
  const out = Array.from({ length: DRAWING_SAMPLES }, (_, index) => side((index + 1) / DRAWING_SAMPLES, 1));
  const back = Array.from({ length: DRAWING_SAMPLES }, (_, index) => side(1 - (index + 1) / DRAWING_SAMPLES, -1));
  return [...out, ...back];
}

/**
 * The sketch drawn on the new note, a sprout in one stroke: up the stem, around a leaf on the right, on up the stem, and
 * around a leaf on the left, in the units of the drawing page.
 */
export const QUICK_NOTES_DRAWING: readonly QuickNotesDrawingPoint[] = (() => {
  const ground: QuickNotesDrawingPoint = [50, 64];
  const lowerNode: QuickNotesDrawingPoint = [50, 44];
  const upperNode: QuickNotesDrawingPoint = [50, 34];
  return [
    ground,
    ...stemPiece(ground, lowerNode),
    ...leafLoop(lowerNode, [70, 30], 7),
    ...stemPiece(lowerNode, upperNode),
    ...leafLoop(upperNode, [31, 19], 6),
  ];
})();

/** The distance along the sketch to each of its points. */
const DRAWING_LENGTHS: readonly number[] = QUICK_NOTES_DRAWING.reduce<number[]>((lengths, point, index) => {
  const previous = QUICK_NOTES_DRAWING[index - 1];
  lengths.push(previous ? (lengths[index - 1] ?? 0) + Math.hypot(point[0] - previous[0], point[1] - previous[1]) : 0);
  return lengths;
}, []);

/**
 * The part of the sketch drawn once `progress` of it, from 0 to 1, has been: its points up to that length along it,
 * ending on the pen's tip, so the pen moves at an even speed.
 */
export function quickNotesDrawingInk(progress: number): QuickNotesDrawingPoint[] {
  const total = DRAWING_LENGTHS.at(-1) ?? 0;
  const reach = Math.min(1, Math.max(0, progress)) * total;
  const ink: QuickNotesDrawingPoint[] = [QUICK_NOTES_DRAWING[0]];
  for (let index = 1; index < QUICK_NOTES_DRAWING.length; index += 1) {
    const length = DRAWING_LENGTHS[index] ?? 0;
    const point = QUICK_NOTES_DRAWING[index];
    if (length <= reach) {
      ink.push(point);
      continue;
    }
    const previous = QUICK_NOTES_DRAWING[index - 1];
    const before = DRAWING_LENGTHS[index - 1] ?? 0;
    const part = length > before ? (reach - before) / (length - before) : 0;
    if (part > 0) ink.push([previous[0] + (point[0] - previous[0]) * part, previous[1] + (point[1] - previous[1]) * part]);
    break;
  }
  return ink;
}

/** The drawing editor: how far it shows, from 0 to 1, and how far the sketch has been drawn, from 0 to 1. */
export interface QuickNotesSceneDrawing {
  opacity: number;
  progress: number;
}

/** The drawing editor at `elapsed`, or null while it is closed. The pen draws the sketch at an even pace. */
export function quickNotesDrawing(elapsed: number, mobile: boolean): QuickNotesSceneDrawing | null {
  if (quickNotesOverlay(elapsed, mobile) !== "drawing") return null;
  const beats = quickNotesSceneBeats(mobile);
  return {
    opacity: overlayOpacity(elapsed, beats.drawTap, beats.doneTap),
    progress: filmSpan(elapsed, beats.strokeStart, beats.strokeEnd),
  };
}

/** The recorder: how far it shows, from 0 to 1, how long it has recorded, and how loud the voice is, from 0 to 1. */
export interface QuickNotesSceneRecorder {
  opacity: number;
  recordedMs: number;
  level: number;
}

/** The recorder at `elapsed`, or null while it is closed. It listens from its opening, and its ring follows the voice. */
export function quickNotesRecorder(elapsed: number, mobile: boolean): QuickNotesSceneRecorder | null {
  if (quickNotesOverlay(elapsed, mobile) !== "recorder") return null;
  const beats = quickNotesSceneBeats(mobile);
  const recordedMs = Math.min(QUICK_NOTES_RECORDING_MS, Math.max(0, elapsed - beats.recordTap));
  const seconds = recordedMs / 1000;
  const voice = 0.5 + 0.3 * Math.sin(seconds * 9.1) + 0.2 * Math.sin(seconds * 23.7 + 1.3);
  return {
    opacity: overlayOpacity(elapsed, beats.recordTap, beats.stopTap),
    recordedMs,
    level: elapsed < beats.stopTap ? Math.min(1, Math.max(0, voice)) : 0,
  };
}

/** The editor writing the new note. */
export interface QuickNotesSceneEditor {
  /** How far the editor shows, from 0 to 1. */
  opacity: number;
  /** As much of the body as has been typed. */
  body: string;
  /** Whether the caret shows in the body: steady while it is typed into, blinking after, and gone once the tag picker takes focus. */
  caretOn: boolean;
  /** How far the note has taken its tag's color, from 0 to 1. */
  tagged: number;
  /** Whether the sketch has been brought into the note, and the voice recording added. */
  drawn: boolean;
  recorded: boolean;
}

/**
 * The editor at `elapsed`, with `body` typed into it, or null while it is closed: it opens as the composer's tap lands,
 * with the caret in the body, and fades out as the tap on its Close, or on a phone's back arrow, lands.
 */
export function quickNotesEditor(elapsed: number, mobile: boolean, body: string): QuickNotesSceneEditor | null {
  const beats = quickNotesSceneBeats(mobile);
  if (elapsed < beats.composerTap || elapsed >= beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS) return null;
  return {
    opacity: overlayOpacity(elapsed, beats.composerTap, beats.closeTap),
    body: filmTyped(elapsed, body, beats.bodyTypeStart, beats.bodyTypeEnd),
    caretOn: elapsed < beats.tagTap && filmCaretOn(elapsed, beats.bodyTypeEnd),
    tagged: quickNotesNewNoteTagged(elapsed, mobile),
    drawn: elapsed >= beats.doneTap,
    recorded: elapsed >= beats.stopTap,
  };
}

/** How far the new note has taken its tag's color, from 0 to 1, from the pick in the tag picker. */
export function quickNotesNewNoteTagged(elapsed: number, mobile: boolean): number {
  const pick = quickNotesSceneBeats(mobile).tagPick;
  return easeInOutCubic(filmSpan(elapsed, pick, pick + QUICK_NOTES_RECOLOR_MS));
}

/** How far the new note has taken the first place among the others, from 0 to 1, once the editor has faded out. */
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

/** The `data-cursor` name of the pen's tip on the drawing page, which the pointer or finger follows as it draws. */
export const QUICK_NOTES_PEN_TARGET = "quick-notes-pen";

/** Where the pointer rests on the Calendar, as fractions of the day's width and height. */
const CALENDAR_REST_ANCHOR = [0.6, 0.45] as const;

/** How long the pen is down on the page before it starts to move. */
const QUICK_NOTES_PEN_DOWN_MS = 120;

/**
 * The pen's stroke on the drawing page: it rests on the sketch's start once the drawing editor opens, goes down, and
 * follows the pen's tip until the sketch is drawn.
 */
function penStroke(beats: QuickNotesSceneBeats): WelcomeCursorScript {
  const down = beats.strokeStart - QUICK_NOTES_PEN_DOWN_MS;
  return [
    cursorRest(QUICK_NOTES_PEN_TARGET, down - WELCOME_CURSOR_REST_MS, { after: beats.drawTap }),
    { target: QUICK_NOTES_PEN_TARGET, depart: beats.strokeStart, arrive: beats.strokeStart, follow: true, press: { start: down, end: beats.strokeEnd } },
  ];
}

/**
 * The desktop pointer's path through the scene: it rests on the Calendar and clicks the title bar's Quick notes button,
 * moves onto the groceries note, whose actions show under it, and clicks its Pin. It then clicks "Take a note" and
 * stays there while the body is typed, opens the editor's tag picker and picks Ideas, opens the drawing editor, draws
 * the sketch, and clicks its back arrow, opens the recorder and stops it with its microphone button, and clicks the
 * editor's Close. It then clicks the Quick notes button again to close the panel and comes back to rest on the Calendar.
 */
export const QUICK_NOTES_CURSOR: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.openTap, { after: 0 }),
  cursorClick(`quick-notes-pin-${QUICK_NOTES_PINNED_NOTE}`, B.pinTap, { after: B.openTap }),
  cursorClick("quick-notes-composer", B.composerTap, { after: B.pinTap, stays: true }),
  cursorClick("quick-notes-editor-tag", B.tagTap, { after: B.bodyTypeEnd }),
  cursorClick(`quick-notes-option-${QUICK_NOTES_NEW_NOTE_TAG}`, B.tagPick, { after: B.tagTap }),
  cursorClick("quick-notes-editor-draw", B.drawTap, { after: B.tagPick }),
  ...penStroke(B),
  cursorClick("quick-notes-drawing-done", B.doneTap, { after: B.strokeEnd }),
  cursorClick("quick-notes-editor-record", B.recordTap, { after: B.doneTap }),
  cursorClick("quick-notes-recorder-stop", B.stopTap, { after: B.recordTap }),
  cursorClick("quick-notes-editor-close", B.closeTap, { after: B.stopTap }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.panelCloseTap, { after: quickNotesSceneStill(false) + QUICK_NOTES_STILL_AWAY_MS }),
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, B.panelCloseTap + WELCOME_CURSOR_REST_MS + WELCOME_CURSOR_TRAVEL_MS, {
    after: B.panelCloseTap + WELCOME_CURSOR_REST_MS,
    anchor: CALENDAR_REST_ANCHOR,
  }),
];

/** The phone finger's way down to the keyboard once "Take a note" opens the editor, until it comes back up for the Tag button. */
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
 * button, holds the groceries note to select it, and taps the selection bar's Pin. It taps "Take a note", drops out of
 * view to the keyboard while the body is typed, and comes back up to tap the editor's Tag button and Ideas in the tag
 * sheet. It opens the add sheet from the bottom toolbar and taps its drawing option, draws the sketch, and taps the
 * drawing editor's back arrow, then opens the add sheet again, taps its recording option, stops the recorder with its
 * microphone button, and taps the editor's back arrow. It then swipes the sheet down by its grabber, moving with the
 * sheet until it lets go, and hides as the sheet slides away.
 */
export const QUICK_NOTES_TOUCH: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_PHONE_BUTTON_TARGET, M.openTap, { after: 0 }),
  touchHold(QUICK_NOTES_PINNED_NOTE, M.pinHold, M.pinHoldLift, M.openTap + BOTTOM_SHEET_SETTLE_MS),
  cursorClick("quick-notes-selection-pin", M.pinTap, { after: M.pinHoldLift }),
  cursorClick("quick-notes-composer", M.composerTap, { after: M.pinTap, anchor: [0.3, 0.5] }),
  QUICK_NOTES_KEYBOARD,
  cursorClick("quick-notes-editor-tag", M.tagTap, cursorRise(QUICK_NOTES_KEYBOARD)),
  cursorClick(`quick-notes-option-${QUICK_NOTES_NEW_NOTE_TAG}`, M.tagPick, { after: M.tagTap }),
  cursorClick("quick-notes-editor-add", M.drawAddTap, { after: M.tagPick }),
  cursorClick("quick-notes-add-drawing", M.drawTap, { after: M.drawAddTap }),
  ...penStroke(M),
  cursorClick("quick-notes-drawing-done", M.doneTap, { after: M.strokeEnd }),
  cursorClick("quick-notes-editor-add", M.recordAddTap, { after: M.doneTap }),
  cursorClick("quick-notes-add-recording", M.recordTap, { after: M.recordAddTap }),
  cursorClick("quick-notes-recorder-stop", M.stopTap, { after: M.recordTap }),
  cursorClick("quick-notes-editor-close", M.closeTap, { after: M.stopTap }),
  ...cursorSwipes(QUICK_NOTES_SHEET_GRIP_TARGET, "quick-notes-panel", [QUICK_NOTES_SWIPE_DRAG], {
    after: quickNotesSceneStill(true) + QUICK_NOTES_STILL_AWAY_MS,
    hides: true,
  }),
];
