// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
import ProjectCreatePrompt from "./ProjectCreatePrompt.svelte";

const store = vi.hoisted(() => ({ projects: [], automaticColor: () => 18, addProject: vi.fn() }));

vi.mock("$lib/stores/projects.svelte", () => ({ useProjects: () => store }));

describe("ProjectCreatePrompt", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount>;
  const onCreated = vi.fn();

  beforeEach(() => {
    store.addProject.mockReset();
    onCreated.mockReset();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ProjectCreatePrompt, { target, props: { onCreated } });
  });

  afterEach(async () => {
    vi.restoreAllMocks();
    await unmount(component);
    target.remove();
  });

  async function submitName(name: string): Promise<void> {
    target.querySelector("button")?.click();
    await tick();
    const input = target.querySelector<HTMLInputElement>('input[type="text"], input:not([type])');
    if (!input) throw new Error("The name field is missing");
    input.value = name;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    input.form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await tick();
  }

  it("creates one ungrouped project with the trimmed name", async () => {
    store.addProject.mockResolvedValue(undefined);
    await submitName("  Garden ");

    await vi.waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    expect(store.addProject).toHaveBeenCalledOnce();
    expect(store.addProject).toHaveBeenCalledWith(null, "Garden", 18, { image: undefined, icon: undefined });
  });

  it("creates the project with the color chosen from its picture", async () => {
    store.addProject.mockResolvedValue(undefined);
    target.querySelector("button")?.click();
    await tick();
    const picture = target.querySelector<HTMLButtonElement>('button[aria-haspopup="dialog"]');
    picture?.click();
    await tick();
    const swatch = document.querySelector<HTMLButtonElement>('[data-color-index="4"]');
    if (!swatch) throw new Error("The color swatches are missing");
    swatch.click();
    await tick();
    const input = target.querySelector<HTMLInputElement>("form input");
    if (!input) throw new Error("The name field is missing");
    input.value = "Garden";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));

    await vi.waitFor(() => expect(store.addProject).toHaveBeenCalledOnce());
    expect(store.addProject.mock.calls[0]?.[2]).toBe(EVENT_COLOR_OPTIONS[4]);
  });

  it("keeps the typed name and offers a retry after a failure", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    store.addProject.mockRejectedValueOnce(new Error("Disk busy")).mockResolvedValue(undefined);
    await submitName("Garden");

    const retry = await vi.waitFor(() => {
      const button = target.querySelector<HTMLButtonElement>('[role="alert"] button, [role="status"] button');
      if (!button) throw new Error("The retry is missing");
      return button;
    });
    expect(onCreated).not.toHaveBeenCalled();
    retry.click();
    await vi.waitFor(() => expect(onCreated).toHaveBeenCalledOnce());
    expect(store.addProject.mock.calls[1]?.[1]).toBe("Garden");
  });
});
