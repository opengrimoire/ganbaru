/**
 * The languages the user dictates in beside the ones that every installation hears. The choice is a portable
 * preference, so each device of the vault downloads the speech models it misses.
 */

import { getConfigKey, setConfigKey } from "$lib/vault/config";
import {
  dictationLanguageOfLocale,
  INCLUDED_DICTATION_LANGUAGES,
  isDictationLanguage,
  isIncludedDictationLanguage,
  type DictationLanguage,
} from "./languages";

/** Portable preference with the tags of the added languages. */
export const DICTATION_LANGUAGES_CONFIG_KEY = "preferences.dictationLanguages";

/** The saved tags. A newer version of the app on another device can save one that this version does not know. */
export function readAddedLanguages(): readonly string[] {
  const saved = getConfigKey<unknown>(DICTATION_LANGUAGES_CONFIG_KEY, undefined);
  return Array.isArray(saved) ? saved.filter((tag): tag is string => typeof tag === "string") : [];
}

/** Saves the added languages; none removes the preference. */
export function saveAddedLanguages(added: readonly string[]): void {
  setConfigKey(DICTATION_LANGUAGES_CONFIG_KEY, added.length === 0 ? undefined : added);
}

/** `added` with `language` when it lacks it, else without it. A language of the included model stays enabled. */
export function toggledLanguage(added: readonly string[], language: DictationLanguage): readonly string[] {
  if (isIncludedDictationLanguage(language)) return added;
  return added.includes(language) ? added.filter((tag) => tag !== language) : [...added, language];
}

/** The tags of `added` that need a speech model this version knows. */
export function languagesToDownload(added: readonly string[]): DictationLanguage[] {
  return [...new Set(added.filter(isDictationLanguage).filter((language) => !isIncludedDictationLanguage(language)))];
}

/** Every language the user dictates in, the included ones first. */
export function enabledLanguages(added: readonly string[]): DictationLanguage[] {
  return [...INCLUDED_DICTATION_LANGUAGES, ...languagesToDownload(added)];
}

/** Enables the language of the app locale that the user set up the app in. */
export function enableLanguageOfLocale(locale: string): void {
  const language = dictationLanguageOfLocale(locale);
  const added = readAddedLanguages();
  if (language === null || enabledLanguages(added).includes(language)) return;
  saveAddedLanguages([...added, language]);
}
