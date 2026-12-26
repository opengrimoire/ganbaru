import {
  LANGUAGE_PREFERENCES,
  LOCALE_METADATA,
  type LocaleDirection,
} from "./locales";
import { plannedLanguageEntries } from "./pre-vault-language";

/** One row of the language selector in Appearance settings. */
export interface LanguageOption {
  /** A language preference, or the BCP 47 tag of a planned language, which is never a valid preference. */
  readonly value: string;
  /** The language's English name, or the localized system option. */
  readonly label: string;
  /** The language's own name, left out when it reads the same as `label`. */
  readonly summary?: string;
  /** On a planned language, a note in that language that it is coming soon. */
  readonly unavailableReason?: string;
}

const RIGHT_TO_LEFT_ISOLATE = "\u2067";
const POP_DIRECTIONAL_ISOLATE = "\u2069";

/** Keeps the punctuation of right-to-left text in place inside a surface that lays out left to right. */
function isolateDirection(text: string, direction: LocaleDirection): string {
  return direction === "rtl" ? `${RIGHT_TO_LEFT_ISOLATE}${text}${POP_DIRECTIONAL_ISOLATE}` : text;
}

function ownName(label: string, nativeLabel: string): string | undefined {
  return nativeLabel === label ? undefined : nativeLabel;
}

/**
 * The language selector's rows, named and ordered like the welcome language screen: following the system, every app
 * language, then the planned languages, which cannot be chosen.
 *
 * @param systemLabel The localized name of the option that follows the system language.
 */
export function languageOptions(systemLabel: string): LanguageOption[] {
  const available = LANGUAGE_PREFERENCES.map((preference): LanguageOption => {
    if (preference === "system") return { value: preference, label: systemLabel };
    const { label, nativeLabel } = LOCALE_METADATA[preference];
    return { value: preference, label, summary: ownName(label, nativeLabel) };
  });
  const planned = plannedLanguageEntries().map((entry): LanguageOption => ({
    value: entry.id,
    label: entry.title,
    summary: ownName(entry.title, entry.detail),
    unavailableReason: isolateDirection(entry.notice, entry.direction),
  }));
  return [...available, ...planned];
}
