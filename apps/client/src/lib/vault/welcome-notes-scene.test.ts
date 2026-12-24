import { describe, expect, it } from "vitest";
import { expectScrollFollowsDrags, expectSwipes, expectTouchLeavesForTyping, type WelcomeSwipeExpectation } from "./welcome-cursor.test-helpers";
import { notesSlashMenuCatalog, notesSlashMenuGroups } from "$lib/components/notes/blocks/slash-menu-presentation";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { blockTypeForTextShortcut } from "$lib/notes/blocks/shortcuts";
import { sectionNotesSlashCommandItems } from "$lib/notes/editor/slash-commands";
import { SUBMENU_OPEN_DELAY_MS } from "$lib/utils/menu-aim";
import {
  WELCOME_CURSOR_SCROLL_OVERLAP_MS,
  welcomeCursorFrame,
  welcomeCursorHovered,
  welcomeCursorScriptOrdered,
  welcomeSwipeLength,
  type WelcomeSwipeDrag,
} from "./welcome-cursor";
import { FILM_TAP_MS, filmPress } from "./welcome-film";
import { PROJECTS_HOVER_LEAD_MS } from "./welcome-projects-scene";
import { WELCOME_EXPLORER_EXPAND_TARGET, WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET } from "./welcome-sidebar";
import {
  NOTES_BEATS,
  NOTES_CAST,
  NOTES_CURSOR,
  NOTES_BOARD_TRACK_TARGET,
  NOTES_PAGE_CONTENT_TARGET,
  NOTES_EXPLORER_FOLDER_TARGET,
  NOTES_SIDEBAR_CLOSE_SWIPE,
  NOTES_SIDEBAR_OPEN_SWIPE,
  notesExplorerExpanded,
  notesSidebarFolderOpen,
  notesSidebarShown,
  NOTES_SLASH_CALLOUT_TARGET,
  NOTES_SUBMENU_LIST_TARGET,
  NOTES_SUBMENU_TARGET,
  NOTES_TOUCH,
  NOTES_HEADING_SHORTCUT,
  NOTES_HEADING_TYPE,
  NOTES_NEW_CHARACTER,
  NOTES_NEW_ROLE,
  NOTES_NAVIGATOR_FOLDER,
  NOTES_NAVIGATOR_FOLDER_ITEMS,
  NOTES_NAVIGATOR_ROOT,
  NOTES_PARAGRAPH_HOVER,
  NOTES_ROLE_COLORS,
  NOTES_ROLE_ORDER,
  NOTES_STILL,
  NOTES_VIEW_FADE_MS,
  notesBoardActive,
  notesBoardScroll,
  NOTES_BOARD_SCROLL,
  NOTES_PAGE_BACK_SCROLL,
  NOTES_PAGE_DOWN_SCROLL,
  NOTES_SUBMENU_SCROLL,
  notesBoardShown,
  notesHeadingAdded,
  notesHeadingCaretOn,
  notesHeadingFocused,
  notesHeadingText,
  notesLineCaretOn,
  notesLineFocused,
  notesLineText,
  notesNameCaretOn,
  notesNameDraft,
  notesNameFocused,
  notesNavigatorFolderOpen,
  notesNavigatorOpen,
  notesNewRole,
  notesOptionHovered,
  notesParagraphCaretOn,
  notesParagraphFocused,
  notesParagraphShown,
  notesParagraphText,
  notesPageScroll,
  notesRoleHighlighted,
  notesRoleMenuOpen,
  notesRowAdded,
  notesSlashMenuOpen,
  notesSlashLineShown,
  notesSlashQuery,
  notesCalloutAdded,
  notesContextMenuOpen,
  notesContextParagraphHighlighted,
  notesContextQuoteHighlighted,
  notesContextSubmenuOpen,
  notesQuoteAdded,
  notesQuoteLineType,
  notesQuoteParts,
  notesQuoteWordSelected,
  notesSubmenuScroll,
  notesTouches,
  NOTES_SWIPE_ANCHORS,
  notesTimeline,
  type NotesScrollKey,
} from "./welcome-notes-scene";
import { welcomeSwipePlay, welcomeTimelineBase, welcomeTimelineReal, welcomeTimelineScript, welcomeTimelineSlot } from "./welcome-timeline";

const B = NOTES_BEATS;
const NAME = "Finnar V. Llain";
const QUERY = "call";
const CALLOUT = "Decide what Llain saw at the station.";
const HEADING = "Llain's secret";
const PARAGRAPH = "Unnde and Dr. Moore grew up on the same street, and only Llain knows why they stopped talking.";

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

/** A translator over one language's catalog. */
function translatorFor(catalog: unknown): Translate {
  return ((key, ...args) => translateFromPartialCatalog(catalog, key, ...args)) as Translate;
}

