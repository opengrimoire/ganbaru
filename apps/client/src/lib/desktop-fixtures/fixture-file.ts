/**
 * Files that the GPUI desktop app in `apps/desktop/` reads and that TypeScript owns.
 *
 * A fixture test computes the content and compares it with the committed file. So the test fails
 * when a rule changes here and the desktop app does not know it yet. Run the tests of this folder
 * with `UPDATE_DESKTOP_FIXTURES=1` to write the files.
 */
import { expect, vi } from "vitest";

const { existsSync, mkdirSync, readFileSync, writeFileSync } = await vi.importActual<{
  existsSync: (path: URL) => boolean;
  mkdirSync: (path: URL, options: { recursive: true }) => void;
  readFileSync: (path: URL, encoding: "utf8") => string;
  writeFileSync: (path: URL, content: string) => void;
}>("node:fs");
const { env } = await vi.importActual<{
  env: Readonly<Record<string, string | undefined>>;
}>("node:process");

const DESKTOP_ROOT = new URL("../../../../desktop/", import.meta.url);
const CLIENT_ROOT = new URL("../../../", import.meta.url);
const UPDATE = env.UPDATE_DESKTOP_FIXTURES === "1";

/** Reads a text file of the client package. */
export function readClientFile(path: string): string {
  return readFileSync(new URL(path, CLIENT_ROOT), "utf8");
}

/** Reads a text file of the desktop workspace. */
export function readDesktopFile(path: string): string {
  return readFileSync(new URL(path, DESKTOP_ROOT), "utf8");
}

/** Compares a generated text file of the desktop workspace, or writes it in update mode. */
export function expectDesktopFile(path: string, content: string): void {
  const url = new URL(path, DESKTOP_ROOT);
  if (UPDATE) {
    mkdirSync(new URL(".", url), { recursive: true });
    writeFileSync(url, content);
    return;
  }
  expect(existsSync(url) ? readFileSync(url, "utf8") : undefined, staleMessage(path)).toBe(content);
}

/** Compares a golden fixture in `apps/desktop/fixtures/`, or writes it in update mode. */
export function expectDesktopFixture(name: string, value: unknown): void {
  expectDesktopFile(`fixtures/${name}.json`, `${JSON.stringify(value, null, 1)}\n`);
}

function staleMessage(path: string): string {
  return `apps/desktop/${path} is stale: run this test with UPDATE_DESKTOP_FIXTURES=1 and check the desktop app`;
}
