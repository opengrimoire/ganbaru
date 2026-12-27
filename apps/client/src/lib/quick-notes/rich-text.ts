import {
  EMPTY_QUICK_NOTE_FORMATTING,
  QUICK_NOTE_BODY_MAX_CHARS,
  type QuickNoteFormatting,
  type QuickNoteFormattingName,
  type QuickNoteHeading,
  type QuickNoteTextRun,
} from "./types";

export interface QuickNoteSelection {
  start: number;
  end: number;
}

function sameFormatting(left: QuickNoteTextRun, right: QuickNoteTextRun): boolean {
  return left.bold === right.bold
    && left.italic === right.italic
    && left.underline === right.underline
    && (left.heading ?? 0) === (right.heading ?? 0);
}

/** A copy of `run` holding `content` on a line of heading `level`. */
function runWithHeading(run: QuickNoteTextRun, content: string, level: QuickNoteHeading): QuickNoteTextRun {
  const next: QuickNoteTextRun = { content, bold: run.bold, italic: run.italic, underline: run.underline };
  if (level !== 0) next.heading = level;
  return next;
}

/** Gives every piece of a line, its ending line break included, the heading of the line's first character. */
function settleLineHeadings(runs: readonly QuickNoteTextRun[]): QuickNoteTextRun[] {
  const output: QuickNoteTextRun[] = [];
  let lineLevel: QuickNoteHeading | null = null;
  for (const run of runs) {
    let rest = run.content;
    while (rest) {
      const breakAt = rest.indexOf("\n");
      const piece = breakAt === -1 ? rest : rest.slice(0, breakAt + 1);
      rest = rest.slice(piece.length);
      lineLevel ??= run.heading ?? 0;
      output.push(runWithHeading(run, piece, lineLevel));
      if (piece.endsWith("\n")) lineLevel = null;
    }
  }
  return output;
}

/**
 * The canonical form of a body: empty runs dropped, each line under one heading, and neighbours of equal formatting
 * merged. The Rust store and the sync codec keep the same form.
 */
export function normalizeQuickNoteRuns(
  runs: readonly QuickNoteTextRun[],
): QuickNoteTextRun[] {
  const normalized: QuickNoteTextRun[] = [];
  for (const run of settleLineHeadings(runs)) {
    const previous = normalized.at(-1);
    if (previous && sameFormatting(previous, run)) {
      previous.content += run.content;
    } else {
      normalized.push({ ...run });
    }
  }
  return normalized;
}

export function quickNotePlainText(runs: readonly QuickNoteTextRun[]): string {
  return runs.map((run) => run.content).join("");
}

export function quickNoteCharacterCount(runs: readonly QuickNoteTextRun[]): number {
  return Array.from(quickNotePlainText(runs)).length;
}

export function quickNoteFormattingAt(
  runs: readonly QuickNoteTextRun[],
  offset: number,
): QuickNoteFormatting {
  let cursor = 0;
  let previous = EMPTY_QUICK_NOTE_FORMATTING;
  for (const run of runs) {
    const end = cursor + run.content.length;
    const formatting = {
      bold: run.bold,
      italic: run.italic,
      underline: run.underline,
    };
    if (offset >= cursor && offset < end) return formatting;
    if (offset === end) previous = formatting;
    cursor = end;
  }
  return { ...previous };
}

export function quickNoteFormattingForSelection(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
): QuickNoteFormatting {
  const start = Math.min(selection.start, selection.end);
  const end = Math.max(selection.start, selection.end);
  if (start === end) return quickNoteFormattingAt(runs, start);
  let cursor = 0;
  let common: QuickNoteFormatting | null = null;
  for (const run of runs) {
    const runEnd = cursor + run.content.length;
    if (end <= cursor) break;
    if (start < runEnd && end > cursor) {
      const formatting = { bold: run.bold, italic: run.italic, underline: run.underline };
      common = common
        ? {
            bold: common.bold && formatting.bold,
            italic: common.italic && formatting.italic,
            underline: common.underline && formatting.underline,
          }
        : formatting;
    }
    cursor = runEnd;
  }
  return common ?? { ...EMPTY_QUICK_NOTE_FORMATTING };
}

