// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Project } from "$lib/projects/types";
import { isAppKeyboardIsolated } from "$lib/modal-focus";
import ProjectSetupDialog from "./ProjectSetupDialog.svelte";

const store = vi.hoisted(() => ({ current: null as unknown }));

vi.mock("$lib/stores/projects.svelte", () => ({ getProjects: () => store.current }));

/** A vault without projects, whose next save waits until the test settles it. */
function emptyVault() {
  let projects = $state.raw<Project[]>([]);
  let settle: ((saved: boolean) => void) | null = null;
  return {
    get projects() { return projects; },
    ensureLoaded: async () => undefined,
    visibleGroups: () => [],
    renameProject: async () => undefined,
    addProjectWithoutSelecting: vi.fn((groupId: string | null, name: string) => new Promise<string>((resolve, reject) => {
      settle = (saved) => {
        if (!saved) return reject(new Error("The change failed"));
        projects = [...projects, { id: `project-${name}`, name, groupId, status: "active" } as Project];
        resolve(`project-${name}`);
      };
    })),
    settle: (saved: boolean) => settle?.(saved),
    receive: (name: string) => {
      projects = [...projects, { id: `project-${name}`, name, groupId: null, status: "active" } as Project];
    },
  };
}

describe("the first projects dialog", () => {
  let vault: ReturnType<typeof emptyVault>;
  let component: ReturnType<typeof mount> | undefined;
  const onDone = vi.fn();
  const onClose = vi.fn();

  const dialog = () => document.body.querySelector<HTMLElement>("[role='dialog']")!;
  const nameField = () => dialog().querySelector<HTMLInputElement>("input[data-own-project-field]")!;
  const primary = () => [...dialog().querySelectorAll("button")].at(-1)!;
  const pressEscape = () => dialog().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

  function type(name: string): void {
    nameField().value = name;
    nameField().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  beforeEach(async () => {
    onDone.mockReset();
    onClose.mockReset();
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    vault = emptyVault();
    store.current = vault;
    component = mount(ProjectSetupDialog, { target: document.body, props: { onDone, onClose } });
    // The screen loads on demand, which takes a while the first time.
    await vi.waitFor(() => expect(nameField()).not.toBeNull(), { timeout: 8_000 });
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    document.body.replaceChildren();
  });

  it("starts in the first name, keeps app shortcuts away, and closes with Escape", async () => {
    expect(document.activeElement).toBe(nameField());
    expect(isAppKeyboardIsolated()).toBe(true);
    expect(primary().disabled).toBe(true);

    pressEscape();
    expect(onClose).toHaveBeenCalledOnce();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("stays open while it saves and hands over the first project", async () => {
    type("Thesis");
    primary().click();
    await vi.waitFor(() => expect(vault.addProjectWithoutSelecting).toHaveBeenCalledOnce());
    flushSync();
    pressEscape();
    expect(onClose).not.toHaveBeenCalled();

    vault.settle(true);
    await vi.waitFor(() => expect(onDone).toHaveBeenCalledExactlyOnceWith("project-Thesis"));
  });

  it("keeps what was typed when the save fails, so it can be tried again", async () => {
    type("Thesis");
    primary().click();
    await vi.waitFor(() => expect(vault.addProjectWithoutSelecting).toHaveBeenCalledOnce());
    vault.settle(false);
    await vi.waitFor(() => expect(primary().disabled).toBe(false));
    expect(nameField().value).toBe("Thesis");
    expect(onDone).not.toHaveBeenCalled();

    primary().click();
    await vi.waitFor(() => expect(vault.addProjectWithoutSelecting).toHaveBeenCalledTimes(2));
    vault.settle(true);
    await vi.waitFor(() => expect(onDone).toHaveBeenCalledExactlyOnceWith("project-Thesis"));
  });

  it("marks a repeated name and cannot save until it changes", () => {
    type("Thesis");
    const fields = () => [...dialog().querySelectorAll<HTMLInputElement>("input[data-own-project-field]")];
    const rename = (name: string) => {
      fields()[1].value = name;
      fields()[1].dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
    };
    rename("thesis");
    const mark = document.getElementById(fields()[1].getAttribute("aria-describedby") ?? "");
    expect(mark?.dataset.appTooltip).toBe("Another project without a group already has this name");
    expect(dialog().querySelector("[role='alert']")).toBeNull();
    expect(primary().disabled).toBe(true);

    rename("Novel");
    expect(fields()[1].hasAttribute("aria-describedby")).toBe(false);
    expect(primary().disabled).toBe(false);
  });

  it("leaves when projects arrive from another device, unless something was typed", async () => {
    type("Thesis");
    vault.receive("Novel");
    await tick();
    expect(onDone).not.toHaveBeenCalled();

    type("");
    await vi.waitFor(() => expect(onDone).toHaveBeenCalledExactlyOnceWith(null));
  });
});
