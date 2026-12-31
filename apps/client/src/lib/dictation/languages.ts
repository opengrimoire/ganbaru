import { APP_LOCALES, LOCALE_METADATA, PLANNED_LOCALES } from "$lib/i18n/locales";

/** The languages of the speech model that every installation includes. */
export const INCLUDED_DICTATION_LANGUAGES = ["en", "es", "it", "pt"] as const;

/** Every language the speech recognizer has a model for, as BCP 47 tags. */
export const DICTATION_LANGUAGES = [
  ...INCLUDED_DICTATION_LANGUAGES,
  "fr", "de", "ar", "hi", "mr", "ur", "id", "ms", "pl", "cs", "sk", "tr", "az", "ru", "uk", "nl", "sv", "nb", "nn",
  "da", "is", "af", "ro", "sq", "hu", "fi", "et", "lt", "lv", "bg", "sr-Cyrl", "sr-Latn", "hr", "bs", "sl", "mk",
  "be", "el", "he", "fa", "kk", "ky", "tg", "tk", "tt", "ba", "uz-Latn", "uz-Cyrl", "mn", "ka", "hy", "kmr", "ckb",
  "bn", "gu", "pa", "si", "or", "as", "ta", "te", "kn", "ml", "km", "my", "th", "lo", "vi", "zh-Hans", "yue", "ja",
  "ko", "am",
] as const;
export type DictationLanguage = (typeof DICTATION_LANGUAGES)[number];

/** The languages a speaker may use, the most likely one first. */
export type DictationCandidates = readonly [DictationLanguage, ...DictationLanguage[]];

/** Tags of the system for languages that the recognizer names differently. */
const LOCALE_ALIASES: Readonly<Record<string, DictationLanguage>> = Object.freeze({
  zh: "zh-Hans",
  sr: "sr-Cyrl",
  uz: "uz-Latn",
  no: "nb",
  ku: "kmr",
  iw: "he",
  in: "id",
});

/** The names of a language, as language selectors show them. */
export interface DictationLanguageName {
  /** The English name. */
  readonly label: string;
  /** The name in the language itself. */
  readonly nativeLabel: string;
}

const NAMES: ReadonlyMap<string, DictationLanguageName> = new Map<string, DictationLanguageName>([
  ...PLANNED_LOCALES.map((locale) => [locale.id, locale] as const),
  ...APP_LOCALES.map((locale) => [locale, LOCALE_METADATA[locale]] as const),
  // The app plans a translation for each side of the Atlantic, and the recognizer hears both.
  ["pt", { label: "Portuguese", nativeLabel: "Português" }],
]);

/** Whether `value` is the tag of a language the recognizer understands. */
export function isDictationLanguage(value: unknown): value is DictationLanguage {
  return DICTATION_LANGUAGES.some((language) => language === value);
}

/** Whether every installation hears `language` without a download. */
export function isIncludedDictationLanguage(language: DictationLanguage): boolean {
  return INCLUDED_DICTATION_LANGUAGES.some((included) => included === language);
}

/** The names of `language`. */
export function dictationLanguageName(language: DictationLanguage): DictationLanguageName {
  return NAMES.get(language) ?? { label: language, nativeLabel: language };
}

/** The language a person with this system or app locale speaks, or null when the recognizer has no model for it. */
export function dictationLanguageOfLocale(locale: string): DictationLanguage | null {
  const parts = locale.toLowerCase().split("-");
  for (let length = parts.length; length > 0; length -= 1) {
    const tag = parts.slice(0, length).join("-");
    const found = DICTATION_LANGUAGES.find((language) => language.toLowerCase() === tag) ?? LOCALE_ALIASES[tag];
    if (found !== undefined) return found;
  }
  return null;
}
