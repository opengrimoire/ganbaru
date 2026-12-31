import type { DictationWord } from "$lib/dictation/types";
import { quickNotePlainText, pasteQuickNoteRuns } from "./rich-text";
import {
  EMPTY_QUICK_NOTE_FORMATTING,
  QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS,
  type QuickNoteChecklistItem,
  type QuickNoteTextRun,
} from "./types";

/** A silence of this many seconds after a sentence starts a new paragraph. */
const PARAGRAPH_GAP_SECONDS = 1.5;

/** Joins the words of a recording into text, with one line for each paragraph. */
export function transcriptText(words: readonly DictationWord[]): string {
  let text = "";
  let previousEnd = 0;
  for (const word of words) {
    const paragraph = word.start - previousEnd >= PARAGRAPH_GAP_SECONDS && /[.!?…]["'”’»)]*$/u.test(text);
    text += (text === "" || word.join ? "" : paragraph ? "\n" : " ") + word.text;
    previousEnd = word.end;
  }
  return text.trim();
}

/** Adds a transcript as new lines after the text of a note. */
export function appendTranscript(runs: readonly QuickNoteTextRun[], transcript: string): QuickNoteTextRun[] {
  const text = quickNotePlainText(runs);
  const content = text === "" || text.endsWith("\n") ? transcript : `\n${transcript}`;
  return pasteQuickNoteRuns(runs, { start: text.length, end: text.length }, [{ content, ...EMPTY_QUICK_NOTE_FORMATTING }]);
}

/** Cuts `line` between words into parts an item can hold. */
function itemTexts(line: string): string[] {
  const parts: string[] = [];
  let rest = line;
  while (rest.length > QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS) {
    const space = rest.lastIndexOf(" ", QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS);
    const cut = space > 0 ? space : QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS;
    parts.push(rest.slice(0, cut));
    rest = rest.slice(cut).trimStart();
  }
  return rest === "" ? parts : [...parts, rest];
}

/** One unchecked item for each paragraph of a transcript, placed after the unchecked items of `items`. */
export function withTranscriptItems(
  items: readonly QuickNoteChecklistItem[],
  transcript: string,
  newId: () => string,
): QuickNoteChecklistItem[] {
  const added = transcript.split("\n").flatMap(itemTexts).map((text) => ({ id: newId(), text, checked: false }));
  const kept = items.filter((item) => item.checked || item.text.trim() !== "");
  const index = kept.findLastIndex((item) => !item.checked);
  return [...kept.slice(0, index + 1), ...added, ...kept.slice(index + 1)];
}
