/**
 * Timing for the welcome scene on Notes. On the Novel project's Characters page, a click on the empty line below its
 * first blocks puts the caret there, and the Markdown shortcut for a level 3 heading turns the line into one as its
 * space is typed. The heading is typed, Enter starts a paragraph, and Enter after it starts a new line, where a slash
 * and a short query narrow the slash menu to Callout, which Enter accepts, and the callout is filled in. The page then
 * scrolls to its Cast database, where a row is added to the table, named, and given a role from its cell, and the
 * database switches to its Board view, with a column for each role, which scrolls sideways to the new row's column.
 * The page then scrolls back up to the plain line at its top, whose text context menu opens, with a right click on
 * desktop or a long press that selects one of its words on a phone, and Quote under Paragraph turns it into a quote.
 * Last, on desktop the page's place in the header opens the note navigator, where the Worldbuilding folder shows what it
 * holds in a panel beside it, and the rail then opens the explorer, where the same folder unfolds. On a phone a swipe
 * uncovers the sidebar, where a tap unfolds the folder, and a swipe back covers it again.
 */

import type { NotesBlockType, NotesColor } from "$lib/notes/types";
import { SUBMENU_OPEN_DELAY_MS } from "$lib/utils/menu-aim";
import {
  WELCOME_EXPLORER_EXPAND_TARGET,
  WELCOME_EXPLORER_FOLD_MS,
  WELCOME_PHONE_AREA_TARGET,
  WELCOME_PHONE_PAGE_TARGET,
  WELCOME_SWIPE_LEFT_ANCHOR,
  WELCOME_SWIPE_RIGHT_ANCHOR,
  welcomeDrawerSwipe,
  welcomeDrawerSwiped,
  welcomeExplorerMoved,
} from "./welcome-sidebar";
import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipes,
  WELCOME_CURSOR_REST_MS,
  WELCOME_CURSOR_SCROLL_OVERLAP_MS,
  welcomeSwipeDrags,
  welcomeWheelSpan,
  type WelcomeCursorScript,
  type WelcomeCursorSpan,
  type WelcomeSwipeDrag,
} from "./welcome-cursor";
import { easeInOutCubic, FILM_TAP_MS, filmCaretOn, filmPress, filmSpan, filmTap, filmTyped } from "./welcome-film";
import { PROJECTS_CURSOR_REST_ANCHOR, PROJECTS_HOVER_LEAD_MS } from "./welcome-projects-scene";
import {
  welcomeTimeline,
  welcomeTimelineBase,
  welcomeTimelineSwiped,
  type WelcomeScrollPlay,
  type WelcomeTimeline,
  type WelcomeTimelineScroll,
} from "./welcome-timeline";

/** The roles of the Cast database's Role property, in the order its options list them. */
export type NotesSceneRole = "lead" | "villain" | "ally";
export const NOTES_ROLE_ORDER: readonly NotesSceneRole[] = ["lead", "villain", "ally"];

/** Each role option's color, as a select option keeps one. */
export const NOTES_ROLE_COLORS: Readonly<Record<NotesSceneRole, NotesColor>> = { lead: "blue", villain: "red", ally: "green" };

/** The characters of the Cast database, by the keys of their names. */
export type NotesSceneCharacter = "unnde" | "hiro" | "adrahma" | "anne" | "moore" | "llain";

/** A row of the Cast database: a character and its role, or null while its Role is empty. */
export interface NotesSceneRow {
  key: NotesSceneCharacter;
  role: NotesSceneRole | null;
}

/** The rows the database starts with, several to a role so the board's columns hold more than one card. */
export const NOTES_CAST: readonly NotesSceneRow[] = [
  { key: "unnde", role: "lead" },
  { key: "hiro", role: "lead" },
  { key: "adrahma", role: "villain" },
  { key: "anne", role: "villain" },
  { key: "moore", role: "villain" },
];

/** The character the scene adds and the role its cell is given. */
export const NOTES_NEW_CHARACTER: NotesSceneCharacter = "llain";
export const NOTES_NEW_ROLE: NotesSceneRole = "ally";

/** The Markdown shortcut typed into the empty line, and the heading it turns the line into once its space is typed. */
export const NOTES_HEADING_SHORTCUT = "###";
export const NOTES_HEADING_TYPE: NotesBlockType = "heading_3";

