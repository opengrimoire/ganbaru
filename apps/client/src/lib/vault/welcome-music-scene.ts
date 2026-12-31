/**
 * Timing for the welcome scene on Music. In the playlist builder's review, a local track is added to the Work (focus)
 * playlist and saved, then a YouTube video to Break (calm), or a second local track on a phone, which plays no YouTube. A desktop checks each playlist beside the folder tree, and a
 * phone in the sheet that Add to playlist opens. The builder's way back leaves the Music panel on its player, with
 * nothing loaded, and the bar's Music button closes it, or the bar's Calendar on a phone. Then in the Calendar, an event is dragged out on the day
 * and its panel opens, where the Thesis project is picked, which has no music of its own, its title is typed, and the
 * Music section opens, where the Focus picker sets Work (focus) and the short break picker sets Break (calm). Once the
 * event is saved, its Focus starts on its own, and the app's notification says the work playlist's track autoplays,
 * then the break playlist's track once the break starts, and the scene ends as the break does.
 */

import { musicReviewTreeRevealScrollTop } from "$lib/music/review/tree";
import type {
  WelcomeEventPanelFrame,
  WelcomeEventPanelMusicPhase,
  WelcomeEventPanelMusicPicker,
} from "./welcome-event-panel";
import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  WELCOME_CURSOR_MIN_REST_MS,
  WELCOME_CURSOR_REST_MS,
  type WelcomeCursorScript,
} from "./welcome-cursor";
import {
  easeInOutCubic,
  FILM_DEFAULT_PRESET,
  FILM_SHEET_RISE_MS,
  filmBeats,
  filmDayRails,
  filmCaretOn,
  filmSpan,
  filmPress,
  filmTap,
  filmTyped,
  monotoneCurve,
  type FilmBreak,
  type FilmKeyframe,
  type FilmRail,
  type FilmSpan,
} from "./welcome-film";

/** The built-in playlists the scene shows, by their localized name's key. */
export type MusicScenePlaylist = "workFocus" | "workGanbare" | "breakCalm" | "breakActive";

/** Where a track in the scene comes from. */
export type MusicSceneSource = "local" | "youtube";

/** One built-in playlist with its icon and how many tracks it holds before the scene adds any. */
export interface MusicScenePlaylistEntry {
  key: MusicScenePlaylist;
  icon: string;
  tracks: number;
}

/** The review's playlist cards, as the app names and draws its built-in playlists. */
export const MUSIC_PLAYLISTS: readonly MusicScenePlaylistEntry[] = [
  { key: "workFocus", icon: "lucide:laptop", tracks: 12 },
  { key: "workGanbare", icon: "lucide:coffee", tracks: 8 },
  { key: "breakCalm", icon: "lucide:armchair", tracks: 7 },
  { key: "breakActive", icon: "lucide:footprints", tracks: 9 },
];

/** One track or video in the scene: user content, so it reads the same in every app language. */
export interface MusicSceneTrack {
  title: string;
  artist: string;
  seconds: number;
  /** The palette slots its artwork or thumbnail blends. */
  artwork: readonly [number, number];
  /** Whether it was reviewed before the scene starts. */
  reviewed: boolean;
}

/** The tracks of the local folder, in the review tree's order. */
export const MUSIC_LOCAL_TRACKS: readonly MusicSceneTrack[] = [
  { title: "Northbound", artist: "The Low Tides", seconds: 198, artwork: [16, 18], reviewed: true },
  { title: "Paper Lanterns", artist: "Kiso", seconds: 245, artwork: [13, 0], reviewed: true },
  { title: "Quiet Hours", artist: "Lumen Drift", seconds: 222, artwork: [18, 22], reviewed: false },
];

/** The videos added from YouTube, in the review tree's order. */
export const MUSIC_YOUTUBE_VIDEOS: readonly MusicSceneTrack[] = [
  { title: "Rain on a cabin window", artist: "Stillwater Sounds", seconds: 3600, artwork: [16, 9], reviewed: true },
  { title: "Soft guitar for a short break", artist: "Night Owl Radio", seconds: 750, artwork: [22, 13], reviewed: false },
  { title: "Sunday morning piano", artist: "Aster Keys", seconds: 1450, artwork: [0, 20], reviewed: false },
];

/** The local folder on a phone, which holds the scene's break tracks too, since a phone plays no YouTube. */
export const MUSIC_PHONE_TRACKS: readonly MusicSceneTrack[] = [
  ...MUSIC_LOCAL_TRACKS,
  { title: "Sea Glass", artist: "Juniper Vale", seconds: 187, artwork: [22, 13], reviewed: false },
  { title: "Slow Tide", artist: "Aster Keys", seconds: 264, artwork: [0, 20], reviewed: false },
];

/** A track in the review: its source and its row among that source's tracks. */
export interface MusicSceneItem {
  source: MusicSceneSource;
  row: number;
}

/** The phases the event's Music section lists, in its order. */
export const MUSIC_PHASES: readonly WelcomeEventPanelMusicPhase[] = ["focus", "short-break", "long-break"];

