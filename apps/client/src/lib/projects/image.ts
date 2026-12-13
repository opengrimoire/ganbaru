import { PROFILE_IMAGE_DEFAULT_CROP, profileImageCropsEqual, type ProfileImageCrop } from "$lib/profile/identity";
import type { ProjectImage, ProjectImageUpdate } from "$lib/projects/types";

/** Stored crop values are ten thousandths, so a crop is the same on every device. */
const CROP_UNIT = 10_000;

/** The image columns of a project or group row. */
export interface ProjectImageColumns {
  image_path: string | null;
  image_center_x: number;
  image_center_y: number;
  image_zoom: number;
  image_enabled: number;
}

/** The image of a stored row, or none when the row has no image file. */
export function projectImageFromRow(row: ProjectImageColumns): ProjectImage | undefined {
  if (row.image_path === null) return undefined;
  return {
    path: row.image_path,
    crop: {
      x: row.image_center_x / CROP_UNIT,
      y: row.image_center_y / CROP_UNIT,
      zoom: row.image_zoom / CROP_UNIT,
    },
    shown: row.image_enabled !== 0,
  };
}

/** The image as an update sends it; no image sends the default crop. */
export function projectImageUpdate(image: ProjectImage | undefined): ProjectImageUpdate {
  const crop = image?.crop ?? PROFILE_IMAGE_DEFAULT_CROP;
  return {
    path: image?.path ?? null,
    centerX: Math.round(crop.x * CROP_UNIT),
    centerY: Math.round(crop.y * CROP_UNIT),
    zoom: Math.round(crop.zoom * CROP_UNIT),
    enabled: image?.shown ?? true,
  };
}

/** Rounds a crop to what a row can store, so a saved crop compares equal to its draft. */
export function storableProjectImageCrop(crop: ProfileImageCrop): ProfileImageCrop {
  const round = (value: number): number => Math.round(value * CROP_UNIT) / CROP_UNIT;
  return { x: round(crop.x), y: round(crop.y), zoom: round(crop.zoom) };
}

/** Returns true when two images show the same file the same way. */
export function projectImagesEqual(a: ProjectImage | undefined, b: ProjectImage | undefined): boolean {
  if (!a || !b) return a === b;
  return a.path === b.path && a.shown === b.shown && profileImageCropsEqual(a.crop, b.crop);
}
