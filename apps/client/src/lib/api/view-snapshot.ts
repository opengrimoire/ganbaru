import { invoke } from "@tauri-apps/api/core";

/** Type of the images `takeViewSnapshot` returns. */
export const VIEW_SNAPSHOT_TYPE = "image/jpeg";

/** A part of the page, with the width of the whole page in the same units, which maps it to window pixels. */
export interface ViewSnapshotRegion {
  x: number;
  y: number;
  width: number;
  height: number;
  pageWidth: number;
}

/**
 * Copies a region of what the Android window shows into a small JPEG image. Returns null while the window is kept out
 * of screenshots or the region is off screen, for which the command sends no bytes.
 */
export async function takeViewSnapshot(region: ViewSnapshotRegion): Promise<Blob | null> {
  const bytes = await invoke<unknown>("view_snapshot", { region });
  if (!(bytes instanceof ArrayBuffer)) throw new Error("The window snapshot must be an ArrayBuffer");
  return bytes.byteLength === 0 ? null : new Blob([bytes], { type: VIEW_SNAPSHOT_TYPE });
}
