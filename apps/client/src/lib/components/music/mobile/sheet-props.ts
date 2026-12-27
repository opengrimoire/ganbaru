import type MusicSoundscapeControl from "../soundscape/MusicSoundscapeControl.svelte";
import type { MusicBuilderInitialAction } from "$lib/music/builder/loader";

/** What the Music panel hands to the phone player page. */
export interface MusicMobileSheetProps {
  /** Whether the playlist builder covers the player, which leaves the sheet inert. */
  builderOpen: boolean;
  onOpenBuilder: (action: MusicBuilderInitialAction | null) => void;
  onRemoveQueueSnooze: (index: number) => Promise<void>;
  firstUseNeedsFolder: boolean;
  firstUseFolderChoosing: boolean;
  firstUseFolderError: string | null;
  onChooseFirstUseFolder: () => void;
  savedQueueUnavailable: boolean;
  savedQueueOfflineSubset: boolean;
  /** The sheet element, which takes focus and keeps Tab inside it. */
  panel?: HTMLElement | null;
  soundscapeControl?: ReturnType<typeof MusicSoundscapeControl> | null;
}
