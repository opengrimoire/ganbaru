import type { MusicHostedMediaController } from "./hosted-media-controller";
import type { MusicArtworkTrack, MusicTrackArtworkLoader } from "./track-artwork-contracts";

/** How long the previous cover stays while the cover of the next track loads. */
export const PREVIOUS_ARTWORK_LOADING_LIMIT_MS = 1_500;
/** How long the previous cover stays over a new one that never reports that it loaded. */
export const PREVIOUS_ARTWORK_SWAP_LIMIT_MS = 600;
/** Time for a loaded image to paint before the previous cover goes. */
const ARTWORK_PAINT_MS = 80;

/** One load of a local track; `key` changes with every new load, even of the same file. */
export interface MusicArtworkSubject extends MusicArtworkTrack {
  key: string;
}

/** The cover the player presents, with the previous one kept on top until the new one paints. */
export type MusicArtworkPresentation =
  | { phase: "none" }
  | { phase: "loading"; subject: MusicArtworkSubject; attempt: number; previousUrl: string | null }
  | { phase: "settled"; subject: MusicArtworkSubject; attempt: number; url: string | null; previousUrl: string | null };

export const NO_MUSIC_ARTWORK: MusicArtworkPresentation = { phase: "none" };

/** One repeated load covers a hosted image that was released or refused once. */
const MAX_ARTWORK_ATTEMPTS = 2;

/** The cover to show for the current track, which is still the previous one while the new one loads. */
export function presentedArtworkUrl(artwork: MusicArtworkPresentation): string | null {
  switch (artwork.phase) {
    case "none": return null;
    case "loading": return artwork.previousUrl;
    case "settled": return artwork.url;
  }
}

/** The previous cover that stays on top until the current one paints, if any. */
export function previousArtworkUrl(artwork: MusicArtworkPresentation): string | null {
  return artwork.phase === "none" ? null : artwork.previousUrl;
}

interface MusicArtworkPresenterOptions {
  state: { artwork: MusicArtworkPresentation };
  hostedMedia: MusicHostedMediaController;
  load: MusicTrackArtworkLoader;
}

export interface MusicArtworkPresenter {
  /** Presents the cover of a track, or clears the artwork when the player shows none. */
  present(subject: MusicArtworkSubject | null): void;
  /** Handles the presented image finishing its load in any surface. */
  imageLoaded(): void;
  /** Handles the presented image failing to load in any surface. */
  imageFailed(): void;
}

/** Owns the cover transition between tracks; every path ends with the previous cover gone. */
export function createMusicArtworkPresenter(options: MusicArtworkPresenterOptions): MusicArtworkPresenter {
  const { state, hostedMedia } = options;
  let limitTimer: ReturnType<typeof setTimeout> | null = null;
  let paintTimer: ReturnType<typeof setTimeout> | null = null;

  function clearTimers(): void {
    if (limitTimer !== null) clearTimeout(limitTimer);
    if (paintTimer !== null) clearTimeout(paintTimer);
    limitTimer = null;
    paintTimer = null;
  }

  function set(artwork: MusicArtworkPresentation): void {
    clearTimers();
    state.artwork = artwork;
    if (artwork.phase !== "none" && artwork.previousUrl !== null) {
      limitTimer = setTimeout(
        dropPrevious,
        artwork.phase === "loading" ? PREVIOUS_ARTWORK_LOADING_LIMIT_MS : PREVIOUS_ARTWORK_SWAP_LIMIT_MS,
      );
    }
  }

  function dropPrevious(): void {
    const artwork = state.artwork;
    if (artwork.phase === "none" || artwork.previousUrl === null) return;
    set({ ...artwork, previousUrl: null });
    hostedMedia.syncRetention();
  }

  function isLoading(subject: MusicArtworkSubject, attempt: number): boolean {
    const artwork = state.artwork;
    return artwork.phase === "loading" && artwork.subject.key === subject.key && artwork.attempt === attempt;
  }

  function settle(subject: MusicArtworkSubject, attempt: number, url: string | null): void {
    const artwork = state.artwork;
    if (artwork.phase !== "loading" || !isLoading(subject, attempt)) return;
    // An image that keeps its URL does not load again, so nothing would end the transition later.
    const previousUrl = url === null || url === artwork.previousUrl ? null : artwork.previousUrl;
    set({ phase: "settled", subject, attempt, url, previousUrl });
  }

  function load(subject: MusicArtworkSubject, attempt: number, previousUrl: string | null): void {
    set({ phase: "loading", subject, attempt, previousUrl });
    void hostedMedia.host(
      (generation) => options.load(subject, generation),
      (url) => settle(subject, attempt, url),
    ).catch((error: unknown) => {
      console.error("Unable to load the cover of the playing track.", error);
      settle(subject, attempt, null);
      hostedMedia.syncRetention();
    });
  }

  function present(subject: MusicArtworkSubject | null): void {
    const artwork = state.artwork;
    if (!subject) {
      if (artwork.phase === "none") return;
      set(NO_MUSIC_ARTWORK);
      hostedMedia.syncRetention();
      return;
    }
    if (artwork.phase !== "none" && artwork.subject.key === subject.key) return;
    load(subject, 1, presentedArtworkUrl(artwork));
  }

  function imageLoaded(): void {
    const artwork = state.artwork;
    if (artwork.phase !== "settled" || artwork.previousUrl === null || paintTimer !== null) return;
    // The limit timer stays armed, because a hidden window never runs animation frames.
    paintTimer = setTimeout(() => {
      requestAnimationFrame(() => {
        if (state.artwork === artwork) dropPrevious();
      });
    }, ARTWORK_PAINT_MS);
  }

  function imageFailed(): void {
    const artwork = state.artwork;
    if (artwork.phase === "loading") {
      dropPrevious();
    } else if (artwork.phase === "settled" && artwork.url !== null) {
      if (artwork.attempt < MAX_ARTWORK_ATTEMPTS) load(artwork.subject, artwork.attempt + 1, null);
      else {
        set({ ...artwork, url: null, previousUrl: null });
        hostedMedia.syncRetention();
      }
    }
  }

  return { present, imageLoaded, imageFailed };
}
