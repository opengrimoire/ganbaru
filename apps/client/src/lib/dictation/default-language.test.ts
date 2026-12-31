import { describe, expect, it } from "vitest";
import { isDefaultDictationLanguage, startingLanguage } from "./default-language";

const INCLUDED = ["en", "es", "it", "pt"] as const;

describe("the language a dictation starts in", () => {
  it("is the display language until the user chooses another one", () => {
    expect(startingLanguage("display", INCLUDED, "es-MX")).toBe("es");
    expect(startingLanguage("pt", INCLUDED, "es")).toBe("pt");
  });

  it("is open when the user chooses automatic, or when the device cannot hear the display language", () => {
    expect(startingLanguage("automatic", INCLUDED, "en")).toBeNull();
    expect(startingLanguage("display", INCLUDED, "fr")).toBeNull();
    expect(startingLanguage("display", INCLUDED, "eo")).toBeNull();
  });

  it("returns to the display language while the device cannot hear the chosen one", () => {
    expect(startingLanguage("fr", INCLUDED, "en")).toBe("en");
    expect(startingLanguage("fr", [...INCLUDED, "fr"], "en")).toBe("fr");
  });
});

it("knows the choices of this version only", () => {
  expect(["display", "automatic", "zh-Hans"].every(isDefaultDictationLanguage)).toBe(true);
  expect([null, "", "klingon", ["en"]].some(isDefaultDictationLanguage)).toBe(false);
});
