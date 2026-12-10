/**
 * Cross-component launcher for opening one Quick note, such as from a reminder notification.
 *
 * The shell that hosts the Quick notes panel shows it when a request arrives, and the panel opens the requested note
 * once it is mounted. Each request carries its own token, so a panel that consumes an older request cannot clear a
 * newer one.
 */

/** A request to show Quick notes with one note open. */
export interface QuickNoteOpenRequest {
  readonly token: symbol;
  readonly noteId: string;
}

class QuickNotesLauncherStore {
  request = $state<QuickNoteOpenRequest | null>(null);

  /** Requests that Quick notes show with this note open, replacing any request not yet consumed. */
  openNote(noteId: string): void {
    this.request = { token: Symbol("quick note open"), noteId };
  }

  /** Marks a request handled, unless a newer one replaced it. */
  consume(request: QuickNoteOpenRequest): void {
    if (this.request?.token === request.token) this.request = null;
  }
}

const quickNotesLauncher = new QuickNotesLauncherStore();

/** Returns the shared Quick notes launcher. */
export function getQuickNotesLauncher(): QuickNotesLauncherStore {
  return quickNotesLauncher;
}
