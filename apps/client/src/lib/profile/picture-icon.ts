import { parseProjectIcon } from "$lib/projects/icons/values";

/** The icon that can stand for a person, a project, or a project group in place of the initials. */
export interface PictureIcon {
  /** Lucide slug, such as `book-open`. */
  name: string;
  /** Whether the icon shows instead of the initials. */
  shown: boolean;
}

/** Returns true for text that can name an icon. */
export function isPictureIconName(value: unknown): value is string {
  return typeof value === "string" && pictureIconFromPickerValue(pictureIconPickerValue(value)) === value;
}

/** Returns true when two icons are the same one, shown alike. */
export function pictureIconsEqual(a: PictureIcon | undefined, b: PictureIcon | undefined): boolean {
  if (!a || !b) return a === b;
  return a.name === b.name && a.shown === b.shown;
}

/**
 * The slug to draw, or null for the initials. A shown image covers the icon, since devices can turn each of them on
 * apart from each other.
 */
export function drawnPictureIcon(icon: PictureIcon | null | undefined, imageShown: boolean): string | null {
  return icon?.shown && !imageShown ? icon.name : null;
}

/** The slug as the icon picker takes it. */
export function pictureIconPickerValue(name: string | null): string {
  return name === null ? "none" : `lucide:${name}`;
}

/** The slug behind an icon picker value, or null for a value that is not a Lucide icon. */
export function pictureIconFromPickerValue(value: string): string | null {
  const parsed = parseProjectIcon(value);
  return parsed.kind === "lucide" ? parsed.slug : null;
}