/** Moments of the scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const NOTES_BEATS = {
  /** A click on the empty line puts the caret there, and the heading shortcut is typed. */
  lineTap: 900,
  shortcutTypeStart: 1640,
  shortcutTypeEnd: 2240,
  /** The space after the shortcut turns the line into a heading, whose text is typed, and Enter starts a paragraph. */
  shortcutSpace: 2490,
  headingTypeStart: 2690,
  headingTypeEnd: 3340,
  headingSubmit: 3640,
  /** The paragraph is typed, and Enter starts a new line. */
  paragraphTypeStart: 3940,
  paragraphTypeEnd: 6140,
  paragraphSubmit: 6440,
  /** A slash opens the slash menu on the new line, and a query narrows it to Callout. */
  slashTyped: 6840,
  queryTypeStart: 7240,
  queryTypeEnd: 7840,
  /**
   * Callout is accepted, which turns the line into a callout: with Enter, as the menu completes its highlighted item from
   * the keyboard, or with a tap on a phone. The callout's text is then typed.
   */
  pick: 8790,
  calloutTypeStart: 9530,
  calloutTypeEnd: 10630,
  /**
   * The page scrolls down to the database, keeping room below its table for the row the scene adds. Each scroll starts as
   * a phone's finger presses to swipe it and has settled on both platforms by its end.
   */
  scrollStart: 11430,
  scrollEnd: 12700,
  /** A tap on the table's New page row adds an empty row with its title focused, a name is typed, and Enter keeps it. */
  newRowTap: 13400,
  nameTypeStart: 14140,
  nameTypeEnd: 14740,
  nameSubmit: 14990,
  /** A tap on the new row's Role cell opens its options, and Ally is picked. */
  roleTap: 15940,
  rolePick: 16840,
  /**
   * A tap on the Board tab shows the database as a board with a column for each role, which scrolls sideways to the
   * column of the new row's role, as the board's columns keep their width rather than shrinking to fit.
   */
  boardTap: 17540,
  boardScrollStart: 18540,
  boardScrollEnd: 19810,
  /** The page scrolls back up to the plain line at its top. */
  scrollBackStart: 20310,
  scrollBackEnd: 21580,
  /**
   * The line's text context menu opens: from a right click on desktop, or on a phone from a long press held from
   * `quotePress`, which selects the word under it at `quoteSelect`, and opens the menu once it lifts at `quoteLift`,
   * so the selection shows before the menu offers what applies to it.
   */
  quotePress: 22080,
  quoteSelect: 22580,
  quoteLift: 22780,
  quoteMenuOpen: 23180,
  /**
   * Paragraph opens its submenu, once the pointer has rested on it on desktop or as a tap lands on it on a phone, and
   * Quote is picked from it, which turns the line into a quote and closes the menu.
   */
  submenuOpen: 23980,
  /** The submenu scrolls Quote into view where its list is taller than the room, as a phone's taller rows make it. */
  quoteScrollStart: 24380,
  quoteScrollEnd: 25650,
  quotePick: 26350,
  /** The quote has settled, and the desktop pointer leaves for the page's place in the header. */
  navStart: 26650,
  /**
   * The project's notes and folders show: in the note navigator once the pointer has rested on the page's place in the
   * header on desktop, as the header waits to, or in the sidebar as a swipe starts to uncover it on a phone.
   */
  navOpen: 27350,
  /**
   * The Worldbuilding folder shows what it holds: in a panel beside it as soon as the pointer reaches its row on
   * desktop, or unfolded under it as a tap on its row lands on a phone.
   */
  folderOpen: 29000,
  /** The desktop explorer opens from its rail as a click lands, and the phone's sidebar starts back under the page. */
  explorerOpen: 31000,
  /** The Worldbuilding folder unfolds in the desktop explorer as a click lands on it. */
  explorerFolder: 32100,
  end: 33400,
} as const;

const B = NOTES_BEATS;

/** How long the last frame rests before the scene starts over. */
export const NOTES_END_HOLD_MS = 900;

/** How long the board takes to fade in over the table once its tab is tapped. */
export const NOTES_VIEW_FADE_MS = 220;

/** The frame shown as a still with reduced motion: the top of the page, with its first line turned into a quote and every block written. */
export const NOTES_STILL = B.navStart;

/** A scroll a person makes: the drags a phone's finger makes, and the desktop wheel's span. */
export interface NotesScroll {
  key: NotesScrollKey;
  drags: readonly WelcomeSwipeDrag[];
  wheel: WelcomeCursorSpan;
}

/** The scrolls a person makes: the page down to the database, the board sideways, the page back up, and the submenu. */
export type NotesScrollKey = "pageDown" | "board" | "pageBack" | "submenu";

/** One scroll, which a phone's finger drags once from `start` in the beats and the desktop wheel scrolls over `wheelMs`. */
function notesScrollAt(key: NotesScrollKey, start: number, wheelMs: number): NotesScroll {
  const drags = welcomeSwipeDrags(start, 1);
  return { key, drags, wheel: welcomeWheelSpan(drags, wheelMs) };
}

