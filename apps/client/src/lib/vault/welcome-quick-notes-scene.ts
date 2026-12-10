/**
 * Timing for the welcome scene on Quick notes. It starts on the Calendar, whose Quick notes button opens the panel over
 * it, and the panel's notes already carry the default tags Quotes and Journal and a References tag the user added, whose
 * note keeps flower photos to draw from. The grocery list is pinned and moves under a Pinned heading above the others,
 * from the Pin action of its card with a pointer, and on a phone from the selection bar that a touch hold on it brings
 * up. "Take a note" then opens the editor, where an idea is typed straight
 * into its body, tagged Ideas from the editor's tag picker, and given a rough wireframe sketched by hand in the drawing
 * editor: with a pointer from the editor's toolbar, and on a phone from the add sheet of its bottom toolbar. Once the
 * editor closes, the idea takes the first place among the others. The tag bar's Journal then filters the notes down to
 * the journal entries and gives the composer the Journal tag's color and background, so "Take a note" now starts a
 * journal entry in them. Today's date is typed as its title and a voice recording added from the recorder, and it takes
 * the first place among the journal entries. The panel then closes back to the Calendar: by the Quick notes button
 * again with a pointer, and by a swipe down on its grabber on a phone.
 */

import type { EventColor } from "$lib/calendar/types";
import { QUICK_NOTE_DEFAULT_TAGS, type QuickNoteDefaultTagKey } from "$lib/quick-notes/default-tags";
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

/** The scene's tags: the default tags a new vault starts with, and one the user added for drawing references. */
export type QuickNotesSceneTag = QuickNoteDefaultTagKey | "references";

/** A tag of the scene, with its palette slot and the background notes created in it start with, if any. */
export interface QuickNotesSceneTagDefinition {
  key: QuickNotesSceneTag;
  color: EventColor;
  background: QuickNoteBackground | null;
}

/** The scene's tags in the order the tag bar and the tag pickers list them: the default tags, then the user's own. */
const QUICK_NOTES_SCENE_TAGS: readonly QuickNotesSceneTagDefinition[] = [
  ...QUICK_NOTE_DEFAULT_TAGS,
  { key: "references", color: 14, background: null },
];

/** The tags in their order, by key. */
export const QUICK_NOTES_TAG_ORDER: readonly QuickNotesSceneTag[] = QUICK_NOTES_SCENE_TAGS.map((tag) => tag.key);

/** The scene's tag named `key`, with its color and background. */
export function quickNotesSceneTag(key: QuickNotesSceneTag): QuickNotesSceneTagDefinition {
  const tag = QUICK_NOTES_SCENE_TAGS.find((candidate) => candidate.key === key);
  if (!tag) throw new Error(`Unknown Quick notes scene tag: ${key}`);
  return tag;
}

/** The notes the scene starts with, by the keys of their text. */
export type QuickNotesSceneNote = "kidlin" | "flowers" | "groceries" | "journalYesterday" | "dentist" | "ego" | "journalEarlier";

/** The notes the scene writes: the idea, and today's journal entry. */
export type QuickNotesSceneNewNote = "dashboard" | "journalToday";

/** The items of the scene's checklist, by the keys of their text. */
export type QuickNotesSceneChecklistItem = "eggs" | "bread" | "tomatoes";

/**
 * A photo the scene's references note carries, by its pixel size, which lays out its tile before the photo loads. The
 * photos are the files `flower-1.webp` to `flower-7.webp` of the client's `static/welcome/flowers/`, in this order.
 */
export interface QuickNotesScenePhoto {
  width: number;
  height: number;
}

/** The references note's photos: more than a card previews, so its last tile counts the rest. */
export const QUICK_NOTES_REFERENCE_PHOTOS: readonly QuickNotesScenePhoto[] = [
  { width: 1200, height: 1200 },
  { width: 676, height: 1200 },
  { width: 676, height: 1200 },
  { width: 676, height: 1200 },
  { width: 1200, height: 1200 },
  { width: 1200, height: 1200 },
  { width: 1200, height: 1200 },
];

/**
 * A note as the scene starts: its tag, if any, which gives it the tag's color and background; its own background, when
 * it has one apart from its tag's; for an untagged note, whether it has the accent color rather than the default one;
 * for a journal entry, how many days before today it was written, whose date in YYYY-MM-DD is its title; whether its
 * text is its title, with no body; whether it carries the reference photos, above its text as a card shows images; and
 * its checklist items, if any, after its body. Every other note has only a body, as notes start in the body.
 */
