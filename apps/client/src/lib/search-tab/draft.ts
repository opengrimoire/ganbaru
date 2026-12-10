import { SEARCH_PLACE_KINDS, type SearchPlaceKind, type SearchResult } from "$lib/api/navigation-search";

/** A place the search runs inside, with the title its breadcrumb shows. */
export interface SearchScope {
  key: string;
  title: string;
}

/**
 * A row the search tab lists: a place it found, something to create from the typed text, or an open tab, listed when
 * the strip has no room to show them all.
 */
export type SearchTabRow =
  | { type: "place"; key: string; result: SearchResult }
  | { type: "create"; key: string; create: SearchCreate }
  | { type: "tab"; key: string; tabId: string };

/** A search the draft waits on. `token` tells its answer apart from those of earlier searches. */
export interface SearchDraftRequest {
  token: number;
  query: string;
  scope: string | null;
}

/** A failed search, kept until the next one answers. */
export interface SearchDraftFailure {
  token: number;
  error: unknown;
}

/** The search tab's draft while the person types: one state, changed only by the functions below. */
export interface SearchDraftState {
  query: string;
  /** Places the search runs inside, outermost first. */
  scopes: readonly SearchScope[];
  /** Rows of the latest answered search. */
  rows: readonly SearchTabRow[];
  /** Whether any search has answered yet. */
  answered: boolean;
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

function innermostScope(scopes: readonly SearchScope[]): string | null {
  return scopes.at(-1)?.key ?? null;
}

function search(state: SearchDraftState, changes: Partial<SearchDraftState>): SearchDraftStep {
  const next = { ...state, ...changes };
  const request = { token: state.lastToken + 1, query: next.query, scope: innermostScope(next.scopes) };
  return { state: { ...next, pending: request, queuedPick: null, lastToken: request.token }, request };
}

/** A new draft, searching for the places shown before anything is typed. */
export function openSearchDraft(): SearchDraftStep {
  return search({
    query: "",
    scopes: [],
    rows: [],
    answered: false,
    pending: null,
    failure: null,
    highlight: 0,
    queuedPick: null,
    lastToken: 0,
  }, {});
}

/** Search for new text. */
export function setDraftQuery(state: SearchDraftState, query: string): SearchDraftStep {
  return query === state.query ? { state } : search(state, { query });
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

/**
 * The row highlighted when rows arrive: the first, unless no place matched and only something to create is listed, so
 * Enter after a typo never creates a project or note.
 */
function firstHighlight(rows: readonly SearchTabRow[]): number {
  return rows[0]?.type === "create" ? -1 : 0;
}

function resolvePick(state: SearchDraftState, index: number | null): number | undefined {
  const target = index ?? state.highlight;
  return target >= 0 && target < state.rows.length ? target : undefined;
}

/**
 * Take the answer to a search. An answer to an older search is ignored. A scope that no longer exists is left, and the
 * search runs again outside it.
 */
export function answerDraftSearch(
  state: SearchDraftState,
  token: number,
  rows: readonly SearchTabRow[],
  scopeMissing: boolean,
): SearchDraftStep {
  if (state.pending?.token !== token) return { state };
  if (scopeMissing && state.scopes.length > 0) return search(state, { scopes: state.scopes.slice(0, -1) });
  const queued = state.queuedPick;
  const next: SearchDraftState = {
    ...state,
    rows,
    answered: true,
    pending: null,
    failure: null,
    highlight: firstHighlight(rows),
    queuedPick: null,
  };
  const pick = queued ? resolvePick(next, queued.index) : undefined;
  return pick === undefined ? { state: next } : { state: next, pick };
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

/** Highlight the first or last row. */
export function edgeDraftHighlight(state: SearchDraftState, edge: "first" | "last"): SearchDraftStep {
  if (state.rows.length === 0) return { state };
  return { state: { ...state, highlight: edge === "first" ? 0 : state.rows.length - 1 } };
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

/** Whether a row is a place that holds others, which the search can run inside. */
export function rowHasChildren(row: SearchTabRow | undefined): row is Extract<SearchTabRow, { type: "place" }> {
  return row?.type === "place" && row.result.hasChildren;
}

/** Search inside the highlighted place, or the place at `index`, when it holds others. */
export function scopeDraftIn(state: SearchDraftState, index: number | null = null): SearchDraftStep {
  const row = state.rows[index ?? state.highlight];
  if (state.pending || !rowHasChildren(row)) return { state };
  return search(state, { query: "", scopes: [...state.scopes, { key: row.result.key, title: row.result.title }] });
}

/** Leave the innermost scope, keeping the text. */
export function scopeDraftOut(state: SearchDraftState): SearchDraftStep {
  if (state.scopes.length === 0) return { state };
  return search(state, { scopes: state.scopes.slice(0, -1) });
}

/** Leave every scope from `depth` inward, as a breadcrumb click does. */
export function scopeDraftTo(state: SearchDraftState, depth: number): SearchDraftStep {
  if (depth < 0 || depth >= state.scopes.length) return { state };
  return search(state, { scopes: state.scopes.slice(0, depth) });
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

/** How many recent places lead the rows before anything is typed, ahead of the app's kinds. */
export const SEARCH_DRAFT_RECENT_LIMIT = 6;

/**
 * The rows shown before anything is typed outside a scope: the most used places, then each kind of the app that is not
 * already among them, so a new vault still lists where to go. `tabIds` lists open tabs after them, for when the strip
 * has no room to show every tab.
 */
export function browseRows(
  recent: readonly SearchResult[],
  kinds: readonly SearchResult[],
  tabIds: readonly string[] = [],
): SearchTabRow[] {
  const shown = recent.slice(0, SEARCH_DRAFT_RECENT_LIMIT);
  const keys = new Set(shown.map((result) => result.key));
  const places = [...shown, ...kinds.filter((kind) => !keys.has(kind.key))].map(placeRow);
  return [...places, ...tabIds.map((tabId): SearchTabRow => ({ type: "tab", key: `tab:${tabId}`, tabId }))];
}

/** A row for a search result. */
export function placeRow(result: SearchResult): SearchTabRow {
  return { type: "place", key: result.key, result };
}

/** Something the search tab creates from the typed text, inside the place it searches. */
export type SearchCreate =
  | { type: "project"; name: string; groupId: string | null }
  | { type: "page"; title: string; parent: { kind: "project" | "folder" | "page"; id: string } };

/** Split a place key into its kind and id, or return null for a key the index does not make. */
function parsePlaceKey(key: string): { kind: SearchPlaceKind; id: string } | null {
  const colon = key.indexOf(":");
  if (colon <= 0) return null;
  const kind = key.slice(0, colon);
  const id = key.slice(colon + 1);
  const known = SEARCH_PLACE_KINDS.find((candidate) => candidate === kind);
  return known && id ? { kind: known, id } : null;
}

/**
 * The create rows listed after the results of a typed search: a project at the top or inside a group, and a note
 * inside a project, folder, or note. A channel or kind holds nothing the search tab can create.
 */
export function createRows(query: string, scope: string | null): SearchTabRow[] {
  const text = query.trim();
  if (!text) return [];
  const place = scope === null ? null : parsePlaceKey(scope);
  if (scope !== null && place === null) return [];
  const create = searchCreate(text, place);
  // The text is part of the key, so a failure shown for one text does not carry over to the next.
  return create ? [{ type: "create", key: `create:${create.type}:${text}`, create }] : [];
}

function searchCreate(text: string, scope: { kind: SearchPlaceKind; id: string } | null): SearchCreate | null {
  if (scope === null) return { type: "project", name: text, groupId: null };
  switch (scope.kind) {
    case "group":
      return { type: "project", name: text, groupId: scope.id };
    case "project":
    case "folder":
    case "page":
      return { type: "page", title: text, parent: { kind: scope.kind, id: scope.id } };
    case "kind":
    case "channel":
      return null;
  }
}
