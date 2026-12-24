// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import { countReruns } from "./reruns.svelte";

describe("countReruns", () => {
  it("does not count the first run and counts each change of a tracked value", () => {
    const state = $state({ tracked: 0, untracked: 0 });
    const counter = countReruns(() => state.tracked);
    expect(counter.reruns).toBe(0);
    state.tracked = 1;
    state.tracked = 2;
    expect(counter.reruns).toBe(1);
    expect(counter.value).toBe(2);
    state.untracked = 5;
    expect(counter.reruns).toBe(1);
    counter.dispose();
    state.tracked = 3;
    expect(counter.reruns).toBe(1);
  });

  it("counts reruns of a derived value only when its result changes", () => {
    const state = $state({ items: [1, 2, 3] });
    const total = $derived(state.items.reduce((sum, item) => sum + item, 0));
    const counter = countReruns(() => total);
    state.items = [3, 2, 1];
    expect(counter.reruns).toBe(0);
    state.items = [3, 2, 2];
    expect(counter.reruns).toBe(1);
    counter.dispose();
  });
});
