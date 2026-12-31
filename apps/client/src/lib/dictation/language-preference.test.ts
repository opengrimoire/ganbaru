import { describe, expect, it } from "vitest";
import {
  DICTATION_LANGUAGE_STORAGE_KEY,
  readDictationLanguage,
  writeDictationLanguage,
  type DictationLanguageStorage,
} from "./language-preference";

function storageWith(value: string | null): DictationLanguageStorage & { stored: Map<string, string> } {
  const stored = new Map<string, string>(value === null ? [] : [[DICTATION_LANGUAGE_STORAGE_KEY, value]]);
  return { stored, getItem: (key) => stored.get(key) ?? null, setItem: (key, next) => { stored.set(key, next); } };
}

describe("dictation language", () => {
  it("prefers the last choice, then the first language it understands, then English", () => {
    expect(readDictationLanguage(["es"], storageWith("it"))).toBe("it");
    expect(readDictationLanguage(["fr-CA", "pt-BR", "es"], storageWith(null))).toBe("pt");
    expect(readDictationLanguage(["ES-419"], storageWith("klingon"))).toBe("es");
    expect(readDictationLanguage(["ja"], null)).toBe("en");
  });

  it("works when the webview refuses storage", () => {
    const refusing: DictationLanguageStorage = {
      getItem: () => { throw new Error("refused"); },
      setItem: () => { throw new Error("refused"); },
    };
    expect(readDictationLanguage(["es-MX"], refusing)).toBe("es");
    expect(writeDictationLanguage("es", refusing)).toBe(false);
  });

  it("remembers a choice", () => {
    const storage = storageWith(null);
    expect(writeDictationLanguage("pt", storage)).toBe(true);
    expect(readDictationLanguage(["en"], storage)).toBe("pt");
  });
});
