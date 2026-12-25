/** A local track whose cover the player shows. */
export interface LocalMusicArtworkTrack {
  kind: "local-file";
  path: string;
  /** Stored cover location from the native queue, or null when only the media file can hold one. */
  artworkPath: string | null;
}

/** A YouTube video whose thumbnail the player shows while a browser tab plays it. */
export interface YouTubeMusicArtworkTrack {
  kind: "youtube-video";
  videoId: string;
}

/** The track whose cover the player shows. */
export type MusicArtworkTrack = LocalMusicArtworkTrack | YouTubeMusicArtworkTrack;

/** Finds the cover of a track and returns a URL an image can show, or null when it has none. */
export type MusicTrackArtworkLoader<Track extends MusicArtworkTrack = MusicArtworkTrack> = (
  track: Track,
  generation: number,
) => Promise<string | null>;
