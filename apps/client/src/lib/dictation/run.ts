import type { DictationLanguage } from "./languages";
import type { DictationWord } from "./types";

/** How much inserted text a run remembers to find its place again. */
const LANDED_LENGTH = 64;

/** Dictated words that stand together before one caret. */
export interface DictationRun {
  /** The end of the text the run inserted last, which must still stand before the caret. */
  readonly landed: string;
  /** The shown words that can still change. They end where `landed` ends. */
  readonly tail: string;
  /** What separates the first word of `tail` from the text before it. */
  readonly gap: string;
  /** Whether no word of the run is final yet, so its first word still has to fit the text before it. */
  readonly opening: boolean;
  /** Whether the run started in the middle of a sentence. */
  readonly lower: boolean;
  /** Words said before this time, in seconds, stand somewhere else. */
  readonly from: number;
  /** When the last inserted word ended, in seconds. */
  readonly until: number;
}

/** The words of a session that the text does not show yet. */
export interface DictationWords {
  committed: readonly DictationWord[];
  pending: readonly DictationWord[];
}

/** One change of the text before the caret. */
export interface DictationEdit {
  /** Characters to remove before the caret. */
  remove: number;
  insert: string;
  run: DictationRun;
}

/** A run that has no words yet and takes the words said after `from`. */
export function startDictationRun(from = 0): DictationRun {
  return { landed: "", tail: "", gap: "", opening: true, lower: false, from, until: from };
}

/** Whether `before` ends inside a sentence, so the next word starts in lowercase. */
export function endsMidSentence(before: string): boolean {
  if (/\n[^\S\n]*$/u.test(before)) return false;
  const text = before.replace(/[\s"'”’»)\]}([{¿¡“«‘]+$/u, "");
  return text !== "" && !/[.!?…:։]$/u.test(text);
}

function gapAfter(before: string): string {
  return before === "" || /[\s([{¿¡“«‘/#@]$/u.test(before) ? "" : " ";
}

/** Chinese and Japanese characters and punctuation, which stand without spaces. */
const UNSPACED = "[\\u3000-\\u30ff\\u3400-\\u4dbf\\u4e00-\\u9fff\\uff00-\\uffef]";
const ENDS_UNSPACED = new RegExp(`${UNSPACED}$`, "u");
const STARTS_UNSPACED = new RegExp(`^${UNSPACED}`, "u");

/** Language that writes every noun with a capital, which therefore says nothing about sentences. */
const CAPITAL_NOUNS: DictationLanguage = "de";

/** Lowercases the first letter of a word the recognizer capitalized as the start of a sentence. */
function lowerFirstLetter(text: string, language: DictationLanguage): string {
  if (language === CAPITAL_NOUNS) return text;
  if (language === "en" && /^I(?:\P{L}|$)/u.test(text)) return text;
  // A second capital marks an acronym.
  if (/^\P{L}*\p{Lu}\p{Lu}/u.test(text)) return text;
  return text.replace(/^(\P{L}*)(\p{Lu})/u, (_, start: string, letter: string) => start + letter.toLocaleLowerCase(language));
}

function sharedLength(left: string, right: string): number {
  const limit = Math.min(left.length, right.length);
  let length = 0;
  while (length < limit && left.charCodeAt(length) === right.charCodeAt(length)) length += 1;
  // A cut between the halves of a surrogate pair would leave a broken character.
  const last = left.charCodeAt(length - 1);
  return length > 0 && last >= 0xd800 && last <= 0xdbff ? length - 1 : length;
}

/**
 * Plans how the text before the caret changes for the newest words of a session. Only the part that differs from the
 * words already shown is replaced.
 *
 * @param run The words that stand before the caret.
 * @param words The words that arrived since the last edit, and the ones that can still change.
 * @param before The text before the caret, or before the selection the words replace.
 * @param language The language the user dictates in.
 */
export function planDictationEdit(
  run: DictationRun,
  words: DictationWords,
  before: string,
  language: DictationLanguage,
): DictationEdit {
  const belongs = (word: DictationWord) => (word.start + word.end) / 2 >= run.from;
  const committed = words.committed.filter(belongs);
  const pending = words.pending.filter(belongs);
  const fresh = run.tail === "";
  const gap = fresh ? gapAfter(before) : run.gap;
  const lower = run.opening && fresh ? endsMidSentence(before) : run.lower;
  const lowered = run.opening && lower;
  let previous = before.slice(0, Math.max(0, before.length - run.tail.length));
  const written = [...committed, ...pending].map((word, index) => {
    const text = index === 0 && lowered ? lowerFirstLetter(word.text, language) : word.text;
    const spaced = !word.join && !ENDS_UNSPACED.test(previous) && !STARTS_UNSPACED.test(text);
    previous = text;
    return (!spaced ? "" : index === 0 ? gap : " ") + text;
  });
  const final = written.slice(0, committed.length).join("");
  const tail = written.slice(committed.length).join("");
  const next = final + tail;
  const shared = sharedLength(run.tail, next);
  const last = pending.at(-1) ?? committed.at(-1);
  return {
    remove: run.tail.length - shared,
    insert: next.slice(shared),
    run: {
      landed: next.slice(-LANDED_LENGTH),
      tail,
      gap: committed.length > 0 ? " " : gap,
      opening: run.opening && committed.length === 0,
      lower,
      from: run.from,
      until: last ? Math.max(run.until, last.end) : run.until,
    },
  };
}
