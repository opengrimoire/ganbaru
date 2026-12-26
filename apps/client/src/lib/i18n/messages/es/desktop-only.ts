import { benchmark } from "./benchmark";
import { diagnostics } from "./diagnostics";
import { musicPlayback } from "./music-playback";
import { musicPlaylistRead } from "./music-playlist-read";
import { musicTabScene } from "./music-tab-scene";

/** Texts of the surfaces only desktop builds hold. */
export const desktopOnly = { benchmark, diagnostics, musicPlayback, musicPlaylistRead, musicTabScene } as const;