export interface QuickNotesSceneCard {
  key: QuickNotesSceneNote;
  tag: QuickNotesSceneTag | null;
  background?: QuickNoteBackground;
  accent?: boolean;
  daysAgo?: number;
  titled?: boolean;
  photos?: boolean;
  checklist?: readonly { item: QuickNotesSceneChecklistItem; checked: boolean }[];
}

/**
 * The notes in their order: the groceries list among them, so pinning it visibly moves it to the top, and two journal
 * entries apart from each other, so filtering by Journal visibly brings them together.
 */
export const QUICK_NOTES_CAST: readonly QuickNotesSceneCard[] = [
  { key: "kidlin", tag: "quotes" },
  { key: "journalYesterday", tag: "journal", daysAgo: 1 },
  { key: "flowers", tag: "references", background: "leaves", titled: true, photos: true },
  {
    key: "groceries",
    tag: null,
    checklist: [
      { item: "eggs", checked: false },
      { item: "bread", checked: true },
      { item: "tomatoes", checked: false },
    ],
  },
  { key: "dentist", tag: null, accent: true },
  { key: "ego", tag: "quotes" },
  { key: "journalEarlier", tag: "journal", daysAgo: 3 },
];

/** The note the scene pins. */
export const QUICK_NOTES_PINNED_NOTE: QuickNotesSceneNote = "groceries";

/** The notes under the Others heading once the pinned note leaves them, in their order. */
export const QUICK_NOTES_OTHER_NOTES: readonly QuickNotesSceneNote[] = QUICK_NOTES_CAST
  .map((card) => card.key)
  .filter((key) => key !== QUICK_NOTES_PINNED_NOTE);

/** The idea the scene writes, and the tag it gives it from the editor's tag picker. */
export const QUICK_NOTES_IDEA_NOTE = "dashboard" satisfies QuickNotesSceneNewNote;
export const QUICK_NOTES_IDEA_TAG: QuickNotesSceneTag = "ideas";

/** The tag the tag bar filters the notes down to, which the journal entry written while filtered takes. */
export const QUICK_NOTES_FILTER_TAG: QuickNotesSceneTag = "journal";

/** The journal entry the scene writes while the notes are filtered. */
export const QUICK_NOTES_JOURNAL_NOTE = "journalToday" satisfies QuickNotesSceneNewNote;

/** The notes the filter keeps, in their order. */
export const QUICK_NOTES_FILTERED_NOTES: readonly QuickNotesSceneNote[] = QUICK_NOTES_CAST
  .filter((card) => card.tag === QUICK_NOTES_FILTER_TAG)
  .map((card) => card.key);

/** The palette slots the accent color prefers, in order, so one taken by the default color or a tag has a fallback. */
const ACCENT_PREFERENCES: readonly EventColor[] = [12, 11, 13, 4, 1, 18];

/** The scene's colors: each tag's own, and the accent, which avoids the default color and every tag color. */
export interface QuickNotesSceneColors {
  tags: Readonly<Record<QuickNotesSceneTag, EventColor>>;
  accent: EventColor;
}

/** The scene's colors for a default note color. */
export function quickNotesSceneColors(defaultColor: EventColor): QuickNotesSceneColors {
  const tags = Object.fromEntries(QUICK_NOTES_SCENE_TAGS.map((tag) => [tag.key, tag.color])) as Record<QuickNotesSceneTag, EventColor>;
  const taken = new Set<EventColor>([defaultColor, ...Object.values(tags)]);
  const accent = ACCENT_PREFERENCES.find((slot) => !taken.has(slot)) ?? ACCENT_PREFERENCES[0];
  return { tags, accent };
}

/** The width and height of the drawing page, in the units of its points. */
export const QUICK_NOTES_DRAWING_WIDTH = 100;
export const QUICK_NOTES_DRAWING_HEIGHT = 75;

/** A point on the drawing page. */
export type QuickNotesDrawingPoint = readonly [x: number, y: number];

/** One stroke of the pen: the points it passes through, in order, while it is down on the page. */
export type QuickNotesDrawingStroke = readonly QuickNotesDrawingPoint[];

/** How many points a stroke is sampled at for each unit of its length between two of its guide points. */
const STROKE_SAMPLES_PER_UNIT = 1.2;

/** A point `share` of the way from `a` to `b`. */
function mixPoint(a: QuickNotesDrawingPoint, b: QuickNotesDrawingPoint, share: number): QuickNotesDrawingPoint {
  return [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share];
}

/**
 * A smooth stroke through `guides`, the places a hand aims for: a centripetal Catmull-Rom curve, which rounds a corner a
 * little without looping past it, so a stroke bends where the hand turns and runs on smoothly between.
 */
