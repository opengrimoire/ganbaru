import { describe, expect, it } from "vitest";
import {
  DICTATION_LANGUAGE_STORAGE_KEY,
  FIXED_DICTATION_LANGUAGE_STORAGE_KEY,
  readDictationCandidates,
  readFixedDictationLanguage,
  writeDictationLanguage,
  writeFixedDictationLanguage,
  type DictationLanguageStorage,
} from "./language-preference";

const INCLUDED = ["en", "es", "it", "pt"] as const;

function storageWith(value: string | null): DictationLanguageStorage & { stored: Map<string, string> } {
  const stored = new Map<string, string>(value === null ? [] : [[DICTATION_LANGUAGE_STORAGE_KEY, value]]);
  return {
    stored,
    getItem: (key) => stored.get(key) ?? null,
    setItem: (key, next) => { stored.set(key, next); },
    removeItem: (key) => { stored.delete(key); },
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
      removeItem: () => { throw new Error("refused"); },
    };
    expect(readDictationCandidates(INCLUDED, ["es-MX"], refusing)[0]).toBe("es");
    expect(writeDictationLanguage("es", refusing)).toBe(false);
    expect(readFixedDictationLanguage(INCLUDED, refusing)).toBeNull();
    expect(writeFixedDictationLanguage("es", refusing)).toBe(false);
    expect(writeFixedDictationLanguage(null, refusing)).toBe(false);
  });

  it("remember the language that was heard", () => {
    const storage = storageWith(null);
    expect(writeDictationLanguage("pt", storage)).toBe(true);
    expect(readDictationCandidates(INCLUDED, ["en"], storage)[0]).toBe("pt");
  });
});

describe("the fixed language", () => {
  it("stays until the user returns to automatic", () => {
    const storage = storageWith("es");
    expect(readFixedDictationLanguage(INCLUDED, storage)).toBeNull();
    expect(writeFixedDictationLanguage("pt", storage)).toBe(true);
    expect(readFixedDictationLanguage(INCLUDED, storage)).toBe("pt");
    expect(readDictationCandidates(INCLUDED, ["en"], storage)[0]).toBe("es");
    expect(writeFixedDictationLanguage(null, storage)).toBe(true);
    expect(readFixedDictationLanguage(INCLUDED, storage)).toBeNull();
  });

  it("does not count while it is off or unknown", () => {
    const storage = storageWith(null);
    writeFixedDictationLanguage("fr", storage);
    expect(readFixedDictationLanguage(INCLUDED, storage)).toBeNull();
    expect(readFixedDictationLanguage([...INCLUDED, "fr"], storage)).toBe("fr");
    storage.stored.set(FIXED_DICTATION_LANGUAGE_STORAGE_KEY, "klingon");
    expect(readFixedDictationLanguage(INCLUDED, storage)).toBeNull();
  });
});
