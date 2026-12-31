import {
  completeMusicAssignmentDrafts,
  musicAssignmentDraftsEqual,
  persistedMusicAssignmentDrafts,
} from "$lib/music/assignment-draft";
import type { MusicContextAssignmentDraft } from "$lib/music/context-assignment";
import type { MusicPlaylistSummary } from "$lib/music/library/contracts";
import { getMusicContextAssignments, getMusicPlaylistSummaries } from "$lib/music/platform-library";
import type { EventDefaultMusicOwner } from "$lib/projects/event-defaults";

/** The most playlists one read returns, which the pickers list whole. */
const PLAYLIST_LIMIT = 500;

/**
 * The playlists new events get per Focus phase. A read carries its token, so a late answer never replaces a newer one,
 * and the saved assignments stay known while they are read again.
 */
type MusicRead =
  | { phase: "idle"; saved: null }
  | { phase: "loading"; token: number; saved: MusicContextAssignmentDraft[] | null }
  | { phase: "loaded"; saved: MusicContextAssignmentDraft[] }
  | { phase: "failed"; saved: MusicContextAssignmentDraft[] | null; error: string };

export type EventDefaultMusic = ReturnType<typeof createEventDefaultMusic>;

/** The draft of an owner's default music, with the reads behind it. */
export function createEventDefaultMusic(options: { available: boolean; owner: () => EventDefaultMusicOwner }) {
  let assignments = $state.raw<MusicContextAssignmentDraft[]>(completeMusicAssignmentDrafts([]));
  let playlists = $state.raw<MusicPlaylistSummary[]>([]);
  let read = $state.raw<MusicRead>({ phase: "idle", saved: null });
  let lastToken = 0;

  const dirty = $derived(read.saved !== null && !musicAssignmentDraftsEqual(assignments, read.saved));

  /** Reads the saved assignments and the playlists to choose from; either can fail alone, and Retry reads both again. */
  async function load(): Promise<void> {
    if (!options.available) return;
    const token = ++lastToken;
    read = { phase: "loading", token, saved: read.saved };
    const owner = options.owner();
    const [savedResult, playlistsResult] = await Promise.allSettled([
      getMusicContextAssignments(owner.kind, owner.id),
      getMusicPlaylistSummaries(Date.now(), 0, PLAYLIST_LIMIT),
    ]);
    if (read.phase !== "loading" || read.token !== token) return;
    const keptEdits = dirty;
    let saved = read.saved;
    if (savedResult.status === "fulfilled") {
      saved = completeMusicAssignmentDrafts(savedResult.value);
      if (!keptEdits) assignments = saved;
    }
    if (playlistsResult.status === "fulfilled") playlists = playlistsResult.value;
    const failures = [savedResult, playlistsResult]
      .filter((result): result is PromiseRejectedResult => result.status === "rejected")
      .map((result) => result.reason instanceof Error ? result.reason.message : String(result.reason));
    read = failures.length > 0
      ? { phase: "failed", saved, error: failures.join(" ") }
      : { phase: "loaded", saved: saved ?? completeMusicAssignmentDrafts([]) };
  }

  return {
    available: options.available,
    get assignments(): MusicContextAssignmentDraft[] {
      return assignments;
    },
    get playlists(): MusicPlaylistSummary[] {
      return playlists;
    },
    get loading(): boolean {
      return read.phase === "loading";
    },
    get error(): string | null {
      return read.phase === "failed" ? read.error : null;
    },
    /** Whether the saved assignments are known, so the draft can be edited. */
    get ready(): boolean {
      return read.saved !== null;
    },
    /** Whether the owner has music saved, as opposed to none at all. */
    get hasSaved(): boolean {
      return read.saved !== null && persistedMusicAssignmentDrafts(read.saved).length > 0;
    },
    get dirty(): boolean {
      return dirty;
    },
    load,
    change(next: MusicContextAssignmentDraft[]): void {
      assignments = next;
    },
    discard(): void {
      if (read.saved) assignments = read.saved;
    },
    /** Records that `saved` is stored, which also ends a read that started before the save. */
    markSaved(saved: MusicContextAssignmentDraft[]): void {
      lastToken += 1;
      read = { phase: "loaded", saved };
    },
    /** Ignores the answer of a read in flight, once its editor closes. */
    stop(): void {
      lastToken += 1;
      if (read.phase === "loading") read = read.saved ? { phase: "loaded", saved: read.saved } : { phase: "idle", saved: null };
    },
  };
}
