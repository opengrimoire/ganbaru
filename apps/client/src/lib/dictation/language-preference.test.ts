import { describe, expect, it } from "vitest";
import {
  DICTATION_LANGUAGE_STORAGE_KEY,
  readDictationCandidates,
  writeDictationLanguage,
  type DictationLanguageStorage,
} from "./language-preference";

const INCLUDED = ["en", "es", "it", "pt"] as const;

function storageWith(value: string | null): DictationLanguageStorage & { stored: Map<string, string> } {
  const stored = new Map<string, string>(value === null ? [] : [[DICTATION_LANGUAGE_STORAGE_KEY, value]]);
  return {
    stored,
    getItem: (key) => stored.get(key) ?? null,
    setItem: (key, next) => { stored.set(key, next); },
  };
}

describe("the languages to expect", () => {
  it("start with the last one, then the first enabled one of the system, then English", () => {
    expect(readDictationCandidates(INCLUDED, ["es"], storageWith("it"))).toEqual(["it", "en", "es", "pt"]);
    expect(readDictationCandidates(INCLUDED, ["fr-CA", "pt-BR", "es"], storageWith(null))[0]).toBe("pt");
    expect(readDictationCandidates([...INCLUDED, "fr"], ["fr-CA", "pt-BR"], storageWith(null))[0]).toBe("fr");
    expect(readDictationCandidates(INCLUDED, ["ES-419"], storageWith("klingon"))[0]).toBe("es");
    expect(readDictationCandidates(INCLUDED, ["ja"], null)[0]).toBe("en");
  });

  it("leave out a remembered language that is off", () => {
    expect(readDictationCandidates(INCLUDED, ["es"], storageWith("fr"))).toEqual(["es", "en", "it", "pt"]);
  });

  it("work when the webview refuses storage", () => {
    const refusing: DictationLanguageStorage = {
      getItem: () => { throw new Error("refused"); },
      setItem: () => { throw new Error("refused"); },
    };
    expect(readDictationCandidates(INCLUDED, ["es-MX"], refusing)[0]).toBe("es");
    expect(writeDictationLanguage("es", refusing)).toBe(false);
  });

  it("remember the language that was heard", () => {
    const storage = storageWith(null);
    expect(writeDictationLanguage("pt", storage)).toBe(true);
    expect(readDictationCandidates(INCLUDED, ["en"], storage)[0]).toBe("pt");
  });
});
