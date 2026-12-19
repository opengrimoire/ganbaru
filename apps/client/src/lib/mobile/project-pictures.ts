import { normalizeEventColor } from "$lib/calendar/utils";
import { isProfileImageCrop } from "$lib/profile/identity";
import { isPictureIconName, type PictureIcon } from "$lib/profile/picture-icon";
import type { Project, ProjectImage } from "$lib/projects/types";

/** What a project's picture is drawn from. */
export type MobileProjectPicture = Pick<Project, "id" | "name" | "color" | "image" | "icon">;

/** Storage key of the pictures; a change of their shape takes a new version, which leaves the old entry unread. */
const STORAGE_PREFIX = "ganbaru.mobile-project-pictures.v1";

function storageKey(vaultId: string): string {
  return `${STORAGE_PREFIX}:${vaultId}`;
}

function parseImage(value: unknown): ProjectImage | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const { path, crop, shown } = value as Readonly<Record<string, unknown>>;
  if (typeof path !== "string" || !path || typeof shown !== "boolean" || !isProfileImageCrop(crop)) return undefined;
  return { path, shown, crop: { x: crop.x, y: crop.y, zoom: crop.zoom } };
}

function parseIcon(value: unknown): PictureIcon | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const { name, shown } = value as Readonly<Record<string, unknown>>;
  return isPictureIconName(name) && typeof shown === "boolean" ? { name, shown } : undefined;
}

function parsePicture(value: unknown): MobileProjectPicture | null {
  if (typeof value !== "object" || value === null) return null;
  const { id, name, color, image, icon } = value as Readonly<Record<string, unknown>>;
  if (typeof id !== "string" || !id || typeof name !== "string") return null;
  return { id, name, color: normalizeEventColor(color), image: parseImage(image), icon: parseIcon(icon) };
}

/** Reads stored pictures, leaving out whatever does not have the current shape. */
export function parseMobileProjectPictures(value: unknown): MobileProjectPicture[] {
  return Array.isArray(value) ? value.map(parsePicture).filter((picture) => picture !== null) : [];
}

/**
 * The pictures of the projects the tabs showed last, which this device keeps per vault so the top bar starts complete
 * instead of waiting for the Projects store.
 */
export function readMobileProjectPictures(vaultId: string): MobileProjectPicture[] {
  try {
    const raw = localStorage.getItem(storageKey(vaultId));
    return raw ? parseMobileProjectPictures(JSON.parse(raw) as unknown) : [];
  } catch (error) {
    console.warn("Failed to read the project pictures of the tabs:", error);
    return [];
  }
}

/** Keeps the pictures of `projects` in place of the ones kept before. */
export function saveMobileProjectPictures(vaultId: string, projects: readonly MobileProjectPicture[]): void {
  const pictures = projects.map(({ id, name, color, image, icon }) => ({ id, name, color, image, icon }));
  const key = storageKey(vaultId);
  const text = JSON.stringify(pictures);
  try {
    if (localStorage.getItem(key) !== text) localStorage.setItem(key, text);
  } catch (error) {
    console.warn("Failed to save the project pictures of the tabs:", error);
  }
}
