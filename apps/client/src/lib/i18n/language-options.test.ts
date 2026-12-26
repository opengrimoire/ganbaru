import { describe, expect, it } from "vitest";
import { languageOptions } from "./language-options";
import { LANGUAGE_PREFERENCES, PLANNED_LOCALES, isLanguagePreference } from "./locales";
import { plannedLanguageEntries } from "./pre-vault-language";

describe("languageOptions", () => {
  it("lists the selectable languages first, then every planned one in the welcome screen's order", () => {
    const options = languageOptions(["es-MX"], "System language");

    expect(options.filter((option) => !option.unavailableReason).map((option) => option.value)).toEqual([...LANGUAGE_PREFERENCES]);
    expect(options.slice(LANGUAGE_PREFERENCES.length).map((option) => option.value)).toEqual(plannedLanguageEntries().map((entry) => entry.id));
    expect(options).toHaveLength(LANGUAGE_PREFERENCES.length + PLANNED_LOCALES.length);
  });

  it("never gives a planned language a value that could be saved as the preference", () => {
    const planned = languageOptions(["es-MX"], "System language").filter((option) => option.unavailableReason);

    expect(planned.some((option) => isLanguagePreference(option.value))).toBe(false);
  });

  it("gives every option an own name, the system one that of the language it resolves to", () => {
    const options = languageOptions(["es-MX"], "Idioma del sistema");
    const find = (value: string) => options.find((option) => option.value === value);

    expect(find("system")).toEqual({ value: "system", label: "Idioma del sistema", summary: "Español" });
    expect(find("en")).toMatchObject({ label: "English", summary: "English" });
    expect(find("es")).toMatchObject({ label: "Spanish", summary: "Español" });
    expect(find("ja")).toMatchObject({ label: "Japanese", summary: "日本語" });
    expect(find("fil")).toMatchObject({ label: "Filipino", summary: "Filipino" });
  });

  it("keeps a right-to-left note's punctuation in place", () => {
    const options = languageOptions(["es-MX"], "System language");

    expect(options.find((option) => option.value === "ar")?.unavailableReason).toBe("\u2067قريبًا. أعتذر عن الإزعاج.\u2069");
    expect(options.find((option) => option.value === "sv")?.unavailableReason).toBe("Kommer snart. Jag ber om ursäkt för besväret.");
  });
});