/** The playlist the event's Music section sets for each phase it sets; the Thesis project has none, and the long break keeps none. */
export const MUSIC_EVENT_PLAYLISTS: readonly { phase: WelcomeEventPanelMusicPhase; playlist: MusicScenePlaylist }[] = [
  { phase: "focus", playlist: "workFocus" },
  { phase: "short-break", playlist: "breakCalm" },
];

/** The Calendar event, in minutes of the day, and the Focus preset it has before and after its project is picked. */
export const MUSIC_EVENT = { start: 10 * 60, end: 11 * 60 } as const;
export const MUSIC_PROJECT_PRESET = "creative";

/** The event's Focus rail before and after its project is picked, planned by the Calendar's own rhythm. */
export const MUSIC_DEFAULT_RAIL: FilmRail = filmDayRails([{ ...MUSIC_EVENT, preset: FILM_DEFAULT_PRESET }])[0];
export const MUSIC_RAIL: FilmRail = filmDayRails([{ ...MUSIC_EVENT, preset: MUSIC_PROJECT_PRESET }])[0];

/** The event's first break, where the player switches playlists. */
const FIRST_BREAK: FilmBreak = MUSIC_RAIL.breaks[0];

/** Moments of the scene that both shells share, in milliseconds from its start. A tap's beat is the moment it lands. */
export interface MusicSceneBeats {
  /** On the first track, a tap checks Work (focus), and a tap on Save and continue saves it and opens the next track. */
  workPickTap: number;
  workSaveTap: number;
  /** On the second track, a tap checks Break (calm), and Save and continue saves it. */
  calmPickTap: number;
  calmSaveTap: number;
  /** A tap on the builder's way back leaves the Music panel on its player, which has nothing loaded yet. */
  backTap: number;
  /** A tap on Music in the bar closes the panel, leaving the Calendar. */
  closeTap: number;
  /** A press drags the event out on the empty hour, and letting go opens the event panel on it. */
  createStart: number;
  createEnd: number;
  panelOpen: number;
  /**
   * The project trigger, then the University group, which the desktop pointer rests on to open its projects, then Thesis,
   * which gives the event its color and Focus rhythm.
   */
  projectTap: number;
  groupTap: number;
  projectPick: number;
  /** The title is focused, with a tap on a phone, and typed once a phone's finger is on its keyboard. */
  titleTap: number;
  typeStart: number;
  typeEnd: number;
  /** On the phone, a drag on the sheet's grabber takes it from its peek to its full height, every section closed. */
  sheetDragStart: number;
  sheetDragEnd: number;
  /** A tap on the Music section's header opens it on its rows, none of which plays anything yet. */
  musicTap: number;
  /** A tap on the Focus row's trigger opens its playlist picker, and a tap on Work (focus) sets it and closes the picker. */
  focusPickerTap: number;
  focusOptionTap: number;
  /** The same for the short break's row, with Break (calm). */
  breakPickerTap: number;
  breakOptionTap: number;
  /** Save saves the event and closes the panel. */
  saveTap: number;
  /** The event's Focus starts on its own, and the app's notification says which work track autoplays. */
  focusStart: number;
  focusNoticeIn: number;
  focusNoticeOut: number;
  /**
   * The break starts, and the notification says which break track autoplays. The scene ends as the break does, with
   * the notification still shown, so it starts over instead of resting on an empty Calendar.
   */
  breakStart: number;
  breakNoticeIn: number;
  end: number;
}

/** The scene after the builder, the same on both shells, each beat as the time since the one before. */
const AFTER_BUILDER = [
  ["closeTap", 1300],
  ["createStart", 1100],
  ["createEnd", 700],
  ["panelOpen", 150],
  ["projectTap", 1000],
  ["groupTap", 1100],
  ["projectPick", 1100],
  ["titleTap", 750],
  ["typeStart", 740],
  ["typeEnd", 1050],
  ["sheetDragStart", 850],
  ["sheetDragEnd", 550],
  ["musicTap", 750],
  ["focusPickerTap", 1400],
  ["focusOptionTap", 1300],
  ["breakPickerTap", 1000],
  ["breakOptionTap", 1300],
  ["saveTap", 1100],
  ["focusStart", 800],
  ["focusNoticeIn", 400],
  ["focusNoticeOut", 4400],
  ["breakStart", 800],
  ["breakNoticeIn", 400],
  ["end", 4400],
] as const;

/** Moments of the desktop scene, whose review lists the playlists beside its folder tree. */
export const MUSIC_BEATS = filmBeats([
  ["workPickTap", 1600],
  ["workSaveTap", 900],
  ["calmPickTap", 1400],
  ["calmSaveTap", 900],
  ["backTap", 900],
  ...AFTER_BUILDER,
] as const);

/**
 * Moments of a phone's scene. Its review keeps the playlists in a sheet, so for each track a tap on Add to playlist
 * opens the sheet, and once the playlist is checked, a tap on the sheet's close button leaves the review to save it.
 */
export const MUSIC_MOBILE_BEATS = filmBeats([
  ["workAddTap", 1400],
  ["workPickTap", 1300],
  ["workSheetClose", 900],
  ["workSaveTap", 1000],
  ["calmAddTap", 1300],
  ["calmPickTap", 1300],
  ["calmSheetClose", 900],
  ["calmSaveTap", 1000],
  ["backTap", 1000],
  ...AFTER_BUILDER,
] as const);

