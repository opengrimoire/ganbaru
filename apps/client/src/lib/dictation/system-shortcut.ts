/** A key of the X keyboard with the modifiers held for it, as the desktop stores a shortcut. */
export interface SystemShortcut {
  control: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  /** The X name of the key, such as `space`, `d`, or `F9`. */
  key: string;
}

/** How this desktop starts a dictation in another app. */
export type SystemShortcutSetup =
  /** Ganbaru sets the shortcut, which is off without one. */
  | { kind: "managed"; shortcut: SystemShortcut | null }
  /** The user gives this command a shortcut in the settings of their desktop. */
  | { kind: "manual"; command: string }
  /** No text of another app can be written. */
  | { kind: "unavailable" };

/** Shown until the user turns on or records a shortcut. */
export const SUGGESTED_DICTATION_SHORTCUT: Readonly<SystemShortcut> = Object.freeze({
  control: true,
  alt: true,
  shift: false,
  meta: false,
  key: "space",
});

type ShortcutKeyEvent = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

/** The names WebViews give to the Super key. */
const SUPER_KEYS = new Set(["Meta", "Super", "OS"]);

/** Whether `event` belongs to the Super key itself. WebKitGTK does not report it as a held modifier. */
export function isSuperKey(event: Pick<KeyboardEvent, "key">): boolean {
  return SUPER_KEYS.has(event.key);
}

/** The X name of a pressed key, or null for a key that makes no good shortcut. */
function keyName({ key, code }: Pick<KeyboardEvent, "key" | "code">): string | null {
  // The letter follows the layout of the user, as the desktop reads it.
  if (/^[a-z]$/i.test(key)) return key.toLowerCase();
  if (code === "Space") return "space";
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  // Modifiers can turn a digit or a letter into another character.
  return /^Digit([0-9])$/.exec(code)?.[1] ?? /^Key([A-Z])$/.exec(code)?.[1]?.toLowerCase() ?? null;
}

/**
 * The shortcut a key press makes, or null while the user holds only modifiers or presses a key alone.
 *
 * @param superHeld Whether the Super key is down.
 */
export function systemShortcutOf(event: ShortcutKeyEvent, superHeld: boolean): SystemShortcut | null {
  const key = keyName(event);
  const meta = event.metaKey || superHeld;
  if (key === null || !(event.ctrlKey || event.altKey || meta)) return null;
  return { control: event.ctrlKey, alt: event.altKey, shift: event.shiftKey, meta, key };
}

/**
 * The keys of a shortcut as keyboards print them, in the order the desktop shows them.
 *
 * @param metaName What the desktop calls the key with its logo.
 */
export function systemShortcutKeys(shortcut: SystemShortcut, spaceName: string, metaName: "Super" | "Win"): string[] {
  const keys: string[] = [];
  if (shortcut.meta) keys.push(metaName);
  if (shortcut.control) keys.push("Ctrl");
  if (shortcut.alt) keys.push("Alt");
  if (shortcut.shift) keys.push("Shift");
  if (shortcut.key === "space") keys.push(spaceName);
  else keys.push(shortcut.key.length === 1 ? shortcut.key.toUpperCase() : shortcut.key);
  return keys;
}