function handStroke(guides: readonly QuickNotesDrawingPoint[]): QuickNotesDrawingStroke {
  const first = guides[0];
  const last = guides.at(-1);
  if (!first || !last || guides.length < 2) return guides;
  const padded = [first, ...guides, last];
  const knot = (a: QuickNotesDrawingPoint, b: QuickNotesDrawingPoint) => Math.max(1e-4, Math.sqrt(Math.hypot(b[0] - a[0], b[1] - a[1])));
  const at = (a: QuickNotesDrawingPoint, b: QuickNotesDrawingPoint, ta: number, tb: number, t: number) => mixPoint(a, b, (t - ta) / (tb - ta));
  const points: QuickNotesDrawingPoint[] = [first];
  for (let index = 1; index < padded.length - 2; index += 1) {
    const p0 = padded[index - 1] ?? first;
    const p1 = padded[index] ?? first;
    const p2 = padded[index + 1] ?? last;
    const p3 = padded[index + 2] ?? last;
    const t1 = knot(p0, p1);
    const t2 = t1 + knot(p1, p2);
    const t3 = t2 + knot(p2, p3);
    const count = Math.max(2, Math.ceil(Math.hypot(p2[0] - p1[0], p2[1] - p1[1]) * STROKE_SAMPLES_PER_UNIT));
    for (let step = 1; step <= count; step += 1) {
      const t = t1 + ((t2 - t1) * step) / count;
      const a1 = at(p0, p1, 0, t1, t);
      const a2 = at(p1, p2, t1, t2, t);
      const a3 = at(p2, p3, t2, t3, t);
      points.push(at(at(a1, a2, 0, t2, t), at(a2, a3, t1, t3, t), t1, t2, t));
    }
  }
  return points;
}

/**
 * The places each stroke of the sketch aims for, a wireframe of a dashboard drawn quickly by hand, in the units of the
 * drawing page. The screen's frame takes two strokes whose corners do not quite meet; the sidebar's edge leans a
 * little; the two menu lines are uneven; each stat box is drawn in one go and left a little open or crossed at its
 * start; and the chart is one quick zigzag. Lines drift and bow gently one way rather than wobbling.
 */
const SKETCH_GUIDES: readonly (readonly QuickNotesDrawingPoint[])[] = [
  [[11.4, 10.9], [40, 10.1], [70, 9.6], [86.8, 10.3], [88.7, 12.1], [89.2, 36], [88.6, 64.6]],
  [[11.9, 8.4], [11.1, 34], [11.5, 64.3], [13.8, 66], [52, 66.5], [91.4, 65.2]],
  [[29.6, 11.6], [29.1, 38], [29.7, 64.4]],
  [[14.6, 18.6], [20, 18.2], [25.4, 18.8]],
  [[14.9, 25.1], [18.5, 25.0], [21.6, 24.3]],
  [[35.4, 17.1], [42.4, 16.5], [48.9, 16.8], [49.3, 22.4], [49.2, 28.2], [42, 28.7], [35.9, 28.4], [35.5, 22.6], [35.9, 18.6]],
  [[54.1, 17.3], [60.6, 17.0], [67.4, 17.7], [67.2, 23], [66.9, 28.5], [60.2, 28.4], [54.6, 28.1], [54.1, 22.6], [53.7, 16.1]],
  [[71.9, 16.3], [78.2, 15.9], [84.9, 15.8], [85.5, 21.4], [85.2, 27.8], [78.6, 28.3], [72.2, 28.4], [71.7, 23], [72.1, 19.1]],
  [[36.6, 57.8], [44.7, 47.4], [53.2, 52.4], [62.8, 39.6], [72.6, 45.3], [84.7, 33.1]],
];

/** The sketch drawn on the idea, one stroke per pen-down, in the order the hand draws them. */
export const QUICK_NOTES_DRAWING: readonly QuickNotesDrawingStroke[] = SKETCH_GUIDES.map(handStroke);

/** The length of each stroke, in the page's units. */
const STROKE_LENGTHS: readonly number[] = QUICK_NOTES_DRAWING.map((stroke) =>
  stroke.reduce((length, point, index) => {
    const previous = stroke[index - 1];
    return previous ? length + Math.hypot(point[0] - previous[0], point[1] - previous[1]) : length;
  }, 0),
);

/** How long a stroke takes to draw: a short one takes about as long to start and finish as to move, so time grows less than evenly with length. */
function strokeMs(length: number): number {
  return Math.round(150 + 4.5 * length);
}

/**
 * How long the hand lifts the pen after each stroke as it looks for where the next starts: longer before a new part of
 * the drawing than between two parts of the same one, and never quite the same.
 */
const PEN_LIFTS_MS: readonly number[] = [300, 470, 330, 270, 490, 350, 310, 450];

