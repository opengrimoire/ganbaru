/** The longest channel name, in characters, the backend accepts. */
export const MAX_CHANNEL_NAME_LENGTH = 80;

/** Leading whitespace and the `#` people type out of habit, which a name never starts with. */
const LEADING_PREFIX = /^[\s#]+/u;
/** A run of whitespace with the dashes around it, which becomes one dash. */
const WHITESPACE_RUN = /-*\s[\s-]*/gu;
/** Control characters and path separators, which a name never holds. */
const UNSUPPORTED_CHARACTERS = /[\p{Cc}/\\]/gu;
/** Dashes at either end of a finished name. */
const EDGE_DASHES = /^-+|-+$/gu;

/**
 * A channel name as the person types it: lowercase, with each run of spaces turned into one dash and characters a
 * name cannot hold dropped. A trailing dash stays so the next word can follow it.
 *
 * @param value The text in the name field.
 */
export function channelNameDraft(value: string): string {
  return value.replace(LEADING_PREFIX, "").toLowerCase().replace(WHITESPACE_RUN, "-").replace(UNSUPPORTED_CHARACTERS, "");
}

/**
 * The channel name a draft saves as, which matches the name the backend stores: the draft without dashes at its ends.
 * Empty when nothing nameable is left.
 *
 * @param value The text in the name field.
 */
export function channelName(value: string): string {
  return channelNameDraft(value).replace(EDGE_DASHES, "");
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
