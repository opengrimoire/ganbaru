import {
  dictationLanguageOfLocale,
  isDictationLanguage,
  type DictationCandidates,
  type DictationLanguage,
} from "./languages";

/** Device-local key of the language the user last dictated in. */
export const DICTATION_LANGUAGE_STORAGE_KEY = "ganbaru-dictation-language";
/** Device-local key of the language the user fixed. It is absent while dictation finds the language by itself. */
export const FIXED_DICTATION_LANGUAGE_STORAGE_KEY = "ganbaru-dictation-fixed-language";

/** The parts of `Storage` the preference uses. */
export type DictationLanguageStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

function defaultStorage(): DictationLanguageStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** The stored language of `key`, when it is one of `enabled`. */
function readLanguage(
  key: string,
  enabled: readonly DictationLanguage[],
  storage: DictationLanguageStorage | null,
): DictationLanguage | null {
  let stored: string | null = null;
  try {
    stored = storage?.getItem(key) ?? null;
  } catch {
    // Storage the webview refuses behaves like a device where nobody dictated.
  }
  return isDictationLanguage(stored) && enabled.includes(stored) ? stored : null;
}

/** Stores `language` under `key`, or clears it; returns whether the storage took it. */
function writeLanguage(key: string, language: DictationLanguage | null, storage: DictationLanguageStorage | null): boolean {
  if (storage === null) return false;
  try {
    if (language === null) storage.removeItem(key);
    else storage.setItem(key, language);
    return true;
  } catch {
    return false;
  }
}

/**
 * The languages to expect in a dictation. The first one is the last one heard on this device, else the first of
 * `locales` that is enabled, else English.
 *
 * @param enabled The languages the user dictates in.
 */
export function readDictationCandidates(
  enabled: readonly DictationLanguage[],
  locales: readonly string[],
  storage: DictationLanguageStorage | null = defaultStorage(),
): DictationCandidates {
  const likely = readLanguage(DICTATION_LANGUAGE_STORAGE_KEY, enabled, storage)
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
  return writeLanguage(DICTATION_LANGUAGE_STORAGE_KEY, language, storage);
}

/** The language every dictation uses, or null when dictation finds it, also while the fixed one is not in `enabled`. */
export function readFixedDictationLanguage(
  enabled: readonly DictationLanguage[],
  storage: DictationLanguageStorage | null = defaultStorage(),
): DictationLanguage | null {
  return readLanguage(FIXED_DICTATION_LANGUAGE_STORAGE_KEY, enabled, storage);
}

/** Fixes the language of every dictation, or lets dictation find it with null; returns whether it was stored. */
export function writeFixedDictationLanguage(
  language: DictationLanguage | null,
  storage: DictationLanguageStorage | null = defaultStorage(),
): boolean {
  return writeLanguage(FIXED_DICTATION_LANGUAGE_STORAGE_KEY, language, storage);
}
