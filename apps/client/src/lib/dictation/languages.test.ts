import { describe, expect, it } from "vitest";
import recognizer from "../../../../../crates/ganbaru-dictation/src/language.rs?raw";
import {
  DICTATION_LANGUAGES,
  INCLUDED_DICTATION_LANGUAGES,
  dictationLanguageName,
  dictationLanguageOfLocale,
} from "./languages";

describe("dictation languages", () => {
  it("lists the languages of the recognizer, each once", () => {
    const models = recognizer.slice(recognizer.indexOf("static MODELS"), recognizer.indexOf("#[cfg(test)]\nmod tests"));
    const codes = [...models.matchAll(/Spoken::(?:same|new)\(\s*"([^"]+)"/gu)].map(([, code]) => code);
    expect(codes.slice(0, INCLUDED_DICTATION_LANGUAGES.length).sort()).toEqual([...INCLUDED_DICTATION_LANGUAGES].sort());
    expect([...DICTATION_LANGUAGES].sort()).toEqual(codes.sort());
  });

  it("names every language", () => {
    for (const language of DICTATION_LANGUAGES) expect(dictationLanguageName(language).label).not.toBe(language);
    expect(dictationLanguageName("fr")).toMatchObject({ label: "French", nativeLabel: "Français" });
    expect(dictationLanguageName("pt").nativeLabel).toBe("Português");
  });

  it("finds the language of a locale", () => {
    for (const [locale, language] of [
      ["ES-419", "es"],
      ["pt-BR", "pt"],
      ["zh-Hant-TW", "zh-Hans"],
      ["sr-Latn-RS", "sr-Latn"],
      ["sr-RS", "sr-Cyrl"],
      ["no", "nb"],
      ["fil", null],
      ["", null],
    ] as const) expect(dictationLanguageOfLocale(locale)).toBe(language);
  });
});
