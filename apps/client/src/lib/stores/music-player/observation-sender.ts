/**
 * Sends browser playback observations one at a time without losing the latest one.
 *
 * A request made while a send is in flight is folded into one follow-up send of the state at that
 * moment, so a terminal state such as an ended track always reaches the session even when it
 * arrives right after a progress report. A failed send is reported and stays unsent until the next
 * request or `retry`, because a terminal state is followed by no further request of its own.
 */
export class MusicObservationSender {
  private active: Promise<void> | null = null;
  private pending = false;
  private unsent = false;

  constructor(
    private readonly send: () => Promise<void>,
    private readonly reportError: (error: unknown) => void,
  ) {}

  /** Sends the current state, resolving once it, or a newer state, has been sent or has failed. */
  request(): Promise<void> {
    if (this.active) {
      this.pending = true;
      return this.active;
    }
    this.active = this.drain();
    return this.active;
  }

  /** Sends the current state again only when the last send failed. */
  retry(): Promise<void> {
    return this.unsent && !this.active ? this.request() : Promise.resolve();
  }

  /** Forgets a failed send of a source that is no longer loaded. */
  discard(): void {
    this.unsent = false;
  }

  private async drain(): Promise<void> {
    do {
      this.pending = false;
      try {
        await this.send();
        this.unsent = false;
      } catch (error) {
        this.unsent = true;
        this.reportError(error);
      }
    } while (this.pending);
    this.active = null;
  }
}