const D = MUSIC_BEATS;
const M = MUSIC_MOBILE_BEATS;

/** The shared moments of a phone's or a desktop's scene. */
export function musicSceneBeats(mobile: boolean): MusicSceneBeats {
  return mobile ? M : D;
}

/** How long the last frame rests before the scene starts over: just long enough to read the break running out. */
export const MUSIC_END_HOLD_MS = 500;

/** How long a run of the scene lasts on a phone or a desktop. */
export function musicSceneEnd(mobile: boolean): number {
  return musicSceneBeats(mobile).end;
}

/** The frame shown as a still with reduced motion: the notification on the break's track. */
export function musicSceneStill(mobile: boolean): number {
  return musicSceneBeats(mobile).breakNoticeIn + 900;
}

/** One of the review's saves, with the playlist its track joins, and a phone's taps that open and close the playlist sheet. */
interface ReviewStep extends MusicSceneItem {
  playlist: MusicScenePlaylist;
  pickTap: number;
  saveTap: number;
  sheet: { openTap: number; closeTap: number } | null;
}

/** The review's two saves on each shell, in the order they happen. */
const DESKTOP_REVIEW_STEPS: readonly ReviewStep[] = [
  { source: "local", row: 2, playlist: "workFocus", pickTap: D.workPickTap, saveTap: D.workSaveTap, sheet: null },
  { source: "youtube", row: 1, playlist: "breakCalm", pickTap: D.calmPickTap, saveTap: D.calmSaveTap, sheet: null },
];
const MOBILE_REVIEW_STEPS: readonly ReviewStep[] = [
  {
    source: "local",
    row: 2,
    playlist: "workFocus",
    pickTap: M.workPickTap,
    saveTap: M.workSaveTap,
    sheet: { openTap: M.workAddTap, closeTap: M.workSheetClose },
  },
  {
    source: "local",
    row: 3,
    playlist: "breakCalm",
    pickTap: M.calmPickTap,
    saveTap: M.calmSaveTap,
    sheet: { openTap: M.calmAddTap, closeTap: M.calmSheetClose },
  },
];

function reviewSteps(mobile: boolean): readonly ReviewStep[] {
  return mobile ? MOBILE_REVIEW_STEPS : DESKTOP_REVIEW_STEPS;
}

/** The track the review opens on after the scene's two saves. */
function lastItem(mobile: boolean): MusicSceneItem {
  return mobile ? { source: "local", row: 4 } : { source: "youtube", row: 2 };
}

/** How long the phone's playlist sheet takes to rise, and to leave, as the app's bottom sheet moves. */
export const MUSIC_SHEET_RISE_MS = 320;
const SHEET_LEAVE_MS = 220;

/**
 * How long the Music section takes to open, as the event sheet slides a section open. The panel's body scrolls it into
 * view over the same time and curve, so the two read as one motion.
 */
const SECTION_OPEN_MS = 360;
/** How long the press that draws the event is held before the event follows it. */
export const MUSIC_CREATE_PRESS_MS = 140;
/** How long the finger rests on the grabber before the sheet follows it. */
const DRAG_LAND_MS = 160;

/**
 * The Music section's playlist pickers, each open from the tap on its row's trigger to the tap on the playlist it
 * sets.
 */
function pickerSteps(
  beats: MusicSceneBeats,
): readonly { phase: WelcomeEventPanelMusicPhase; openTap: number; closeTap: number }[] {
  return [
    { phase: "focus", openTap: beats.focusPickerTap, closeTap: beats.focusOptionTap },
    { phase: "short-break", openTap: beats.breakPickerTap, closeTap: beats.breakOptionTap },
  ];
}

/** The playlist the event's Music section sets for `phase`, or null for a phase it leaves on none. */
function eventPlaylist(phase: WelcomeEventPanelMusicPhase): MusicScenePlaylist | null {
  return MUSIC_EVENT_PLAYLISTS.find((entry) => entry.phase === phase)?.playlist ?? null;
}

/** How long the music notification takes to slide in, and to slide away, as the Calendar film's notification does. */
const NOTICE_IN_MS = 280;
const NOTICE_OUT_MS = 220;
/** How far a track plays per millisecond of scene time, as a fraction of its length, slow enough to read as listening. */
const TRACK_PROGRESS_PER_MS = 1 / 24000;

/** The current time against scene time, in minutes of the day: it reaches the event, then crosses its first break. */
function clockKeyframes(beats: MusicSceneBeats): readonly FilmKeyframe[] {
  return [
    [beats.closeTap, MUSIC_EVENT.start - 9],
    [beats.saveTap, MUSIC_EVENT.start - 2],
    [beats.focusStart, MUSIC_EVENT.start],
    [beats.breakStart, FIRST_BREAK.start],
    [beats.end, FIRST_BREAK.end],
  ];
}

/** The sources whose tracks the review holds: a phone has no online music. */
export function musicSceneSources(mobile: boolean): readonly MusicSceneSource[] {
  return mobile ? ["local"] : ["local", "youtube"];
}