/** When each stroke is drawn, in milliseconds from the pen's first move. */
const STROKE_TIMES: readonly { start: number; end: number }[] = (() => {
  let at = 0;
  return STROKE_LENGTHS.map((length, index) => {
    const start = at;
    const end = start + strokeMs(length);
    at = end + (PEN_LIFTS_MS[index] ?? 0);
    return { start, end };
  });
})();

/** How long the drawing takes, from the pen's first move to its last, the same on both shells. */
export const QUICK_NOTES_DRAWING_MS = STROKE_TIMES.at(-1)?.end ?? 0;

/** When each stroke is drawn, as fractions of the drawing's time. */
export const QUICK_NOTES_DRAWING_STROKE_SPANS: readonly { start: number; end: number }[] = STROKE_TIMES.map((span) => ({
  start: span.start / QUICK_NOTES_DRAWING_MS,
  end: span.end / QUICK_NOTES_DRAWING_MS,
}));

/**
 * How far along its length a stroke is once `time` of it, from 0 to 1, has passed: a hand sets off slowly, moves fastest
 * midway, and slows down into the stroke's end, as the smoothest reach does.
 */
function strokePace(time: number): number {
  const t = Math.min(1, Math.max(0, time));
  return t * t * t * (10 - 15 * t + 6 * t * t);
}

/** The part of `stroke` drawn once `part` of its length, from 0 to 1, has been, ending on the pen's tip. */
function strokeInk(stroke: QuickNotesDrawingStroke, length: number, part: number): QuickNotesDrawingPoint[] {
  const first = stroke[0];
  if (!first) return [];
  const reach = Math.min(1, Math.max(0, part)) * length;
  const ink: QuickNotesDrawingPoint[] = [first];
  let walked = 0;
  for (let index = 1; index < stroke.length; index += 1) {
    const previous = stroke[index - 1] ?? first;
    const point = stroke[index] ?? previous;
    const piece = Math.hypot(point[0] - previous[0], point[1] - previous[1]);
    if (walked + piece <= reach) {
      ink.push(point);
      walked += piece;
      continue;
    }
    const share = piece > 0 ? (reach - walked) / piece : 0;
    if (share > 0) ink.push(mixPoint(previous, point, share));
    break;
  }
  return ink;
}

/** The sketch as drawn so far: its strokes up to the pen, the last one cut at the pen's tip, and where the tip is. */
export interface QuickNotesDrawingInk {
  strokes: QuickNotesDrawingPoint[][];
  tip: QuickNotesDrawingPoint;
}

/**
 * The sketch once `progress` of the drawing's time, from 0 to 1, has passed: the finished strokes, the one under way
 * cut at the pen's tip, and the tip, which moves through the air from one stroke's end to the next one's start while
 * lifted.
 */
export function quickNotesDrawingInk(progress: number): QuickNotesDrawingInk {
  const strokes: QuickNotesDrawingPoint[][] = [];
  let tip: QuickNotesDrawingPoint = QUICK_NOTES_DRAWING[0]?.[0] ?? [0, 0];
  for (const [index, stroke] of QUICK_NOTES_DRAWING.entries()) {
    const span = QUICK_NOTES_DRAWING_STROKE_SPANS[index];
    const start = stroke[0];
    if (!span || !start) break;
    if (progress < span.start) {
      const lifted = QUICK_NOTES_DRAWING_STROKE_SPANS[index - 1];
      if (lifted) tip = mixPoint(tip, start, easeInOutCubic(Math.max(0, (progress - lifted.end) / (span.start - lifted.end))));
      break;
    }
    const ink = strokeInk(stroke, STROKE_LENGTHS[index] ?? 0, strokePace((progress - span.start) / (span.end - span.start)));
    strokes.push(ink);
    tip = ink.at(-1) ?? start;
  }
  return { strokes, tip };
}

/** How long the recorder stays open on screen: from its opening to the tap that stops it, the same on both shells. */
export const QUICK_NOTES_RECORDING_MS = 3000;

/**
 * How long the voice recording is: a little over a minute, as a spoken journal entry runs, while the recorder stays open
 * only for `QUICK_NOTES_RECORDING_MS`, so its time runs fast, as a time-lapse does.
 */
export const QUICK_NOTES_RECORDED_MS = 64_000;

/** Beats laid out one after another, each the given milliseconds after the one before. */
function beatsFrom<const Key extends string>(gaps: readonly (readonly [Key, number])[]): Readonly<Record<Key, number>> {
  let at = 0;
  return Object.fromEntries(gaps.map(([key, gap]) => [key, (at += gap)])) as Record<Key, number>;
}