function sliceRun(run: QuickNoteTextRun, start: number, end: number): QuickNoteTextRun | null {
  const content = run.content.slice(start, end);
  return content ? { ...run, content } : null;
}

function runsBeforeOffset(
  runs: readonly QuickNoteTextRun[],
  offset: number,
): QuickNoteTextRun[] {
  const output: QuickNoteTextRun[] = [];
  let cursor = 0;
  for (const run of runs) {
    const end = cursor + run.content.length;
    if (cursor >= offset) break;
    const slice = sliceRun(run, 0, Math.min(run.content.length, offset - cursor));
    if (slice) output.push(slice);
    cursor = end;
  }
  return output;
}

function runsAfterOffset(
  runs: readonly QuickNoteTextRun[],
  offset: number,
): QuickNoteTextRun[] {
  const output: QuickNoteTextRun[] = [];
  let cursor = 0;
  for (const run of runs) {
    const end = cursor + run.content.length;
    if (end > offset) {
      const slice = sliceRun(run, Math.max(0, offset - cursor), run.content.length);
      if (slice) output.push(slice);
    }
    cursor = end;
  }
  return output;
}

export function replaceQuickNoteRange(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  replacement: readonly QuickNoteTextRun[],
): QuickNoteTextRun[] {
  const textLength = quickNotePlainText(runs).length;
  const start = Math.max(0, Math.min(selection.start, selection.end, textLength));
  const end = Math.max(start, Math.min(Math.max(selection.start, selection.end), textLength));
  return normalizeQuickNoteRuns([
    ...runsBeforeOffset(runs, start),
    ...replacement,
    ...runsAfterOffset(runs, end),
  ]);
}

/** The start of the line holding `offset` and the end of its text, before its line break. */
function lineBounds(text: string, offset: number): { start: number; end: number } {
  const start = text.lastIndexOf("\n", offset - 1) + 1;
  const breakAt = text.indexOf("\n", offset);
  return { start, end: breakAt === -1 ? text.length : breakAt };
}

/** The heading of the line holding `offset`; a last line without characters is normal text. */
export function quickNoteHeadingAt(runs: readonly QuickNoteTextRun[], offset: number): QuickNoteHeading {
  const text = quickNotePlainText(runs);
  const lineStart = lineBounds(text, Math.max(0, Math.min(offset, text.length))).start;
  let cursor = 0;
  for (const run of runs) {
    const end = cursor + run.content.length;
    if (lineStart < end) return run.heading ?? 0;
    cursor = end;
  }
  return 0;
}

/** The heading every line of the selection shares, or null when they differ. */
export function quickNoteHeadingForSelection(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
): QuickNoteHeading | null {
  const text = quickNotePlainText(runs);
  const start = Math.min(selection.start, selection.end);
  const end = Math.max(selection.start, selection.end);
  const level = quickNoteHeadingAt(runs, start);
  for (let breakAt = text.indexOf("\n", start); breakAt !== -1 && breakAt < end; breakAt = text.indexOf("\n", breakAt + 1)) {
    if (quickNoteHeadingAt(runs, breakAt + 1) !== level) return null;
  }
  return level;
}

/** Rewrites the runs over `[start, end)` with `change`, splitting the runs at both ends. */
function mapQuickNoteRange(
  runs: readonly QuickNoteTextRun[],
  start: number,
  end: number,
  change: (run: QuickNoteTextRun) => QuickNoteTextRun,
): QuickNoteTextRun[] {
  const output: QuickNoteTextRun[] = [];
  let cursor = 0;
  for (const run of runs) {
    const runEnd = cursor + run.content.length;
    if (runEnd > start && cursor < end) {
      const middleStart = Math.max(0, start - cursor);
      const middleEnd = Math.min(run.content.length, end - cursor);
      const before = sliceRun(run, 0, middleStart);
      const middle = sliceRun(run, middleStart, middleEnd);
      const after = sliceRun(run, middleEnd, run.content.length);
      if (before) output.push(before);
      if (middle) output.push(change(middle));
      if (after) output.push(after);
    } else {
      output.push({ ...run });
    }
    cursor = runEnd;
  }
  return output;
}

