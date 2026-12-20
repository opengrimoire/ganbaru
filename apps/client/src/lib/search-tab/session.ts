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
  open(
    sessionId: string,
    places: readonly SearchClientPlace[],
    weights: readonly SearchPlaceWeight[],
    untitled: string,
  ): Promise<void>;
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

/** What a session reads when it opens: the latest client places, place weights, and the name of untitled notes. */
export interface SearchSessionSources {
  places(): readonly SearchClientPlace[];
  weights(): readonly SearchPlaceWeight[];
  untitled(): string;
}

/**
 * Where a session stands with the backend. The opening request is kept so every caller waits on the same one, and
 * `stale` marks places that changed after the open read them.
 */
type SessionPhase =
  | { type: "closed" }
  | { type: "opening"; request: Promise<void>; stale: boolean }
  | { type: "open" }
  | { type: "disposed" };

/**
 * One search tab's backend session. It opens on the first search, reopens once when the backend evicted it, and
 * sends place changes as they come, including those made while it was opening.
 */
export class SearchSession {
  readonly #id: string;
  readonly #sources: SearchSessionSources;
  readonly #api: SearchSessionApi;
  #phase: SessionPhase = { type: "closed" };
  /** The place update being sent, which a search waits for so it never answers from the places before it. */
  #update: Promise<void> | null = null;

  constructor(id: string, sources: SearchSessionSources, api: SearchSessionApi = SEARCH_SESSION_API) {
    this.#id = id;
    this.#sources = sources;
    this.#api = api;
  }

  /** Open the session now, so the first search does not wait on reading the vault. */
  prepare(): Promise<void> {
    return this.#ensureOpen();
  }

  #isOpening(request: Promise<void>): boolean {
    return this.#phase.type === "opening" && this.#phase.request === request;
  }

  /** Send the places that changed while `request` opened the session, until none changed during a send. */
  async #catchUp(request: Promise<void>): Promise<void> {
    while (this.#phase.type === "opening" && this.#phase.request === request && this.#phase.stale) {
      this.#phase = { ...this.#phase, stale: false };
      await this.#api.update(this.#id, this.#sources.places());
    }
  }

  #ensureOpen(): Promise<void> {
    const phase = this.#phase;
    if (phase.type === "open") return Promise.resolve();
    if (phase.type === "opening") return phase.request;
    if (phase.type === "disposed") return Promise.reject(new Error("search session closed"));
    const sources = this.#sources;
    const request: Promise<void> = this.#api
      .open(this.#id, sources.places(), sources.weights(), sources.untitled())
      .then(() => this.#catchUp(request))
      .then(
        () => {
          if (this.#isOpening(request)) this.#phase = { type: "open" };
          // Disposed while opening: the backend session exists now, so close it here.
          else if (this.#phase.type === "disposed") this.#closeQuietly();
        },
        (error: unknown) => {
          if (this.#isOpening(request)) this.#phase = { type: "closed" };
          throw error;
        },
      );
    this.#phase = { type: "opening", request, stale: false };
    return request;
  }

  #forgetEvicted(): void {
    if (this.#phase.type === "open") this.#phase = { type: "closed" };
  }

  /** Search, reopening the session once when the backend no longer has it. */
  async search(request: SearchQuery): Promise<SearchResults> {
    await this.#ensureOpen();
    // A failed update leaves the earlier places, which still answer, and updatePlaces reports the failure.
    if (this.#update) await this.#update.catch(() => undefined);
    try {
      return await this.#api.query(this.#id, request);
    } catch (error) {
      if (!this.#api.isMissing(error)) throw error;
      this.#forgetEvicted();
      await this.#ensureOpen();
      return this.#api.query(this.#id, request);
    }
  }

  /**
   * Send changed client places. A session still opening sends them once it has opened, and a closed one reads them
   * when it opens. A search started meanwhile waits for the update.
   */
  updatePlaces(): Promise<void> {
    if (this.#phase.type === "opening") {
      this.#phase = { ...this.#phase, stale: true };
      return Promise.resolve();
    }
    if (this.#phase.type !== "open") return Promise.resolve();
    const update: Promise<void> = this.#api.update(this.#id, this.#sources.places())
      .catch((error: unknown) => {
        if (!this.#api.isMissing(error)) throw error;
        this.#forgetEvicted();
      })
      .finally(() => {
        if (this.#update === update) this.#update = null;
      });
    this.#update = update;
    return update;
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