/**
 * Moments of the desktop scene, in milliseconds from its start, each given as the time since the one before. A tap's
 * beat is the moment it lands. The title bar's Quick notes button opens the panel, and the groceries card's Pin pins
 * it. "Take a note" opens the editor and the idea's body is typed; the editor's Tag button opens its picker and Ideas is
 * picked; the drawing button opens the drawing editor, the sketch is drawn, and its back arrow brings it into the note;
 * and Close closes the idea. The tag bar's Journal filters the notes, "Take a note" opens a journal entry, a click on
 * its title moves the caret there and the date is typed, the recording button opens the recorder until its microphone
 * button stops it, and Close closes the entry. The Quick notes button then closes the panel.
 */
export const QUICK_NOTES_BEATS = beatsFrom([
  ["openTap", 900],
  ["pinTap", 1500],
  ["composerTap", 1300],
  ["bodyTypeStart", 400],
  ["bodyTypeEnd", 1600],
  ["tagTap", 700],
  ["tagPick", 800],
  ["drawTap", 800],
  ["strokeStart", 800],
  ["strokeEnd", QUICK_NOTES_DRAWING_MS],
  ["doneTap", 700],
  ["closeTap", 800],
  ["filterTap", 1300],
  ["journalComposerTap", 1200],
  ["titleTap", 800],
  ["titleTypeStart", 300],
  ["titleTypeEnd", 700],
  ["recordTap", 800],
  ["stopTap", QUICK_NOTES_RECORDING_MS],
  ["journalCloseTap", 800],
  ["panelCloseTap", 2800],
  ["end", 1200],
] as const);

/**
 * Moments of a phone's scene, as the desktop's are given. A hold's beat is the moment the finger goes down; it selects
 * the groceries note once held for a long press and lifts a little after, and the selection bar's Pin pins it. The
 * editor's Tag button opens the tag sheet, and the bottom toolbar's add button opens the add sheet, whose drawing and
 * recording options open the drawing editor and the recorder. The back arrow closes the editor, and once everything is
 * written a finger presses on the sheet's grabber, drags the sheet down, and lets go, and the sheet slides away.
 */
export const QUICK_NOTES_MOBILE_BEATS = beatsFrom([
  ["openTap", 900],
  ["pinHold", 1000],
  ["pinHoldLift", 600],
  ["pinTap", 700],
  ["composerTap", 1100],
  ["bodyTypeStart", 740],
  ["bodyTypeEnd", 1500],
  ["tagTap", 960],
  ["tagPick", 800],
  ["drawAddTap", 800],
  ["drawTap", 800],
  ["strokeStart", 800],
  ["strokeEnd", QUICK_NOTES_DRAWING_MS],
  ["doneTap", 700],
  ["closeTap", 800],
  ["filterTap", 1300],
  ["journalComposerTap", 1200],
  ["titleTap", 900],
  ["titleTypeStart", 740],
  ["titleTypeEnd", 700],
  ["recordAddTap", 960],
  ["recordTap", 800],
  ["stopTap", QUICK_NOTES_RECORDING_MS],
  ["journalCloseTap", 800],
  ["swipePress", 2500],
  ["swipeLift", 400],
  ["end", 1300],
] as const);

/** The moments both shells share: opening the panel, pinning, writing the idea with its sketch, filtering, and writing the journal entry with its recording. */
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
  closeTap: number;
  filterTap: number;
  journalComposerTap: number;
  titleTap: number;
  titleTypeStart: number;
  titleTypeEnd: number;
  recordTap: number;
  stopTap: number;
  journalCloseTap: number;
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

/** How long a new note takes to fade into the first place as the notes after it move along. */
export const QUICK_NOTES_INSERT_MS = 360;

/** How long the idea takes to change to its tag's color once the tag is picked. */
export const QUICK_NOTES_RECOLOR_MS = 260;

/** How long the notes take to glide into their places under the Pinned and Others headings, as the headings fade in. */
export const QUICK_NOTES_PIN_GLIDE_MS = 420;

/**
 * How long the filter takes: the notes it leaves out fade away with the headings, the journal entries glide together,
 * and the composer takes the Journal tag's color and background.
 */
export const QUICK_NOTES_FILTER_MS = 420;

/** How long a run of the scene lasts on a phone or with a pointer. */
export function quickNotesSceneEnd(mobile: boolean): number {
  return quickNotesSceneBeats(mobile).end;
}

/**
 * The frame shown as a still with reduced motion: the panel filtered to the journal entries, with today's first and its
 * recording, once the pointer or finger has hidden after closing the editor.
 */