/** The span of whole lines the selection touches, their line breaks included. */
function touchedLines(text: string, selection: QuickNoteSelection): { start: number; end: number } {
  const start = lineBounds(text, Math.min(selection.start, selection.end)).start;
  const end = lineBounds(text, Math.max(selection.start, selection.end)).end;
  return { start, end: Math.min(text.length, end + 1) };
}

/** Sets the heading of every line the selection touches. */
export function setQuickNoteHeading(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  level: QuickNoteHeading,
): QuickNoteTextRun[] {
  const lines = touchedLines(quickNotePlainText(runs), selection);
  return normalizeQuickNoteRuns(
    mapQuickNoteRange(runs, lines.start, lines.end, (run) => runWithHeading(run, run.content, level)),
  );
}

/** Removes bold, italic, and underline from the selection and turns the lines it touches into normal text. */
export function clearQuickNoteFormatting(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
): QuickNoteTextRun[] {
  const start = Math.min(selection.start, selection.end);
  const end = Math.max(selection.start, selection.end);
  const cleared = mapQuickNoteRange(runs, start, end, (run) => ({ ...run, ...EMPTY_QUICK_NOTE_FORMATTING }));
  return setQuickNoteHeading(cleared, selection, 0);
}

/**
 * Gives the first line of inserted runs the heading of the line they land on, as they join that line, unless that
 * line is empty, where the inserted runs keep their own headings.
 */
function adoptLineHeading(
  runs: readonly QuickNoteTextRun[],
  offset: number,
  replacement: readonly QuickNoteTextRun[],
  level: QuickNoteHeading | undefined,
): QuickNoteTextRun[] {
  const text = quickNotePlainText(runs);
  const line = lineBounds(text, Math.max(0, Math.min(offset, text.length)));
  if (level === undefined && line.start === line.end) return [...replacement];
  const lineLevel = level ?? quickNoteHeadingAt(runs, offset);
  const output: QuickNoteTextRun[] = [];
  let firstLine = true;
  for (const run of replacement) {
    if (!firstLine) {
      output.push({ ...run });
      continue;
    }
    const breakAt = run.content.indexOf("\n");
    const head = breakAt === -1 ? run.content : run.content.slice(0, breakAt + 1);
    output.push(runWithHeading(run, head, lineLevel));
    if (breakAt !== -1) {
      firstLine = false;
      const rest = run.content.slice(head.length);
      if (rest) output.push({ ...run, content: rest });
    }
  }
  return output;
}

/** Replaces the selection with pasted runs, whose first line joins the line they land on. */
export function pasteQuickNoteRuns(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  replacement: readonly QuickNoteTextRun[],
): QuickNoteTextRun[] {
  const start = Math.min(selection.start, selection.end);
  return replaceQuickNoteRange(runs, selection, adoptLineHeading(runs, start, replacement, undefined));
}

/**
 * Inserts typed text at the selection. The text joins the line at the selection start, taking its heading, or
 * `heading` when given, which an empty last line uses to carry a heading chosen before its first character.
 */
export function insertQuickNoteText(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  content: string,
  formatting: QuickNoteFormatting,
  heading?: QuickNoteHeading,
): { runs: QuickNoteTextRun[]; selection: QuickNoteSelection } {
  const start = Math.min(selection.start, selection.end);
  const level = heading ?? quickNoteHeadingAt(runs, start);
  const replacement = content ? [runWithHeading({ content, ...formatting }, content, level)] : [];
  const nextRuns = replaceQuickNoteRange(runs, selection, replacement);
  const cursor = start + content.length;
  return { runs: nextRuns, selection: { start: cursor, end: cursor } };
}

/**
 * Starts a new line at the selection. A new line left empty is normal text, so a line break at the end of a
 * heading leads into body text, while splitting a heading keeps both halves as headings.
 */
