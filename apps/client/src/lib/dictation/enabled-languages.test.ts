import { beforeEach, describe, expect, it, vi } from "vitest";

const saved = vi.hoisted(() => ({ value: undefined as unknown }));
vi.mock("$lib/vault/config", () => ({
  getConfigKey: (_key: string, fallback: unknown) => saved.value ?? fallback,
  setConfigKey: (_key: string, value: unknown) => { saved.value = value; },
}));

import {
  enabledLanguages,
  enableLanguageOfLocale,
  languagesToDownload,
  readAddedLanguages,
  saveAddedLanguages,
  toggledLanguage,
} from "./enabled-languages";

beforeEach(() => { saved.value = undefined; });

describe("enabled dictation languages", () => {
  it("always has the included languages and adds the saved ones once", () => {
    expect(enabledLanguages([])).toEqual(["en", "es", "it", "pt"]);
    expect(enabledLanguages(["fr", "es", "fr"])).toEqual(["en", "es", "it", "pt", "fr"]);
  });

  it("does not use a language of a newer version but keeps it when another one changes", () => {
    expect(languagesToDownload(["tlh", "fr"])).toEqual(["fr"]);
    expect(toggledLanguage(["tlh", "fr"], "fr")).toEqual(["tlh"]);
    expect(toggledLanguage(["tlh"], "de")).toEqual(["tlh", "de"]);
  });

  it("cannot turn an included language off", () => {
    expect(toggledLanguage(["fr"], "en")).toEqual(["fr"]);
  });

  it("reads a damaged value as no choice, and removes an empty one", () => {
    saved.value = { fr: true };
    expect(readAddedLanguages()).toEqual([]);
    saved.value = ["fr", 3];
    expect(readAddedLanguages()).toEqual(["fr"]);
    saveAddedLanguages([]);
    expect(saved.value).toBeUndefined();
  });

  it("enables the language of the setup only when it needs a model", () => {
    enableLanguageOfLocale("es");
    enableLanguageOfLocale("fil");
    expect(saved.value).toBeUndefined();
    enableLanguageOfLocale("fr");
    enableLanguageOfLocale("fr");
    expect(saved.value).toEqual(["fr"]);
  });
});
