import { saveMusicItemSkipRanges } from "$lib/api/music-library";
import { translate } from "$lib/i18n/translator.svelte";
import type { MusicBuilderInspectorController } from "$lib/music/builder/inspector.svelte";
import type { MusicInspectorDetail, MusicSkipRange } from "$lib/music/library/contracts";
import {
  addMusicPart,
  beginMusicPartAt,
  endMusicPartAt,
  joinKeptParts,
  keptMusicParts,
  moveMusicPartEdge,
  skippedMusicParts,
  MUSIC_KEPT_PART_LIMIT,
  type MusicKeptPart,
  type MusicPartEdge,
} from "$lib/music/builder/skip-parts";
import { musicErrorMessage } from "$lib/music/user-errors";

/** Waits this long after a change, so a run of small moves is saved once. */
const SAVE_DELAY_MS = 500;

export interface MusicSkipPartsEditorOptions {
  itemId: string;
  parts: readonly MusicSkipRange[];
  /** Stores the skipped parts of the item. */
  save: (itemId: string, parts: readonly MusicSkipRange[]) => Promise<void>;
  /** Turns a failed save into the message a person sees. */
  errorMessage: (cause: unknown) => string;
}

/** Edits which parts of one track play. The track stores what it skips, which saves as it changes. */
export class MusicSkipPartsEditor {
  /** The skipped parts in the order they are reached. */
  parts = $state.raw<readonly MusicSkipRange[]>([]);
  /** Whether the last change was refused because the track already keeps the most parts. */
  full = $state(false);
  /** The message of the last save when it failed. */
  saveError = $state<string | null>(null);

  /** Whether the parts changed since the editor opened. */
  get changed(): boolean { return this.parts !== this.options.parts; }

  readonly itemId: string;
  private readonly options: MusicSkipPartsEditorOptions;
  private savedParts: readonly MusicSkipRange[];
  private saveTimer: ReturnType<typeof setTimeout> | null = null;
  private saveTask: Promise<boolean> | null = null;

  constructor(options: MusicSkipPartsEditorOptions) {
    this.options = options;
    this.itemId = options.itemId;
    this.parts = options.parts;
    this.savedParts = options.parts;
  }

  /** The parts that play, in order. */
  kept(durationMs: number): readonly MusicKeptPart[] {
    return keptMusicParts(this.parts, durationMs);
  }

  /** Begins a kept part at a position. */
  beginAt(positionMs: number, durationMs: number): void {
    const kept = this.kept(durationMs);
    this.keep(kept, beginMusicPartAt(kept, positionMs, durationMs));
  }

  /**
   * Keeps the skipped sound after a position as one more part.
   *
   * @returns The new part, or null when there is nothing to add or the track already keeps the most parts.
   */
  addAfter(positionMs: number, durationMs: number): MusicKeptPart | null {
    const kept = this.kept(durationMs);
    const addition = addMusicPart(kept, positionMs, durationMs);
    this.full = addition !== null && kept.length >= MUSIC_KEPT_PART_LIMIT;
    if (!addition || this.full) return null;
    this.keep(kept, addition.kept);
    return addition.added;
  }

  /** Ends a kept part at a position. */
  endAt(positionMs: number, durationMs: number): void {
    const kept = this.kept(durationMs);
    this.keep(kept, endMusicPartAt(kept, positionMs, durationMs));
  }

  /** Moves an edge of a kept part. Two parts that meet become one. */
  move(index: number, edge: MusicPartEdge, targetMs: number, durationMs: number): void {
    const kept = this.kept(durationMs);
    this.keep(kept, joinKeptParts(moveMusicPartEdge(kept, index, edge, targetMs, durationMs)));
  }

  /** Skips a kept part. Without any part left, the whole track plays. */
  remove(index: number, durationMs: number): void {
    const kept = this.kept(durationMs);
    this.keep(kept, kept.filter((_, position) => position !== index));
  }

  /** Saves the changes that wait, and resolves whether everything is stored. */
  flush(): Promise<boolean> {
    if (this.saveTimer !== null) clearTimeout(this.saveTimer);
    this.saveTimer = null;
    if (!this.saveTask) {
      const task = this.saveChanges().finally(() => {
        if (this.saveTask === task) this.saveTask = null;
      });
      this.saveTask = task;
    }
    return this.saveTask;
  }

  /**
   * Saves what waits before the editor closes.
   *
   * @returns Whether to close: after a failed save the editor stays open once, so its message is seen.
   */
  async finish(): Promise<boolean> {
    const warned = this.saveError !== null;
    return await this.flush() || warned;
  }

  /** Saves what waits after the editor is gone, reporting a failure where one can still be seen. */
  async saveDetached(report: (message: string) => void): Promise<void> {
    if (!await this.flush() && this.saveError) report(this.saveError);
  }

  private keep(before: readonly MusicKeptPart[], after: readonly MusicKeptPart[]): void {
    if (after === before) return;
    this.full = false;
    this.parts = skippedMusicParts(after);
    if (this.saveTimer !== null) clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => { void this.flush(); }, SAVE_DELAY_MS);
  }

  /** Saves until the stored parts are the shown ones, since a person can go on editing during a save. */
  private async saveChanges(): Promise<boolean> {
    while (this.savedParts !== this.parts) {
      const parts = this.parts;
      try {
        await this.options.save(this.itemId, parts);
        this.savedParts = parts;
        this.saveError = null;
      } catch (cause) {
        this.saveError = this.options.errorMessage(cause);
        return false;
      }
    }
    return true;
  }
}

/** Edits the parts of a loaded track, and keeps the builder's copy of the track current. */
export function editMusicSkipParts(
  detail: MusicInspectorDetail,
  inspector: Pick<MusicBuilderInspectorController, "setSkipRanges">,
): MusicSkipPartsEditor {
  return new MusicSkipPartsEditor({
    itemId: detail.item.id,
    parts: detail.skipRanges,
    save: async (itemId, parts) => {
      const saved = await saveMusicItemSkipRanges(itemId, parts);
      inspector.setSkipRanges(saved.itemId, saved.skipRanges);
    },
    errorMessage: (cause) => musicErrorMessage(cause, translate("music.errors.trackSettingsSaveFailed")),
  });
}