/** A heading of the review tree: the music of this device, or the online services. */
export type MusicReviewHeading = "local" | "online";

/** A folder under a heading: the linked local folder, or an online service, which the tree lists even while empty. */
export type MusicReviewFolder = MusicSceneSource | "spotify";

/** A heading of the review tree with its folders, in the tree's order. */
export interface MusicReviewGroup {
  heading: MusicReviewHeading;
  folders: readonly MusicReviewFolder[];
}

const LOCAL_GROUP: MusicReviewGroup = { heading: "local", folders: ["local"] };
const ONLINE_GROUP: MusicReviewGroup = { heading: "online", folders: ["youtube", "spotify"] };

/** The headings of the review tree. A phone lists only the music of this device. */
export function musicReviewGroups(mobile: boolean): readonly MusicReviewGroup[] {
  return mobile ? [LOCAL_GROUP] : [LOCAL_GROUP, ONLINE_GROUP];
}

/** The tracks in a folder of the review tree. */
export function musicFolderTracks(folder: MusicReviewFolder, mobile: boolean): readonly MusicSceneTrack[] {
  return folder === "spotify" ? [] : musicTracks(folder, mobile);
}

/** The heading that is open. The tree opens one at a time, and it follows the open track. */
export function musicReviewOpenHeading(elapsed: number, mobile: boolean): MusicReviewHeading {
  return musicReviewItem(elapsed, mobile).source === "local" ? "local" : "online";
}

/** How long the tree takes to scroll to a track that opens out of view. */
const TREE_SCROLL_MS = 300;

/**
 * How far the open heading's list is scrolled, in the unit of its `viewport` and `rowHeight`. Each track that opens out
 * of view is centered, as the review tree reveals it, and a heading that opens starts from its top.
 */
export function musicReviewTreeScroll(elapsed: number, mobile: boolean, viewport: number, rowHeight: number): number {
  if (viewport <= 0 || rowHeight <= 0) return 0;
  let scroll = 0;
  let source: MusicSceneSource | null = null;
  const openings = [0, ...reviewSteps(mobile).map((step) => step.saveTap)];
  for (const openedAt of openings) {
    if (elapsed < openedAt) break;
    const item = musicReviewItem(openedAt, mobile);
    const group = item.source === "local" ? LOCAL_GROUP : ONLINE_GROUP;
    const rows = group.folders.reduce((sum, folder) => sum + 1 + musicFolderTracks(folder, mobile).length, 0);
    if (item.source !== source) scroll = 0;
    source = item.source;
    // The folder that holds the open track is the first of its heading, so its own row is the only one above the tracks.
    const revealed = musicReviewTreeRevealScrollTop(scroll, viewport, (1 + item.row) * rowHeight - scroll, rowHeight);
    if (revealed === null) continue;
    const target = Math.min(revealed, Math.max(0, rows * rowHeight - viewport));
    const progress = openedAt === 0 ? 1 : Math.min(1, (elapsed - openedAt) / TREE_SCROLL_MS);
    scroll += (target - scroll) * easeInOutCubic(progress);
  }
  return scroll;
}

/** The tracks of `source`. */
export function musicTracks(source: MusicSceneSource, mobile: boolean): readonly MusicSceneTrack[] {
  if (source === "youtube") return MUSIC_YOUTUBE_VIDEOS;
  return mobile ? MUSIC_PHONE_TRACKS : MUSIC_LOCAL_TRACKS;
}

/** A page of the Music panel: the playlist builder, or the player it returns to. */
export type MusicScenePanelPage = "builder" | "player";

/**
 * What the open Music panel shows, or null once it is closed. A desktop opens the builder as a window over the player,
 * and a phone as a page in its place. The app changes between them and closes the panel at once, so neither fades.
 */
export function musicPlayerPanelPage(elapsed: number, mobile: boolean): MusicScenePanelPage | null {
  const beats = musicSceneBeats(mobile);
  if (elapsed < beats.backTap) return "builder";
  return elapsed < beats.closeTap ? "player" : null;
}

/** The track the review is on. */
export function musicReviewItem(elapsed: number, mobile: boolean): MusicSceneItem {
  const step = reviewSteps(mobile).find((entry) => elapsed < entry.saveTap);
  return step ? { source: step.source, row: step.row } : lastItem(mobile);
}

/** Whether the track at `row` of `source` has been reviewed. */
export function musicItemReviewed(elapsed: number, source: MusicSceneSource, row: number, mobile: boolean): boolean {
  if (musicTracks(source, mobile)[row]?.reviewed) return true;
  return reviewSteps(mobile).some((step) => step.source === source && step.row === row && elapsed >= step.saveTap);
}

/** How many tracks across its sources have been reviewed, and how many there are. */
export function musicReviewProgress(elapsed: number, mobile: boolean): { reviewed: number; total: number } {
  const rows = musicSceneSources(mobile).flatMap((source) => musicTracks(source, mobile).map((_, row) => musicItemReviewed(elapsed, source, row, mobile)));
  return { reviewed: rows.filter(Boolean).length, total: rows.length };
}

