import { describe, expect, it } from "vitest";
import cardSource from "$lib/components/quick-notes/QuickNoteCard.svelte?raw";
import editorSource from "$lib/components/quick-notes/QuickNoteEditorModal.svelte?raw";
import {
  QUICK_NOTES_CARD_ACTIONS,
  QUICK_NOTES_EDITOR_TOOLS,
  QUICK_NOTES_PHONE_EDITOR_TOOLS,
} from "./welcome-quick-notes-scene";

/** The part of `source` between two markers that must both exist, in order. */
function between(source: string, start: string, end: string): string {
  const from = source.indexOf(start);
  expect(from, start).toBeGreaterThanOrEqual(0);
  const to = source.indexOf(end, from + start.length);
  expect(to, end).toBeGreaterThan(from);
  return source.slice(from + start.length, to);
}

/** The controls `markup` holds, in the order it draws them, each found by the marker that `markers` gives it. */
function drawnOrder<T extends string>(markup: string, markers: Record<T, string>): T[] {
  const found = (Object.keys(markers) as T[]).map((name) => ({ name, at: markup.indexOf(markers[name]) }));
  for (const { name, at } of found) expect(at, name).toBeGreaterThanOrEqual(0);
  return found.sort((a, b) => a.at - b.at).map(({ name }) => name);
}

/** How many buttons, pickers, and button snippets `markup` draws. */
function controlCount(markup: string): number {
  return markup.match(/<button\b|<QuickNote[A-Za-z]+(?:Picker|Panel|Button)\b|\{@render [A-Za-z]+(?:Button|Actions)\(/g)?.length ?? 0;
}

describe("welcome Quick notes controls", () => {
  it("lists a card's actions in the real card's order", () => {
    const actions = between(cardSource, 'data-quick-note-no-drag>\n        {#if collection === "active"}', "{:else}\n          <button class={actionClass} type=\"button\" aria-label={t(\"quickNotes.action.restore\")}");
    expect(drawnOrder(actions, {
      pin: "quickNotes.action.pin",
      color: "<QuickNoteColorPicker",
      tag: "<QuickNoteTagPicker",
      reminder: "<QuickNoteReminderPicker",
      archive: "quickNotes.action.archive",
      trash: "quickNotes.action.trash",
      copy: "<QuickNoteCopyTextButton",
    })).toEqual([...QUICK_NOTES_CARD_ACTIONS]);
    expect(controlCount(actions)).toBe(QUICK_NOTES_CARD_ACTIONS.length);
  });

  it("lists the desktop editor's tools in the real toolbar's order", () => {
    const tools = between(between(editorSource, "<footer", "</footer>"), ">", '<div class="ml-auto');
    expect(drawnOrder(tools, {
      formatting: "<QuickNoteFormattingPanel",
      color: "<QuickNoteColorPicker",
      tag: "<QuickNoteTagPicker",
      reminder: "<QuickNoteReminderPicker",
      images: "<ImagePlus",
      drawing: "<Brush",
      dictation: "{@render dictationButton(",
      recording: "<FileVolume",
      checklist: "{@render checklistButton(",
      archive: "{@render archiveButton(",
      more: "{@render moreActions(",
    })).toEqual([...QUICK_NOTES_EDITOR_TOOLS]);
    expect(controlCount(tools)).toBe(QUICK_NOTES_EDITOR_TOOLS.length);
  });

  it("lists a phone editor's tools in the real toolbar's order", () => {
    const before = editorSource.slice(0, editorSource.indexOf("{@render historyButtons(mobileToolbarButton)}"));
    const tools = before.slice(before.lastIndexOf("@container"));
    expect(drawnOrder(tools, {
      add: "<QuickNoteAddSheet",
      color: "<QuickNoteColorPicker",
      formatting: "<Baseline",
      dictation: "{@render dictationButton(",
    })).toEqual([...QUICK_NOTES_PHONE_EDITOR_TOOLS]);
  });
});
