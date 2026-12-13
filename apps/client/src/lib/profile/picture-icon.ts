import { parseProjectIcon } from "$lib/projects/icons/values";

/** Marks a name that is an emoji. */
const EMOJI_PREFIX = "emoji:";
/** Longest emoji accepted, in UTF-16 units; joined family and flag sequences stay well below it. */
const MAX_EMOJI_LENGTH = 40;
const EMOJI_CHARACTER = /\p{Extended_Pictographic}|\p{Regional_Indicator}|\u20e3/u;

/** The icon that can stand for a person, a project, or a project group in place of the initials. */
export interface PictureIcon {
  /** Lucide slug, such as `book-open`, or `emoji:` followed by an emoji. */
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
 * The icon name to draw, or null for the initials. A shown image covers the icon, since devices can turn each of them on
 * apart from each other.
 */
export function drawnPictureIcon(icon: PictureIcon | null | undefined, imageShown: boolean): string | null {
  return icon?.shown && !imageShown ? icon.name : null;
}

/** The emoji an icon name stands for, or null for a Lucide slug and for text that is not an emoji. */
export function pictureIconEmoji(name: string): string | null {
  if (!name.startsWith(EMOJI_PREFIX)) return null;
  const emoji = name.slice(EMOJI_PREFIX.length);
  return emoji.length <= MAX_EMOJI_LENGTH && !/[\sA-Za-z]/.test(emoji) && EMOJI_CHARACTER.test(emoji) ? emoji : null;
}

/** The icon name as the icon picker takes it. */
export function pictureIconPickerValue(name: string | null): string {
  if (name === null) return "none";
  return name.startsWith(EMOJI_PREFIX) ? name : `lucide:${name}`;
}

/** The icon name behind an icon picker value, or null for a value that is neither a Lucide icon nor an emoji. */
export function pictureIconFromPickerValue(value: string): string | null {
  const parsed = parseProjectIcon(value);
  if (parsed.kind === "lucide") return parsed.slug;
  if (parsed.kind !== "emoji") return null;
  const name = `${EMOJI_PREFIX}${parsed.emoji}`;
  return pictureIconEmoji(name) === null ? null : name;
}
