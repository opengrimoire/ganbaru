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
      { names: "a, b", blocks: [{ kind: "paragraph", text: "First =====" }, { kind: "paragraph", text: "Second" }] },
      { names: "c", blocks: [{ kind: "paragraph", text: "Third" }] },
    ]);
  });

  it("refuses a notice without a license text", () => {
    expect(() => parseThirdPartyNotices(`${rule("=")}\na\n`)).toThrow("no license text");
  });

  it.each([["rust", rust], ["npm", npm], ["other", other]])("reads every notice of the shipped %s file", (_name, source) => {
    const notices = parseThirdPartyNotices(source);
    expect(notices.length).toBeGreaterThan(5);
    expect(notices.filter((notice) => !notice.names || notice.blocks.length === 0)).toEqual([]);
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
