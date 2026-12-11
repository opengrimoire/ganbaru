import { invoke } from "@tauri-apps/api/core";

/** A part of the page, with the width of the whole page in the same units, which maps it to window pixels. */
export interface ViewSnapshotRegion {
  x: number;
  y: number;
  width: number;
  height: number;
  pageWidth: number;
}

const SNAPSHOT_PREFIX = "data:image/jpeg;base64,";

/**
 * Copies a region of what the Android window shows into a small image, as a data URL. Returns null while the window is
 * kept out of screenshots or the region is off screen.
 */
export async function takeViewSnapshot(region: ViewSnapshotRegion): Promise<string | null> {
  const value = await invoke<unknown>("view_snapshot", { region });
  if (value === null) return null;
  if (typeof value !== "string" || !value.startsWith(SNAPSHOT_PREFIX)) throw new Error("The window snapshot is not a JPEG image");
  return value;
}
