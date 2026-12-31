import type { DictationPage } from "./page";
import type { DictationWord } from "./types";
import type { DictationClock } from "./writer";

/** Consecutive words of half a second each, the first at `start` seconds. */
export function dictatedWords(text: string, start = 0): DictationWord[] {
  return text.split(" ").filter(Boolean).map((part, index) => ({
    text: part,
    join: false,
    start: start + index * 0.5,
    end: start + index * 0.5 + 0.5,
  }));
}

/** A clock that moves only when a test moves it. */
export function createTestClock(): DictationClock & { advance(ms: number): void } {
  let now = 1_000;
  let nextHandle = 1;
  const timers = new Map<number, { at: number; callback: () => void }>();
  return {
    now: () => now,
    setTimeout(callback, delayMs) {
      const handle = nextHandle;
      nextHandle += 1;
      timers.set(handle, { at: now + delayMs, callback });
      return handle as unknown as ReturnType<typeof setTimeout>;
    },
    clearTimeout(handle) {
      timers.delete(handle as unknown as number);
    },
    advance(ms) {
      const until = now + ms;
      for (;;) {
        const due = [...timers].filter(([, timer]) => timer.at <= until).sort(([, left], [, right]) => left.at - right.at)[0];
        if (due === undefined) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].callback();
      }
      now = until;
    },
  };
}

/** One editable text of a `TestPage`. */
export interface TestText {
  value: string;
  start: number;
  end: number;
}

/** Creates a text with the caret at its end. */
export function testText(value = ""): TestText {
  return { value, start: value.length, end: value.length };
}

/** A page of plain texts whose edits show at once, unless `lag` holds them back. */
export interface TestPage extends DictationPage<TestText> {
  focused: TestText | null;
  /** Edits wait in `held` while this is set. */
  lag: boolean;
  /** Applies the edits that wait. */
  settle(): void;
}

export function createTestPage(focused: TestText | null): TestPage {
  const held: Array<() => void> = [];
  const page: TestPage = {
    focused,
    lag: false,
    settle() {
      for (const edit of held.splice(0)) edit();
    },
    active: () => page.focused,
    caret: (text) => ({ before: text.value.slice(0, text.start), collapsed: text.start === text.end }),
    replace(text, remove, insert) {
      const apply = () => {
        const from = text.start - remove;
        text.value = text.value.slice(0, from) + insert + text.value.slice(text.end);
        text.start = text.end = from + insert.length;
      };
      if (page.lag) held.push(apply);
      else apply();
    },
    following: (text) => text.value.charAt(text.end),
    focus(text) {
      page.focused = text;
    },
  };
  return page;
}
