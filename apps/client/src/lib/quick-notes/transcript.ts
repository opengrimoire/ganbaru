import type { DictationWord } from "$lib/dictation/types";

/** A silence of this many seconds after a sentence starts a new paragraph. */
const PARAGRAPH_GAP_SECONDS = 1.5;

/** A word of a transcript with what separates it from the word before it. */
export interface TranscriptPart {
  before: "" | " " | "\n";
  text: string;
}

/** The words of a recording as text parts, in order, with a line break before each paragraph. */
export function transcriptParts(words: readonly DictationWord[]): TranscriptPart[] {
  return words.map((word, index) => {
    const previous = words[index - 1];
    if (previous === undefined || word.join) return { before: "", text: word.text };
    const paragraph = word.start - previous.end >= PARAGRAPH_GAP_SECONDS && /[.!?…]["'”’»)]*$/u.test(previous.text);
    return { before: paragraph ? "\n" : " ", text: word.text };
  });
}

/** Joins the words of a recording into text, with one line for each paragraph. */
export function transcriptText(words: readonly DictationWord[]): string {
  return transcriptParts(words).map((part) => part.before + part.text).join("").trim();
}

/** The index of the word heard at `seconds`, which stays the last one through a silence, or -1 before the first word. */
export function transcriptWordAt(words: readonly DictationWord[], seconds: number): number {
  let low = 0;
  let high = words.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((words[middle]?.start ?? Infinity) <= seconds) low = middle + 1;
    else high = middle;
  }
  return low - 1;
}
