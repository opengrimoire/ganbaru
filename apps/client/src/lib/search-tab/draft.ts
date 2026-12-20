import type { SearchResult } from "$lib/api/navigation-search";

/** A row the search tab lists: a place it found, or an open tab, listed when the strip has no room to show them all. */
export type SearchTabRow =
  | { type: "place"; key: string; result: SearchResult }
  | { type: "tab"; key: string; tabId: string };

/** A search the draft waits on. `token` tells its answer apart from those of earlier searches. */
export interface SearchDraftRequest {
  token: number;
  query: string;
}

/** A failed search, kept until the next one answers. */
export interface SearchDraftFailure {
  token: number;
  error: unknown;
}

/** The search tab's draft while the person types: one state, changed only by the functions below. */
export interface SearchDraftState {
  query: string;
  /**
   * Whether the last edit added text at the end, so the top pick may complete it inline. Deleting text turns it off,
   * as a browser's address bar does, so Backspace removes what the person typed instead of the completion.
   */
  completes: boolean;
  /** Rows of the latest answered search. */
  rows: readonly SearchTabRow[];
  /** The text whose answer `rows` holds, or null until a search answers. */
  answeredQuery: string | null;
  /** The search still waiting for its answer; the rows stay those of the previous search until it answers. */
  pending: SearchDraftRequest | null;
  failure: SearchDraftFailure | null;
  /** Index of the highlighted row, or -1 when none is, so Enter does nothing until a key or the pointer picks one. */
  highlight: number;
  /** A pick made while a search was pending, which applies to that search's rows once they arrive. */
  queuedPick: { index: number | null } | null;
  lastToken: number;
}

/** A draft change, with the search to run and the row to pick when the change calls for them. */
export interface SearchDraftStep {
  state: SearchDraftState;
  request?: SearchDraftRequest;
  /** Index of the row to pick now. */
  pick?: number;
}

function search(state: SearchDraftState, changes: Partial<SearchDraftState>): SearchDraftStep {
  const next = { ...state, ...changes };
  const request = { token: state.lastToken + 1, query: next.query };
  return { state: { ...next, pending: request, queuedPick: null, lastToken: request.token }, request };
}

/**
 * The row highlighted when rows arrive: the top pick of typed text, or none before anything is typed, so Enter in a
 * fresh field goes nowhere until a key or the pointer picks a row.
 */
function initialHighlight(query: string): number {
  return query.trim() === "" ? -1 : 0;
}

/** A new draft with nothing typed yet. */
export function openSearchDraft(): SearchDraftStep {
  return search({
    query: "",
    completes: false,
    rows: [],
    answeredQuery: null,
    pending: null,
    failure: null,
    highlight: initialHighlight(""),
    queuedPick: null,
    lastToken: 0,
  }, {});
}

/** Search for new text. */
export function setDraftQuery(state: SearchDraftState, query: string): SearchDraftStep {
  if (query === state.query) return { state };
  const completes = query.length > state.query.length && query.startsWith(state.query);
  return search(state, { query, completes });
}

/** Search again after a failure. */
export function retryDraftSearch(state: SearchDraftState): SearchDraftStep {
  return search(state, {});
}

/** Search again for the same text after the places changed, keeping a pick that waits for the rows. */
export function refreshDraftSearch(state: SearchDraftState): SearchDraftStep {
  const step = search(state, {});
  return { ...step, state: { ...step.state, queuedPick: state.queuedPick } };
}

function resolvePick(state: SearchDraftState, index: number | null): number | undefined {
  const target = index ?? state.highlight;
  return target >= 0 && target < state.rows.length ? target : undefined;
}

/** Take the answer to a search, highlighting the top pick of typed text. An answer to an older search is ignored. */
export function answerDraftSearch(
  state: SearchDraftState,
  token: number,
  rows: readonly SearchTabRow[],
): SearchDraftStep {
  if (state.pending?.token !== token) return { state };
  const queued = state.queuedPick;
  const next: SearchDraftState = {
    ...state,
    rows,
    answeredQuery: state.query,
    pending: null,
    failure: null,
    highlight: initialHighlight(state.query),
    queuedPick: null,
  };
  const pick = queued ? resolvePick(next, queued.index) : undefined;
  return pick === undefined ? { state: next } : { state: next, pick };
}

/**
 * Whether the latest answer found nothing for typed text. It holds while the next search is pending, so the list keeps
 * saying so until that search answers.
 */