/** The playlist checked for the open track, so Save and continue has something to save, or null while none is. */
export function musicCheckedPlaylist(elapsed: number, mobile: boolean): MusicScenePlaylist | null {
  return reviewSteps(mobile).find((step) => elapsed >= step.pickTap && elapsed < step.saveTap)?.playlist ?? null;
}

/** How many tracks `playlist` holds at this moment. */
export function musicPlaylistCount(elapsed: number, playlist: MusicScenePlaylist, mobile: boolean): number {
  const base = MUSIC_PLAYLISTS.find((entry) => entry.key === playlist)?.tracks ?? 0;
  return base + reviewSteps(mobile).filter((step) => step.playlist === playlist && elapsed >= step.saveTap).length;
}

/** The playlist sheet over a phone's review at one moment. */
export interface MusicPlaylistSheetFrame {
  /** How far the sheet has risen to its peek, from 0 to 1. */
  rise: number;
  /** How strongly the backdrop behind it shows, from 0 to 1. */
  backdrop: number;
}

/** The phone's playlist sheet, rising from each tap on Add to playlist and leaving from the tap that closes it, or null while it is closed. */
export function musicPlaylistSheet(elapsed: number): MusicPlaylistSheetFrame | null {
  for (const { sheet } of MOBILE_REVIEW_STEPS) {
    if (!sheet || elapsed < sheet.openTap || elapsed >= sheet.closeTap + SHEET_LEAVE_MS) continue;
    const opened = filmSpan(elapsed, sheet.openTap, sheet.openTap + MUSIC_SHEET_RISE_MS);
    const left = filmSpan(elapsed, sheet.closeTap, sheet.closeTap + SHEET_LEAVE_MS);
    return { rise: (1 - (1 - opened) ** 5) * (1 - left ** 3), backdrop: opened * (1 - left) };
  }
  return null;
}

/**
 * The Music panel's taps, each from 0 to 1 as it presses: the review's picks and saves, the taps that open and close a
 * phone's playlist sheet, the builder's way back, and the bar's Music button.
 */
export function musicBuilderTouches(elapsed: number, mobile: boolean): {
  add: number;
  pick: number;
  sheetClose: number;
  save: number;
  back: number;
  close: number;
} {
  const beats = musicSceneBeats(mobile);
  const steps = reviewSteps(mobile);
  const tap = (beat: (step: ReviewStep) => number | undefined) =>
    Math.max(
      ...steps.map((step) => {
        const at = beat(step);
        return at === undefined ? 0 : filmTap(elapsed, at);
      }),
    );
  return {
    add: tap((step) => step.sheet?.openTap),
    pick: tap((step) => step.pickTap),
    sheetClose: tap((step) => step.sheet?.closeTap),
    save: tap((step) => step.saveTap),
    back: filmTap(elapsed, beats.backTap),
    close: filmTap(elapsed, beats.closeTap),
  };
}

/** Whether the event is on the day: from the press that starts drawing it. */
export function musicEventDrawnIn(elapsed: number, mobile: boolean): boolean {
  return elapsed >= musicSceneBeats(mobile).createStart;
}

/** How far the event has been dragged out to its full length, from 0 to 1, easing as the press moves. */
export function musicEventDrawn(elapsed: number, mobile: boolean): number {
  const beats = musicSceneBeats(mobile);
  return easeInOutCubic(filmSpan(elapsed, beats.createStart, beats.createEnd));
}

/** Whether the event is still being created: from the press that draws it until Save. */
export function musicEventCreating(elapsed: number, mobile: boolean): boolean {
  const beats = musicSceneBeats(mobile);
  return elapsed >= beats.createStart && elapsed < beats.saveTap;
}

/** Whether the event panel is open: from letting go of the drawn event until Save is tapped. */
export function musicPanelOpen(elapsed: number, mobile: boolean): boolean {
  const beats = musicSceneBeats(mobile);
  return elapsed >= beats.panelOpen && elapsed < beats.saveTap;
}

/** As much of `title` as has been typed into the event panel at `elapsed`. */
export function musicTypedTitle(elapsed: number, title: string, mobile: boolean): string {
  const beats = musicSceneBeats(mobile);
  return filmTyped(elapsed, title, beats.typeStart, beats.typeEnd);
}

/** Whether the event has the Thesis project, with its color and Focus rhythm; the project has no music of its own. */
export function musicProjectPicked(elapsed: number, mobile: boolean): boolean {
  return elapsed >= musicSceneBeats(mobile).projectPick;
}

/** The project picker's open pane: the groups after the project trigger is tapped, then the group's projects. */
function projectPane(elapsed: number, beats: MusicSceneBeats): "groups" | "projects" | null {
  if (elapsed >= beats.groupTap && elapsed < beats.projectPick) return "projects";
  if (elapsed >= beats.projectTap && elapsed < beats.groupTap) return "groups";
  return null;
}

/** How far the Music section has opened, from 0 to 1. */
export function musicSectionOpen(elapsed: number, mobile: boolean): number {
  const { musicTap } = musicSceneBeats(mobile);
  return easeInOutCubic(filmSpan(elapsed, musicTap, musicTap + SECTION_OPEN_MS));
}

