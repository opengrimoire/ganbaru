import type { SearchPlaceWeight, SearchResult, SearchResults, SearchQuery } from "$lib/api/navigation-search";
import {
  answerDraftSearch,
  completeDraftQuery,
  draftCompletion,
  failDraftSearch,
  moveDraftHighlight,
  openSearchDraft,
  pickDraftRow,
  refreshDraftSearch,
  retryDraftSearch,
  setDraftHighlight,
  setDraftQuery,
  type SearchDraftRequest,
  type SearchDraftState,
  type SearchDraftStep,
} from "./draft";
import { searchTabKeyAction, type SearchTabFieldState, type SearchTabKey } from "./keys";

/** Most results one search lists: past the best few, typing another word finds a place sooner than reading on. */
export const SEARCH_DRAFT_RESULT_LIMIT = 10;
/** Most recent places listed before anything is typed. */
export const SEARCH_DRAFT_RECENT_LIMIT = 8;

/** What the draft needs from the search tab around it. */
export interface SearchDraftHost {
  search(request: SearchQuery): Promise<SearchResults>;
  /** Places picked before after typing text like this. */
  boosts(query: string): readonly SearchPlaceWeight[];
  /** Keys of the places picked before, newest first. The first ones that still exist show before anything is typed. */
  recents(): readonly string[];
  /**
   * Open a picked place, with the text typed before picking it. It rejects when the place could not be opened, and it
   * opens nothing once `isCurrent` turns false, which happens when the draft closes or another pick takes over.
   */
  open(result: SearchResult, typed: string, isCurrent: () => boolean): Promise<void>;
  /** Close the search tab. */
  close(): void;
}

/** Where opening a picked place stands. The key tells which place a failure belongs to. */
export type SearchDraftOpening =
  | { type: "idle" }
  | { type: "opening"; key: string; token: symbol }
  | { type: "failed"; key: string; error: unknown };

/** Runs one search tab's draft: its searches, keys, and the place it opens. */
export class SearchDraftController {
  state = $state.raw<SearchDraftState>(openSearchDraft().state);
  opening = $state.raw<SearchDraftOpening>({ type: "idle" });
  /** The rest of the top pick's title, shown after the typed text and taken with Tab. */
  readonly completion = $derived(draftCompletion(this.state));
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
    const browsing = request.query.trim() === "";
    const recents = browsing ? this.#host.recents() : [];
    if (browsing && recents.length === 0) {
      this.#apply(answerDraftSearch(this.state, request.token, []));
      return;
    }
    try {
      const answer = await this.#host.search(browsing
        ? { query: "", boosts: [], recents, limit: SEARCH_DRAFT_RECENT_LIMIT }
        : { query: request.query, boosts: this.#host.boosts(request.query), limit: SEARCH_DRAFT_RESULT_LIMIT });
      this.#apply(answerDraftSearch(this.state, request.token, answer.results));
    } catch (error) {
      this.#apply(failDraftSearch(this.state, request.token, error));
    }
  }

  #pick(index: number): void {
    const result = this.state.rows[index];
    if (!result || this.opening.type === "opening") return;
    const typed = this.state.query;
    const token = Symbol(result.key);
    const isCurrent = () => !this.#disposed && this.opening.type === "opening" && this.opening.token === token;
    this.opening = { type: "opening", key: result.key, token };
    this.#host.open(result, typed, isCurrent).then(
      () => {
        if (!isCurrent()) return;
        this.opening = { type: "idle" };
        this.#host.close();
      },
      (error: unknown) => {
        if (!isCurrent()) return;
        this.opening = { type: "failed", key: result.key, error };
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

  /** Take the inline completion into the text. */
  complete(): void {
    this.#apply(completeDraftQuery(this.state));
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

  /** Handle a key pressed in the field; returns whether the draft used it. */
  handleKey(event: SearchTabKey, field: Omit<SearchTabFieldState, "query" | "completion">): boolean {
    const action = searchTabKeyAction(event, {
      ...field,
      query: this.state.query,
      completion: this.completion !== "",
    });
    switch (action.type) {
      case "none":
        return false;
      case "hold":
        return true;
      case "move":
        this.#apply(moveDraftHighlight(this.state, action.step));
        return true;
      case "pick":
        this.pick(null);
        return true;
      case "complete":
        this.complete();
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
