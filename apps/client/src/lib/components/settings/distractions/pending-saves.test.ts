// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DistractionsRulesEditOutcome } from "$lib/distractions";
import { getDistractions } from "$lib/stores/distractions.svelte";
import DistractionsCategoryDialog from "./DistractionsCategoryDialog.svelte";
import DistractionsRuleList from "./DistractionsRuleList.svelte";

const native = vi.hoisted(() => ({
  parseHosts: vi.fn<(text: string) => Promise<string[]>>(),
  saveCategory: vi.fn<() => Promise<DistractionsRulesEditOutcome>>(),
}));

vi.mock("$lib/api/distractions", async (importOriginal) => {
  const { DEFAULT_DISTRACTIONS_CONFIG } = await import("$lib/distractions");
  return {
    ...await importOriginal<typeof import("$lib/api/distractions")>(),
    loadDistractionsRules: async () => DEFAULT_DISTRACTIONS_CONFIG,
    parseDistractionsHostsText: native.parseHosts,
    saveDistractionsCustomCategory: native.saveCategory,
  };
});

vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/sync")>(),
  listenSyncApplied: async () => () => undefined,
}));

let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

beforeEach(() => {
  vi.spyOn(console, "warn").mockImplementation(() => undefined);
  native.parseHosts.mockReset();
  native.saveCategory.mockReset();
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  target.remove();
  vi.restoreAllMocks();
});

/** Finds the element that must exist for the test to go on. */
function required<T extends Element>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) throw new Error(`Nothing matches ${selector}`);
  return element;
}

function type(input: HTMLInputElement, text: string): void {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

/** Lets every answer that is ready reach the store and the forms. */
async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

describe("website rule list", () => {
  function mountList(onAdd: (text: string) => Promise<string | null>): HTMLInputElement {
    component = mount(DistractionsRuleList, {
      target,
      props: {
        id: "hosts",
        heading: "Websites",
        description: "",
        placeholder: "",
        emptyText: "",
        items: [],
        onAdd,
        onEnabledChange: () => undefined,
        onDelete: () => undefined,
      },
    });
    flushSync();
    return required<HTMLInputElement>("#hosts");
  }

  it.each([
    { problem: "Not a website", shown: true },
    { problem: null, shown: false },
  ])("keeps text typed during an add that ends with $problem", async ({ problem, shown }) => {
    const answer = Promise.withResolvers<string | null>();
    const input = mountList(() => answer.promise);
    type(input, "first");
    required<HTMLFormElement>("form").requestSubmit();
    type(input, "second.example");
    answer.resolve(problem);
    await settle();
    expect(input.value).toBe("second.example");
    expect(target.textContent?.includes("Not a website")).toBe(shown);
  });
});

describe("category dialog closed while it saves", () => {
  /** Opens a new category, fills it, and starts the save. */
  function startSave(): void {
    component = mount(DistractionsCategoryDialog, {
      target,
      props: { category: null, onDelete: () => undefined, onClose: () => undefined },
    });
    flushSync();
    const [name, host] = document.querySelectorAll<HTMLInputElement>("[role=dialog] input");
    if (!name || !host) throw new Error("The dialog has no fields");
    type(name, "Videos");
    type(host, "example.com");
    required<HTMLButtonElement>("[role=dialog] footer button:last-child").click();
  }

  async function close(): Promise<void> {
    if (component) await unmount(component);
    component = undefined;
  }

  it("does not store the category while its typed website is still being read", async () => {
    const hosts = Promise.withResolvers<string[]>();
    native.parseHosts.mockReturnValue(hosts.promise);
    startSave();
    expect(native.parseHosts).toHaveBeenCalledWith("example.com");
    await close();
    hosts.resolve(["example.com"]);
    await settle();
    expect(native.saveCategory).not.toHaveBeenCalled();
  });

  it("leaves the reason of a refused save where the section shows it", async () => {
    const outcome = Promise.withResolvers<DistractionsRulesEditOutcome>();
    native.parseHosts.mockResolvedValue(["example.com"]);
    native.saveCategory.mockReturnValue(outcome.promise);
    startSave();
    await settle();
    expect(native.saveCategory).toHaveBeenCalledOnce();
    await close();
    outcome.resolve({ status: "refused", reason: "duplicate-name" });
    await settle();
    expect(getDistractions().editProblem).toEqual({ kind: "refused", reason: "duplicate-name" });
  });
});
