import { describe, expect, it } from "vitest";
import {
  projectImageFromRow,
  projectImagesEqual,
  projectImageUpdate,
  storableProjectImageCrop,
} from "./image";

const ROW = {
  image_path: "project-icons/a.png",
  image_center_x: 2500,
  image_center_y: 10_000,
  image_zoom: 15_001,
  image_enabled: 0,
};

describe("project images", () => {
  it("reads a row and sends the same values back", () => {
    const image = projectImageFromRow(ROW);
    expect(image).toEqual({ path: "project-icons/a.png", crop: { x: 0.25, y: 1, zoom: 1.5001 }, shown: false });
    expect(projectImageUpdate(image)).toEqual({
      path: "project-icons/a.png",
      centerX: 2500,
      centerY: 10_000,
      zoom: 15_001,
      enabled: false,
    });
  });

  it("has no image without a file and sends the default crop", () => {
    expect(projectImageFromRow({ ...ROW, image_path: null })).toBeUndefined();
    expect(projectImageUpdate(undefined)).toEqual({
      path: null,
      centerX: 5000,
      centerY: 5000,
      zoom: 10_000,
      enabled: true,
    });
  });

  it("rounds a crop to a value that survives being saved", () => {
    const crop = storableProjectImageCrop({ x: 1 / 3, y: 2 / 3, zoom: 1.23456789 });
    const image = { path: ROW.image_path, crop, shown: true };
    const update = projectImageUpdate(image);
    const saved = projectImageFromRow({
      image_path: update.path,
      image_center_x: update.centerX,
      image_center_y: update.centerY,
      image_zoom: update.zoom,
      image_enabled: 1,
    });
    expect(projectImagesEqual(saved, image)).toBe(true);
  });

  it("tells images apart by file, crop, and whether they show", () => {
    const image = projectImageFromRow(ROW);
    if (!image) throw new Error("The row has an image");
    expect(projectImagesEqual(image, { ...image })).toBe(true);
    expect(projectImagesEqual(image, undefined)).toBe(false);
    expect(projectImagesEqual(undefined, undefined)).toBe(true);
    expect(projectImagesEqual(image, { ...image, shown: true })).toBe(false);
    expect(projectImagesEqual(image, { ...image, path: "project-icons/b.png" })).toBe(false);
    expect(projectImagesEqual(image, { ...image, crop: { ...image.crop, zoom: 2 } })).toBe(false);
  });
});
