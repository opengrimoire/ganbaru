/** Folder the Sources view shows: a source browser node id, or `null` for all sources. */
export type MusicSourceLocation = string | null;

/** Back and forward history of Sources locations, like a file browser's. */
export interface MusicSourceHistory {
  readonly entries: readonly MusicSourceLocation[];
  readonly index: number;
}

/** History that starts at all sources, with nothing to go back or forward to. */
export function createMusicSourceHistory(location: MusicSourceLocation = null): MusicSourceHistory {
  return { entries: [location], index: 0 };
}

/** The location the history points at. */
export function currentMusicSourceLocation(history: MusicSourceHistory): MusicSourceLocation {
  return history.entries[history.index] ?? null;
}

/** Records a visit, dropping any forward entries; visiting the current location changes nothing. */
export function visitMusicSourceLocation(history: MusicSourceHistory, location: MusicSourceLocation): MusicSourceHistory {
  if (currentMusicSourceLocation(history) === location) return history;
  const entries = [...history.entries.slice(0, history.index + 1), location];
  return { entries, index: entries.length - 1 };
}

export function canGoBackInMusicSources(history: MusicSourceHistory): boolean {
  return history.index > 0;
}

export function canGoForwardInMusicSources(history: MusicSourceHistory): boolean {
  return history.index < history.entries.length - 1;
}

/** Moves one step back or forward, staying put at either end. */
export function stepMusicSourceHistory(history: MusicSourceHistory, direction: -1 | 1): MusicSourceHistory {
  const index = history.index + direction;
  if (index < 0 || index >= history.entries.length) return history;
  return { entries: history.entries, index };
}