/** The event panel at `elapsed`, with the event's `title` and `playlist`'s icon and localized name for each phase. */
export function musicEventPanelFrame(
  elapsed: number,
  title: string,
  playlist: (key: MusicScenePlaylist) => { icon: string; name: string },
  mobile: boolean,
): WelcomeEventPanelFrame {
  const beats = musicSceneBeats(mobile);
  const steps = pickerSteps(beats);
  const picked = musicProjectPicked(elapsed, mobile);
  const opened = musicSectionOpen(elapsed, mobile);
  return {
    sheetRise: 1 - (1 - filmSpan(elapsed, beats.panelOpen, beats.panelOpen + FILM_SHEET_RISE_MS)) ** 3,
    sheetExpand: easeInOutCubic(filmSpan(elapsed, beats.sheetDragStart, beats.sheetDragEnd)),
    pane: projectPane(elapsed, beats),
    picked,
    typed: musicTypedTitle(elapsed, title, mobile),
    typing: elapsed >= beats.titleTap && elapsed < beats.musicTap,
    caretOn: filmCaretOn(elapsed, beats.typeEnd),
    touches: {
      project: filmTap(elapsed, beats.projectTap),
      projectPick: filmTap(elapsed, beats.projectPick),
      title: filmTap(elapsed, beats.titleTap),
      sheetDrag: filmPress(elapsed, beats.sheetDragStart - DRAG_LAND_MS, beats.sheetDragEnd),
      music: filmTap(elapsed, beats.musicTap),
      save: filmTap(elapsed, beats.saveTap),
    },
    preset: picked ? MUSIC_PROJECT_PRESET : FILM_DEFAULT_PRESET,
    music: {
      enabled: steps.some((step) => elapsed >= step.closeTap),
      expanded: opened,
      rows: MUSIC_PHASES.map((phase) => {
        const key = eventPlaylist(phase);
        const { icon, name } = key ? playlist(key) : { icon: "", name: "" };
        const step = steps.find((entry) => entry.phase === phase);
        return {
          phase,
          playlistIcon: icon,
          playlistName: name,
          // A row takes the playlist its picker sets from the tap that closes the picker.
          chosen: step !== undefined && elapsed >= step.closeTap,
          touch: step ? filmTap(elapsed, step.openTap) : 0,
        };
      }),
      picker: musicPlaylistPicker(elapsed, playlist, mobile),
    },
    scroll: opened,
  };
}

/** The phase whose playlist picker is open, or null while every picker is closed. */
export function musicPickerPhase(elapsed: number, mobile: boolean): WelcomeEventPanelMusicPhase | null {
  const steps = pickerSteps(musicSceneBeats(mobile));
  return steps.find((step) => elapsed >= step.openTap && elapsed < step.closeTap)?.phase ?? null;
}

/** The open playlist picker, listing every playlist with its count, with none checked and the tap on the one it sets. */
function musicPlaylistPicker(
  elapsed: number,
  playlist: (key: MusicScenePlaylist) => { icon: string; name: string },
  mobile: boolean,
): WelcomeEventPanelMusicPicker | null {
  const phase = musicPickerPhase(elapsed, mobile);
  const step = pickerSteps(musicSceneBeats(mobile)).find((entry) => entry.phase === phase);
  const target = phase ? eventPlaylist(phase) : null;
  if (!phase || !step || !target) return null;
  return {
    phase,
    options: MUSIC_PLAYLISTS.map(({ key }) => ({ key, ...playlist(key), count: musicPlaylistCount(elapsed, key, mobile) })),
    selected: null,
    target,
    touch: filmTap(elapsed, step.closeTap),
  };
}

/**
 * The event's rail at this moment: none while it is still being drawn, then its default rhythm once the panel opens on
 * it, then the project's once the project is picked.
 */
export function musicEventRail(elapsed: number, mobile: boolean): FilmRail | null {
  if (elapsed < musicSceneBeats(mobile).panelOpen) return null;
  return musicProjectPicked(elapsed, mobile) ? MUSIC_RAIL : MUSIC_DEFAULT_RAIL;
}

/** The current time, in minutes of the day. */
export function musicClock(elapsed: number, mobile: boolean): number {
  return monotoneCurve(clockKeyframes(musicSceneBeats(mobile)), elapsed);
}

/**
 * The Focus phase at `elapsed`, or null before the event's Focus starts: its first focus, then its first break, which
 * lasts to the scene's end so the last frame shows the break running out.
 */
export function musicPhase(elapsed: number, mobile: boolean): WelcomeEventPanelMusicPhase | null {
  const beats = musicSceneBeats(mobile);
  if (elapsed < beats.focusStart) return null;
  if (elapsed < beats.breakStart) return "focus";
  return FIRST_BREAK.long ? "long-break" : "short-break";
}

/** The current phase's remaining and total seconds, as the Focus ring counts them; zeros outside the event's Focus. */
export function musicPhaseSeconds(elapsed: number, mobile: boolean): { remaining: number; total: number } {
  const phase = musicPhase(elapsed, mobile);
  if (!phase) return { remaining: 0, total: 0 };
  const span = phase === "focus" ? MUSIC_RAIL.focus[0] : FIRST_BREAK;
  if (!span) return { remaining: 0, total: 0 };
  const remaining = Math.max(0, Math.round((span.end - musicClock(elapsed, mobile)) * 60));
  return { remaining, total: Math.round((span.end - span.start) * 60) };
}

