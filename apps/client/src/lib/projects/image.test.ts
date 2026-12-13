import { describe, expect, it } from "vitest";
import {
  projectIconFromRow,
  projectIconUpdate,
  projectImageFromRow,
  projectImagesEqual,
  projectImageUpdate,
  storableProjectImageCrop,
  withoutProjectIcon,
  withProjectIcon,
  withProjectImage,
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

describe("project pictures", () => {
  const image = { path: ROW.image_path, crop: { x: 0.5, y: 0.5, zoom: 1 }, shown: true };
  const icon = { name: "book-open", shown: true };

  it("reads an icon and sends the same values back", () => {
    const saved = projectIconFromRow({ icon_name: "book-open", icon_enabled: 0 });
    expect(saved).toEqual({ name: "book-open", shown: false });
    expect(projectIconUpdate(saved)).toEqual({ name: "book-open", enabled: false });
    expect(projectIconFromRow({ icon_name: null, icon_enabled: 0 })).toBeUndefined();
    expect(projectIconUpdate(undefined)).toEqual({ name: null, enabled: false });
  });

  it("keeps the image when the icon takes its place, and the other way around", () => {
    const withIcon = withProjectIcon({ image, icon: undefined }, icon);
    expect(withIcon).toEqual({ image: { ...image, shown: false }, icon });
    expect(withProjectImage(withIcon, image)).toEqual({ image, icon: { ...icon, shown: false } });
  });

  it("changes nothing else when one of them is turned off or removed", () => {
    const hiddenImage = { ...image, shown: false };
    const hiddenIcon = { ...icon, shown: false };
    expect(withProjectIcon({ image: hiddenImage, icon }, hiddenIcon)).toEqual({ image: hiddenImage, icon: hiddenIcon });
    expect(withProjectIcon({ image, icon: undefined }, hiddenIcon)).toEqual({ image, icon: hiddenIcon });
    expect(withProjectImage({ image: hiddenImage, icon }, undefined)).toEqual({ image: undefined, icon });
  });

  it("brings the image back when the icon is removed", () => {
    expect(withoutProjectIcon({ image: { ...image, shown: false }, icon })).toEqual({ image, icon: undefined });
    expect(withoutProjectIcon({ image: undefined, icon })).toEqual({ image: undefined, icon: undefined });
  });
});
