import { describe, expect, it } from "vitest";
import npm from "../../../../../third-party-notices/npm.txt?raw";
import other from "../../../../../third-party-notices/other.txt?raw";
import rust from "../../../../../third-party-notices/rust.txt?raw";
import { NPM_DEPENDENCY_CREDITS, RUST_DEPENDENCY_CREDITS } from "./dependency-credits.generated";
import { filterShippedSoftware, parseThirdPartyNotices, readLicenseParagraphs } from "./third-party-notices";

const gradleFiles = import.meta.glob<string>([
  "../../../src-tauri/gen/android/app/build.gradle.kts",
  "../../../../../crates/ganbaru-mobile-*/android/build.gradle.kts",
], { eager: true, query: "?raw", import: "default" });

const rule = (character: string): string => character.repeat(80);

describe("parseThirdPartyNotices", () => {
  it("gives each listed package every text that names it and keeps shorter rules inside the text", () => {
    const source = `Introduction.\n\na (MIT)\nb ((MIT OR ISC) AND Zlib)\n\n${rule("=")}\na, b\n${rule("-")}\nFirst\n=====\n\n${rule("=")}\r\nb\r\n${rule("-")}\r\nSecond\r\n`;
    expect(parseThirdPartyNotices(source).map(({ texts, ...entry }) => ({ ...entry, texts: texts.map((text) => text.trim()) }))).toEqual([
      { name: "a", license: "MIT", texts: ["First\n====="] },
      { name: "b", license: "(MIT OR ISC) AND Zlib", texts: ["First\n=====", "Second"] },
    ]);
  });

  it("refuses a notice without a license text or with a name outside the list", () => {
    expect(() => parseThirdPartyNotices(`a (MIT)\n\n${rule("=")}\na\n`)).toThrow("no license text");
    expect(() => parseThirdPartyNotices(`a (MIT)\n\n${rule("=")}\nb\n${rule("-")}\nText\n`)).toThrow("do not list b");
  });

  it.each([["rust", rust], ["npm", npm], ["other", other]])("reads a license text for all software of the shipped %s file", (_name, source) => {
    const software = parseThirdPartyNotices(source);
    expect(software.length).toBeGreaterThan(5);
    expect(new Set(software.map(({ name }) => name)).size).toBe(software.length);
    expect(software.filter(({ texts }) => texts.length === 0)).toEqual([]);
    const words = (text: string): string[] => text.split(/\s+/u).filter(Boolean);
    for (const text of new Set(software.flatMap(({ texts }) => texts))) {
      expect(readLicenseParagraphs(text).flatMap(words)).toEqual(words(text));
    }
  });

  it("holds the packages that Ganbaru uses directly under the names of their credits", () => {
    const names = (source: string): Set<string> => new Set(parseThirdPartyNotices(source).map(({ name }) => name));
    const withoutText = (credits: readonly { name: string }[], source: string): string[] => {
      const shipped = names(source);
      return credits.map(({ name }) => name).filter((name) => !shipped.has(name));
    };
    expect(withoutText(RUST_DEPENDENCY_CREDITS, rust)).not.toContain("tauri");
    expect(withoutText(RUST_DEPENDENCY_CREDITS, rust).length).toBeLessThan(RUST_DEPENDENCY_CREDITS.length / 4);
    expect(withoutText(NPM_DEPENDENCY_CREDITS, npm)).not.toContain("svelte");
  });

  it("names every Android library that the Gradle projects ask for", () => {
    const libraries = Object.values(gradleFiles)
      .flatMap((source) => [...source.matchAll(/^\s*(?:implementation|api)\("([^":]+:[^":]+):[^"]+"\)/gmu)])
      .map((match) => match[1]);
    const named = new Set(parseThirdPartyNotices(other).map(({ name }) => name));
    expect(libraries.length).toBeGreaterThan(5);
    expect(libraries.filter((library) => !named.has(library))).toEqual([]);
  });
});

describe("filterShippedSoftware", () => {
  it("finds software by words of the name and the license", () => {
    const adler = { name: "adler2", license: "0BSD OR MIT", texts: [] };
    const aead = { name: "aead", license: "Apache-2.0", texts: [] };
    expect(filterShippedSoftware([adler, aead], "mit ADLER")).toEqual([adler]);
    expect(filterShippedSoftware([adler, aead], "apache")).toEqual([aead]);
  });
});

describe("readLicenseParagraphs", () => {
  it("joins hard-wrapped lines at any indentation and keeps the lines that stand on their own", () => {
    const text = [
      "                                 Apache License",
      "                           Version 2.0, January 2004",
      "",
      "Copyright (c) 2020 A person with a name that is long enough to fill a line",
      "Copyright (c) 2021 Another person",
      "",
      "      \"License\" shall mean the terms and conditions for use, reproduction,",
      "      and distribution as defined by this document.",
      "",
      "    * Redistributions of source code must retain the above copyright notice,",
      "      this list of conditions.",
      "    * Redistributions in binary form must reproduce the above notice.",
    ].join("\n");
    expect(readLicenseParagraphs(text)).toEqual([
      "Apache License\nVersion 2.0, January 2004",
      "Copyright (c) 2020 A person with a name that is long enough to fill a line\nCopyright (c) 2021 Another person",
      "\"License\" shall mean the terms and conditions for use, reproduction, and distribution as defined by this document.",
      "* Redistributions of source code must retain the above copyright notice, this list of conditions.\n* Redistributions in binary form must reproduce the above notice.",
    ]);
  });
});
