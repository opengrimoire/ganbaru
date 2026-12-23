import { describe, expect, it } from "vitest";
import npm from "../../../../../third-party-notices/npm.txt?raw";
import other from "../../../../../third-party-notices/other.txt?raw";
import rust from "../../../../../third-party-notices/rust.txt?raw";
import { parseThirdPartyNotices } from "./third-party-notices";

const gradleFiles = import.meta.glob<string>([
  "../../../src-tauri/gen/android/app/build.gradle.kts",
  "../../../../../crates/ganbaru-mobile-*/android/build.gradle.kts",
], { eager: true, query: "?raw", import: "default" });

const rule = (character: string): string => character.repeat(80);

describe("parseThirdPartyNotices", () => {
  it("separates the software from its license text and keeps shorter rules inside the text", () => {
    const source = `Introduction.\n\n${rule("=")}\na, b\n${rule("-")}\nFirst\n=====\n\nSecond\n\n${rule("=")}\r\nc\r\n${rule("-")}\r\nThird\r\n`;
    expect(parseThirdPartyNotices(source)).toEqual([
      { names: "a, b", paragraphs: ["First\n=====", "Second"] },
      { names: "c", paragraphs: ["Third"] },
    ]);
  });

  it("refuses a notice without a license text", () => {
    expect(() => parseThirdPartyNotices(`${rule("=")}\na\n`)).toThrow("no license text");
  });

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
    expect(parseThirdPartyNotices(`${rule("=")}\na\n${rule("-")}\n${text}`)[0].paragraphs).toEqual([
      "Apache License\nVersion 2.0, January 2004",
      "Copyright (c) 2020 A person with a name that is long enough to fill a line\nCopyright (c) 2021 Another person",
      "\"License\" shall mean the terms and conditions for use, reproduction, and distribution as defined by this document.",
      "* Redistributions of source code must retain the above copyright notice, this list of conditions.\n* Redistributions in binary form must reproduce the above notice.",
    ]);
  });

  it.each([["rust", rust], ["npm", npm], ["other", other]])("reads every notice of the shipped %s file", (_name, source) => {
    const notices = parseThirdPartyNotices(source);
    expect(notices.length).toBeGreaterThan(5);
    expect(notices.filter((notice) => !notice.names || notice.paragraphs.length === 0)).toEqual([]);
    const words = (text: string): string[] => text.split(/\s+/u).filter(Boolean);
    const shown = notices.flatMap((notice) => [notice.names, ...notice.paragraphs]).flatMap(words);
    const rules = [rule("="), rule("-")];
    const written = words(source.slice(source.indexOf(rule("=")))).filter((word) => !rules.includes(word));
    expect(shown).toEqual(written);
  });

  it("names every Android library that the Gradle projects ask for", () => {
    const libraries = Object.values(gradleFiles)
      .flatMap((source) => [...source.matchAll(/^\s*(?:implementation|api)\("([^":]+:[^":]+):[^"]+"\)/gmu)])
      .map((match) => match[1]);
    const named = new Set(parseThirdPartyNotices(other).flatMap((notice) => notice.names.split(", ")));
    expect(libraries.length).toBeGreaterThan(5);
    expect(libraries.filter((library) => !named.has(library))).toEqual([]);
  });
});