/** How long the desktop wheel takes to scroll the page and the board, and the short Paragraph submenu. */
const PAGE_WHEEL_MS = 700;
const SUBMENU_WHEEL_MS = 400;

export const NOTES_PAGE_DOWN_SCROLL: NotesScroll = notesScrollAt("pageDown", B.scrollStart, PAGE_WHEEL_MS);
export const NOTES_BOARD_SCROLL: NotesScroll = notesScrollAt("board", B.boardScrollStart, PAGE_WHEEL_MS);
export const NOTES_PAGE_BACK_SCROLL: NotesScroll = notesScrollAt("pageBack", B.scrollBackStart, PAGE_WHEEL_MS);
export const NOTES_SUBMENU_SCROLL: NotesScroll = notesScrollAt("submenu", B.quoteScrollStart, SUBMENU_WHEEL_MS);

/** The scene's scrolls in order, each spanning its one drag in the beats, which a layout plays as it needs. */
export const NOTES_SCROLLS: readonly WelcomeTimelineScroll<NotesScrollKey>[] = [
  NOTES_PAGE_DOWN_SCROLL,
  NOTES_BOARD_SCROLL,
  NOTES_PAGE_BACK_SCROLL,
  NOTES_SUBMENU_SCROLL,
].map(({ key, drags }) => ({ key, span: { start: drags[0].press.start, end: drags[0].press.end } }));

/** The scene's timeline as its beats lay it out; see {@link notesTimeline}. */
export const NOTES_TIMELINE: WelcomeTimeline<NotesScrollKey> = welcomeTimeline(B.end, NOTES_SCROLLS);

/** The scene's timeline with each scroll played as `plays` says, as the scene's measured layout needs. */
export function notesTimeline(plays: Partial<Record<NotesScrollKey, WelcomeScrollPlay>>): WelcomeTimeline<NotesScrollKey> {
  return welcomeTimeline(B.end, NOTES_SCROLLS, plays);
}

/**
 * How far `scroll` has gone at `elapsed` of the scene as `timeline` plays it, from 0 to 1: as a phone's finger drags it
 * with `touch`, or as the desktop wheel scrolls it.
 */
function notesScrolled(elapsed: number, scroll: NotesScroll, touch: boolean, timeline: WelcomeTimeline<NotesScrollKey>): number {
  if (touch) return welcomeTimelineSwiped(timeline, scroll.key, elapsed);
  return easeInOutCubic(filmSpan(welcomeTimelineBase(timeline, elapsed), scroll.wheel.start, scroll.wheel.end));
}

/** A name the note navigator lists, by the key of its text. */
export type NotesSceneNavigatorName =
  | "chapters"
  | "research"
  | "worldbuilding"
  | "plot"
  | "style"
  | "timeline"
  | "maps"
  | "glossary"
  | "oldTown"
  | "station";

/** A row of the note navigator: a folder or a note, with whether it holds anything, by the key of its name. */
export interface NotesSceneNavigatorItem {
  /** The key of its name, or `page` for the Characters page the scene is on. */
  key: NotesSceneNavigatorName | "page";
  kind: "folder" | "page";
  hasChildren: boolean;
}

/** The project's notes and folders, which the navigator lists in the sidebar's order. */
export const NOTES_NAVIGATOR_ROOT: readonly NotesSceneNavigatorItem[] = [
  { key: "chapters", kind: "folder", hasChildren: true },
  { key: "research", kind: "folder", hasChildren: true },
  { key: "worldbuilding", kind: "folder", hasChildren: true },
  { key: "page", kind: "page", hasChildren: true },
  { key: "plot", kind: "page", hasChildren: false },
  { key: "style", kind: "page", hasChildren: false },
  { key: "timeline", kind: "page", hasChildren: false },
];

/** The folder the scene opens, and what it holds. */
export const NOTES_NAVIGATOR_FOLDER: NotesSceneNavigatorName = "worldbuilding";
export const NOTES_NAVIGATOR_FOLDER_ITEMS: readonly NotesSceneNavigatorItem[] = [
  { key: "maps", kind: "folder", hasChildren: true },
  { key: "glossary", kind: "page", hasChildren: false },
  { key: "oldTown", kind: "page", hasChildren: false },
  { key: "station", kind: "page", hasChildren: false },
];

/** The plain line at the page's top, split around the word a long press selects on a phone. */
export interface NotesQuoteParts {
  before: string;
  word: string;
  after: string;
}

/** `line` split around the first `word` in it, or the whole line as the word when it does not hold `word`. */
export function notesQuoteParts(line: string, word: string): NotesQuoteParts {
  const index = word ? line.indexOf(word) : -1;
  if (index < 0) return { before: "", word: line, after: "" };
  return { before: line.slice(0, index), word, after: line.slice(index + word.length) };
}