export function quickNotesSceneStill(mobile: boolean): number {
  const beats = quickNotesSceneBeats(mobile);
  return Math.max(
    beats.journalCloseTap + QUICK_NOTES_EDITOR_FADE_MS + QUICK_NOTES_INSERT_MS,
    beats.journalCloseTap + WELCOME_CURSOR_HIDDEN_AFTER_MS,
  );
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

/**
 * How far the notes are filtered down to the journal entries, from 0 to 1, from the tap on the tag bar's Journal. The
 * pinned list has no tag, so the filter leaves no pinned note and its headings go with the other notes.
 */
export function quickNotesFiltered(elapsed: number, mobile: boolean): number {
  const tap = quickNotesSceneBeats(mobile).filterTap;
  return easeInOutCubic(filmSpan(elapsed, tap, tap + QUICK_NOTES_FILTER_MS));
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

/** The drawing editor: how far it shows, from 0 to 1, and how far the sketch has been drawn, from 0 to 1. */
export interface QuickNotesSceneDrawing {
  opacity: number;
  progress: number;
}

/** The drawing editor at `elapsed`, or null while it is closed. */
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

/**
 * The recorder at `elapsed`, or null while it is closed. It listens from its opening, its ring follows the voice, and its
 * time runs fast to the recording's length by the stop.
 */
export function quickNotesRecorder(elapsed: number, mobile: boolean): QuickNotesSceneRecorder | null {
  if (quickNotesOverlay(elapsed, mobile) !== "recorder") return null;
  const beats = quickNotesSceneBeats(mobile);
  const listened = Math.min(QUICK_NOTES_RECORDING_MS, Math.max(0, elapsed - beats.recordTap));
  const recordedMs = Math.round((listened / QUICK_NOTES_RECORDING_MS) * QUICK_NOTES_RECORDED_MS);
  const seconds = listened / 1000;
  const voice = 0.5 + 0.3 * Math.sin(seconds * 9.1) + 0.2 * Math.sin(seconds * 23.7 + 1.3);
  return {
    opacity: overlayOpacity(elapsed, beats.recordTap, beats.stopTap),
    recordedMs,
    level: elapsed < beats.stopTap ? Math.min(1, Math.max(0, voice)) : 0,
  };
}

/** The editor writing one of the new notes. */
export interface QuickNotesSceneEditor {
  /** The note it writes: the idea, then the journal entry. */
  note: QuickNotesSceneNewNote;
  /** How far the editor shows, from 0 to 1. */
  opacity: number;
  /** As much of the title and of the body as has been typed. */
  title: string;
  body: string;
  /** Whether the caret shows in the title or in the body: steady while typed into, blinking after, and gone once another control takes focus. */
  titleCaret: boolean;
  bodyCaret: boolean;
  /** How far the note has taken its tag's color and background, from 0 to 1: the idea from the pick, the journal entry from its start. */
  tagged: number;
  /** Whether the sketch has been brought into the note, and the voice recording added. */
  drawn: boolean;
  recorded: boolean;
}

/** What the editor types: the idea's body, and the journal entry's title. */
export interface QuickNotesSceneTexts {
  ideaBody: string;
  journalTitle: string;
}

/**
 * The editor at `elapsed`, or null while it is closed. It opens as a composer tap lands, with the caret in the body as a
 * new note starts, and fades out as the tap on its Close, or on a phone's back arrow, lands. The idea's body is typed
 * and it takes the Ideas tag from the picker; the journal entry starts in the filter's tag, and its title is tapped and
 * typed.
 */
export function quickNotesEditor(elapsed: number, mobile: boolean, texts: QuickNotesSceneTexts): QuickNotesSceneEditor | null {
  const beats = quickNotesSceneBeats(mobile);
  if (elapsed >= beats.composerTap && elapsed < beats.closeTap + QUICK_NOTES_EDITOR_FADE_MS) {
    return {
      note: QUICK_NOTES_IDEA_NOTE,
      opacity: overlayOpacity(elapsed, beats.composerTap, beats.closeTap),
      title: "",
      body: filmTyped(elapsed, texts.ideaBody, beats.bodyTypeStart, beats.bodyTypeEnd),
      titleCaret: false,
      bodyCaret: elapsed < beats.tagTap && filmCaretOn(elapsed, beats.bodyTypeEnd),
      tagged: easeInOutCubic(filmSpan(elapsed, beats.tagPick, beats.tagPick + QUICK_NOTES_RECOLOR_MS)),
      drawn: elapsed >= beats.doneTap,
      recorded: false,
    };
  }
  if (elapsed >= beats.journalComposerTap && elapsed < beats.journalCloseTap + QUICK_NOTES_EDITOR_FADE_MS) {
    const focusLeaves = mobile ? M.recordAddTap : beats.recordTap;
    return {
      note: QUICK_NOTES_JOURNAL_NOTE,
      opacity: overlayOpacity(elapsed, beats.journalComposerTap, beats.journalCloseTap),
      title: filmTyped(elapsed, texts.journalTitle, beats.titleTypeStart, beats.titleTypeEnd),
      body: "",
      titleCaret: elapsed >= beats.titleTap && elapsed < focusLeaves && filmCaretOn(elapsed, beats.titleTypeEnd),
      bodyCaret: elapsed < beats.titleTap && filmCaretOn(elapsed, beats.journalComposerTap),
      tagged: 1,
      drawn: false,
      recorded: elapsed >= beats.stopTap,
    };
  }
  return null;
}

/** How far the idea has taken the first place among the others, from 0 to 1, once its editor has faded out. */
export function quickNotesInserted(elapsed: number, mobile: boolean): number {
  const start = quickNotesSceneBeats(mobile).closeTap + QUICK_NOTES_EDITOR_FADE_MS;
  return easeInOutCubic(filmSpan(elapsed, start, start + QUICK_NOTES_INSERT_MS));
}

/** How far the journal entry has taken the first place among the filtered notes, from 0 to 1, once its editor has faded out. */
export function quickNotesJournalInserted(elapsed: number, mobile: boolean): number {
  const start = quickNotesSceneBeats(mobile).journalCloseTap + QUICK_NOTES_EDITOR_FADE_MS;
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

/** The `data-cursor` name of the tag bar's filter: the filter tag's chip, or the count of hidden tags when it does not fit. */
export const QUICK_NOTES_FILTER_TARGET = "quick-notes-filter";

/** The `data-cursor` name of the pen's tip on the drawing page, which the pointer or finger follows as it draws. */
export const QUICK_NOTES_PEN_TARGET = "quick-notes-pen";

/** Where the pointer rests on the Calendar, as fractions of the day's width and height. */
const CALENDAR_REST_ANCHOR = [0.6, 0.45] as const;

/** How long the pen is down on the page before it starts to move. */
const QUICK_NOTES_PEN_DOWN_MS = 120;

/**
 * The pen's strokes on the drawing page: it rests on the sketch's start once the drawing editor opens, and follows the
 * pen's tip until the sketch is drawn, pressed for each stroke and lifted between them.
 */
function penStrokes(beats: QuickNotesSceneBeats): WelcomeCursorScript {
  const down = beats.strokeStart - QUICK_NOTES_PEN_DOWN_MS;
  const at = (fraction: number) => beats.strokeStart + fraction * (beats.strokeEnd - beats.strokeStart);
  return [
    cursorRest(QUICK_NOTES_PEN_TARGET, down - WELCOME_CURSOR_REST_MS, { after: beats.drawTap }),
    ...QUICK_NOTES_DRAWING_STROKE_SPANS.map((span, index): WelcomeCursorStop => {
      const start = at(span.start);
      return { target: QUICK_NOTES_PEN_TARGET, depart: start, arrive: start, follow: true, press: { start: index === 0 ? down : start, end: at(span.end) } };
    }),
  ];
}

/**
 * The desktop pointer's path through the scene: it rests on the Calendar and clicks the title bar's Quick notes button,
 * moves onto the groceries note, whose actions show under it, and clicks its Pin. It clicks "Take a note" and stays
 * there while the idea is typed, opens the editor's tag picker and picks Ideas, opens the drawing editor, draws the
 * sketch stroke by stroke, clicks its back arrow, and clicks the editor's Close. It clicks the tag bar's Journal and
 * "Take a note" again, clicks the title and stays while the date is typed, opens the recorder and stops it with its
 * microphone button, and clicks Close. It then clicks the Quick notes button again to close the panel and comes back
 * to rest on the Calendar.
 */
export const QUICK_NOTES_CURSOR: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.openTap, { after: 0 }),
  cursorClick(`quick-notes-pin-${QUICK_NOTES_PINNED_NOTE}`, B.pinTap, { after: B.openTap }),
  cursorClick("quick-notes-composer", B.composerTap, { after: B.pinTap, stays: true }),
  cursorClick("quick-notes-editor-tag", B.tagTap, { after: B.bodyTypeEnd }),
  cursorClick(`quick-notes-option-${QUICK_NOTES_IDEA_TAG}`, B.tagPick, { after: B.tagTap }),
  cursorClick("quick-notes-editor-draw", B.drawTap, { after: B.tagPick }),
  ...penStrokes(B),
  cursorClick("quick-notes-drawing-done", B.doneTap, { after: B.strokeEnd }),
  cursorClick("quick-notes-editor-close", B.closeTap, { after: B.doneTap }),
  cursorClick(QUICK_NOTES_FILTER_TARGET, B.filterTap, { after: B.closeTap }),
  cursorClick("quick-notes-composer", B.journalComposerTap, { after: B.filterTap }),
  cursorClick("quick-notes-editor-title", B.titleTap, { after: B.journalComposerTap, stays: true }),
  cursorClick("quick-notes-editor-record", B.recordTap, { after: B.titleTypeEnd }),
  cursorClick("quick-notes-recorder-stop", B.stopTap, { after: B.recordTap }),
  cursorClick("quick-notes-editor-close", B.journalCloseTap, { after: B.stopTap }),
  cursorClick(QUICK_NOTES_TITLE_BUTTON_TARGET, B.panelCloseTap, { after: quickNotesSceneStill(false) + QUICK_NOTES_STILL_AWAY_MS }),
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, B.panelCloseTap + WELCOME_CURSOR_REST_MS + WELCOME_CURSOR_TRAVEL_MS, {
    after: B.panelCloseTap + WELCOME_CURSOR_REST_MS,
    anchor: CALENDAR_REST_ANCHOR,
  }),
];

