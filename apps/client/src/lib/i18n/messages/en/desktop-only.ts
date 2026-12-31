import { benchmark } from "./benchmark";
import { diagnostics } from "./diagnostics";
import { dictationShortcut } from "./dictation-shortcut";
import { musicPlayback } from "./music-playback";
import { musicPlaylistRead } from "./music-playlist-read";
import { musicTabScene } from "./music-tab-scene";
import { shortcutList } from "./shortcut-list";

/** Texts of the surfaces only desktop builds hold. */
export const desktopOnly = {
  benchmark,
  diagnostics,
  dictationShortcut,
  musicPlayback,
  musicPlaylistRead,
  musicTabScene,
  shortcutList,
} as const;
