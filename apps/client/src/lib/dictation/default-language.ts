/**
 * The language that every dictation starts in. The choice is a portable preference, and a language picked for one
 * dictation does not change it.
 */

import { getConfigKey, setConfigKey } from "$lib/vault/config";
import { dictationLanguageOfLocale, isDictationLanguage, type DictationLanguage } from "./languages";

/** Portable preference with the default language. It is absent while dictation follows the display language. */
export const DEFAULT_DICTATION_LANGUAGE_CONFIG_KEY = "preferences.dictationLanguage";

/** What every dictation starts in: the display language, one language, or whatever language it finds. */
export type DefaultDictationLanguage = "display" | "automatic" | DictationLanguage;

/** Whether `value` is a choice for the default language. */
export function isDefaultDictationLanguage(value: unknown): value is DefaultDictationLanguage {
  return value === "display" || value === "automatic" || isDictationLanguage(value);
}

/** The saved choice. A newer version of the app on another device can save one that this version does not know. */
export function readDefaultLanguage(): DefaultDictationLanguage {
  const saved = getConfigKey<unknown>(DEFAULT_DICTATION_LANGUAGE_CONFIG_KEY, undefined);
  return isDefaultDictationLanguage(saved) ? saved : "display";
}

/** Saves the choice; following the display language removes the preference. */
export function saveDefaultLanguage(choice: DefaultDictationLanguage): void {
  setConfigKey(DEFAULT_DICTATION_LANGUAGE_CONFIG_KEY, choice === "display" ? undefined : choice);
}

/**
 * The language a dictation starts in, or null when it finds the language by itself. A chosen language that this device
 * cannot hear gives way to the display language, and that one to finding the language.
 *
 * @param usable The languages this device can hear.
 * @param locale The display language.
 */
export function startingLanguage(
  choice: DefaultDictationLanguage,
  usable: readonly DictationLanguage[],
  locale: string,
): DictationLanguage | null {
  if (choice === "automatic") return null;
  if (choice !== "display" && usable.includes(choice)) return choice;
  const displayed = dictationLanguageOfLocale(locale);
  return displayed !== null && usable.includes(displayed) ? displayed : null;
}