export function draftFoundNothing(state: SearchDraftState): boolean {
  return state.rows.length === 0 && state.answeredQuery !== null && state.answeredQuery.trim() !== "";
}

/** Record that a search failed. A failure of an older search is ignored. */
export function failDraftSearch(state: SearchDraftState, token: number, error: unknown): SearchDraftStep {
  if (state.pending?.token !== token) return { state };
  return { state: { ...state, pending: null, failure: { token, error }, queuedPick: null } };
}

/** Move the highlight, wrapping around the rows. With none highlighted, it starts from the first or last row. */
export function moveDraftHighlight(state: SearchDraftState, step: 1 | -1): SearchDraftStep {
  const count = state.rows.length;
  if (count === 0) return { state };
  if (state.highlight < 0) return { state: { ...state, highlight: step === 1 ? 0 : count - 1 } };
  return { state: { ...state, highlight: (state.highlight + step + count) % count } };
}

/** Highlight a row, as the pointer does. */
export function setDraftHighlight(state: SearchDraftState, index: number): SearchDraftStep {
  if (index < 0 || index >= state.rows.length || index === state.highlight) return { state };
  return { state: { ...state, highlight: index } };
}

/**
 * Pick the highlighted row, or the row at `index`. While a search is pending the pick waits for its rows, so a key
 * pressed right after typing picks from what was typed.
 */
export function pickDraftRow(state: SearchDraftState, index: number | null): SearchDraftStep {
  if (state.pending) return { state: { ...state, queuedPick: { index } } };
  const pick = resolvePick(state, index);
  return pick === undefined ? { state } : { state, pick };
}

/** Whether `title` starts with `prefix`, ignoring case and accents. */
function startsLike(title: string, prefix: string): boolean {
  return title.slice(0, prefix.length).localeCompare(prefix, undefined, { sensitivity: "base" }) === 0;
}

/** Marks before the first letter or digit of a title, such as the one before a channel's name. */
const LEADING_MARKS = /^[^\p{L}\p{N}]+(?=[\p{L}\p{N}])/u;

/**
 * The text that completes the query inline: the rest of the top pick's title when the title starts with what was
 * typed, with or without the marks before its first word. While a search is pending, the top pick shown still completes
 * text it starts with, so typing along a name never blinks. There is none after a deletion, or once the highlight moved
 * off the top pick.
 */
export function draftCompletion(state: SearchDraftState): string {
  if (!state.completes || state.highlight !== 0 || state.query.trim() === "") return "";
  const row = state.rows[0];
  if (row?.type !== "place") return "";
  const { title } = row.result;
  const name = [title, title.replace(LEADING_MARKS, "")].find((candidate) => startsLike(candidate, state.query));
  return name?.slice(state.query.length) ?? "";
}

/** Take the inline completion into the query, keeping the top pick highlighted while the search runs again. */
export function completeDraftQuery(state: SearchDraftState): SearchDraftStep {
  const completion = draftCompletion(state);
  if (completion === "") return { state };
  return search(state, { query: state.query + completion, completes: false });
}

/** A place's title cut into the parts the search matched and the parts between them. */
export interface HighlightSegment {
  text: string;
  match: boolean;
}

/**
 * Cut a title at the matched ranges, which count UTF-16 code units like JavaScript strings. Ranges out of order,
 * overlapping, or past the end are clamped, so a stale answer never breaks the title.
 */
export function highlightSegments(title: string, ranges: readonly (readonly [number, number])[]): HighlightSegment[] {
  const segments: HighlightSegment[] = [];
  let cursor = 0;
  for (const [rawStart, rawEnd] of ranges) {
    const start = Math.max(cursor, Math.min(rawStart, title.length));
    const end = Math.min(Math.max(rawEnd, start), title.length);
    if (end <= start) continue;
    if (start > cursor) segments.push({ text: title.slice(cursor, start), match: false });
    segments.push({ text: title.slice(start, end), match: true });
    cursor = end;
  }
  if (cursor < title.length || segments.length === 0) segments.push({ text: title.slice(cursor), match: false });
  return segments;
}

/** Rows for the open tabs `tabIds` names, listed before anything is typed while the strip cannot show every tab. */
export function tabRows(tabIds: readonly string[]): SearchTabRow[] {
  return tabIds.map((tabId): SearchTabRow => ({ type: "tab", key: `tab:${tabId}`, tabId }));
}

/** A row for a search result. */
export function placeRow(result: SearchResult): SearchTabRow {
  return { type: "place", key: result.key, result };
}
