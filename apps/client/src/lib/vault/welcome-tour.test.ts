import { describe, expect, it } from "vitest";
import { adoptPendingWelcomeTour, carryWelcomeTour, completeWelcomeTour, markWelcomeTourPending, welcomeTourPending } from "./welcome-tour";

function memoryStorage() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { values.set(key, value); },
    removeItem: (key: string) => { values.delete(key); },
    get length() { return values.size; },
    key: (index: number) => [...values.keys()][index] ?? null,
  };
}

describe("welcome tour state", () => {
  it("shows the tour only for a vault the setup screens marked", () => {
    const storage = memoryStorage();
    expect(welcomeTourPending(storage, "vault-a")).toBe(false);
    markWelcomeTourPending(storage, "vault-a");
    expect(welcomeTourPending(storage, "vault-a")).toBe(true);
    expect(welcomeTourPending(storage, "vault-b")).toBe(false);
  });

  it("stops showing the tour once it completes", () => {
    const storage = memoryStorage();
    markWelcomeTourPending(storage, "vault-a");
    markWelcomeTourPending(storage, "vault-b");
    completeWelcomeTour(storage, "vault-a");
    expect(welcomeTourPending(storage, "vault-a")).toBe(false);
    expect(welcomeTourPending(storage, "vault-b")).toBe(true);
  });

  it("moves a pending tour to the vault a synced copy put in place of the one setup opened", () => {
    const storage = memoryStorage();
    markWelcomeTourPending(storage, "starter");
    carryWelcomeTour(storage, "starter", "synced");
    expect(welcomeTourPending(storage, "starter")).toBe(false);
    expect(welcomeTourPending(storage, "synced")).toBe(true);
  });

  it("leaves the tour alone when the vault stayed the same or had no pending tour", () => {
    const storage = memoryStorage();
    markWelcomeTourPending(storage, "vault-a");
    carryWelcomeTour(storage, "vault-a", "vault-a");
    expect(welcomeTourPending(storage, "vault-a")).toBe(true);
    carryWelcomeTour(storage, "vault-b", "vault-c");
    expect(welcomeTourPending(storage, "vault-c")).toBe(false);
  });

  it("adopts a tour pending for a replaced vault after the app reloads with the synced copy", () => {
    const storage = memoryStorage();
    markWelcomeTourPending(storage, "starter");
    storage.setItem("unrelated", "pending");
    adoptPendingWelcomeTour(storage, "synced");
    expect(welcomeTourPending(storage, "synced")).toBe(true);
    expect(welcomeTourPending(storage, "starter")).toBe(false);
    expect(storage.getItem("unrelated")).toBe("pending");
  });

  it("adopts nothing when no other vault has a pending tour", () => {
    const storage = memoryStorage();
    markWelcomeTourPending(storage, "active");
    adoptPendingWelcomeTour(storage, "active");
    expect(welcomeTourPending(storage, "active")).toBe(true);
    adoptPendingWelcomeTour(memoryStorage(), "other");
    adoptPendingWelcomeTour(undefined, "other");
  });

  it("skips the tour when storage is missing or refuses access", () => {
    const refusing = {
      getItem: () => { throw new Error("denied"); },
      setItem: () => { throw new Error("denied"); },
      removeItem: () => { throw new Error("denied"); },
    };
    expect(welcomeTourPending(undefined, "vault-a")).toBe(false);
    expect(() => markWelcomeTourPending(refusing, "vault-a")).not.toThrow();
    expect(() => completeWelcomeTour(refusing, "vault-a")).not.toThrow();
    expect(welcomeTourPending(refusing, "vault-a")).toBe(false);
  });
});
