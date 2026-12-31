import {
  getMusicAttentionTracks,
  removeMusicAttentionTracks,
  useFoundMusicFiles,
} from "$lib/api/music-library";
import type { LocalizedError } from "$lib/i18n/user-errors";
import { localizedMusicError } from "$lib/music/user-errors";
import type { MusicAttentionTrack } from "./contracts";

/** Tracks that one read asks for. */
const PAGE_SIZE = 500;
/** Tracks that one change names, below the limit of the native library. */
const CHANGE_SIZE = 5_000;

export interface MusicAttentionApi {
  tracks: typeof getMusicAttentionTracks;
  remove: typeof removeMusicAttentionTracks;
  useFoundFiles: typeof useFoundMusicFiles;
}

export type MusicAttentionLoad =
  | { phase: "idle" }
  | { phase: "loading"; token: symbol }
  | { phase: "failed"; error: LocalizedError };

export type MusicAttentionAction =
  | { phase: "idle" }
  /** The user asked to remove these tracks and has not confirmed yet. */
  | { phase: "confirming"; itemIds: readonly string[] }
  | { phase: "working"; kind: "remove" | "use-found-files"; token: symbol }
  | { phase: "failed"; error: LocalizedError };

/** Tracks shown under one heading. */
export interface MusicAttentionGroup {
  id: string;
  /** `found` holds tracks whose file was found in another place, whatever their source. */
  kind: "found" | "local" | "online";
  /** The source of the tracks, or null for tracks that belong to none and for `found`. */
  collectionId: string | null;
  name: string | null;
  tracks: MusicAttentionTrack[];
}

/** Groups tracks by what the user can do: found files first, then one group for each source. */
export function groupMusicAttentionTracks(tracks: readonly MusicAttentionTrack[]): MusicAttentionGroup[] {
  const found: MusicAttentionGroup = { id: "found", kind: "found", collectionId: null, name: null, tracks: [] };
  const sources = new Map<string, MusicAttentionGroup>();
  for (const track of tracks) {
    if (track.foundPath !== null) {
      found.tracks.push(track);
      continue;
    }
    const kind = track.sourceKind === "local-file" ? "local" : "online";
    const id = `${kind}:${track.collectionId ?? ""}`;
    let group = sources.get(id);
    if (!group) {
      group = { id, kind, collectionId: track.collectionId, name: track.collectionName, tracks: [] };
      sources.set(id, group);
    }
    group.tracks.push(track);
  }
  return found.tracks.length > 0 ? [found, ...sources.values()] : [...sources.values()];
}

/** Names of the playlists that hold any of these tracks, in the order they appear. */
export function musicAttentionPlaylistNames(
  tracks: readonly MusicAttentionTrack[],
  itemIds: Iterable<string>,
): string[] {
  const wanted = new Set(itemIds);
  return [...new Set(tracks.flatMap((track) => wanted.has(track.itemId) ? track.playlistNames : []))];
}

/** Owns the tracks that cannot play here, which of them are selected, and what happens to them. */
export class MusicAttentionController {
  /** Every track that cannot play here, or null before the first read ends. */
  tracks = $state.raw<MusicAttentionTrack[] | null>(null);
  selectedIds = $state.raw<ReadonlySet<string>>(new Set());
  load = $state.raw<MusicAttentionLoad>({ phase: "idle" });
  action = $state.raw<MusicAttentionAction>({ phase: "idle" });

  constructor(
    private readonly api: MusicAttentionApi = {
      tracks: getMusicAttentionTracks,
      remove: removeMusicAttentionTracks,
      useFoundFiles: useFoundMusicFiles,
    },
    private readonly now: () => number = Date.now,
  ) {}

  get working(): boolean {
    return this.action.phase === "working";
  }

  /** Forgets everything, for another vault or a closed dialog. Late results are dropped. */
  reset(): void {
    this.tracks = null;
    this.selectedIds = new Set();
    this.load = { phase: "idle" };
    this.action = { phase: "idle" };
  }