/** Whether the clicked line holds the caret: from the click on it until Enter starts the paragraph below it. */
export function notesHeadingFocused(elapsed: number): boolean {
  return elapsed >= B.lineTap && elapsed < B.headingSubmit;
}

/** Whether the clicked line has turned into a heading: from the space typed after the shortcut. */
export function notesHeadingAdded(elapsed: number): boolean {
  return elapsed >= B.shortcutSpace;
}

/** The clicked line's text: the shortcut as it is typed, then, once the line is a heading, as much of `heading` as it holds. */
export function notesHeadingText(elapsed: number, heading: string): string {
  if (notesHeadingAdded(elapsed)) return filmTyped(elapsed, heading, B.headingTypeStart, B.headingTypeEnd);
  return filmTyped(elapsed, NOTES_HEADING_SHORTCUT, B.shortcutTypeStart, B.shortcutTypeEnd);
}

/** Whether the clicked line's caret shows: steady while something is typed into it, and blinking in between. */
export function notesHeadingCaretOn(elapsed: number): boolean {
  if (!notesHeadingFocused(elapsed)) return false;
  if (elapsed >= B.headingTypeStart) return filmCaretOn(elapsed, B.headingTypeEnd);
  return filmCaretOn(elapsed, elapsed >= B.shortcutTypeStart ? B.shortcutSpace : B.lineTap);
}

/** Whether the paragraph below the heading exists: from the Enter that starts it. */
export function notesParagraphShown(elapsed: number): boolean {
  return elapsed >= B.headingSubmit;
}

/** Whether the paragraph holds the caret: from the Enter that starts it until Enter moves the caret to a new line. */
export function notesParagraphFocused(elapsed: number): boolean {
  return elapsed >= B.headingSubmit && elapsed < B.paragraphSubmit;
}

/** As much of `paragraph` as the paragraph holds, typed a character at a time. */
export function notesParagraphText(elapsed: number, paragraph: string): string {
  return filmTyped(elapsed, paragraph, B.paragraphTypeStart, B.paragraphTypeEnd);
}

/** Whether the paragraph's caret shows: blinking once it starts, steady while typing, then blinking until Enter. */
export function notesParagraphCaretOn(elapsed: number): boolean {
  if (!notesParagraphFocused(elapsed)) return false;
  return filmCaretOn(elapsed, elapsed >= B.paragraphTypeStart ? B.paragraphTypeEnd : B.headingSubmit);
}

/** Whether the new line below the paragraph exists: from the Enter that starts it. */
export function notesSlashLineShown(elapsed: number): boolean {
  return elapsed >= B.paragraphSubmit;
}

/** Whether the slash line holds the caret: from the Enter that starts it until the page scrolls away to the database. */
export function notesLineFocused(elapsed: number): boolean {
  return elapsed >= B.paragraphSubmit && elapsed < B.scrollStart;
}

/** Whether the slash menu is open: from the typed slash until a block is accepted. */
export function notesSlashMenuOpen(elapsed: number): boolean {
  return elapsed >= B.slashTyped && elapsed < B.pick;
}

/** As much of `query` as follows the slash, typed a character at a time. */
export function notesSlashQuery(elapsed: number, query: string): string {
  return filmTyped(elapsed, query, B.queryTypeStart, B.queryTypeEnd);
}

/** Whether the slash line has turned into a callout. */
export function notesCalloutAdded(elapsed: number): boolean {
  return elapsed >= B.pick;
}

/**
 * The slash line's text: empty until the slash, then the slash and its query until a block is accepted, then as much
 * of `callout` as the new callout holds.
 */
export function notesLineText(elapsed: number, query: string, callout: string): string {
  if (notesCalloutAdded(elapsed)) return filmTyped(elapsed, callout, B.calloutTypeStart, B.calloutTypeEnd);
  return elapsed >= B.slashTyped ? `/${notesSlashQuery(elapsed, query)}` : "";
}

/** Whether the slash line's caret shows: steady while something is typed into it, and blinking in between. */
export function notesLineCaretOn(elapsed: number): boolean {
  if (!notesLineFocused(elapsed)) return false;
  if (elapsed >= B.pick) return filmCaretOn(elapsed, B.calloutTypeEnd);
  if (elapsed >= B.queryTypeStart) return filmCaretOn(elapsed, B.queryTypeEnd);
  return filmCaretOn(elapsed, elapsed >= B.slashTyped ? B.slashTyped : B.paragraphSubmit);
}

/**
 * How far the page has scrolled down to the database, from 0 to 1, until it scrolls back up to its top. With `touch`, a
 * phone's finger drags it, so it moves only while the finger does; otherwise the desktop wheel scrolls it. `elapsed` is
 * the time `timeline` plays the scene at.
 */
