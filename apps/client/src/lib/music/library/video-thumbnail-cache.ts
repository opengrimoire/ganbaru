import { loadMusicVideoStill, type MusicVideoStill } from "$lib/music/review/video-still";

/** A frame of a video as its list row shows it. */
export type MusicVideoThumbnail = MusicVideoStill["picture"];

const MAX_CACHED_THUMBNAILS = 96;
/** The frames of videos already shown, with null for a video that shows no picture. */
const thumbnails = new Map<string, MusicVideoThumbnail | null>();
/** Settles when the last frame that was asked for is read, since every read decodes a video. */
let lastRead: Promise<unknown> = Promise.resolve();

/**
 * Reads a small frame of the local video at `path`, one video at a time.
 *
 * A row that scrolls away aborts its request, and a request that still waits is then dropped.
 *
 * @param revision Changes with the track, so a replaced file gets a new frame.
 * @returns The frame, or null when the video shows no picture, cannot be read, or the request was aborted.
 */
export function musicVideoThumbnail(
  path: string,
  revision: number,
  hold: Parameters<typeof loadMusicVideoStill>[1],
  signal: AbortSignal,
): Promise<MusicVideoThumbnail | null> {
  const key = `${revision}:${path}`;
  const cached = cachedThumbnail(key);
  if (cached !== undefined) return Promise.resolve(cached);
  const read = lastRead.then(async () => {
    if (signal.aborted) return null;
    const known = cachedThumbnail(key);
    if (known !== undefined) return known;
    try {
      const picture = (await loadMusicVideoStill(path, hold, signal, "small"))?.picture ?? null;
      if (!signal.aborted) rememberThumbnail(key, picture);
      return picture;
    } catch (error) {
      console.warn("Unable to read a frame of a Music video.", error);
      return null;
    }
  });
  lastRead = read;
  return read;
}

export function clearMusicVideoThumbnails(): void {
  thumbnails.clear();
}

function cachedThumbnail(key: string): MusicVideoThumbnail | null | undefined {
  const cached = thumbnails.get(key);
  if (cached !== undefined) {
    thumbnails.delete(key);
    thumbnails.set(key, cached);
  }
  return cached;
}

function rememberThumbnail(key: string, picture: MusicVideoThumbnail | null): void {
  thumbnails.set(key, picture);
  while (thumbnails.size > MAX_CACHED_THUMBNAILS) {
    const oldest = thumbnails.keys().next().value;
    if (oldest === undefined) break;
    thumbnails.delete(oldest);
  }
}
