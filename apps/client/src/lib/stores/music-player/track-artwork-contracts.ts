/** The local track whose cover the player shows. */
export interface MusicArtworkTrack {
  path: string;
  /** Stored cover location from the native queue, or null when only the media file can hold one. */
  artworkPath: string | null;
}

/** Finds the cover of a playing track and returns a URL an image can show, or null when it has none. */
export type MusicTrackArtworkLoader = (
  track: MusicArtworkTrack,
  generation: number,
) => Promise<string | null>;
