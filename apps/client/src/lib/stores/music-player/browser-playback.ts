import type { PlaybackSnapshot, PlaybackStatus } from "$lib/music/playback";

/** The snapshot the Music surfaces render. */
interface MusicPresentation {
  snapshot: PlaybackSnapshot;
}

type BrowserProgress = Pick<PlaybackSnapshot, "status" | "positionMs" | "durationMs" | "error">;

const NO_BROWSER_PROGRESS: BrowserProgress = { status: "idle", positionMs: 0, durationMs: null, error: null };

/**
 * What the browser decoder of this window is doing, kept apart from the presented snapshot.
 *
 * A native snapshot can replace the presented status before the decoder has reported its own, so
 * reports to the session read this state; otherwise an ended or failed track could be lost. Every
 * decoder change is also shown at once. Volume and rate belong to the session and are read from
 * the presentation.
 */
export class MusicBrowserPlayback {
  private progress: BrowserProgress = NO_BROWSER_PROGRESS;

  constructor(private readonly presentation: MusicPresentation) {}

  get snapshot(): PlaybackSnapshot {
    const { volume, rate } = this.presentation.snapshot;
    return { ...this.progress, volume, rate };
  }

  set snapshot(next: PlaybackSnapshot) {
    const { status, positionMs, durationMs, error } = next;
    this.progress = { status, positionMs, durationMs, error };
    this.presentation.snapshot = next;
  }

  get status(): PlaybackStatus {
    return this.progress.status;
  }

  /** Forgets a stopped decoder without changing what is shown, which may be another backend. */
  clear(): void {
    this.progress = NO_BROWSER_PROGRESS;
  }
}