/** The focus the rail has recorded up to the current time, in minutes of the day, once the event's Focus runs. */
export function musicRailRecorded(elapsed: number, mobile: boolean): FilmSpan[] {
  if (elapsed < musicSceneBeats(mobile).focusStart) return [];
  const now = Math.min(musicClock(elapsed, mobile), MUSIC_RAIL.end);
  return MUSIC_RAIL.focus.filter((span) => span.start < now).map((span) => ({ start: span.start, end: Math.min(span.end, now) }));
}

/**
 * How far the app's notification that a phase's music autoplays has come in, from 0 hidden to 1 shown. It slides in
 * after the event's Focus starts and slides away before the break, then slides in again after the break starts and
 * stays until the scene ends.
 */
export function musicNotification(elapsed: number, mobile: boolean): number {
  const beats = musicSceneBeats(mobile);
  const visits: readonly { in: number; out: number | null }[] = [
    { in: beats.focusNoticeIn, out: beats.focusNoticeOut },
    { in: beats.breakNoticeIn, out: null },
  ];
  for (const notice of visits) {
    if (elapsed < notice.in || (notice.out !== null && elapsed >= notice.out + NOTICE_OUT_MS)) continue;
    const shown = filmSpan(elapsed, notice.in, notice.in + NOTICE_IN_MS);
    const gone = notice.out === null ? 0 : filmSpan(elapsed, notice.out, notice.out + NOTICE_OUT_MS);
    return easeInOutCubic(shown) * (1 - easeInOutCubic(gone));
  }
  return 0;
}

/** What plays at this moment: the track, the playlist it comes from, and how far it has played. */
export interface MusicNowPlaying extends MusicSceneItem {
  playlist: MusicScenePlaylist;
  /** How far through the track it is, from 0 to 1. */
  progress: number;
}

/** The track that plays at this moment, or null before the event's Focus starts. A fresh track starts at each phase. */
export function musicNowPlaying(elapsed: number, mobile: boolean): MusicNowPlaying | null {
  const { focusStart, breakStart } = musicSceneBeats(mobile);
  if (elapsed < focusStart) return null;
  const onBreak = elapsed >= breakStart;
  const playlist: MusicScenePlaylist = onBreak ? "breakCalm" : "workFocus";
  const step = reviewSteps(mobile).find((entry) => entry.playlist === playlist);
  if (!step) return null;
  const progress = Math.min(1, (elapsed - (onBreak ? breakStart : focusStart)) * TRACK_PROGRESS_PER_MS);
  return { source: step.source, row: step.row, playlist, progress };
}

/** How far the review's open track has played, from 0 to 1, as its autoplay runs from the moment it opens. */
export function musicReviewProgressOfTrack(elapsed: number, mobile: boolean): number {
  const save = [...reviewSteps(mobile)].reverse().find((entry) => elapsed >= entry.saveTap);
  return Math.min(1, (elapsed - (save?.saveTap ?? 0)) * TRACK_PROGRESS_PER_MS);
}

/** The desktop pointer's resting place as the scene starts: the review's artwork. */
const CURSOR_START = "music-review-media";

/** The target on the playlist card the open track joins, at its checkbox. */
export function musicCursorCard(playlist: MusicScenePlaylist): string {
  return `music-card-${playlist}`;
}

/** The target on the review's Save and continue. */
export const MUSIC_SAVE_TARGET = "music-save";

/** The target on the builder's way back to the player: the window's close button, or a phone page's back button. */
export const MUSIC_BACK_TARGET = "music-back";

/** The desktop pointer's target on the dimmed app above the Music modal, where a click closes it. */
export const MUSIC_BACKDROP_TARGET = "music-backdrop";

/** The touch's targets on a phone review's Add to playlist and on the close button of the sheet it opens. */
export const MUSIC_ADD_TARGET = "music-add-to-playlist";
export const MUSIC_SHEET_CLOSE_TARGET = "music-sheet-close";

/** The phone bottom bar's Calendar item, which the touch taps to close the Music page and go back to the Calendar. */
export const MUSIC_PHONE_CALENDAR_TARGET = "phone-music-calendar";

/** The builder's part of the scene: each track's playlist, from a phone's sheet, and its save, then the way back. */
function builderStops(mobile: boolean): WelcomeCursorScript {
  const steps = reviewSteps(mobile);
  return [
    cursorRest(CURSOR_START, 0),
    ...steps.flatMap(({ playlist, pickTap, saveTap, sheet }, index) => {
      const opened = index > 0 ? steps[index - 1].saveTap : undefined;
      const card = musicCursorCard(playlist);
      if (!sheet) {
        return [
          cursorClick(card, pickTap, { glyph: "pointer", after: opened }),
          cursorClick(MUSIC_SAVE_TARGET, saveTap, { after: pickTap }),
        ];
      }
      return [
        cursorClick(MUSIC_ADD_TARGET, sheet.openTap, { after: opened }),
        cursorClick(card, pickTap, { after: sheet.openTap + MUSIC_SHEET_RISE_MS }),
        cursorClick(MUSIC_SHEET_CLOSE_TARGET, sheet.closeTap, { after: pickTap }),
        cursorClick(MUSIC_SAVE_TARGET, saveTap, { after: sheet.closeTap }),
      ];
    }),
    cursorClick(MUSIC_BACK_TARGET, musicSceneBeats(mobile).backTap, { after: steps[steps.length - 1].saveTap }),
  ];
}

