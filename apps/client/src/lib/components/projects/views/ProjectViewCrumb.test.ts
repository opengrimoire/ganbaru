// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ProjectViewCrumb from "./ProjectViewCrumb.svelte";

const tabs = vi.hoisted(() => ({ canOpenTabs: true, openLocation: vi.fn() }));

vi.mock("$lib/stores/workspace-tabs.svelte", () => ({ getWorkspaceTabs: () => tabs }));

vi.mock("$lib/stores/projects.svelte", () => ({
  useProjects: () => ({
    activeViewId: "view-1",
    viewsForProject: () => [{ id: "view-1", projectId: "project-a", viewType: "list", orderKey: "a", createdAt: "", updatedAt: "" }],
  }),
}));

const LOCATION = { kind: "projects", projectId: "project-a", item: { type: "project-view", id: "view-1" } };
const onToggle = vi.fn();
const onOpenedInFront = vi.fn();
let component: ReturnType<typeof mount>;

function press(type: "click" | "auxclick", init: MouseEventInit = {}): void {
  document.querySelector("[data-project-view-crumb]")
    ?.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, ...init }));
  flushSync();
}

beforeEach(() => {
  tabs.canOpenTabs = true;
  vi.clearAllMocks();
  component = mount(ProjectViewCrumb, {
    target: document.body,
    props: {
      projectId: "project-a",
      open: false,
      terminal: true,
      hover: { enterTrigger: vi.fn(), enterPanel: vi.fn(), leave: vi.fn(), pin: vi.fn(), claimClick: () => false, cancel: vi.fn() },
      onOpen: vi.fn(),
      onToggle,
      onOpenedInFront,
    },
  });
  flushSync();
});

afterEach(() => unmount(component));

describe("ProjectViewCrumb", () => {
  it("toggles the views panel on a plain click", () => {
    press("click");
    expect(onToggle).toHaveBeenCalledOnce();
    expect(tabs.openLocation).not.toHaveBeenCalled();
  });

  it("opens the view in a tab behind on a middle click and leaves the panel alone", () => {
    press("auxclick", { button: 1 });
    expect(tabs.openLocation).toHaveBeenCalledExactlyOnceWith(LOCATION, { background: true });
    expect(onToggle).not.toHaveBeenCalled();
    expect(onOpenedInFront).not.toHaveBeenCalled();
  });

  it("reports a tab opened in front, so the host closes its navigator", () => {
    press("auxclick", { button: 1, shiftKey: true });
    expect(tabs.openLocation).toHaveBeenCalledExactlyOnceWith(LOCATION, { background: false });
    expect(onOpenedInFront).toHaveBeenCalledOnce();
  });
});
