import { describe, expect, it } from "vitest";
import { countReads, createWorkCounter, sharedEntries } from "./work";

describe("countReads", () => {
  it("counts array index reads from iteration, spreading, and search but not length or methods", () => {
    const counter = createWorkCounter();
    const ids = countReads(["a", "b", "c", "d"], "ids", counter);

    expect(ids.length).toBe(4);
    expect(counter.get("ids")).toBe(0);
    expect(ids.some((id) => id === "b")).toBe(true);
    expect(counter.get("ids")).toBe(2);
    expect([...ids]).toEqual(["a", "b", "c", "d"]);
    expect(counter.get("ids")).toBe(6);
    expect(ids.includes("z")).toBe(false);
    expect(counter.get("ids")).toBe(10);
  });

  it("counts own property reads of an object and wraps nested values", () => {
    const counter = createWorkCounter();
    const record = countReads({ first: ["x", "y"], second: ["z"] }, "lists", counter, {
      wrap: (value) => (Array.isArray(value) ? countReads(value, "items", counter) : value),
    });

    const flattened = Object.entries(record).flatMap(([, items]) => [...items]);

    expect(flattened).toEqual(["x", "y", "z"]);
    expect(counter.counts()).toEqual({ lists: 2, items: 3 });
    expect(counter.get("missing")).toBe(0);
    expect("third" in record).toBe(false);
    expect(counter.get("lists")).toBe(2);
  });

  it("starts from zero after reset", () => {
    const counter = createWorkCounter();
    const values = countReads([1, 2], "values", counter);
    void values[0];
    counter.reset();
    expect(counter.counts()).toEqual({});
    void values[1];
    expect(counter.get("values")).toBe(1);
  });
});

describe("sharedEntries", () => {
  it("counts nothing when the container was kept", () => {
    const blocks = { a: { id: "a" } };
    expect(sharedEntries(blocks, blocks)).toBe(0);
  });

  it("counts entries carried over by reference into a copy", () => {
    const a = { id: "a" };
    const b = { id: "b" };
    const before = { a, b, c: { id: "c" } };
    const after = { ...before, c: { id: "c" }, d: { id: "d" } };
    expect(sharedEntries(before, after)).toBe(2);
  });

  it("compares arrays by index", () => {
    const first = { id: 1 };
    const second = { id: 2 };
    expect(sharedEntries([first, second], [first, { id: 2 }, second])).toBe(1);
  });
});
