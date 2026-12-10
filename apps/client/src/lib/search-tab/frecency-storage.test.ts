import { describe, expect, it } from "vitest";
import { forgetPlaceUse, readFrecency, recordPlaceUse, type FrecencyStorage } from "./frecency-storage";

function memoryStorage(): FrecencyStorage & { values: Map<string, string> } {
  const values = new Map<string, string>();
  return {
    values,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => { values.set(key, value); },
  };
}

const NOW = 1_000_000;

describe("search tab frecency storage", () => {
  it("keeps each vault's uses apart", () => {
    const storage = memoryStorage();
    recordPlaceUse("vault-a", "page:n1", "caf", NOW, storage);
    expect(readFrecency("vault-a", NOW, storage).places.map((entry) => entry.key)).toEqual(["page:n1"]);
    expect(readFrecency("vault-b", NOW, storage).places).toEqual([]);
  });

  it("reads the stored value again before writing, so another window's use is kept", () => {
    const storage = memoryStorage();
    recordPlaceUse("vault", "page:n1", "", NOW, storage);
    const otherWindow = memoryStorage();
    otherWindow.values.set([...storage.values.keys()][0] ?? "", [...storage.values.values()][0] ?? "");
    recordPlaceUse("vault", "project:p1", "", NOW, otherWindow);
    storage.values.clear();
    for (const [key, value] of otherWindow.values) storage.values.set(key, value);
    recordPlaceUse("vault", "channel:c1", "", NOW, storage);
    expect(readFrecency("vault", NOW, storage).places.map((entry) => entry.key).sort())
      .toEqual(["channel:c1", "page:n1", "project:p1"]);
  });

  it("forgets a place with the text typed for it", () => {
    const storage = memoryStorage();
    recordPlaceUse("vault", "page:n1", "plan", NOW, storage);
    const state = forgetPlaceUse("vault", "page:n1", NOW, storage);
    expect(state).toEqual({ places: [], inputs: [] });
    expect(readFrecency("vault", NOW, storage)).toEqual({ places: [], inputs: [] });
  });

  it("starts empty when storage fails", () => {
    const broken: FrecencyStorage = {
      getItem: () => { throw new Error("denied"); },
      setItem: () => { throw new Error("denied"); },
    };
    expect(readFrecency("vault", NOW, broken)).toEqual({ places: [], inputs: [] });
    expect(recordPlaceUse("vault", "page:n1", "", NOW, broken).places).toHaveLength(1);
  });
});
