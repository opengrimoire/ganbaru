/**
 * Sends a changing state to the music session one send at a time without losing the latest one.
 *
 * A request made while a send is in flight is folded into one follow-up send of the state at that moment. Browser
 * playback uses it so a terminal state such as an ended track always reaches the session even when it arrives right
 * after a progress report, and the volume uses it so a held key does not queue one command per step. A send that fails
 * or finds no connection stays unsent until the next request or `retry`, because a terminal state is followed by no
 * further request of its own.
 */
export class LatestStateSender {
  private active: Promise<void> | null = null;
  private pending = false;
  private unsent = false;

  constructor(
    /** Resolves whether the state was sent. */
    private readonly send: () => Promise<boolean>,
    private readonly reportError: (error: unknown) => void,
  ) {}

  /** Sends the current state, resolving once it, or a newer state, has been sent or could not be. */
  request(): Promise<void> {
    if (this.active) {
      this.pending = true;
      return this.active;
    }
    this.active = this.drain();
    return this.active;
  }

  /** Sends the current state again only when the last one did not reach the session. */
  retry(): Promise<void> {
    return this.unsent && !this.active ? this.request() : Promise.resolve();
  }

  /** Forgets a failed send of a source that is no longer loaded. */
  discard(): void {
    this.unsent = false;
  }

  private async drain(): Promise<void> {
    try {
      do {
        this.pending = false;
        this.unsent = true;
        try {
          this.unsent = !await this.send();
        } catch (error) {
          this.reportError(error);
        }
      } while (this.pending);
    } finally {
      this.active = null;
    }
  }
}