export function notesPageScroll(elapsed: number, touch = false, timeline: WelcomeTimeline<NotesScrollKey> = NOTES_TIMELINE): number {
  if (welcomeTimelineBase(timeline, elapsed) >= B.scrollBackStart) return 1 - notesScrolled(elapsed, NOTES_PAGE_BACK_SCROLL, touch, timeline);
  return notesScrolled(elapsed, NOTES_PAGE_DOWN_SCROLL, touch, timeline);
}

/** Whether the new row has been added to the table. */
export function notesRowAdded(elapsed: number): boolean {
  return elapsed >= B.newRowTap;
}

/** Whether the new row's title is focused: from the tap that adds the row until Enter keeps its name. */
export function notesNameFocused(elapsed: number): boolean {
  return elapsed >= B.newRowTap && elapsed < B.nameSubmit;
}

/** As much of `name` as the new row's title holds, typed a character at a time. */
export function notesNameDraft(elapsed: number, name: string): string {
  return filmTyped(elapsed, name, B.nameTypeStart, B.nameTypeEnd);
}

/** Whether the new row's caret shows: steady while typing, then blinking until Enter. */
export function notesNameCaretOn(elapsed: number): boolean {
  return notesNameFocused(elapsed) && filmCaretOn(elapsed, B.nameTypeEnd);
}

/** Whether the new row's Role menu is open. */
export function notesRoleMenuOpen(elapsed: number): boolean {
  return elapsed >= B.roleTap && elapsed < B.rolePick;
}

/** Whether the new row's Role cell is highlighted on a phone: from just before its tap and while its menu is open. */
export function notesRoleHighlighted(elapsed: number): boolean {
  return elapsed >= B.roleTap - PROJECTS_HOVER_LEAD_MS && elapsed < B.rolePick;
}

/** Whether the option about to be picked shows as hovered on a phone, just before its tap lands. */
export function notesOptionHovered(elapsed: number): boolean {
  return elapsed >= B.rolePick - PROJECTS_HOVER_LEAD_MS && elapsed < B.rolePick;
}

/** The new row's role: empty as the row is added, then the picked role. */
export function notesNewRole(elapsed: number): NotesSceneRole | null {
  return elapsed >= B.rolePick ? NOTES_NEW_ROLE : null;
}

/** Whether the database shows its Board view rather than its Table view. */
export function notesBoardActive(elapsed: number): boolean {
  return elapsed >= B.boardTap;
}

/** How far the board has faded in over the table, from 0 to 1. */
export function notesBoardShown(elapsed: number): number {
  return filmSpan(elapsed, B.boardTap, B.boardTap + NOTES_VIEW_FADE_MS);
}

/** How far the board has scrolled sideways to the new row's column, from 0 to 1, by a phone's finger with `touch` or by the desktop wheel. */
export function notesBoardScroll(elapsed: number, touch = false, timeline: WelcomeTimeline<NotesScrollKey> = NOTES_TIMELINE): number {
  return notesScrolled(elapsed, NOTES_BOARD_SCROLL, touch, timeline);
}

/** Whether the text context menu is open on the line at the page's top: from the click or press that opens it until Quote is picked. */
export function notesContextMenuOpen(elapsed: number): boolean {
  return elapsed >= B.quoteMenuOpen && elapsed < B.quotePick;
}

/** Whether the context menu's Paragraph submenu is open: from the moment it opens until Quote is picked. */
export function notesContextSubmenuOpen(elapsed: number): boolean {
  return elapsed >= B.submenuOpen && elapsed < B.quotePick;
}

/** When the desktop pointer reaches Paragraph, so the submenu opens after it has rested there as the menu waits to. */
export const NOTES_PARAGRAPH_HOVER = B.submenuOpen - SUBMENU_OPEN_DELAY_MS;

/**
 * Whether the word the long press selects shows as selected on a phone: from the moment the held press selects it,
 * through the menu it opens, until Quote is picked.
 */
export function notesQuoteWordSelected(elapsed: number): boolean {
  return elapsed >= B.quoteSelect && elapsed < B.quotePick;
}

/** Whether the menu's Paragraph row shows as highlighted on a phone: just before its tap lands and while its submenu is open. */
export function notesContextParagraphHighlighted(elapsed: number): boolean {
  return elapsed >= B.submenuOpen - PROJECTS_HOVER_LEAD_MS && elapsed < B.quotePick;
}

/** Whether the submenu's Quote row shows as highlighted on a phone, just before its tap lands. */
export function notesContextQuoteHighlighted(elapsed: number): boolean {
  return elapsed >= B.quotePick - PROJECTS_HOVER_LEAD_MS && elapsed < B.quotePick;
}

