// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import HostedProjectViewStrip from "./HostedProjectViewStrip.svelte";

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({ selectedProjectId: "project-a", activeViewId: null, showInactiveProjects: false });
  return { getProjects, useProjects: getProjects };
});

vi.mock("./ProjectViewStrip.svelte", async () => ({
  default: (await import("./HostedProjectViewStripStripMock.test.svelte")).default,
}));

vi.mock("./settings/ProjectSettingsPopover.svelte", async () => ({
  default: (await import("./HostedProjectViewStripPopoverMock.test.svelte")).default,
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
  component = mount(HostedProjectViewStrip, { target, props: { onSelectView: () => undefined } });
  flushSync();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

describe("HostedProjectViewStrip", () => {
  it("opens project settings whose panel reports its unsaved state from an effect", () => {
    button("[data-strip-settings]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-popover]")).not.toBeNull();

    button("[data-make-dirty]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-popover]")).not.toBeNull();
  });

  it("asks before discarding unsaved settings and closes at once when nothing changed", () => {
    button("[data-strip-settings]").click();
    flushSync();
    button("[data-strip-settings]").click();
    flushSync();
    expect(document.body.querySelector("[data-settings-popover]")).toBeNull();

    button("[data-strip-settings]").click();
    flushSync();
    button("[data-make-dirty]").click();
    flushSync();
    button("[data-strip-settings]").click();
    flushSync();
    expect(document.body.querySelector('[role="dialog"]')).not.toBeNull();
    expect(document.body.querySelector("[data-settings-popover]")).not.toBeNull();
  });
});
