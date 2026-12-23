import { filterByWords } from "$lib/utils/word-search";

/** The registries that dependencies come from, and `other` for software that neither of them holds. */
export type SoftwareSource = "rust" | "npm" | "other";

/** Software that ships inside the app or its server. */
export interface ShippedSoftware {
  name: string;
  /** Its license as an SPDX expression, or in words where one expression cannot say it. */
  license: string;
  /** The copyright notices and license texts it ships under, as their authors laid them out. */
  texts: readonly string[];
}

/** The separator lines that `scripts/licenses/third-party-notices.mjs` writes. */
const NOTICE_SEPARATOR = /^={80}$/mu;
const TEXT_SEPARATOR = /^-{80}$/mu;
/** A line of the list before the notices: a name and its license in parentheses. */
const LISTED_SOFTWARE = /^(\S.*?) \((.+)\)$/gmu;
/** A line that starts a copyright notice, a list item, or a drawn rule, so it never continues the line above. */
const OWN_LINE = /^(?:Copyright\b|COPYRIGHT\b|\([cC]\)|©|[-*•]\s|\(?(?:\d{1,2}|[a-z]|[ivx]+)[.)]\s|[-=*_]{3,})/u;
/** A line that starts in lowercase goes on with the sentence above, however short that line is. */
const CONTINUATION = /^\p{Ll}/u;
const DRAWN_RULE = /^[-=*_]{3,}$/u;
/** The width, in characters, that most license texts wrap at. A line that ends well before it ends on purpose. */
const USUAL_WRAP_WIDTH = 72;
const DELIBERATE_BREAK_RATIO = 0.75;

/**
 * Joins the hard-wrapped lines of one paragraph and keeps the breaks between lines that stand on their own.
 *
 * @param lines - Trimmed lines of the paragraph.
 * @param wrapWidth - Width that the text wraps at.
 */
function joinWrappedLines(lines: readonly string[], wrapWidth: number): string {
  return lines.reduce((text, line, index) => {
    if (index === 0) return line;
    const previous = lines[index - 1];
    const firstWord = line.split(/\s/u, 1)[0];
    const hadRoom = previous.length + 1 + firstWord.length <= wrapWidth * DELIBERATE_BREAK_RATIO;
    const isOwnLine = OWN_LINE.test(line) || DRAWN_RULE.test(previous) || (hadRoom && !CONTINUATION.test(line));
    return `${text}${isOwnLine ? "\n" : " "}${line}`;
  }, "");
}

/**
 * Splits a hard-wrapped license text into paragraphs that wrap at any width. Only whitespace changes, and a line break inside a paragraph carries meaning.
 */
export function readLicenseParagraphs(text: string): string[] {
  const paragraphs = text
    .split(/\n[ \t]*\n/u)
    .map((paragraph) => paragraph.split("\n").map((line) => line.trim()).filter(Boolean))
    .filter((lines) => lines.length > 0);
  const widestLine = Math.max(0, ...paragraphs.flat().map((line) => line.length));
  const wrapWidth = Math.min(widestLine, USUAL_WRAP_WIDTH);
  return paragraphs.map((lines) => joinWrappedLines(lines, wrapWidth));
}

/**
 * Reads one file of `third-party-notices/`.
 *
 * @param source - Text of the file: an introduction, the list of software, and the notices with the names they cover.
 * @returns Software in the order of the list.
 */
export function parseThirdPartyNotices(source: string): ShippedSoftware[] {
  const [list, ...notices] = source.replace(/\r\n?/gu, "\n").split(NOTICE_SEPARATOR);
  const software = [...list.matchAll(LISTED_SOFTWARE)].map(([, name, license]) => ({ name, license, texts: [] as string[] }));
  const softwareByName = new Map(software.map((entry) => [entry.name, entry]));
  for (const notice of notices) {
    const separator = TEXT_SEPARATOR.exec(notice);
    if (!separator) throw new Error("A third-party notice has no license text");
    const text = notice.slice(separator.index + separator[0].length);
    for (const name of notice.slice(0, separator.index).trim().split(", ")) {
      const entry = softwareByName.get(name);
      if (!entry) throw new Error(`The third-party notices do not list ${name}`);
      entry.texts.push(text);
    }
  }
  return software;
}

const NOTICE_FILES: Record<SoftwareSource, () => Promise<{ default: string }>> = {
  rust: () => import("../../../../../third-party-notices/rust.txt?raw"),
  npm: () => import("../../../../../third-party-notices/npm.txt?raw"),
  other: () => import("../../../../../third-party-notices/other.txt?raw"),
};

/** Loads the shipped software of one source. The texts are long and few people read them, so nothing loads them earlier. */
export async function loadShippedSoftware(source: SoftwareSource): Promise<ShippedSoftware[]> {
  return parseThirdPartyNotices((await NOTICE_FILES[source]()).default);
}

/** Software whose name and license together hold every word of `query`. */
export function filterShippedSoftware(software: readonly ShippedSoftware[], query: string): readonly ShippedSoftware[] {
  return filterByWords(software, query, ({ name, license }) => `${name} ${license}`);
}