/** How far the Paragraph submenu has scrolled down to Quote, from 0 to 1, by a phone's finger with `touch` or by the desktop wheel. */
export function notesSubmenuScroll(elapsed: number, touch = false, timeline: WelcomeTimeline<NotesScrollKey> = NOTES_TIMELINE): number {
  return notesScrolled(elapsed, NOTES_SUBMENU_SCROLL, touch, timeline);
}

/** Whether the line at the page's top has turned into a quote: from the moment Quote is picked. */
export function notesQuoteAdded(elapsed: number): boolean {
  return elapsed >= B.quotePick;
}

/** The type of the line at the page's top: a paragraph until Quote turns it into a quote. */
export function notesQuoteLineType(elapsed: number): NotesBlockType {
  return notesQuoteAdded(elapsed) ? "quote" : "paragraph";
}

/** Whether the desktop note navigator is open: until the pointer presses the rail. */
export function notesNavigatorOpen(elapsed: number): boolean {
  return elapsed >= B.navOpen && elapsed < B.explorerOpen - FILM_TAP_MS;
}

/** Whether the desktop navigator shows what the Worldbuilding folder holds. */
export function notesNavigatorFolderOpen(elapsed: number): boolean {
  return elapsed >= B.folderOpen && notesNavigatorOpen(elapsed);
}

/** When the desktop pointer reaches the page's place in the header, so the navigator opens after it has rested there as the header waits to. */
export const NOTES_BREADCRUMB_HOVER = B.navOpen - SUBMENU_OPEN_DELAY_MS;

/** The Worldbuilding folder's row in the sidebar. */
export const NOTES_EXPLORER_FOLDER_TARGET = "notes-explorer-folder";

/** The phone swipes that uncover the sidebar and cover it again. */
export const NOTES_SIDEBAR_OPEN_SWIPE = welcomeDrawerSwipe(B.navOpen);
export const NOTES_SIDEBAR_CLOSE_SWIPE = welcomeDrawerSwipe(B.explorerOpen);

/** How far the phone's sidebar is uncovered, from 0 to 1. */
export function notesSidebarShown(elapsed: number): number {
  return welcomeDrawerSwiped(elapsed, NOTES_SIDEBAR_OPEN_SWIPE) - welcomeDrawerSwiped(elapsed, NOTES_SIDEBAR_CLOSE_SWIPE);
}

/** How far the desktop explorer has opened from its rail, from 0 to 1. */
export function notesExplorerExpanded(elapsed: number): number {
  return welcomeExplorerMoved(elapsed, B.explorerOpen);
}

/** Whether the Worldbuilding folder is unfolded in the sidebar, on a phone or in the desktop explorer. */
export function notesSidebarFolderOpen(elapsed: number, touch: boolean): boolean {
  return elapsed >= (touch ? B.folderOpen : B.explorerFolder);
}

/** A phone scene's taps, each from 0 to 1 as it presses. */
export interface NotesSceneTouches {
  line: number;
  pick: number;
  newRow: number;
  role: number;
  roleOption: number;
  board: number;
  quoteWord: number;
  paragraph: number;
  quote: number;
  folder: number;
}

/** A phone scene's taps at `elapsed`. */
export function notesTouches(elapsed: number): NotesSceneTouches {
  return {
    line: filmTap(elapsed, B.lineTap),
    pick: filmTap(elapsed, B.pick),
    newRow: filmTap(elapsed, B.newRowTap),
    role: filmTap(elapsed, B.roleTap),
    roleOption: filmTap(elapsed, B.rolePick),
    board: filmTap(elapsed, B.boardTap),
    quoteWord: filmPress(elapsed, B.quotePress, B.quoteLift),
    paragraph: filmTap(elapsed, B.submenuOpen),
    quote: filmTap(elapsed, B.quotePick),
    folder: filmTap(elapsed, B.folderOpen),
  };
}

/** Where on the board the pointer rests while the board scrolls sideways under it: across its middle, among the cards. */
export const NOTES_BOARD_CURSOR_ANCHOR = [0.5, 0.4] as const;

/**
 * Where a click or touch lands on a menu row or a table cell: near its start, on the icon and label, which stays in view
 * when a narrow page clips the cell's end.
 */
const ROW_ANCHOR = [0.2, 0.5] as const;

/**
 * The desktop pointer's path through the scene: it clicks the empty line and hides there while the heading and the
 * paragraph are typed, the slash menu narrows and Enter accepts Callout, and the callout is typed, showing again in
 * place as the page scrolls. It clicks New page once the table is in view, opens the new row's Role and picks Ally, switches the
 * database to its board, then moves onto the board, which scrolls sideways under it as a mouse wheel scrolls it. Once
 * the page scrolls back up under it, it right clicks the line at the top, rests on Paragraph until its submenu opens,
 * and clicks Quote. Last, it rests on the page's place in the header until the navigator opens, and moves onto the
 * Worldbuilding folder, which opens beside it, then clicks the rail to open the explorer and unfolds the folder there.
 */