function breakQuickNoteLine(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  formatting: QuickNoteFormatting,
  heading?: QuickNoteHeading,
): { runs: QuickNoteTextRun[]; selection: QuickNoteSelection } {
  const inserted = insertQuickNoteText(runs, selection, "\n", formatting, heading);
  const text = quickNotePlainText(inserted.runs);
  const cursor = inserted.selection.start;
  const line = lineBounds(text, cursor);
  if (line.start !== line.end || quickNoteHeadingAt(inserted.runs, cursor) === 0) return inserted;
  return { runs: setQuickNoteHeading(inserted.runs, inserted.selection, 0), selection: inserted.selection };
}

export function toggleQuickNoteFormatting(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  name: QuickNoteFormattingName,
): QuickNoteTextRun[] {
  const start = Math.min(selection.start, selection.end);
  const end = Math.max(selection.start, selection.end);
  if (start === end) return normalizeQuickNoteRuns(runs);
  const active = quickNoteFormattingForSelection(runs, selection)[name];
  return normalizeQuickNoteRuns(mapQuickNoteRange(runs, start, end, (run) => ({ ...run, [name]: !active })));
}

function previousCodePointOffset(text: string, offset: number): number {
  const previous = Array.from(text.slice(0, offset)).at(-1);
  return Math.max(0, offset - (previous?.length ?? 1));
}

function nextCodePointOffset(text: string, offset: number): number {
  const next = Array.from(text.slice(offset)).at(0);
  return Math.min(text.length, offset + (next?.length ?? 1));
}

function previousWordOffset(text: string, offset: number): number {
  const before = text.slice(0, offset);
  const withoutTrailingSpace = before.replace(/\s+$/u, "");
  return Math.max(0, withoutTrailingSpace.search(/[^\s]*$/u));
}

function nextWordOffset(text: string, offset: number): number {
  const after = text.slice(offset);
  const leadingSpaceLength = after.match(/^\s*/u)?.[0].length ?? 0;
  const wordLength = after.slice(leadingSpaceLength).match(/^[^\s]*/u)?.[0].length ?? 0;
  return Math.min(text.length, offset + leadingSpaceLength + wordLength);
}

export function applyQuickNoteBeforeInput(
  runs: readonly QuickNoteTextRun[],
  selection: QuickNoteSelection,
  inputType: string,
  data: string | null,
  formatting: QuickNoteFormatting,
  heading?: QuickNoteHeading,
): { runs: QuickNoteTextRun[]; selection: QuickNoteSelection } | null {
  const text = quickNotePlainText(runs);
  const start = Math.min(selection.start, selection.end);
  const end = Math.max(selection.start, selection.end);
  if ([
    "insertText",
    "insertReplacementText",
    "insertFromDrop",
    "insertFromYank",
    "insertFromDictation",
  ].includes(inputType) && data !== null) {
    return insertQuickNoteText(runs, selection, data, formatting, heading);
  }
  if (inputType === "insertParagraph" || inputType === "insertLineBreak") {
    return breakQuickNoteLine(runs, selection, formatting, heading);
  }
  if (inputType === "deleteContentBackward") {
    const deleteStart = start === end ? previousCodePointOffset(text, start) : start;
    return insertQuickNoteText(runs, { start: deleteStart, end }, "", formatting);
  }
  if (inputType === "deleteContentForward") {
    const deleteEnd = start === end ? nextCodePointOffset(text, end) : end;
    return insertQuickNoteText(runs, { start, end: deleteEnd }, "", formatting);
  }
  if (inputType === "deleteWordBackward") {
    const deleteStart = start === end ? previousWordOffset(text, start) : start;
    return insertQuickNoteText(runs, { start: deleteStart, end }, "", formatting);
  }
  if (inputType === "deleteWordForward") {
    const deleteEnd = start === end ? nextWordOffset(text, end) : end;
    return insertQuickNoteText(runs, { start, end: deleteEnd }, "", formatting);
  }
  if (inputType === "deleteByCut" || inputType === "deleteContent") {
    return insertQuickNoteText(runs, selection, "", formatting);
  }
  return null;
}

