/** Text with hidden characters removed, and how many were removed. */
export interface SanitizedComposerText {
  text: string;
  hiddenCharacters: number;
}

const ZERO_WIDTH_JOINER = 0x200d;
const COMBINING_ENCLOSING_KEYCAP = 0x20e3;
const TEXT_PRESENTATION_SELECTOR = 0xfe0e;
const EMOJI_PRESENTATION_SELECTOR = 0xfe0f;

/**
 * Characters that are always removed: control characters except tab and newline, the soft
 * hyphen, bidirectional embeddings, overrides, and isolates, zero-width characters other than the
 * joiner, variation selectors other than the two emoji presentation selectors, and tag characters.
 * Hidden characters let a reader see one text while an agent reads another.
 */
const ALWAYS_HIDDEN = /[\u{0}-\u{8}\u{B}\u{C}\u{E}-\u{1F}\u{7F}-\u{9F}\u{AD}\u{200B}\u{200C}\u{202A}-\u{202E}\u{2060}\u{2066}-\u{2069}\u{FE00}-\u{FE0D}\u{FEFF}\u{E0000}-\u{E007F}\u{E0100}-\u{E01EF}]/gu;
/** Zero-width joiner and non-joiner, and the Latin, Hebrew, and Arabic direction marks. */
const JOINER_OR_DIRECTION_MARK = /^[\u{200C}-\u{200F}\u{61C}]$/u;
const PICTOGRAPHIC = /^\p{Extended_Pictographic}$/u;
const EMOJI_MODIFIER = /^\p{Emoji_Modifier}$/u;
const KEYCAP_BASE = /^[0-9#*]$/u;

/**
 * Removes hidden characters from text entering the composer from outside, such as a paste or a
 * drop, and normalizes line endings to newlines.
 *
 * Every other character is kept as it is, including surrounding whitespace. A zero-width joiner
 * stays only between two emoji parts, and an emoji presentation selector stays only after an
 * emoji or a keycap base, so emoji sequences keep rendering as one emoji.
 *
 * @param raw The incoming text.
 * @returns The visible text and how many hidden characters were removed; a line ending
 *   normalization is not counted.
 */
export function sanitizeComposerText(raw: string): SanitizedComposerText {
  let hiddenCharacters = 0;
  const normalized = raw.replace(/\r\n?/gu, "\n").replace(ALWAYS_HIDDEN, () => {
    hiddenCharacters += 1;
    return "";
  });
  const characters = Array.from(normalized);
  const kept = characters.filter((character, index) => {
    const codePoint = character.codePointAt(0);
    if (codePoint === ZERO_WIDTH_JOINER) {
      const keep = isEmojiPart(characters[index - 1]) && isEmojiPart(characters[index + 1]);
      if (!keep) hiddenCharacters += 1;
      return keep;
    }
    if (codePoint === TEXT_PRESENTATION_SELECTOR || codePoint === EMOJI_PRESENTATION_SELECTOR) {
      const keep = selectsEmojiPresentation(characters[index - 1], characters[index + 1]);
      if (!keep) hiddenCharacters += 1;
      return keep;
    }
    return true;
  });
  return { text: kept.join(""), hiddenCharacters };
}

/**
 * Replaces hidden characters with a visible mark such as `[U+202E]`, for showing text that a person
 * decides on.
 *
 * It marks the characters that {@link sanitizeComposerText} removes. Joiners and direction marks
 * belong to ordinary Arabic, Persian, and Hebrew text, so they are marked only between ASCII
 * characters; the start and the end of the text count as ASCII. Everything else is kept as it is.
 *
 * @param text The text to show. The result is for display only and never replaces the value itself.
 */
export function revealHiddenCharacters(text: string): string {
  const characters = Array.from(text);
  return characters.map((character, index) => (
    isHiddenAt(characters, index) ? `[U+${codePointLabel(character)}]` : character
  )).join("");
}

function isHiddenAt(characters: readonly string[], index: number): boolean {
  const character = characters[index] ?? "";
  if (JOINER_OR_DIRECTION_MARK.test(character)) {
    return isAsciiOrEdge(nearestVisible(characters, index, -1)) && isAsciiOrEdge(nearestVisible(characters, index, 1));
  }
  const codePoint = character.codePointAt(0);
  if (codePoint === TEXT_PRESENTATION_SELECTOR || codePoint === EMOJI_PRESENTATION_SELECTOR) {
    return !selectsEmojiPresentation(characters[index - 1], characters[index + 1]);
  }
  return isAlwaysHidden(character);
}

/** The closest character in one direction that is neither hidden nor a joiner or direction mark. */
function nearestVisible(characters: readonly string[], index: number, step: 1 | -1): string | undefined {
  let position = index + step;
  while (position >= 0 && position < characters.length) {
    const character = characters[position] ?? "";
    if (!JOINER_OR_DIRECTION_MARK.test(character) && !isAlwaysHidden(character)) return character;
    position += step;
  }
  return undefined;
}

function isAlwaysHidden(character: string): boolean {
  return character.search(ALWAYS_HIDDEN) === 0;
}

function isAsciiOrEdge(character: string | undefined): boolean {
  return character === undefined || (character.codePointAt(0) ?? 0) < 0x80;
}

function codePointLabel(character: string): string {
  return (character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0");
}

function isEmojiPart(character: string | undefined): boolean {
  if (character === undefined) return false;
  return PICTOGRAPHIC.test(character)
    || EMOJI_MODIFIER.test(character)
    || character.codePointAt(0) === EMOJI_PRESENTATION_SELECTOR;
}

function selectsEmojiPresentation(previous: string | undefined, next: string | undefined): boolean {
  if (previous === undefined) return false;
  if (PICTOGRAPHIC.test(previous)) return true;
  return KEYCAP_BASE.test(previous) && next?.codePointAt(0) === COMBINING_ENCLOSING_KEYCAP;
}