/** The phone finger's ways down to the keyboard as the idea's body and the journal entry's title are typed, until it comes back up. */
const QUICK_NOTES_IDEA_KEYBOARD = cursorKeyboard(M.composerTap, M.bodyTypeEnd);
const QUICK_NOTES_JOURNAL_KEYBOARD = cursorKeyboard(M.titleTap, M.titleTypeEnd);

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
 * view to the keyboard while the idea is typed, and comes back up to tap the editor's Tag button and Ideas in the tag
 * sheet. It opens the add sheet from the bottom toolbar and taps its drawing option, draws the sketch stroke by stroke,
 * taps the drawing editor's back arrow, and taps the editor's back arrow. It taps the tag bar's Journal and "Take a
 * note" again, taps the title and drops to the keyboard while the date is typed, opens the add sheet and taps its
 * recording option, stops the recorder with its microphone button, and taps the back arrow. It then swipes the sheet
 * down by its grabber, moving with the sheet until it lets go, and hides as the sheet slides away.
 */
export const QUICK_NOTES_TOUCH: WelcomeCursorScript = [
  cursorRest(QUICK_NOTES_CALENDAR_TARGET, 0, { anchor: CALENDAR_REST_ANCHOR }),
  cursorClick(QUICK_NOTES_PHONE_BUTTON_TARGET, M.openTap, { after: 0 }),
  touchHold(QUICK_NOTES_PINNED_NOTE, M.pinHold, M.pinHoldLift, M.openTap + BOTTOM_SHEET_SETTLE_MS),
  cursorClick("quick-notes-selection-pin", M.pinTap, { after: M.pinHoldLift }),
  cursorClick("quick-notes-composer", M.composerTap, { after: M.pinTap, anchor: [0.3, 0.5] }),
  QUICK_NOTES_IDEA_KEYBOARD,
  cursorClick("quick-notes-editor-tag", M.tagTap, cursorRise(QUICK_NOTES_IDEA_KEYBOARD)),
  cursorClick(`quick-notes-option-${QUICK_NOTES_IDEA_TAG}`, M.tagPick, { after: M.tagTap }),
  cursorClick("quick-notes-editor-add", M.drawAddTap, { after: M.tagPick }),
  cursorClick("quick-notes-add-drawing", M.drawTap, { after: M.drawAddTap }),
  ...penStrokes(M),
  cursorClick("quick-notes-drawing-done", M.doneTap, { after: M.strokeEnd }),
  cursorClick("quick-notes-editor-close", M.closeTap, { after: M.doneTap }),
  cursorClick(QUICK_NOTES_FILTER_TARGET, M.filterTap, { after: M.closeTap }),
  cursorClick("quick-notes-composer", M.journalComposerTap, { after: M.filterTap, anchor: [0.3, 0.5] }),
  cursorClick("quick-notes-editor-title", M.titleTap, { after: M.journalComposerTap, anchor: [0.2, 0.5] }),
  QUICK_NOTES_JOURNAL_KEYBOARD,
  cursorClick("quick-notes-editor-add", M.recordAddTap, cursorRise(QUICK_NOTES_JOURNAL_KEYBOARD)),
  cursorClick("quick-notes-add-recording", M.recordTap, { after: M.recordAddTap }),
  cursorClick("quick-notes-recorder-stop", M.stopTap, { after: M.recordTap }),
  cursorClick("quick-notes-editor-close", M.journalCloseTap, { after: M.stopTap }),
  ...cursorSwipes(QUICK_NOTES_SHEET_GRIP_TARGET, "quick-notes-panel", [QUICK_NOTES_SWIPE_DRAG], {
    after: quickNotesSceneStill(true) + QUICK_NOTES_STILL_AWAY_MS,
    hides: true,
  }),
];
