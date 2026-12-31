import { readVideoStill, type VideoStillSize } from "$lib/api/media-player";
import { BUILD_PLATFORM } from "$lib/platform";

const STILL_MAX_WIDTH_PX: Readonly<Record<VideoStillSize, number>> = { small: 192, large: 640 };
/** The first frames of a video are often black, so the still comes from a little later. */
const STILL_POSITION_SHARE = 0.1;
const STILL_MAX_POSITION_S = 30;
const STILL_TIMEOUT_MS = 10_000;
const HAVE_CURRENT_DATA = 2;

/** The shape of a video whose size is not known yet. */
export const DEFAULT_VIDEO_RATIO = 16 / 9;

/** One frame of a video, and the width of the video divided by its height. */
export interface MusicVideoStill {
  picture: HTMLCanvasElement | HTMLImageElement;
  ratio: number;
}

/** A hosted media file that stays available until it is released. */
interface HeldFile {
  url: string;
  release(): void;
}

/** The width of a video area divided by its height: that of the video, but never narrower than a square. */
export function videoAreaRatio(width: number, height: number): number {
  return width > 0 && height > 0 ? Math.max(1, width / height) : DEFAULT_VIDEO_RATIO;
}

/** Where in a video its still comes from, in seconds. */
export function videoStillPositionS(durationS: number): number {
  return Number.isFinite(durationS) && durationS > 0
    ? Math.min(durationS * STILL_POSITION_SHARE, STILL_MAX_POSITION_S)
    : 0;
}

/** Reads one frame of the local video at `path`, or returns null when it was aborted or shows no picture. */
export function loadMusicVideoStill(
  path: string,
  hold: () => Promise<HeldFile>,
  signal: AbortSignal,
  size: VideoStillSize = "large",
): Promise<MusicVideoStill | null> {
  // WebKitGTK draws noise for a frame that a graphics card decoded, so the backend reads it on Linux.
  return BUILD_PLATFORM === "linux" ? readBackendStill(path, signal, size) : captureVideoStill(hold, signal, size);
}

/** Shows the frame that the backend read. */
export async function readBackendStill(
  path: string,
  signal: AbortSignal,
  size: VideoStillSize = "large",
): Promise<MusicVideoStill | null> {
  const source = await readVideoStill(path, size);
  if (source === null || signal.aborted) return null;
  const picture = new Image();
  picture.alt = "";
  picture.draggable = false;
  picture.src = source;
  await picture.decode();
  return signal.aborted ? null : { picture, ratio: videoAreaRatio(picture.naturalWidth, picture.naturalHeight) };
}

/** Copies a frame from a video element that no page shows. The decoder closes at once. */
export async function captureVideoStill(
  hold: () => Promise<HeldFile>,
  signal: AbortSignal,
  size: VideoStillSize = "large",
): Promise<MusicVideoStill | null> {
  const file = await hold();
  const video = document.createElement("video");
  try {
    if (signal.aborted) return null;
    video.muted = true;
    video.playsInline = true;
    video.preload = "auto";
    await decodeStillFrame(video, file.url, signal);
    return signal.aborted ? null : drawStill(video, STILL_MAX_WIDTH_PX[size]);
  } finally {
    video.removeAttribute("src");
    video.load();
    file.release();
  }
}

/** Settles when the video shows the frame of its still, fails, or takes too long. */
function decodeStillFrame(video: HTMLVideoElement, src: string, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const listeners = new AbortController();
    const settle = () => {
      window.clearTimeout(timeoutId);
      listeners.abort();
      resolve();
    };
    const timeoutId = window.setTimeout(settle, STILL_TIMEOUT_MS);
    // WebKit can report the end of a seek just before the new frame is ready to draw.
    const settleAfterPaint = () => {
      window.requestAnimationFrame(() => window.requestAnimationFrame(settle));
    };
    const options = { once: true, signal: listeners.signal };
    signal.addEventListener("abort", settle, options);
    video.addEventListener("error", settle, options);
    video.addEventListener("loadeddata", () => {
      const positionS = videoStillPositionS(video.duration);
      if (positionS === 0) {
        settleAfterPaint();
        return;
      }
      video.addEventListener("seeked", settleAfterPaint, options);
      video.currentTime = positionS;
    }, options);
    video.src = src;
    video.load();
  });
}

function drawStill(video: HTMLVideoElement, maxWidthPx: number): MusicVideoStill | null {
  const { videoWidth, videoHeight } = video;
  if (video.readyState < HAVE_CURRENT_DATA || videoWidth === 0 || videoHeight === 0) return null;
  const scale = Math.min(1, maxWidthPx / videoWidth);
  const picture = document.createElement("canvas");
  picture.width = Math.max(1, Math.round(videoWidth * scale));
  picture.height = Math.max(1, Math.round(videoHeight * scale));
  const context = picture.getContext("2d");
  if (!context) return null;
  context.drawImage(video, 0, 0, picture.width, picture.height);
  return { picture, ratio: videoAreaRatio(videoWidth, videoHeight) };
}
