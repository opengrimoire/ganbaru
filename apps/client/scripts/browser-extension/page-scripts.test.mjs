import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const EXTENSION_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "..",
  "extensions",
  "chromium",
);

const PAGES = readdirSync(EXTENSION_DIR).filter((name) => name.endsWith(".html"));

describe("Chromium extension pages", () => {
  it.each(PAGES)("%s loads a script and styles that exist", (page) => {
    const html = readFileSync(path.join(EXTENSION_DIR, page), "utf8");
    const scripts = [...html.matchAll(/<script src="([^"]+)" type="module"><\/script>/g)].map((match) => match[1]);
    const styles = [...html.matchAll(/<link rel="stylesheet" href="([^"]+)"/g)].map((match) => match[1]);

    expect(scripts).not.toEqual([]);
    for (const file of [...scripts, ...styles]) {
      expect(existsSync(path.join(EXTENSION_DIR, file)), `${page} names ${file}`).toBe(true);
    }
  });
});
