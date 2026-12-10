import {
  closeSearchSession,
  isMissingSearchSession,
  openSearchSession,
  querySearchSession,
  updateSearchSession,
  type SearchClientPlace,
  type SearchPlaceWeight,
  type SearchQuery,
  type SearchResults,
} from "$lib/api/navigation-search";

/** The backend calls a search session makes, replaceable in tests. */
export interface SearchSessionApi {
  open(sessionId: string, places: readonly SearchClientPlace[], weights: readonly SearchPlaceWeight[]): Promise<void>;
  update(sessionId: string, places: readonly SearchClientPlace[]): Promise<void>;
  query(sessionId: string, request: SearchQuery): Promise<SearchResults>;
  close(sessionId: string): Promise<void>;
  isMissing(error: unknown): boolean;
}

export const SEARCH_SESSION_API: SearchSessionApi = {
  open: openSearchSession,
  update: updateSearchSession,
  query: querySearchSession,
  close: closeSearchSession,
  isMissing: isMissingSearchSession,
};

/** What a session reads when it opens: the latest client places and place weights. */
export interface SearchSessionSources {
  places(): readonly SearchClientPlace[];
  weights(): readonly SearchPlaceWeight[];
}

/** Where a session stands with the backend. The opening request is kept so every caller waits on the same one. */
type SessionPhase =
  | { type: "closed" }
  | { type: "opening"; request: Promise<void> }
  | { type: "open" }
  | { type: "disposed" };

/**
 * One search tab's backend session. It opens on the first search, reopens once when the backend evicted it, and
 * sends place changes only while it is open, since opening reads the latest places anyway.
 */
export class SearchSession {
  readonly #id: string;
  readonly #sources: SearchSessionSources;
  readonly #api: SearchSessionApi;
  #phase: SessionPhase = { type: "closed" };

  constructor(id: string, sources: SearchSessionSources, api: SearchSessionApi = SEARCH_SESSION_API) {
    this.#id = id;
    this.#sources = sources;
    this.#api = api;
  }

  /** Open the session now, so the first search does not wait on reading the vault. */
  prepare(): Promise<void> {
    return this.#ensureOpen();
  }

  #ensureOpen(): Promise<void> {
    const phase = this.#phase;
    if (phase.type === "open") return Promise.resolve();
    if (phase.type === "opening") return phase.request;
    if (phase.type === "disposed") return Promise.reject(new Error("search session closed"));
    const request = this.#api.open(this.#id, this.#sources.places(), this.#sources.weights()).then(
      () => {
        if (this.#phase.type === "opening" && this.#phase.request === request) this.#phase = { type: "open" };
        // Disposed while opening: the backend session exists now, so close it here.
        else if (this.#phase.type === "disposed") this.#closeQuietly();
      },
      (error: unknown) => {
        if (this.#phase.type === "opening" && this.#phase.request === request) this.#phase = { type: "closed" };
        throw error;
      },
    );
    this.#phase = { type: "opening", request };
    return request;
  }

  #forgetEvicted(): void {
    if (this.#phase.type === "open") this.#phase = { type: "closed" };
  }

  /** Search, reopening the session once when the backend no longer has it. */
  async search(request: SearchQuery): Promise<SearchResults> {
    await this.#ensureOpen();
    try {
      return await this.#api.query(this.#id, request);
    } catch (error) {
      if (!this.#api.isMissing(error)) throw error;
      this.#forgetEvicted();
      await this.#ensureOpen();
      return this.#api.query(this.#id, request);
    }
  }

  /** Send changed client places to an open session; a session that is not open reads them when it opens. */
  async updatePlaces(): Promise<void> {
    if (this.#phase.type !== "open") return;
    try {
      await this.#api.update(this.#id, this.#sources.places());
    } catch (error) {
      if (!this.#api.isMissing(error)) throw error;
      this.#forgetEvicted();
    }
  }

  #closeQuietly(): void {
    this.#api.close(this.#id).catch((error: unknown) => {
      console.warn("Failed to close a search session:", error);
    });
  }

  /** Close the session for good. A session still opening closes once it has opened. */
  dispose(): void {
    const wasOpen = this.#phase.type === "open";
    this.#phase = { type: "disposed" };
    if (wasOpen) this.#closeQuietly();
  }
}
