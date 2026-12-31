import type { DictationPage } from "./page";
import { planDictationEdit, startDictationRun, type DictationRun } from "./run";
import type { DictationLanguage } from "./languages";
import type { DictationWord } from "./types";

/** How long an editor may take to show an edit before a different text means that the caret moved. */
export const DICTATION_SETTLE_MS = 150;

/** Clock services, injectable for tests. */
export interface DictationClock {
  now(): number;
  setTimeout(callback: () => void, delayMs: number): ReturnType<typeof setTimeout>;
  clearTimeout(handle: ReturnType<typeof setTimeout>): void;
}

/** Puts the words of one session where the caret is. */
export interface DictationWriter {
  /** Takes the newest words of the session. */
  receive(committed: readonly DictationWord[], pending: readonly DictationWord[]): void;
  /** Writes waiting words when the caret allows it. Call it after the focus or the selection changes. */
  write(): void;
  /** Writes the last words even when the focus left the text, and separates them from the text after them. */
  finish(): void;
  /** Drops waiting words and leaves the text as it is. */
  cancel(): void;
}

/**
 * Creates the writer of one session. Words follow the caret: when the user moves it, the words already shown stay and
 * later words go to the new place. Words wait while nothing editable has the focus or while the user selects text.
 */
export function createDictationWriter<Target>(
  page: DictationPage<Target>,
  clock: DictationClock,
  language: () => DictationLanguage,
): DictationWriter {
  let committed: DictationWord[] = [];
  let pending: readonly DictationWord[] = [];
  let waiting = false;
  let run: DictationRun = startDictationRun();
  let runStartedAt = 0;
  let target: Target | null = page.active();
  let written = false;
  let settling: { since: number; timer: ReturnType<typeof setTimeout> } | null = null;

  function settle(): void {
    if (settling) clock.clearTimeout(settling.timer);
    settling = null;
  }

  /** Whether the editor may still be applying the last edit. */
  function stillSettling(): boolean {
    if (settling) return clock.now() - settling.since < DICTATION_SETTLE_MS;
    settling = { since: clock.now(), timer: clock.setTimeout(() => write(false), DICTATION_SETTLE_MS) };
    return true;
  }

  function startOver(): void {
    run = startDictationRun(run.until);
    runStartedAt = 0;
  }

  /** The space that keeps a word at the caret apart from the word after it. */
  function separatorAfter(place: Target): string {
    return /[\p{L}\p{N}]/u.test(page.following(place)) ? " " : "";
  }

  /**
   * Writes the waiting words. The last ones take the space after them along, because an editor may show an edit late
   * and a second edit would then land in the old text.
   *
   * @returns Whether the text changed.
   */
  function write(last: boolean): boolean {
    if (!waiting) return false;
    let place = page.active();
    if (place === null) {
      if (!last || target === null) return false;
      page.focus(target);
      place = page.active();
      if (place === null) return false;
    }
    const caret = page.caret(place);
    if (caret === null) return false;
    // Only the first words replace a selection, which the user made before speaking. A later one may be for copying.
    if (!caret.collapsed && written && !last) return false;
    if (place !== target) {
      startOver();
      target = place;
    } else if (!caret.before.endsWith(run.landed)) {
      if (!last && stillSettling()) return false;
      startOver();
    }
    settle();
    if (runStartedAt === 0) runStartedAt = clock.now();
    const edit = planDictationEdit(run, { committed, pending }, caret.before, language());
    run = edit.run;
    committed = [];
    waiting = false;
    if (edit.remove === 0 && edit.insert === "") return false;
    written = true;
    page.replace(place, edit.remove, last ? edit.insert + separatorAfter(place) : edit.insert, runStartedAt);
    return true;
  }

  return {
    receive(nextCommitted, nextPending) {
      committed.push(...nextCommitted);
      pending = nextPending;
      waiting = true;
      write(false);
    },
    write: () => { write(false); },
    finish() {
      const changed = write(true);
      settle();
      waiting = false;
      const place = page.active();
      if (changed || !written || place === null || place !== target) return;
      const separator = separatorAfter(place);
      if (separator !== "") page.replace(place, 0, separator, runStartedAt);
    },
    cancel() {
      settle();
      waiting = false;
    },
  };
}
