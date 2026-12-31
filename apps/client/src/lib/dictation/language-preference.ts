import {
  dictationLanguageOfLocale,
  isDictationLanguage,
  type DictationCandidates,
  type DictationLanguage,
} from "./languages";

/** Device-local key of the language the user last dictated in. */
export const DICTATION_LANGUAGE_STORAGE_KEY = "ganbaru-dictation-language";

/** The parts of `Storage` the preference uses. */
export type DictationLanguageStorage = Pick<Storage, "getItem" | "setItem">;

function defaultStorage(): DictationLanguageStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** The language heard last, when it is one of `enabled`. */
function readHeardLanguage(
  enabled: readonly DictationLanguage[],
  storage: DictationLanguageStorage | null,
): DictationLanguage | null {
  let stored: string | null = null;
  try {
    stored = storage?.getItem(DICTATION_LANGUAGE_STORAGE_KEY) ?? null;
  } catch {
    // Storage the webview refuses behaves like a device where nobody dictated.
  }
  return isDictationLanguage(stored) && enabled.includes(stored) ? stored : null;
}

/**
 * The languages to expect in a dictation that finds its language. The first one is the last one heard on this device,
 * else the first of `locales` that is enabled, else English.
 *
 * @param enabled The languages the user dictates in.
 */
export function readDictationCandidates(
  enabled: readonly DictationLanguage[],
  locales: readonly string[],
  storage: DictationLanguageStorage | null = defaultStorage(),
): DictationCandidates {
  const likely = readHeardLanguage(enabled, storage)
    ?? locales.map(dictationLanguageOfLocale)
      .find((language): language is DictationLanguage => isDictationLanguage(language) && enabled.includes(language))
    ?? "en";
  return [likely, ...enabled.filter((language) => language !== likely)];
}

/** Remembers the language the user spoke; returns whether it was stored. */
export function writeDictationLanguage(
  language: DictationLanguage,
  storage: DictationLanguageStorage | null = defaultStorage(),
): boolean {
  if (storage === null) return false;
  try {
    storage.setItem(DICTATION_LANGUAGE_STORAGE_KEY, language);
    return true;
  } catch {
    return false;
  }
}
