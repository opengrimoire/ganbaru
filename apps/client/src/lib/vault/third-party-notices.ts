/** One license text and the software it applies to. */
export interface ThirdPartyNotice {
  /** The names of that software, as one readable list. */
  names: string;
  /** The license text without its hard wrapping. A line break inside a paragraph carries meaning. */
  paragraphs: string[];
}

/** The separator lines that `scripts/licenses/third-party-notices.mjs` writes. */
const NOTICE_SEPARATOR = /^={80}$/mu;
const TEXT_SEPARATOR = /^-{80}$/mu;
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

/** Splits a license text into paragraphs that wrap at any width. Only whitespace changes. */
function readParagraphs(text: string): string[] {
  const paragraphs = text
    .split(/\n[ \t]*\n/u)
    .map((paragraph) => paragraph.split("\n").map((line) => line.trim()).filter(Boolean))
    .filter((lines) => lines.length > 0);
  const widestLine = Math.max(0, ...paragraphs.flat().map((line) => line.length));
  const wrapWidth = Math.min(widestLine, USUAL_WRAP_WIDTH);
  return paragraphs.map((lines) => joinWrappedLines(lines, wrapWidth));
}

/**
 * Reads the notices of one file in `third-party-notices/`.
 *
 * @param source - Text of the file, which starts with an introduction for people who read it outside the app.
 * @returns Notices in file order.
 */
export function parseThirdPartyNotices(source: string): ThirdPartyNotice[] {
  return source
    .replace(/\r\n?/gu, "\n")
    .split(NOTICE_SEPARATOR)
    .slice(1)
    .map((notice) => {
      const separator = TEXT_SEPARATOR.exec(notice);
      if (!separator) throw new Error("A third-party notice has no license text");
      return {
        names: notice.slice(0, separator.index).trim(),
        paragraphs: readParagraphs(notice.slice(separator.index + separator[0].length)),
      };
    });
}
