// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { activateIsolatingKeyboardLayer } from "$lib/modal-focus";
import { createOwnProjectsEditor, type OwnProjectsEditor, type OwnProjectsStore } from "$lib/vault/own-projects-editor.svelte";
import { revealInScroller } from "$lib/utils/scroll-reveal";
import WelcomeOwnProjectsStep from "./WelcomeOwnProjectsStep.svelte";

vi.mock("$lib/utils/scroll-reveal", () => ({ revealInScroller: vi.fn() }));

/** A Projects store with nothing saved, for a screen that only edits. */
const EMPTY_STORE: OwnProjectsStore = {
  projects: [],
  ensureLoaded: async () => {},
  visibleGroups: () => [],
  addGroup: async () => undefined,
  updateGroup: async () => {},
  removeGroup: async () => {},
  addProjectWithoutSelecting: async () => undefined,
  renameProject: async () => {},
  updateProject: async () => {},
  moveProjectToGroup: async () => {},
  removeProject: async () => {},
};

describe("own projects picture panel", () => {
  let root: HTMLDivElement;
  let editor: OwnProjectsEditor;
  let component: ReturnType<typeof mount>;
  let novel: string;
  const closeHost = vi.fn();
  let deactivateHost: () => void;

  beforeEach(async () => {
    closeHost.mockReset();
    // The replayed tour closes on Escape through a layer like this one.
    deactivateHost = activateIsolatingKeyboardLayer((event) => {
      if (event.key === "Escape") closeHost();
      return event.key === "Escape";
    });
    root = document.createElement("div");
    root.dataset.floatingRoot = "";
    document.body.append(root);
    editor = createOwnProjectsEditor(EMPTY_STORE, () => {});
    component = mount(WelcomeOwnProjectsStep, { target: root, props: { editor, onContinue: () => {} } });
    await tick();
    novel = editor.rowsOf(null)[0].key;
    editor.setProjectName(novel, "Novel");
    editor.addGroup();
    editor.setGroupName(editor.groups[0].key, "Writing");
    await tick();
  });

  afterEach(async () => {
    await unmount(component);
    deactivateHost();
    root.remove();
  });

  it("scrolls to a new group with its projects and the button after it", async () => {
    vi.mocked(revealInScroller).mockClear();
    const create = () => [...root.querySelectorAll("button")].find((button) => button.textContent?.includes("Create a group"))!;
    create().click();
    await vi.waitFor(() => expect(revealInScroller).toHaveBeenCalledOnce());
    const [, first, last] = vi.mocked(revealInScroller).mock.calls[0];
    const name = root.querySelector(`input[data-own-project-field="${editor.groups[1].key}"]`);
    expect(document.activeElement).toBe(name);
    expect(first.contains(name)).toBe(true);
    expect(first.querySelectorAll("li")).toHaveLength(1);
    expect(last).toBe(create());
  });

  const pictureOf = (key: string) => root.querySelector<HTMLButtonElement>(`button[data-own-project-picture="${key}"]`)!;
  const panel = () => root.querySelector<HTMLElement>("[data-app-floating-surface][role='dialog']");
  const panelButton = (text: string) =>
    [...panel()!.querySelectorAll("button")].find((button) => button.textContent?.trim().endsWith(text))!;

  it("opens from a picture and closes from the same picture", async () => {
    expect(panel()).toBeNull();
    pictureOf(novel).click();
    await tick();
    expect(panel()?.parentElement).toBe(root);
    expect(pictureOf(novel).getAttribute("aria-expanded")).toBe("true");
    pictureOf(novel).click();
    await tick();
    expect(panel()).toBeNull();
  });

  it("closes only the panel on Escape and returns focus to the picture", async () => {
    pictureOf(novel).click();
    await tick();
    await vi.waitFor(() => expect(document.activeElement).toBe(panel()));
    panel()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    await tick();
    expect(panel()).toBeNull();
    expect(closeHost).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(pictureOf(novel));
  });

  it("moves a project to the picked group and follows it there", async () => {
    pictureOf(novel).click();
    await tick();
    panelButton("Writing").click();
    await tick();
    await tick();
    expect(editor.projectRow(novel)?.groupKey).toBe(editor.groups[0].key);
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(pictureOf(novel));
  });

  it("asks for the name of a group only once the person tries to move on", async () => {
    const group = editor.groups[0].key;
    editor.setGroupName(group, "");
    editor.setProjectName(editor.rowsOf(group)[0].key, "Thesis");
    await tick();
    expect(root.querySelector("[role='alert']")).toBeNull();
    expect(await editor.save()).toBe(false);
    await tick();
    expect(root.querySelector("[role='alert']")?.id.endsWith(group)).toBe(true);
    editor.setGroupName(group, "University");
    await tick();
    expect(root.querySelector("[role='alert']")).toBeNull();
  });

  it("offers no group for a group", async () => {
    pictureOf(editor.groups[0].key).click();
    await tick();
    expect(panel()).not.toBeNull();
    expect(panelButton("New group")).toBeUndefined();
  });
});