/** The press that drags the event out by its growing bottom edge, resting on the empty hour before it goes down. */
function createStops({ createStart, createEnd }: MusicSceneBeats): WelcomeCursorScript {
  return [
    cursorRest("music-create-edge", createStart - MUSIC_CREATE_PRESS_MS - WELCOME_CURSOR_REST_MS),
    {
      target: "music-create-edge",
      depart: createStart,
      arrive: createStart,
      follow: true,
      press: { start: createStart - MUSIC_CREATE_PRESS_MS, end: createEnd },
    },
  ];
}

/** The Music section's pickers once the panel has scrolled it into view, and Save, after which the pointer hides. */
function pickerStops(beats: MusicSceneBeats): WelcomeCursorScript {
  const steps = pickerSteps(beats);
  return [
    ...steps.flatMap((step, index) => [
      cursorClick(`panel-playlist-${step.phase}`, step.openTap, {
        after: index > 0 ? steps[index - 1].closeTap : beats.musicTap + SECTION_OPEN_MS,
      }),
      cursorClick("panel-playlist-option", step.closeTap, { after: step.openTap }),
    ]),
    cursorClick("panel-save", beats.saveTap, { after: steps[steps.length - 1].closeTap, hides: true }),
  ];
}

/**
 * The desktop pointer's path through the scene. It checks each track's playlist card and clicks Save and continue,
 * closes the builder onto the player and the Music modal from the dimmed app around it, drags the event out by its growing bottom
 * edge, then in the event panel picks the project, opens Music and each picker after the panel scrolls it into view,
 * and clicks Save. The panel focuses its title on its own, so the title is typed without a click, where a phone taps
 * it. Playlist cards are labels, so the pointer shows its hand over them; every other control keeps the arrow.
 */
export const MUSIC_CURSOR_SCRIPT: WelcomeCursorScript = [
  ...builderStops(false),
  cursorClick(MUSIC_BACKDROP_TARGET, D.closeTap, { after: D.backTap }),
  ...createStops(D),
  cursorClick("panel-project", D.projectTap, { after: D.createEnd }),
  cursorRest("panel-group", D.groupTap),
  cursorClick("panel-project-pick", D.projectPick, { after: D.groupTap }),
  cursorClick("panel-title", D.titleTap, { after: D.projectPick, anchor: [0.9, 0.5], glyph: "text", stays: true }),
  cursorClick("panel-music", D.musicTap, { anchor: [0.25, 0.5], after: D.typeEnd }),
  ...pickerStops(D),
];

/** The phone finger's way down to the keyboard once it taps the title, while the title is typed. */
const MUSIC_TITLE_KEYBOARD = cursorKeyboard(M.titleTap, M.typeEnd);

/**
 * The phone's touch through the scene: the builder with each track's playlist checked in the sheet that Add to playlist
 * opens, then the Calendar in the bottom bar, which closes the Music page, the same drag that draws the event, and in
 * the event sheet once it has risen, the project trigger, the project in the picker's one list, and the title, which a phone taps
 * before it types, dropping out of view to the keyboard while the title is typed. Once it is, it comes back up to hold
 * the sheet's grabber and drags the sheet to its full height, following the grabber up, before it opens Music, the
 * pickers, and Save.
 */
export const MUSIC_TOUCH_SCRIPT: WelcomeCursorScript = [
  ...builderStops(true),
  cursorClick(MUSIC_PHONE_CALENDAR_TARGET, M.closeTap, { after: M.backTap }),
  ...createStops(M),
  cursorClick("panel-project", M.projectTap, { after: M.panelOpen + FILM_SHEET_RISE_MS }),
  cursorClick("panel-project-pick", M.projectPick, { after: M.projectTap, anchor: [0.4, 0.5] }),
  cursorClick("panel-title", M.titleTap, { after: M.projectPick, anchor: [0.25, 0.5] }),
  MUSIC_TITLE_KEYBOARD,
  cursorRest("panel-grabber", M.sheetDragStart - DRAG_LAND_MS - WELCOME_CURSOR_MIN_REST_MS, cursorRise(MUSIC_TITLE_KEYBOARD)),
  {
    target: "panel-grabber",
    depart: M.sheetDragStart,
    arrive: M.sheetDragStart,
    follow: true,
    press: { start: M.sheetDragStart - DRAG_LAND_MS, end: M.sheetDragEnd },
  },
  cursorClick("panel-music", M.musicTap, { anchor: [0.25, 0.5], after: M.sheetDragEnd }),
  ...pickerStops(M),
];
