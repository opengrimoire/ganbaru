/** The longest channel name, in characters, the backend accepts. */
export const MAX_CHANNEL_NAME_LENGTH = 80;

/** Whitespace, which separates words. Matches the Unicode White_Space property the backend uses. */
const WHITESPACE = /^\p{White_Space}$/u;
/** Apostrophes, emoji variation selectors, and invisible characters, which a name drops. */
const DROPPED = /^['‘’︀-️\u{E0100}-\u{E01EF}\p{C}]$/u;
/** Letters, marks, numbers, and the underscore, which a name keeps. */
const KEPT = /^[\p{L}\p{Mn}\p{Mc}\p{N}_]$/u;
/** Dashes at the end of a draft. */
const TRAILING_DASHES = /-+$/u;

/** What a channel name does with one character of the lowercase text. */
type NameCharacter = "kept" | "dash" | "separator" | "dropped";

function nameCharacter(character: string): NameCharacter {
  if (character === "-") return "dash";
  if (WHITESPACE.test(character)) return "separator";
  if (DROPPED.test(character)) return "dropped";
  if (KEPT.test(character)) return "kept";
  return "separator";
}

/**
 * A channel name as the person types it, under the backend's rule: lowercase in NFC and made of letters, marks,
 * numbers, underscores, and dashes. Each run of whitespace, punctuation, or symbols (emoji included) and the dashes
 * around it becomes one dash, and apostrophes and invisible characters are dropped. Agents read and write channel
 * names, so they hold no symbols. Nothing leads the draft, and a trailing dash stays so the next word can follow it.
 *
 * @param value The text in the name field.
 */
export function channelNameDraft(value: string): string {
  let draft = "";
  let dashes = "";
  let separated = false;
  for (const character of value.toLowerCase().normalize("NFC")) {
    switch (nameCharacter(character)) {
      case "kept":
        if (draft) draft += separated ? "-" : dashes;
        dashes = "";
        separated = false;
        draft += character;
        break;
      case "dash":
        dashes += "-";
        break;
      case "separator":
        separated = true;
        break;
      case "dropped":
        break;
    }
  }
  return draft ? draft + (separated ? "-" : dashes) : "";
}

/**
 * The channel name a draft saves as, which matches the name the backend stores: the draft without trailing dashes.
 * Empty when nothing nameable is left.
 *
 * @param value The text in the name field.
 */
export function channelName(value: string): string {
  return channelNameDraft(value).replace(TRAILING_DASHES, "");
}

/**
 * Rewrites a name field's text as a channel name draft, keeping the caret after the same typed character.
 *
 * @param input The name field, after an input event.
 * @returns The draft now in the field.
 */
export function applyChannelNameDraft(input: HTMLInputElement): string {
  const draft = channelNameDraft(input.value);
  if (draft === input.value) return draft;
  const caret = input.selectionStart ?? input.value.length;
  const draftCaret = channelNameDraft(input.value.slice(0, caret)).length;
  input.value = draft;
  input.setSelectionRange(draftCaret, draftCaret);
  return draft;
}

/**
 * Whether another channel of the project already holds the name a draft saves as.
 *
 * @param channels The channels this device knows.
 * @param projectId The project the name belongs to.
 * @param value The text in the name field.
 * @param exceptChannelId The channel being renamed, which may keep its own name.
 */
export function channelNameTaken(
  channels: readonly { id: string; projectId: string; name: string }[],
  projectId: string,
  value: string,
  exceptChannelId: string | null,
): boolean {
  const name = channelName(value);
  return name !== "" && channels.some((channel) => channel.projectId === projectId && channel.id !== exceptChannelId && channel.name.toLowerCase() === name);
}