function formattingFromElement(element: Element, inherited: QuickNoteFormatting): QuickNoteFormatting {
  const tag = element.tagName;
  const style = element.getAttribute("style")?.toLowerCase() ?? "";
  return {
    bold: inherited.bold || tag === "B" || tag === "STRONG" || /font-weight\s*:\s*(bold|[6-9]00)/u.test(style),
    italic: inherited.italic || tag === "I" || tag === "EM" || /font-style\s*:\s*italic/u.test(style),
    underline: inherited.underline || tag === "U" || /text-decoration[^:]*:\s*[^;]*underline/u.test(style),
  };
}

/** Remove the zero-width spaces that rich text editors put in empty lines, which would stay in the note unseen. */
export function withoutFillerCharacters(text: string): string {
  return text.replaceAll("\u200b", "");
}

export function quickNoteRunsFromHtml(html: string): QuickNoteTextRun[] {
  const document = new DOMParser().parseFromString(html, "text/html");
  const output: QuickNoteTextRun[] = [];
  const ignored = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "SVG", "IMG", "VIDEO", "AUDIO"]);
  const blocks = new Set(["DIV", "P", "LI", "H1", "H2", "H3", "H4", "H5", "H6", "BLOCKQUOTE"]);
  const headings = new Map<string, QuickNoteHeading>([["H1", 1], ["H2", 2]]);

  function append(content: string, formatting: QuickNoteFormatting, heading: QuickNoteHeading): void {
    if (content) output.push(runWithHeading({ content, ...formatting }, content, heading));
  }

  function visit(node: Node, formatting: QuickNoteFormatting, heading: QuickNoteHeading): void {
    if (node.nodeType === Node.TEXT_NODE) {
      append(node.textContent ?? "", formatting, heading);
      return;
    }
    if (!(node instanceof Element) || ignored.has(node.tagName)) return;
    if (node.tagName === "BR") {
      append("\n", formatting, heading);
      return;
    }
    const nextFormatting = formattingFromElement(node, formatting);
    const nextHeading = headings.get(node.tagName) ?? heading;
    const block = blocks.has(node.tagName);
    if (block && output.length > 0 && !quickNotePlainText(output).endsWith("\n")) append("\n", formatting, heading);
    for (const child of node.childNodes) visit(child, nextFormatting, nextHeading);
    if (block && output.length > 0 && !quickNotePlainText(output).endsWith("\n")) append("\n", formatting, nextHeading);
  }

  for (const child of document.body.childNodes) visit(child, EMPTY_QUICK_NOTE_FORMATTING, 0);
  // A filler character marks an empty line until here, so its line break is kept.
  const normalized = normalizeQuickNoteRuns(output.map((run) => ({ ...run, content: withoutFillerCharacters(run.content) })));
  const text = quickNotePlainText(normalized).replace(/\n+$/u, "");
  if (!text) return [];
  return replaceQuickNoteRange(normalized, { start: text.length, end: quickNotePlainText(normalized).length }, []);
}

export function quickNoteBodyWithinLimit(runs: readonly QuickNoteTextRun[]): boolean {
  return quickNoteCharacterCount(runs) <= QUICK_NOTE_BODY_MAX_CHARS;
}

export function reconcileQuickNotePlainText(
  runs: readonly QuickNoteTextRun[],
  nextText: string,
): QuickNoteTextRun[] {
  const current = quickNotePlainText(runs);
  if (current === nextText) return normalizeQuickNoteRuns(runs);
  let prefix = 0;
  while (prefix < current.length && prefix < nextText.length && current[prefix] === nextText[prefix]) {
    prefix += 1;
  }
  let currentSuffix = current.length;
  let nextSuffix = nextText.length;
  while (
    currentSuffix > prefix
    && nextSuffix > prefix
    && current[currentSuffix - 1] === nextText[nextSuffix - 1]
  ) {
    currentSuffix -= 1;
    nextSuffix -= 1;
  }
  const formatting = quickNoteFormattingAt(runs, prefix);
  const content = nextText.slice(prefix, nextSuffix);
  return replaceQuickNoteRange(
    runs,
    { start: prefix, end: currentSuffix },
    content ? [runWithHeading({ content, ...formatting }, content, quickNoteHeadingAt(runs, prefix))] : [],
  );
}
