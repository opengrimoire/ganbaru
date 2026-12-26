// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ProjectContentSettingsButton from "./ProjectContentSettingsButton.svelte";

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({ selectedProjectId: "project-a", activeViewId: null, showInactiveProjects: false });
  return { getProjects, useProjects: getProjects };
});

vi.mock("./settings/ProjectSettingsDialog.svelte", async () => ({
  default: (await import("./ProjectContentSettingsDialogMock.test.svelte")).default,
}));

let target: HTMLDivElement;
let component: ReturnType<typeof mount> | undefined;

function button(selector: string): HTMLButtonElement {
  const match = document.body.querySelector<HTMLButtonElement>(selector);
  if (!match) throw new Error(`No ${selector}`);
  return match;
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  component = mount(ProjectContentSettingsButton, { target });
  flushSync();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("ProjectContentSettingsButton", () => {
  it("opens project settings whose panel reports its unsaved state from an effect", () => {
    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-dialog]")).not.toBeNull();

    button("[data-make-dirty]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-dialog]")).not.toBeNull();
  });

  it("asks before discarding unsaved settings and closes at once when nothing changed", () => {
    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-dialog]")).toBeNull();

    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    button("[data-make-dirty]").click();
    flushSync();
    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    expect(document.body.querySelector('[role="dialog"]')).not.toBeNull();
    expect(document.body.querySelector("[data-settings-dialog]")).not.toBeNull();
  });

  it("switches views at once without unsaved settings and only after they are discarded otherwise", () => {
    const openView = vi.fn();
    const { closeSettingsThen } = component as ReturnType<typeof ProjectContentSettingsButton>;
    closeSettingsThen(openView);
    expect(openView).toHaveBeenCalledTimes(1);

    button("[data-project-toolbar-trigger=\"settings\"]").click();
    flushSync();
    button("[data-make-dirty]").click();
    flushSync();
    closeSettingsThen(openView);
    flushSync();
    expect(openView).toHaveBeenCalledTimes(1);

    const discard = [...document.body.querySelectorAll("button")].find((entry) => entry.textContent?.trim().startsWith("Discard"));
    discard?.click();
    flushSync();
    expect(openView).toHaveBeenCalledTimes(2);
    expect(document.body.querySelector("[data-settings-dialog]")).toBeNull();
  });
});
