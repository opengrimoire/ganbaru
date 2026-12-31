/**
 * Place a builder view shows: in Sources a source browser node id, or `null` for all sources; in Playlists a playlist
 * id, or `null` for the list of playlists.
 */
export type MusicSourceLocation = string | null;

/** Back and forward history of the places in one view, like a file browser's. */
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

/**
 * The history without the places that are gone, so a step never lands on one. The top level and the current place stay,
 * and repeated neighbors that a removal leaves become one.
 */
export function existingMusicSourceHistory(
  history: MusicSourceHistory,
  exists: (location: string) => boolean,
): MusicSourceHistory {
  const entries: MusicSourceLocation[] = [];
  let index = 0;
  history.entries.forEach((location, position) => {
    const current = position === history.index;
    if (!current && location !== null && !exists(location)) return;
    if (entries.length === 0 || entries[entries.length - 1] !== location) entries.push(location);
    if (current) index = entries.length - 1;
  });
  return { entries, index };
}

/** Moves one step back or forward, staying put at either end. */
export function stepMusicSourceHistory(history: MusicSourceHistory, direction: -1 | 1): MusicSourceHistory {
  const index = history.index + direction;
  if (index < 0 || index >= history.entries.length) return history;
  return { entries: history.entries, index };
}