  /** Reads all tracks again and keeps the ones on screen until the read ends. */
  async refresh(): Promise<boolean> {
    const token = Symbol("music-attention-load");
    this.load = { phase: "loading", token };
    try {
      const tracks: MusicAttentionTrack[] = [];
      for (;;) {
        const page = await this.api.tracks(tracks.length, PAGE_SIZE);
        if (!this.isLoading(token)) return false;
        tracks.push(...page);
        if (page.length < PAGE_SIZE) break;
      }
      const present = new Set(tracks.map((track) => track.itemId));
      this.tracks = tracks;
      this.select([...this.selectedIds].filter((id) => present.has(id)));
      this.load = { phase: "idle" };
      return true;
    } catch (error) {
      if (!this.isLoading(token)) return false;
      this.load = { phase: "failed", error: localizedMusicError(error, "music.errors.attentionLoadFailed") };
      return false;
    }
  }

  /** Replaces the selection. A question about the previous selection is withdrawn. */
  select(itemIds: Iterable<string>): void {
    this.selectedIds = new Set(itemIds);
    if (this.action.phase === "confirming" || this.action.phase === "failed") this.action = { phase: "idle" };
  }

  /** Selects or clears several tracks and leaves the others as they are. */
  setSelected(itemIds: Iterable<string>, selected: boolean): void {
    const next = new Set(this.selectedIds);
    for (const id of itemIds) {
      if (selected) next.add(id);
      else next.delete(id);
    }
    this.select(next);
  }

  /** Asks the user to confirm that these tracks leave the library. */
  askRemoval(itemIds: Iterable<string>): void {
    const ids = [...itemIds];
    if (this.working || ids.length === 0) return;
    this.action = { phase: "confirming", itemIds: ids };
  }

  cancelRemoval(): void {
    if (this.action.phase === "confirming") this.action = { phase: "idle" };
  }

  /** Removes the tracks that the user was asked about. */
  async confirmRemoval(): Promise<boolean> {
    if (this.action.phase !== "confirming") return false;
    return this.change("remove", this.action.itemIds);
  }

  /** Continues these tracks with the files that were found for them. Tracks without one are left out. */
  async useFoundFiles(itemIds: Iterable<string>): Promise<boolean> {
    const wanted = new Set(itemIds);
    const ids = (this.tracks ?? []).flatMap((track) =>
      track.foundPath !== null && wanted.has(track.itemId) ? [track.itemId] : []);
    if (this.working || ids.length === 0) return false;
    return this.change("use-found-files", ids);
  }

  private async change(kind: "remove" | "use-found-files", itemIds: readonly string[]): Promise<boolean> {
    const token = Symbol("music-attention-change");
    this.action = { phase: "working", kind, token };
    const isCurrent = (): boolean => this.action.phase === "working" && this.action.token === token;
    try {
      for (let start = 0; start < itemIds.length; start += CHANGE_SIZE) {
        const request = { itemIds: itemIds.slice(start, start + CHANGE_SIZE), requestedAtMs: this.now() };
        await (kind === "remove" ? this.api.remove(request) : this.api.useFoundFiles(request));
        if (!isCurrent()) return false;
      }
      // The next read brings back a track that could not change.
      const changed = new Set(itemIds);
      this.tracks = this.tracks?.filter((track) => !changed.has(track.itemId)) ?? null;
      this.selectedIds = new Set([...this.selectedIds].filter((id) => !changed.has(id)));
      this.action = { phase: "idle" };
      return true;
    } catch (error) {
      if (!isCurrent()) return false;
      this.action = {
        phase: "failed",
        error: localizedMusicError(
          error,
          kind === "remove" ? "music.errors.attentionRemoveFailed" : "music.errors.foundFilesFailed",
        ),
      };
      return false;
    }
  }

  private isLoading(token: symbol): boolean {
    return this.load.phase === "loading" && this.load.token === token;
  }
}

export const createMusicAttentionController = (): MusicAttentionController => new MusicAttentionController();
