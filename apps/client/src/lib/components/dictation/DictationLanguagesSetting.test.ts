// @vitest-environment jsdom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationModel, WantedDictationModel } from "$lib/api/dictation-models";

const api = vi.hoisted(() => ({
  want: vi.fn(async (_languages: readonly string[]) => undefined),
  send: { current: (_models: WantedDictationModel[]): void => undefined },
}));
const FRENCH_AND_GERMAN: DictationModel = { languages: ["fr", "de"], downloadBytes: 33_000_000, state: null };

vi.mock("$lib/api/dictation-models", () => ({
  readDictationModels: async (): Promise<DictationModel[]> => [
    { languages: ["en", "es", "it", "pt"], downloadBytes: null, state: null },
    FRENCH_AND_GERMAN,
  ],
  wantDictationLanguages: api.want,
  onDictationModelsChanged: async (handler: (models: WantedDictationModel[]) => void) => {
    api.send.current = handler;
    return () => undefined;
  },
}));
vi.mock("$lib/vault/config", async (original) => ({
  ...await original<typeof import("$lib/vault/config")>(),
  ensureConfigLoaded: async () => undefined,
}));

import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";
import DictationLanguagesSetting from "./DictationLanguagesSetting.svelte";
import DictationModelsHost from "./DictationModelsHost.svelte";

let root: HTMLElement;
let mounted: Record<string, unknown>[] = [];

function trigger(): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find((button) => /languages$/u.test(button.textContent?.trim() ?? ""));
  if (!found) throw new Error("no trigger");
  return found;
}

function option(name: string): HTMLButtonElement {
  const found = [...document.querySelectorAll<HTMLButtonElement>('[role="option"]')].find((entry) => entry.textContent?.includes(name));
  if (!found) throw new Error(`no option ${name}`);
  return found;
}

beforeEach(async () => {
  root = document.createElement("div");
  document.body.append(root);
  mounted = [
    mount(DictationModelsHost, { target: root, props: { host: true } }),
    mount(DictationLanguagesSetting, { target: root }),
  ];
  await vi.waitFor(() => expect(api.want).toHaveBeenCalled());
  await getDictationLanguages().follow();
  api.want.mockClear();
});

afterEach(async () => {
  for (const component of mounted) await unmount(component);
  getDictationLanguages().reset();
  api.want.mockClear();
  root.remove();
});

describe("dictation languages setting", () => {
  it("starts with the included languages, which stay on", async () => {
    expect(trigger().textContent).toContain("4 languages");
    trigger().click();
    await tick();
    expect(option("Spanish").getAttribute("aria-selected")).toBe("true");
    option("Spanish").click();
    flushSync();
    expect(trigger().textContent).toContain("4 languages");
    expect(getDictationLanguages().isDefault).toBe(true);
  });

  it("downloads the model of an added language and shows how far it is", async () => {
    trigger().click();
    await tick();
    option("French").click();
    flushSync();
    expect(trigger().textContent).toContain("5 languages");
    await vi.waitFor(() => expect(api.want).toHaveBeenCalledExactlyOnceWith(["fr"]));
    api.send.current([{ languages: ["fr", "de"], state: { kind: "downloading", percent: 40 } }]);
    flushSync();
    expect(root.textContent).toContain("Downloading Français");
    expect(getDictationLanguages().usable).not.toContain("fr");
    api.send.current([{ languages: ["fr", "de"], state: { kind: "installed" } }]);
    flushSync();
    expect(root.textContent).not.toContain("Downloading");
    expect(getDictationLanguages().usable).toContain("fr");
  });

  it("offers a retry after a failed download", async () => {
    getDictationLanguages().toggle("de");
    flushSync();
    await vi.waitFor(() => expect(api.want).toHaveBeenCalledOnce());
    api.send.current([{ languages: ["fr", "de"], state: { kind: "failed" } }]);
    flushSync();
    const alert = root.querySelector('[role="alert"]');
    expect(alert?.textContent).toContain("Deutsch could not be downloaded");
    alert?.querySelector("button")?.click();
    await vi.waitFor(() => expect(api.want).toHaveBeenCalledTimes(2));
    expect(api.want).toHaveBeenLastCalledWith(["de"]);
  });
});
