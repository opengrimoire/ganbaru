import { isDictationLanguage, type DictationLanguage } from "./types";

/** Device-local key of the language the user last dictated in. */
export const DICTATION_LANGUAGE_STORAGE_KEY = "ganbaru-dictation-language";

/** The parts of `Storage` the preference uses. */
export type DictationLanguageStorage = Pick<Storage, "getItem" | "setItem">;

function defaultStorage(): DictationLanguageStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/**
 * The language to dictate in: the last choice on this device, else the first of `locales` the recognizer understands,
 * else English.
 */
export function readDictationLanguage(
  locales: readonly string[],
  storage: DictationLanguageStorage | null = defaultStorage(),
): DictationLanguage {
  let chosen: string | null = null;
  try {
    chosen = storage?.getItem(DICTATION_LANGUAGE_STORAGE_KEY) ?? null;
  } catch {
    // Storage the webview refuses behaves like a device without a choice.
  }
  if (isDictationLanguage(chosen)) return chosen;
  return locales.map((locale) => locale.toLowerCase().split("-")[0]).find(isDictationLanguage) ?? "en";
}

/** Remembers the language the user chose; returns whether the choice was stored. */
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
