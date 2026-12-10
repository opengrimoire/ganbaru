import type { SearchPlaceWeight, SearchResult, SearchResults, SearchQuery } from "$lib/api/navigation-search";
import {
  answerDraftSearch,
  browseRows,
  createRows,
  edgeDraftHighlight,
  failDraftSearch,
  moveDraftHighlight,
  openSearchDraft,
  pickDraftRow,
  refreshDraftSearch,
  rowHasChildren,
  placeRow,
  retryDraftSearch,
  scopeDraftIn,
  scopeDraftOut,
  scopeDraftTo,
  setDraftHighlight,
  setDraftQuery,
  type SearchCreate,
  type SearchDraftRequest,
  type SearchDraftState,
  type SearchDraftStep,
} from "./draft";
import { searchTabKeyAction, type SearchTabFieldState, type SearchTabKey } from "./keys";

/** Most results one search asks for. */
export const SEARCH_DRAFT_RESULT_LIMIT = 40;

/** What the draft needs from the search tab around it. */
export interface SearchDraftHost {
  search(request: SearchQuery): Promise<SearchResults>;
  /** Places picked before after typing text like this. */
  boosts(query: string): readonly SearchPlaceWeight[];
  /** The app's kinds as results, listed before anything is typed. */
  kindResults(): readonly SearchResult[];
  /** Open tabs to list before anything is typed, or none while the strip shows every tab. */
  listedTabIds(): readonly string[];
  /**
   * Open a picked place, with the text typed before picking it. It rejects when the place could not be opened, and it
   * opens nothing once `isCurrent` turns false, which happens when the draft closes or another pick takes over.
   */
  open(result: SearchResult, typed: string, isCurrent: () => boolean): Promise<void>;
  /** Create something from the typed text and open it, with the same rules as `open`. */
  create(create: SearchCreate, isCurrent: () => boolean): Promise<void>;
  activateTab(tabId: string): void;
  /** Close the search tab. */
  close(): void;
}

/** Where opening a picked place stands. The key tells which place a failure belongs to. */
export type SearchDraftOpening =
  | { type: "idle" }
  | { type: "opening"; key: string; token: symbol }
  | { type: "failed"; key: string; error: unknown };

function holdsOthers(result: SearchResult): boolean {
  return result.kind === "group" || result.kind === "folder";
}

/** Runs one search tab's draft: its searches, keys, and the place it opens. */
export class SearchDraftController {
  state = $state.raw<SearchDraftState>(openSearchDraft().state);
  opening = $state.raw<SearchDraftOpening>({ type: "idle" });
  readonly #host: SearchDraftHost;
  #disposed = false;

  constructor(host: SearchDraftHost) {
    this.#host = host;
    this.#apply(openSearchDraft());
  }

  #apply(step: SearchDraftStep): void {
    if (this.#disposed) return;
    this.state = step.state;
    if (step.request) void this.#search(step.request);
    if (step.pick !== undefined) this.#pick(step.pick);
  }

  async #search(request: SearchDraftRequest): Promise<void> {
    try {
      const answer = await this.#host.search({
        query: request.query,
        scope: request.scope,
        boosts: this.#host.boosts(request.query),
        limit: SEARCH_DRAFT_RESULT_LIMIT,
      });
      const browsing = request.query.trim() === "" && request.scope === null;
      const rows = browsing
        ? browseRows(answer.results, this.#host.kindResults(), this.#host.listedTabIds())
        : [...answer.results.map(placeRow), ...createRows(request.query, request.scope)];
      this.#apply(answerDraftSearch(this.state, request.token, rows, answer.scopeMissing));
    } catch (error) {
      this.#apply(failDraftSearch(this.state, request.token, error));
    }
  }

  #pick(index: number): void {
    const row = this.state.rows[index];
    if (!row || this.opening.type === "opening") return;
    if (row.type === "tab") {
      this.#host.activateTab(row.tabId);
      this.#host.close();
      return;
    }
    if (row.type === "create") {
      const create = row.create;
      this.#run(row.key, (isCurrent) => this.#host.create(create, isCurrent));
      return;
    }
    if (holdsOthers(row.result)) {
      this.#apply(scopeDraftIn(this.state, index));
      return;
    }
    const { result } = row;
    const typed = this.state.query;
    this.#run(row.key, (isCurrent) => this.#host.open(result, typed, isCurrent));
  }

  /** Run an open or create for the row with `key`, closing the draft when it succeeds while still the latest. */
  #run(key: string, work: (isCurrent: () => boolean) => Promise<void>): void {
    const token = Symbol(key);
    const isCurrent = () => !this.#disposed && this.opening.type === "opening" && this.opening.token === token;
    this.opening = { type: "opening", key, token };
    work(isCurrent).then(
      () => {
        if (!isCurrent()) return;
        this.opening = { type: "idle" };
        this.#host.close();
      },
      (error: unknown) => {
        if (!isCurrent()) return;
        this.opening = { type: "failed", key, error };
      },
    );
  }

  setQuery(query: string): void {
    this.#apply(setDraftQuery(this.state, query));
  }

  retry(): void {
    this.#apply(retryDraftSearch(this.state));
  }

  /** Search again for the same text, once the places it searches changed. */
  refresh(): void {
    this.#apply(refreshDraftSearch(this.state));
  }

  highlight(index: number): void {
    this.#apply(setDraftHighlight(this.state, index));
  }

  pick(index: number | null): void {
    this.#apply(pickDraftRow(this.state, index));
  }

  /** Try opening the place that failed to open again. */
  retryOpen(): void {
    const failed = this.opening;
    if (failed.type !== "failed") return;
    const index = this.state.rows.findIndex((row) => row.key === failed.key);
    this.opening = { type: "idle" };
    if (index >= 0) this.#pick(index);
  }

  dismissOpenFailure(): void {
    if (this.opening.type === "failed") this.opening = { type: "idle" };
  }

  scopeIn(index: number | null = null): void {
    this.#apply(scopeDraftIn(this.state, index));
  }

  scopeTo(depth: number): void {
    this.#apply(scopeDraftTo(this.state, depth));
  }

  /** Handle a key pressed in the field; returns whether the draft used it. */
  handleKey(event: SearchTabKey, field: Omit<SearchTabFieldState, "query" | "scoped" | "highlightHasChildren">): boolean {
    const highlighted = this.state.rows[this.state.highlight];
    const action = searchTabKeyAction(event, {
      ...field,
      query: this.state.query,
      scoped: this.state.scopes.length > 0,
      highlightHasChildren: rowHasChildren(highlighted),
    });
    switch (action.type) {
      case "none":
        return false;
      case "hold":
        return true;
      case "move":
        this.#apply(moveDraftHighlight(this.state, action.step));
        return true;
      case "edge":
        this.#apply(edgeDraftHighlight(this.state, action.edge));
        return true;
      case "pick":
        this.pick(action.index);
        return true;
      case "scope-in":
        this.scopeIn();
        return true;
      case "scope-out":
        this.#apply(scopeDraftOut(this.state));
        return true;
      case "clear":
        this.setQuery("");
        return true;
      case "close":
        this.#host.close();
        return true;
    }
  }

  /** Stop taking answers and opening places, once the search tab is gone. */
  dispose(): void {
    this.#disposed = true;
  }
}
