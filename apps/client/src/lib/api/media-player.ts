import { invoke } from "@tauri-apps/api/core";

export type LocalBackendKind = "none" | "rodio" | "webview" | "media3";

export interface MediaProbe {
  path: string;
  title: string;
  fileSizeBytes: number;
  extension: string | null;
  mediaKind: "audio" | "video" | "unknown";
  playableStartMs: number | null;
}

/** How large a video frame is: small for a list row, large for the picture of Review. */
export type VideoStillSize = "small" | "large";

/** Reads one frame of a local video as an image data URL, or null when it shows no picture. Only on Linux. */
export function readVideoStill(path: string, size: VideoStillSize): Promise<string | null> {
  return invoke("music_video_still", { path, size });
}

/** Inspect a local source without changing the native Music session. */
export function probeLocalMedia(path: string): Promise<MediaProbe> {
  return invoke("media_player_probe", { path });
}
