import { emit, listen } from "@tauri-apps/api/event";

/** What a key pressed on the break screen does to the music. */
export type BreakMusicAction = "toggle-play" | "volume-up" | "volume-down";

/** A key press on the break screen, from its main surface or from the blocker of another display. */
export interface BreakScreenKeyPress {
  code: string;
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  repeat: boolean;
}

/** The part of the music player that the break screen keys use. */
export interface BreakMusicPlayer {
  togglePlay: () => Promise<void>;
  adjustVolume: (delta: number) => Promise<void>;
}

const BREAK_MUSIC_ACTION_EVENT = "focus-break-music-action";
const BREAK_MUSIC_VOLUME_STEP = 0.05;

/** The music action of a key: Space pauses or resumes once per press, and a held Up or Down keeps changing the volume. */
export function breakMusicActionForKey(press: BreakScreenKeyPress): BreakMusicAction | null {
  if (press.ctrlKey || press.metaKey || press.shiftKey) return null;
  if (press.code === "Space") return press.repeat ? null : "toggle-play";
  if (press.key === "ArrowUp") return "volume-up";
  if (press.key === "ArrowDown") return "volume-down";
  return null;
}

/** Asks the main window, which holds the music player, to apply `action`. */
export function requestBreakMusicAction(action: BreakMusicAction): void {
  emit(BREAK_MUSIC_ACTION_EVENT, action).catch((error: unknown) => {
    console.warn("Failed to send a music action from the break screen:", error);
  });
}

function applyBreakMusicAction(player: BreakMusicPlayer, action: unknown): Promise<void> {
  switch (action) {
    case "toggle-play":
      return player.togglePlay();
    case "volume-up":
      return player.adjustVolume(BREAK_MUSIC_VOLUME_STEP);
    case "volume-down":
      return player.adjustVolume(-BREAK_MUSIC_VOLUME_STEP);
    default:
      return Promise.reject(new Error("Unknown break screen music action"));
  }
}

/**
 * Applies the music actions of the break screen to `player`. Only one window may listen, or each action applies twice.
 *
 * @returns Stops listening.
 */
export function followBreakMusicActions(player: BreakMusicPlayer): () => void {
  let stopped = false;
  let unlisten: (() => void) | null = null;
  listen<unknown>(BREAK_MUSIC_ACTION_EVENT, (event) => {
    if (stopped) return;
    applyBreakMusicAction(player, event.payload).catch((error: unknown) => {
      console.warn("Failed to apply a music action from the break screen:", error);
    });
  }).then((stop) => {
    if (stopped) stop();
    else unlisten = stop;
  }).catch((error: unknown) => {
    console.error("Failed to listen for break screen music actions:", error);
  });
  return () => {
    stopped = true;
    unlisten?.();
  };
}