describe("welcome notes scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const values = [
        notesPageScroll(elapsed),
        notesPageScroll(elapsed, true),
        notesBoardShown(elapsed),
        notesBoardScroll(elapsed),
        notesBoardScroll(elapsed, true),
        notesSubmenuScroll(elapsed, true),
        ...Object.values(notesTouches(elapsed))];
      for (const value of values) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("gives every role its own color and starts with rows in other roles than the new one", () => {
    for (const role of NOTES_ROLE_ORDER) expect(NOTES_ROLE_COLORS[role]).toBeTruthy();
    expect(new Set(NOTES_ROLE_ORDER.map((role) => NOTES_ROLE_COLORS[role])).size).toBe(NOTES_ROLE_ORDER.length);
    expect(NOTES_CAST.map((row) => row.role)).not.toContain(NOTES_NEW_ROLE);
    expect(NOTES_CAST.map((row) => row.key)).not.toContain(NOTES_NEW_CHARACTER);
  });

  it("types the editor's own Markdown shortcut for the heading it turns the line into", () => {
    expect(blockTypeForTextShortcut(NOTES_HEADING_SHORTCUT)).toBe(NOTES_HEADING_TYPE);
  });

  it("types the shortcut into the clicked line, turns it into a heading with the space, types the heading, and starts the paragraph with Enter", () => {
    expect(notesHeadingFocused(B.lineTap - 1)).toBe(false);
    expect(notesHeadingFocused(B.lineTap)).toBe(true);
    expect(notesHeadingCaretOn(B.lineTap)).toBe(true);
    expect(notesHeadingText(B.shortcutTypeStart, HEADING)).toBe("");
    expect(notesHeadingText(B.shortcutTypeEnd, HEADING)).toBe(NOTES_HEADING_SHORTCUT);
    expect(notesHeadingAdded(B.shortcutSpace - 1)).toBe(false);
    expect(notesHeadingText(B.shortcutSpace - 1, HEADING)).toBe(NOTES_HEADING_SHORTCUT);
    expect(notesHeadingAdded(B.shortcutSpace)).toBe(true);
    expect(notesHeadingText(B.shortcutSpace, HEADING)).toBe("");
    expect(notesHeadingText((B.headingTypeStart + B.headingTypeEnd) / 2, HEADING).length).toBeGreaterThan(0);
    expect(notesHeadingCaretOn((B.headingTypeStart + B.headingTypeEnd) / 2)).toBe(true);
    expect(notesHeadingText(B.headingTypeEnd, HEADING)).toBe(HEADING);
    expect(notesParagraphShown(B.headingSubmit - 1)).toBe(false);
    expect(notesParagraphFocused(B.headingSubmit - 1)).toBe(false);
    expect(notesHeadingFocused(B.headingSubmit)).toBe(false);
    expect(notesHeadingCaretOn(B.headingSubmit)).toBe(false);
    expect(notesParagraphShown(B.headingSubmit)).toBe(true);
    expect(notesParagraphFocused(B.headingSubmit)).toBe(true);
    expect(notesHeadingText(B.end, HEADING)).toBe(HEADING);
  });

  it("types the paragraph below the heading, then starts the slash line with Enter", () => {
    expect(notesParagraphText(B.paragraphTypeStart, PARAGRAPH)).toBe("");
    expect(notesParagraphText((B.paragraphTypeStart + B.paragraphTypeEnd) / 2, PARAGRAPH).length).toBeGreaterThan(0);
    expect(notesParagraphCaretOn((B.paragraphTypeStart + B.paragraphTypeEnd) / 2)).toBe(true);
    expect(notesParagraphText(B.paragraphTypeEnd, PARAGRAPH)).toBe(PARAGRAPH);
    expect(notesSlashLineShown(B.paragraphSubmit - 1)).toBe(false);
    expect(notesLineFocused(B.paragraphSubmit - 1)).toBe(false);
    expect(notesSlashLineShown(B.paragraphSubmit)).toBe(true);
    expect(notesParagraphFocused(B.paragraphSubmit)).toBe(false);
    expect(notesParagraphCaretOn(B.paragraphSubmit)).toBe(false);
    expect(notesLineFocused(B.paragraphSubmit)).toBe(true);
    expect(notesParagraphText(B.end, PARAGRAPH)).toBe(PARAGRAPH);
  });

  it("opens the slash menu with the slash, narrows it with the query typed straight after, and closes it as Enter accepts", () => {
    expect(notesLineText(B.slashTyped - 1, QUERY, CALLOUT)).toBe("");
    expect(notesSlashMenuOpen(B.slashTyped - 1)).toBe(false);
    expect(notesLineText(B.slashTyped, QUERY, CALLOUT)).toBe("/");
    expect(notesSlashMenuOpen(B.slashTyped)).toBe(true);
    expect(notesSlashQuery(B.queryTypeStart, QUERY)).toBe("");
    expect(notesLineText(B.queryTypeEnd, QUERY, CALLOUT)).toBe(`/${QUERY}`);
    expect(notesSlashMenuOpen(B.pick - 1)).toBe(true);
    expect(notesSlashMenuOpen(B.pick)).toBe(false);
  });

  it("turns the line into a callout as Enter accepts it, clears the slash, and types the callout", () => {
    expect(notesCalloutAdded(B.pick - 1)).toBe(false);
    expect(notesCalloutAdded(B.pick)).toBe(true);
    expect(notesLineText(B.pick, QUERY, CALLOUT)).toBe("");
    expect(notesLineText((B.calloutTypeStart + B.calloutTypeEnd) / 2, QUERY, CALLOUT).length).toBeGreaterThan(0);
    expect(notesLineText(B.calloutTypeEnd, QUERY, CALLOUT)).toBe(CALLOUT);
    expect(notesLineText(B.end, QUERY, CALLOUT)).toBe(CALLOUT);
    expect(notesLineCaretOn((B.calloutTypeStart + B.calloutTypeEnd) / 2)).toBe(true);
    expect(notesLineCaretOn(B.scrollStart)).toBe(false);
  });

  it("narrows the slash menu to Callout first with each language's query", () => {
    for (const catalog of [en, es]) {
      const t = translatorFor(catalog);
      const query = t("vaultSetup.notes.slashQuery");
      const sections = sectionNotesSlashCommandItems(notesSlashMenuCatalog(true, t), query, []);
      const first = notesSlashMenuGroups(sections, t).flatMap((group) => group.items)[0];
      expect(first?.command).toEqual({ kind: "block", blockType: "callout" });
    }
  });

  it("scrolls the page to the database before the new row is added, and back to its top after the board scrolls", () => {
    expect(notesPageScroll(B.scrollStart)).toBe(0);
    expect(notesPageScroll(B.scrollEnd)).toBe(1);
    expect(notesPageScroll(B.newRowTap)).toBe(1);
    expect(notesPageScroll(B.boardScrollEnd)).toBe(1);
    expect(B.scrollBackStart).toBeGreaterThanOrEqual(B.boardScrollEnd);
    expect(notesPageScroll(B.scrollBackStart)).toBe(1);
    expect(notesPageScroll((B.scrollBackStart + B.scrollBackEnd) / 2)).toBeGreaterThan(0);
    expect(notesPageScroll(B.scrollBackEnd)).toBe(0);
    expect(notesPageScroll(B.end)).toBe(0);
  });

  it("drags each scroll once on a phone, moving only while the finger does, while the desktop wheel scrolls as the drag starts", () => {
    const scrolls = [
      [NOTES_PAGE_DOWN_SCROLL, B.scrollStart, B.scrollEnd, (elapsed: number) => notesPageScroll(elapsed, true)],
      [NOTES_BOARD_SCROLL, B.boardScrollStart, B.boardScrollEnd, (elapsed: number) => notesBoardScroll(elapsed, true)],
      [NOTES_PAGE_BACK_SCROLL, B.scrollBackStart, B.scrollBackEnd, (elapsed: number) => 1 - notesPageScroll(Math.max(elapsed, B.scrollBackStart), true)],
      [NOTES_SUBMENU_SCROLL, B.quoteScrollStart, B.quoteScrollEnd, (elapsed: number) => notesSubmenuScroll(elapsed, true)],
    ] as const;
    for (const [scroll, start, end, scrolled] of scrolls) {
      expect(scroll.drags).toHaveLength(1);
      expect(scroll.drags[0]?.press).toEqual({ start, end });
      expect(end - start).toBe(welcomeSwipeLength(1));
      expect(scroll.wheel.start).toBe(scroll.drags[0]?.move.start);
      expect(scroll.wheel.end).toBeLessThanOrEqual(end);
      expect(scrolled(end)).toBe(1);
      expectScrollFollowsDrags(scroll.drags, scrolled);
    }
  });

  it("selects the pressed word before the first line's context menu opens once the page is back at its top, opens Paragraph, and turns the line into a quote with Quote", () => {
    expect(B.quotePress).toBeGreaterThanOrEqual(B.scrollBackEnd);
    expect(notesQuoteLineType(B.quotePick - 1)).toBe("paragraph");
    expect(notesContextMenuOpen(B.quoteMenuOpen - 1)).toBe(false);
    expect(notesContextMenuOpen(B.quoteMenuOpen)).toBe(true);
    expect(notesQuoteWordSelected(B.quoteMenuOpen)).toBe(true);
    expect(notesQuoteWordSelected(B.quoteSelect - 1)).toBe(false);
    expect(notesQuoteWordSelected(B.quoteSelect)).toBe(true);
    expect(B.quoteSelect).toBeGreaterThan(B.quotePress);
    expect(B.quoteMenuOpen).toBeGreaterThan(B.quoteLift);
    expect(notesContextMenuOpen(B.quoteLift)).toBe(false);
    expect(notesContextSubmenuOpen(B.submenuOpen - 1)).toBe(false);
    expect(notesContextParagraphHighlighted(B.submenuOpen - 1)).toBe(true);
    expect(notesContextSubmenuOpen(B.submenuOpen)).toBe(true);
    expect(notesContextQuoteHighlighted(B.submenuOpen)).toBe(false);
    expect(notesContextQuoteHighlighted(B.quotePick - 1)).toBe(true);
    expect(notesSubmenuScroll(B.submenuOpen)).toBe(0);
    expect(notesSubmenuScroll(B.quoteScrollEnd)).toBe(1);
    expect(B.quoteScrollEnd).toBeLessThanOrEqual(B.quotePick - PROJECTS_HOVER_LEAD_MS);
    expect(notesContextMenuOpen(B.quotePick)).toBe(false);
    expect(notesContextSubmenuOpen(B.quotePick)).toBe(false);
    expect(notesQuoteWordSelected(B.quotePick)).toBe(false);
    expect(notesQuoteAdded(B.quotePick)).toBe(true);
    expect(notesQuoteLineType(B.quotePick)).toBe("quote");
  });

  it("opens the submenu only inside the context menu, and never opens two menus or the navigator with a menu", () => {
    for (const elapsed of moments()) {
      if (notesContextSubmenuOpen(elapsed)) expect(notesContextMenuOpen(elapsed)).toBe(true);
      const open = [notesContextMenuOpen(elapsed), notesSlashMenuOpen(elapsed), notesRoleMenuOpen(elapsed), notesNavigatorOpen(elapsed)].filter(Boolean);
      expect(open.length).toBeLessThanOrEqual(1);
    }
  });

  it("finds each language's selected word in its first line", () => {
    for (const catalog of [en, es]) {
      const t = translatorFor(catalog);
      const line = t("vaultSetup.notes.quote");
      const word = t("vaultSetup.notes.quoteWord");
      const parts = notesQuoteParts(line, word);
      expect(parts.word).toBe(word);
      expect(parts.before + parts.word + parts.after).toBe(line);
    }
  });

  it("splits a line without the word into the whole line as its word", () => {
    expect(notesQuoteParts("A quiet line", "missing")).toEqual({ before: "", word: "A quiet line", after: "" });
    expect(notesQuoteParts("one two one", "one")).toEqual({ before: "", word: "one", after: " two one" });
  });

  it("adds an empty row with its title focused, types its name, and keeps it with Enter", () => {
    expect(notesRowAdded(B.newRowTap - 1)).toBe(false);
    expect(notesRowAdded(B.newRowTap)).toBe(true);
    expect(notesNameFocused(B.newRowTap - 1)).toBe(false);
    expect(notesNameFocused(B.newRowTap)).toBe(true);
    expect(notesNameDraft(B.nameTypeStart, NAME)).toBe("");
    expect(notesNameDraft((B.nameTypeStart + B.nameTypeEnd) / 2, NAME).length).toBeGreaterThan(0);
    expect(notesNameDraft(B.nameTypeEnd, NAME)).toBe(NAME);
    expect(notesNameCaretOn((B.nameTypeStart + B.nameTypeEnd) / 2)).toBe(true);
    expect(notesNameFocused(B.nameSubmit - 1)).toBe(true);
    expect(notesNameFocused(B.nameSubmit)).toBe(false);
    expect(notesNameCaretOn(B.nameSubmit)).toBe(false);
  });

  it("opens the role menu with its tap, highlights the cell and the option before their taps, and picks the role", () => {
    expect(notesRoleMenuOpen(B.roleTap - 1)).toBe(false);
    expect(notesRoleHighlighted(B.roleTap - 1)).toBe(true);
    expect(notesRoleMenuOpen(B.roleTap)).toBe(true);
    expect(notesOptionHovered(B.rolePick - 1)).toBe(true);
    expect(notesOptionHovered(B.roleTap)).toBe(false);
    expect(notesNewRole(B.rolePick - 1)).toBeNull();
    expect(notesRoleMenuOpen(B.rolePick)).toBe(false);
    expect(notesNewRole(B.rolePick)).toBe(NOTES_NEW_ROLE);
  });

  it("never has two carets, or a caret and an open menu that does not belong to it, at once", () => {
    for (const elapsed of moments()) {
      expect(notesLineFocused(elapsed) && notesNameFocused(elapsed)).toBe(false);
      expect(notesParagraphFocused(elapsed) && (notesLineFocused(elapsed) || notesNameFocused(elapsed))).toBe(false);
      expect(notesHeadingFocused(elapsed) && (notesParagraphFocused(elapsed) || notesLineFocused(elapsed) || notesNameFocused(elapsed))).toBe(false);
      expect(notesNameFocused(elapsed) && notesRoleMenuOpen(elapsed)).toBe(false);
      expect(notesSlashMenuOpen(elapsed) && notesRoleMenuOpen(elapsed)).toBe(false);
    }
  });

  it("shows the board from its tab's tap, fading it in over the table", () => {
    expect(notesBoardActive(B.boardTap - 1)).toBe(false);
    expect(notesBoardShown(B.boardTap - 1)).toBe(0);
    expect(notesBoardActive(B.boardTap)).toBe(true);
    expect(notesBoardShown(B.boardTap + NOTES_VIEW_FADE_MS / 2)).toBeGreaterThan(0);
    expect(notesBoardShown(B.boardTap + NOTES_VIEW_FADE_MS)).toBe(1);
  });

  it("scrolls the board sideways only after it has fully faded in, and rests on the new row's column", () => {
    expect(B.boardScrollStart).toBeGreaterThanOrEqual(B.boardTap + NOTES_VIEW_FADE_MS);
    expect(notesBoardScroll(B.boardScrollStart)).toBe(0);
    expect(notesBoardScroll((B.boardScrollStart + B.boardScrollEnd) / 2)).toBeGreaterThan(0);
    expect(notesBoardScroll(B.boardScrollEnd)).toBe(1);
    expect(notesBoardScroll(NOTES_STILL)).toBe(1);
  });

  it("shows the page's top with its first line as a quote, the board with the new row's card in its role, every block written, and every menu closed in its still frame", () => {
    expect(notesPageScroll(NOTES_STILL)).toBe(0);
    expect(notesQuoteLineType(NOTES_STILL)).toBe("quote");
    expect(notesContextMenuOpen(NOTES_STILL)).toBe(false);
    expect(notesContextSubmenuOpen(NOTES_STILL)).toBe(false);
    expect(notesNavigatorOpen(NOTES_STILL)).toBe(false);
    expect(notesBoardShown(NOTES_STILL)).toBe(1);
    expect(notesHeadingAdded(NOTES_STILL)).toBe(true);
    expect(notesHeadingText(NOTES_STILL, HEADING)).toBe(HEADING);
    expect(notesNewRole(NOTES_STILL)).toBe(NOTES_NEW_ROLE);
    expect(notesLineText(NOTES_STILL, QUERY, CALLOUT)).toBe(CALLOUT);
    expect(notesParagraphText(NOTES_STILL, PARAGRAPH)).toBe(PARAGRAPH);
    expect(notesSlashMenuOpen(NOTES_STILL)).toBe(false);
    expect(notesRoleMenuOpen(NOTES_STILL)).toBe(false);
    expect(notesNameFocused(NOTES_STILL)).toBe(false);
    expect(Object.values(notesTouches(NOTES_STILL)).every((touch) => touch === 0)).toBe(true);
  });

  it("clicks with the desktop pointer on the beats the touches land on, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(NOTES_CURSOR)).toBe(true);
    const clicks = NOTES_CURSOR.filter((stop) => stop.press);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      ["notes-line", B.lineTap],
      ["notes-new-row", B.newRowTap],
      ["notes-role", B.roleTap],
      ["notes-role-option", B.rolePick],
      ["notes-board-tab", B.boardTap],
      ["notes-quote-word", B.quoteMenuOpen],
      ["notes-context-quote", B.quotePick],
      [WELCOME_EXPLORER_EXPAND_TARGET, B.explorerOpen],
      [NOTES_EXPLORER_FOLDER_TARGET, B.explorerFolder],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(NOTES_CURSOR, elapsed)).toBe(stop.target);
    }
  });

  it("leaves Callout to the keyboard, stays in sight on the line while the page is written and for the scroll, and waits for the scroll before the new row", () => {
    expect(NOTES_CURSOR.some((stop) => stop.target === "notes-slash-pick")).toBe(false);
    expect(NOTES_CURSOR[2]?.target).toBe("notes-new-row");
    expect(welcomeCursorFrame(NOTES_CURSOR, B.headingTypeStart).shown).toBe(1);
    expect(welcomeCursorFrame(NOTES_CURSOR, B.calloutTypeEnd).shown).toBe(1);
    for (let elapsed = B.lineTap; elapsed <= B.calloutTypeEnd; elapsed += 10) expect(welcomeCursorFrame(NOTES_CURSOR, elapsed).to.target).toBe("notes-line");
    const { wheel } = NOTES_PAGE_DOWN_SCROLL;
    for (let elapsed = wheel.start; elapsed <= wheel.end; elapsed += 10) expect(welcomeCursorFrame(NOTES_CURSOR, elapsed).shown).toBe(1);
    expect(NOTES_CURSOR.find((stop) => stop.target === "notes-new-row")?.depart).toBeGreaterThan(B.scrollStart);
    expect(NOTES_CURSOR.find((stop) => stop.target === "notes-role")?.depart).toBeGreaterThanOrEqual(B.nameSubmit);
  });

  it("moves the pointer from the Board tab onto the board before the board scrolls sideways under it", () => {
    const board = NOTES_CURSOR.find((stop) => stop.target === "notes-board");
    expect(board?.depart).toBeGreaterThanOrEqual(B.boardTap);
    expect(board?.arrive).toBeLessThanOrEqual(B.boardScrollStart);
    expect(board?.busy).toEqual([NOTES_BOARD_SCROLL.wheel, NOTES_PAGE_BACK_SCROLL.wheel]);
    for (let elapsed = NOTES_BOARD_SCROLL.wheel.start; elapsed <= NOTES_BOARD_SCROLL.wheel.end; elapsed += 10) {
      expect(welcomeCursorHovered(NOTES_CURSOR, elapsed)).toBe("notes-board");
      expect(welcomeCursorFrame(NOTES_CURSOR, elapsed).away).toBe(false);
    }
  });

  it("rests the pointer on Paragraph until its submenu opens, then moves onto Quote", () => {
    for (let elapsed = NOTES_PARAGRAPH_HOVER; elapsed < B.submenuOpen; elapsed += 10) {
      expect(welcomeCursorHovered(NOTES_CURSOR, elapsed)).toBe("notes-context-paragraph");
    }
    expect(NOTES_CURSOR.find((stop) => stop.target === "notes-context-quote")?.depart).toBeGreaterThanOrEqual(B.submenuOpen);
  });

  it("opens the navigator once the quote is picked, and the folder's level after it", () => {
    expect(B.navStart).toBeGreaterThanOrEqual(B.quotePick);
    expect(notesNavigatorOpen(B.navOpen - 1)).toBe(false);
    expect(notesNavigatorOpen(B.navOpen)).toBe(true);
    expect(notesNavigatorFolderOpen(B.folderOpen - 1)).toBe(false);
    expect(notesNavigatorFolderOpen(B.folderOpen)).toBe(true);
    expect(notesNavigatorOpen(B.explorerOpen)).toBe(false);
    for (const elapsed of moments()) {
      if (notesNavigatorFolderOpen(elapsed)) expect(notesNavigatorOpen(elapsed)).toBe(true);
    }
  });

  it("opens the desktop explorer with a click on its rail, then unfolds the folder there", () => {
    const clicks = NOTES_CURSOR.filter((stop) => stop.press).slice(-2);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      [WELCOME_EXPLORER_EXPAND_TARGET, B.explorerOpen],
      [NOTES_EXPLORER_FOLDER_TARGET, B.explorerFolder],
    ]);
    expect(notesExplorerExpanded(B.explorerOpen)).toBe(0);
    expect(notesExplorerExpanded(clicks[1].depart)).toBe(1);
    expect(notesSidebarFolderOpen(B.explorerFolder - 1, false)).toBe(false);
    expect(notesSidebarFolderOpen(B.explorerFolder, false)).toBe(true);
  });

  it("uncovers the phone's sidebar for the folder's tap and covers it again before the scene ends", () => {
    expect(notesSidebarShown(B.navOpen)).toBe(0);
    expect(notesSidebarShown(B.folderOpen)).toBe(1);
    expect(notesSidebarShown(B.end)).toBe(0);
    expect(notesSidebarFolderOpen(B.folderOpen, true)).toBe(true);
    expect(notesTouches(B.folderOpen - FILM_TAP_MS / 2).folder).toBeGreaterThan(0);
  });

  it("lists folders that hold something at the project's root, and the opened folder with both folders and notes inside it", () => {
    const folder = NOTES_NAVIGATOR_ROOT.find((item) => item.key === NOTES_NAVIGATOR_FOLDER);
    expect(folder).toEqual({ key: NOTES_NAVIGATOR_FOLDER, kind: "folder", hasChildren: true });
    expect(NOTES_NAVIGATOR_ROOT.some((item) => item.key === "page")).toBe(true);
    expect(new Set(NOTES_NAVIGATOR_FOLDER_ITEMS.map((item) => item.kind))).toEqual(new Set(["folder", "page"]));
    const keys = [...NOTES_NAVIGATOR_ROOT, ...NOTES_NAVIGATOR_FOLDER_ITEMS].map((item) => item.key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("rests the pointer on the page's place in the header until the navigator opens, then moves onto the folder", () => {
    const breadcrumb = NOTES_CURSOR.find((stop) => stop.target === "notes-breadcrumb");
    const folder = NOTES_CURSOR.find((stop) => stop.target === "notes-nav-folder");
    expect(breadcrumb?.arrive).toBe(B.navOpen - SUBMENU_OPEN_DELAY_MS);
    expect(breadcrumb?.depart).toBeGreaterThanOrEqual(B.navStart);
    for (let elapsed = B.navOpen - SUBMENU_OPEN_DELAY_MS; elapsed <= B.navOpen; elapsed += 10) {
      expect(welcomeCursorHovered(NOTES_CURSOR, elapsed)).toBe("notes-breadcrumb");
    }
    expect(folder?.depart).toBeGreaterThanOrEqual(B.navOpen);
    expect(folder?.arrive).toBeLessThanOrEqual(B.folderOpen);
    const rail = NOTES_CURSOR.find((stop) => stop.target === WELCOME_EXPLORER_EXPAND_TARGET);
    expect(welcomeCursorHovered(NOTES_CURSOR, (rail?.depart ?? 0) - 10)).toBe("notes-nav-folder");
  });

  describe("phone touch", () => {
    /** Each place the touch taps, with when its press goes down and lets go, and the beat that draws the place. */
    const PRESSES: readonly [target: string, start: number, end: number, shown: number][] = [
      ["notes-line", B.lineTap - FILM_TAP_MS, B.lineTap, 0],
      [NOTES_SLASH_CALLOUT_TARGET, B.pick - FILM_TAP_MS, B.pick, B.queryTypeEnd],
      ["notes-new-row", B.newRowTap - FILM_TAP_MS, B.newRowTap, B.scrollEnd],
      ["notes-role", B.roleTap - FILM_TAP_MS, B.roleTap, B.newRowTap],
      ["notes-role-option", B.rolePick - FILM_TAP_MS, B.rolePick, B.roleTap],
      ["notes-board-tab", B.boardTap - FILM_TAP_MS, B.boardTap, B.rolePick],
      ["notes-quote-word", B.quotePress, B.quoteLift, B.scrollBackEnd],
      ["notes-context-paragraph", B.submenuOpen - FILM_TAP_MS, B.submenuOpen, B.quoteMenuOpen],
      ["notes-context-quote", B.quotePick - FILM_TAP_MS, B.quotePick, B.quoteScrollEnd],
      [NOTES_EXPLORER_FOLDER_TARGET, B.folderOpen - FILM_TAP_MS, B.folderOpen, NOTES_SIDEBAR_OPEN_SWIPE[0].move.end],
    ];
    /** The page dragged down and back up, the board dragged sideways, the submenu dragged up until Quote shows, and the page swiped off the sidebar and back. */
    const SWIPES: readonly WelcomeSwipeExpectation[] = [
      { content: NOTES_PAGE_CONTENT_TARGET, drags: NOTES_PAGE_DOWN_SCROLL.drags, scrolled: (elapsed) => (elapsed < B.scrollBackStart ? notesPageScroll(elapsed, true) : 1) },
      { content: NOTES_BOARD_TRACK_TARGET, drags: NOTES_BOARD_SCROLL.drags, scrolled: (elapsed) => notesBoardScroll(elapsed, true) },
      { content: NOTES_PAGE_CONTENT_TARGET, drags: NOTES_PAGE_BACK_SCROLL.drags, scrolled: (elapsed) => (elapsed < B.scrollBackStart ? 0 : 1 - notesPageScroll(elapsed, true)) },
      { content: NOTES_SUBMENU_LIST_TARGET, drags: NOTES_SUBMENU_SCROLL.drags, scrolled: (elapsed) => notesSubmenuScroll(elapsed, true) },
      { content: WELCOME_PHONE_PAGE_TARGET, drags: NOTES_SIDEBAR_OPEN_SWIPE },
      { content: WELCOME_PHONE_PAGE_TARGET, drags: NOTES_SIDEBAR_CLOSE_SWIPE },
    ];

    it("moves from place to place in order", () => {
      expect(welcomeCursorScriptOrdered(NOTES_TOUCH)).toBe(true);
    });

    it("drops out of view to the keyboard while text is typed, and comes back up for each tap or swipe once the typing has finished", () => {
      expectTouchLeavesForTyping(NOTES_TOUCH, [
        { start: B.shortcutTypeStart, end: B.queryTypeEnd },
        { start: B.calloutTypeStart, end: B.calloutTypeEnd },
        { start: B.nameTypeStart, end: B.nameSubmit },
      ]);
    });

    it("taps each place on its phone beats, leaving for it only once it is drawn, and rests there through the press", () => {
      const presses = NOTES_TOUCH.filter((stop) => stop.press && !stop.holds);
      expect(presses.map((stop) => [stop.target, stop.press?.start, stop.press?.end])).toEqual(PRESSES.map(([target, start, end]) => [target, start, end]));
      presses.forEach((stop, index) => {
        expect(stop.depart).toBeGreaterThanOrEqual(PRESSES[index][3]);
        expect(stop.arrive).toBeLessThanOrEqual(PRESSES[index][1]);
      });
    });

    it("swipes the page, the board, and the submenu where a person scrolls them, in place of the desktop pointer's wheel", () => {
      expectSwipes(NOTES_TOUCH, SWIPES);
      expect(NOTES_TOUCH.filter((stop) => stop.holds).map((stop) => stop.target)).toEqual(["notes-page", "notes-board", "notes-page", NOTES_SUBMENU_TARGET, WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_AREA_TARGET]);
    });

    it("presses exactly as the phone's taps, long press, and swipes show, with no two presses at once", () => {
      const swipes = expectSwipes(NOTES_TOUCH, SWIPES);
      const spans = NOTES_TOUCH.flatMap((stop) => (stop.press ? [stop.press] : [])).sort((a, b) => a.start - b.start);
      spans.slice(1).forEach((span, index) => expect(span.start).toBeGreaterThanOrEqual(spans[index].end));
      for (const elapsed of moments()) {
        const expected = Math.max(...Object.values(notesTouches(elapsed)), ...swipes.map((press) => filmPress(elapsed, press.start, press.end)));
        expect(welcomeCursorFrame(NOTES_TOUCH, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(expected);
      }
    });

    describe("on a layout whose scrolls need more drags", () => {
      const room = (anchor: number, forward: boolean) => ({ extent: 300, anchor, forward });
      const timeline = notesTimeline({
        pageDown: welcomeSwipePlay(600, room(NOTES_SWIPE_ANCHORS.pageDown[1], true)),
        board: welcomeSwipePlay(500, room(NOTES_SWIPE_ANCHORS.board[0], true)),
        pageBack: welcomeSwipePlay(600, room(NOTES_SWIPE_ANCHORS.pageBack[1], false)),
        submenu: { kind: "skip" },
      });
      const script = welcomeTimelineScript(timeline, NOTES_TOUCH);
      const slot = (key: NotesScrollKey) => welcomeTimelineSlot(timeline, key);
      const back = (elapsed: number) => elapsed >= (slot("pageBack")?.real.start ?? 0);
      /** The sidebar's drags at the time the scrolls before them leave. */
      const shifted = (drags: readonly WelcomeSwipeDrag[]): WelcomeSwipeDrag[] => {
        const shift = timeline.end - B.end;
        const move = (span: WelcomeSwipeDrag["press"]) => ({ start: span.start + shift, end: span.end + shift });
        return drags.map((drag) => ({ press: move(drag.press), move: move(drag.move) }));
      };
      const swipes: readonly WelcomeSwipeExpectation[] = [
        { content: NOTES_PAGE_CONTENT_TARGET, drags: slot("pageDown")?.drags ?? [], scrolled: (elapsed) => (back(elapsed) ? 1 : notesPageScroll(elapsed, true, timeline)) },
        { content: NOTES_BOARD_TRACK_TARGET, drags: slot("board")?.drags ?? [], scrolled: (elapsed) => notesBoardScroll(elapsed, true, timeline) },
        { content: NOTES_PAGE_CONTENT_TARGET, drags: slot("pageBack")?.drags ?? [], scrolled: (elapsed) => (back(elapsed) ? 1 - notesPageScroll(elapsed, true, timeline) : 0) },
        { content: WELCOME_PHONE_PAGE_TARGET, drags: shifted(NOTES_SIDEBAR_OPEN_SWIPE) },
        { content: WELCOME_PHONE_PAGE_TARGET, drags: shifted(NOTES_SIDEBAR_CLOSE_SWIPE) },
      ];

      it("splits each scroll into the drags its layout needs, and drops the submenu's when Quote already shows", () => {
        expect(slot("pageDown")?.drags.length).toBeGreaterThan(1);
        expect(slot("board")?.drags.length).toBeGreaterThan(1);
        expect(welcomeCursorScriptOrdered(script)).toBe(true);
        expectSwipes(script, swipes);
        expect(notesSubmenuScroll(slot("submenu")?.real.start ?? 0, true, timeline)).toBe(1);
      });

      it("shifts the rest of the scene by the time its scrolls gain or lose", () => {
        const shift = timeline.end - B.end;
        expect(shift).toBe((slot("submenu")?.real.end ?? 0) - NOTES_SUBMENU_SCROLL.drags[0].press.end);
        expect(welcomeTimelineBase(timeline, B.navStart + shift)).toBe(B.navStart);
        const taps = script.filter((stop) => stop.press && !stop.holds).map((stop) => stop.press?.end);
        const baseTaps = NOTES_TOUCH.filter((stop) => stop.press && !stop.holds).map((stop) => stop.press?.end ?? 0);
        expect(taps).toEqual(baseTaps.map((tap) => welcomeTimelineReal(timeline, tap)));
      });
    });
  });
});
