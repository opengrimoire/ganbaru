export interface PlaybackHostRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface PixelAlignedPlaybackHostRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Expands a CSS rectangle to physical-pixel boundaries.
 *
 * This prevents the persistent media layer from leaving a partially covered
 * pixel around the placeholder when the WebView composites local video.
 */
export function coverPlaybackHostRect(
  rect: PlaybackHostRect,
  devicePixelRatio: number,
): PixelAlignedPlaybackHostRect {
  const scale = Number.isFinite(devicePixelRatio) && devicePixelRatio > 0
    ? devicePixelRatio
    : 1;
  const left = Math.floor(rect.left * scale) / scale;
  const top = Math.floor(rect.top * scale) / scale;
  const right = Math.ceil(rect.right * scale) / scale;
  const bottom = Math.ceil(rect.bottom * scale) / scale;
  return {
    left,
    top,
    width: Math.max(0, right - left),
    height: Math.max(0, bottom - top),
  };
}

/**
 * Clips the media layer to the scroll areas that hold its surface, since the layer floats above them.
 *
 * Returns a `clip-path` value, or null while the whole surface is in sight.
 */
export function playbackHostClipPath(
  host: PixelAlignedPlaybackHostRect,
  scrollAreas: readonly PlaybackHostRect[],
): string | null {
  const right = host.left + host.width;
  const bottom = host.top + host.height;
  let clip = { top: 0, right: 0, bottom: 0, left: 0 };
  for (const area of scrollAreas) {
    clip = {
      top: Math.max(clip.top, area.top - host.top),
      right: Math.max(clip.right, right - area.right),
      bottom: Math.max(clip.bottom, bottom - area.bottom),
      left: Math.max(clip.left, area.left - host.left),
    };
  }
  if (clip.top < 1 && clip.right < 1 && clip.bottom < 1 && clip.left < 1) return null;
  return `inset(${clip.top}px ${clip.right}px ${clip.bottom}px ${clip.left}px)`;
}