export const NOTES_CURSOR: WelcomeCursorScript = [
  cursorRest("notes-page", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  cursorClick("notes-line", B.lineTap, { glyph: "text", after: 0, busy: [NOTES_PAGE_DOWN_SCROLL.wheel], stays: true }),
  cursorClick("notes-new-row", B.newRowTap, { after: NOTES_PAGE_DOWN_SCROLL.wheel.end - WELCOME_CURSOR_SCROLL_OVERLAP_MS, stays: true }),
  cursorClick("notes-role", B.roleTap, { glyph: "pointer", after: B.nameSubmit, anchor: ROW_ANCHOR }),
  cursorClick("notes-role-option", B.rolePick, { after: B.roleTap }),
  cursorClick("notes-board-tab", B.boardTap, { after: B.rolePick }),
  cursorRest("notes-board", NOTES_BOARD_SCROLL.wheel.start - WELCOME_CURSOR_REST_MS, {
    anchor: NOTES_BOARD_CURSOR_ANCHOR,
    busy: [NOTES_BOARD_SCROLL.wheel, NOTES_PAGE_BACK_SCROLL.wheel],
  }),
  cursorClick("notes-quote-word", B.quoteMenuOpen, { glyph: "text", after: NOTES_PAGE_BACK_SCROLL.wheel.end - WELCOME_CURSOR_SCROLL_OVERLAP_MS }),
  cursorRest("notes-context-paragraph", NOTES_PARAGRAPH_HOVER),
  cursorClick("notes-context-quote", B.quotePick, { after: B.submenuOpen }),
  cursorRest("notes-breadcrumb", NOTES_BREADCRUMB_HOVER),
  cursorRest("notes-nav-folder", B.folderOpen),
  cursorClick(WELCOME_EXPLORER_EXPAND_TARGET, B.explorerOpen, { after: B.folderOpen }),
  cursorClick(NOTES_EXPLORER_FOLDER_TARGET, B.explorerFolder, { after: B.explorerOpen + WELCOME_EXPLORER_FOLD_MS, anchor: ROW_ANCHOR }),
];

/** The phone touch's target on the slash menu's Callout. */
export const NOTES_SLASH_CALLOUT_TARGET = "notes-slash-callout";

/**
 * What a phone's finger holds as it scrolls: the page's content in its viewport, the board's columns, and the Paragraph
 * submenu's list in its body, which it names as the place it swipes on.
 */
export const NOTES_PAGE_CONTENT_TARGET = "notes-page-content";
export const NOTES_BOARD_TRACK_TARGET = "notes-board-track";
export const NOTES_SUBMENU_TARGET = "notes-context-submenu";
export const NOTES_SUBMENU_LIST_TARGET = "notes-context-submenu-list";

/**
 * Where the finger presses to swipe, near the edge it drags away from so a long drag stays in view: low on the page to
 * drag it down, high on it to drag it back up, right on the board to drag it left, and low on the submenu to drag its
 * list up.
 */
export const NOTES_SWIPE_ANCHORS = {
  pageDown: [0.5, 0.92],
  board: [0.85, 0.4],
  pageBack: [0.5, 0.08],
  submenu: [0.5, 0.85],
} as const satisfies Record<NotesScrollKey, readonly [number, number]>;
const PAGE_DOWN_SWIPE_ANCHOR = NOTES_SWIPE_ANCHORS.pageDown;
const PAGE_UP_SWIPE_ANCHOR = NOTES_SWIPE_ANCHORS.pageBack;
const BOARD_SWIPE_ANCHOR = NOTES_SWIPE_ANCHORS.board;
const SUBMENU_SWIPE_ANCHOR = NOTES_SWIPE_ANCHORS.submenu;

/**
 * The phone finger's ways down to the keyboard: once it taps the empty line, while the heading, the paragraph, the
 * slash, and the query are typed; once it picks Callout, while the callout is typed; and once New page adds the row,
 * while its name is typed and kept with Enter.
 */
const NOTES_TEXT_KEYBOARD = cursorKeyboard(B.lineTap, B.queryTypeEnd);
const NOTES_CALLOUT_KEYBOARD = cursorKeyboard(B.pick, B.calloutTypeEnd);
const NOTES_NAME_KEYBOARD = cursorKeyboard(B.newRowTap, B.nameSubmit);

/** The finger's drags: the page down and back up, the board sideways, and the submenu list up. */
const NOTES_PAGE_SWIPE = cursorSwipes("notes-page", NOTES_PAGE_CONTENT_TARGET, NOTES_PAGE_DOWN_SCROLL.drags, {
  ...cursorRise(NOTES_CALLOUT_KEYBOARD),
  anchor: PAGE_DOWN_SWIPE_ANCHOR,
});
const NOTES_BOARD_SWIPE = cursorSwipes("notes-board", NOTES_BOARD_TRACK_TARGET, NOTES_BOARD_SCROLL.drags, { after: B.boardTap, anchor: BOARD_SWIPE_ANCHOR });
const NOTES_PAGE_BACK_SWIPE = cursorSwipes("notes-page", NOTES_PAGE_CONTENT_TARGET, NOTES_PAGE_BACK_SCROLL.drags, {
  after: NOTES_BOARD_SWIPE.at(-1)?.press.end,
  anchor: PAGE_UP_SWIPE_ANCHOR,
});
const NOTES_SUBMENU_SWIPE = cursorSwipes(NOTES_SUBMENU_TARGET, NOTES_SUBMENU_LIST_TARGET, NOTES_SUBMENU_SCROLL.drags, { after: B.submenuOpen, anchor: SUBMENU_SWIPE_ANCHOR });

/** The finger's swipes that uncover the sidebar and cover it again. */
const NOTES_SIDEBAR_OPEN_STOPS = cursorSwipes(WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET, NOTES_SIDEBAR_OPEN_SWIPE, {
  after: B.navStart,
  anchor: WELCOME_SWIPE_RIGHT_ANCHOR,
});
const NOTES_SIDEBAR_CLOSE_STOPS = cursorSwipes(WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET, NOTES_SIDEBAR_CLOSE_SWIPE, {
  after: B.folderOpen,
  anchor: WELCOME_SWIPE_LEFT_ANCHOR,
});

/**
 * The phone's touch through the scene, on the desktop pointer's path at the phone's taps. It taps the empty line and
 * drops out of view to the keyboard while the heading, the paragraph, the slash, and the query are typed, comes back up
 * once the query has narrowed the slash menu, and taps Callout, where a desktop accepts it with Enter. It drops to the
 * keyboard again while the callout is typed, comes back up to drag the page down to the database and tap New page,
 * drops again while the new row's name is typed, then taps the new row's Role and Ally, and the Board tab, drags the
 * board sideways, and drags the page back up. It long presses the line's word until the selection shows, taps
 * Paragraph, drags the submenu up until Quote shows, and taps it, and last swipes the page aside, taps the Worldbuilding
 * folder in the sidebar, and swipes the page back.
 */
export const NOTES_TOUCH: WelcomeCursorScript = [
  cursorRest("notes-page", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  cursorClick("notes-line", B.lineTap, { after: 0 }),
  NOTES_TEXT_KEYBOARD,
  cursorClick(NOTES_SLASH_CALLOUT_TARGET, B.pick, { ...cursorRise(NOTES_TEXT_KEYBOARD), anchor: ROW_ANCHOR }),
  NOTES_CALLOUT_KEYBOARD,
  ...NOTES_PAGE_SWIPE,
  cursorClick("notes-new-row", B.newRowTap, { after: NOTES_PAGE_SWIPE.at(-1)?.press.end }),
  NOTES_NAME_KEYBOARD,
  cursorClick("notes-role", B.roleTap, { ...cursorRise(NOTES_NAME_KEYBOARD), anchor: ROW_ANCHOR }),
  cursorClick("notes-role-option", B.rolePick, { after: B.roleTap, anchor: ROW_ANCHOR }),
  cursorClick("notes-board-tab", B.boardTap, { after: B.rolePick }),
  ...NOTES_BOARD_SWIPE,
  ...NOTES_PAGE_BACK_SWIPE,
  // The long press is placed as a tap landing a tap's length after it goes down, then held until it lifts.
  {
    ...cursorClick("notes-quote-word", B.quotePress + FILM_TAP_MS, { after: NOTES_PAGE_BACK_SWIPE.at(-1)?.press.end }),
    press: { start: B.quotePress, end: B.quoteLift },
  },
  cursorClick("notes-context-paragraph", B.submenuOpen, { after: B.quoteMenuOpen, anchor: ROW_ANCHOR }),
  ...NOTES_SUBMENU_SWIPE,
  cursorClick("notes-context-quote", B.quotePick, { after: NOTES_SUBMENU_SWIPE.at(-1)?.press.end, anchor: ROW_ANCHOR }),
  ...NOTES_SIDEBAR_OPEN_STOPS,
  cursorClick(NOTES_EXPLORER_FOLDER_TARGET, B.folderOpen, { after: NOTES_SIDEBAR_OPEN_STOPS.at(-1)?.press.end, anchor: ROW_ANCHOR }),
  ...NOTES_SIDEBAR_CLOSE_STOPS,
];
