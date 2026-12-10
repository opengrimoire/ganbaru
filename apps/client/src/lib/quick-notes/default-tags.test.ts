import { describe, expect, it, vi } from "vitest";
import { QUICK_NOTE_BACKGROUNDS } from "./types";
import {
  defaultQuickNoteTagsPending,
  markDefaultQuickNoteTagsPending,
  QUICK_NOTE_DEFAULT_TAGS,
  seedDefaultQuickNoteTags,
  type QuickNoteDefaultTag,
} from "./default-tags";

function memoryStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> {
  const values = new Map<string, string>();
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
  };
}

const DUPLICATE = new Error("duplicate");

function seeding(create: (tag: QuickNoteDefaultTag, name: string) => Promise<void>) {
  return { create, name: (key: string) => `name:${key}`, alreadyExists: (error: unknown) => error === DUPLICATE };
}

describe("default quick note tags", () => {
  it("are Ideas, Quotes, and Journal with Journal's mind background, each in its own valid palette slot", () => {
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.key)).toEqual(["ideas", "quotes", "journal"]);
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.color)).toEqual([8, 26, 23]);
    expect(QUICK_NOTE_DEFAULT_TAGS.map((tag) => tag.background)).toEqual([null, null, "mind"]);
    expect(QUICK_NOTE_BACKGROUNDS).toContain("mind");
  });

  it("creates the tags in order, named in the current language, only for a vault marked as new, and only once", async () => {
    const storage = memoryStorage();
    const create = vi.fn(async (_tag: QuickNoteDefaultTag, _name: string) => {});
    await seedDefaultQuickNoteTags(storage, "vault-a", seeding(create));
    expect(create).not.toHaveBeenCalled();

    markDefaultQuickNoteTagsPending(storage, "vault-a");
    await seedDefaultQuickNoteTags(storage, "vault-b", seeding(create));
    expect(create).not.toHaveBeenCalled();

    await seedDefaultQuickNoteTags(storage, "vault-a", seeding(create));
    expect(create.mock.calls.map(([tag, name]) => [tag.key, name])).toEqual([
      ["ideas", "name:ideas"],
      ["quotes", "name:quotes"],
      ["journal", "name:journal"],
    ]);
    expect(defaultQuickNoteTagsPending(storage, "vault-a")).toBe(false);

    await seedDefaultQuickNoteTags(storage, "vault-a", seeding(create));
    expect(create).toHaveBeenCalledTimes(3);
  });

  it("counts a tag whose name is taken as created, and keeps the tags pending after any other failure", async () => {
    const storage = memoryStorage();
    markDefaultQuickNoteTagsPending(storage, "vault");
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await seedDefaultQuickNoteTags(storage, "vault", seeding(async (tag) => {
      if (tag.key === "quotes") throw new Error("database locked");
    }));
    expect(defaultQuickNoteTagsPending(storage, "vault")).toBe(true);

    const created: string[] = [];
    await seedDefaultQuickNoteTags(storage, "vault", seeding(async (tag) => {
      if (tag.key === "ideas") throw DUPLICATE;
      created.push(tag.key);
    }));
    expect(created).toEqual(["quotes", "journal"]);
    expect(defaultQuickNoteTagsPending(storage, "vault")).toBe(false);
    warn.mockRestore();
  });
});
