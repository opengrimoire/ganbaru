import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createNewVaultDefaults,
  markNewVaultDefaultsPending,
  newVaultDefaultsPending,
} from "./new-vault-defaults";

function memoryStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> {
  const values = new Map<string, string>();
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
  };
}

const EXISTS = new Error("exists");
const items = ["first", "second", "third"] as const;

function seeding(create: (item: string) => Promise<void>) {
  return { items, create, alreadyExists: (error: unknown) => error === EXISTS };
}

describe("new vault defaults", () => {
  afterEach(() => vi.restoreAllMocks());

  it("creates the items in order, only in a vault marked as new, and only once", async () => {
    const storage = memoryStorage();
    const create = vi.fn(async (_item: string) => {});
    await createNewVaultDefaults(storage, "music-playlists", "vault-a", seeding(create));
    expect(create).not.toHaveBeenCalled();

    markNewVaultDefaultsPending(storage, "vault-a");
    await createNewVaultDefaults(storage, "music-playlists", "vault-b", seeding(create));
    expect(create).not.toHaveBeenCalled();

    await createNewVaultDefaults(storage, "music-playlists", "vault-a", seeding(create));
    await createNewVaultDefaults(storage, "music-playlists", "vault-a", seeding(create));
    expect(create.mock.calls.map(([item]) => item)).toEqual(["first", "second", "third"]);
  });

  it("keeps each set of defaults pending on its own", async () => {
    const storage = memoryStorage();
    markNewVaultDefaultsPending(storage, "vault");
    await createNewVaultDefaults(storage, "quick-note-tags", "vault", seeding(async () => {}));
    expect(newVaultDefaultsPending(storage, "quick-note-tags", "vault")).toBe(false);
    expect(newVaultDefaultsPending(storage, "music-playlists", "vault")).toBe(true);
  });

  it("counts an item that is already there as created, and keeps the set pending after any other failure", async () => {
    const storage = memoryStorage();
    markNewVaultDefaultsPending(storage, "vault");
    vi.spyOn(console, "warn").mockImplementation(() => {});
    await createNewVaultDefaults(storage, "music-playlists", "vault", seeding(async (item) => {
      if (item === "second") throw new Error("database locked");
    }));
    expect(newVaultDefaultsPending(storage, "music-playlists", "vault")).toBe(true);

    const created: string[] = [];
    await createNewVaultDefaults(storage, "music-playlists", "vault", seeding(async (item) => {
      if (item === "first") throw EXISTS;
      created.push(item);
    }));
    expect(created).toEqual(["second", "third"]);
    expect(newVaultDefaultsPending(storage, "music-playlists", "vault")).toBe(false);
  });
});
