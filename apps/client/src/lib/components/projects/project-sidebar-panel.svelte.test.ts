// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const state = vi.hoisted(() => ({ store: {} as Record<string, unknown> }));

vi.mock("$lib/stores/projects.svelte", () => ({
  getProjects: () => state.store,
  useProjects: () => state.store,
  getProjectsStore: () => state.store,
}));

import ProjectSidebarPanel from "./ProjectSidebarPanel.svelte";

const ungrouped = { id: "errands", name: "Errands", groupId: null, status: "active" };
const grouped = { id: "thesis", name: "Thesis", groupId: "studies", status: "active" };
let mounted: ReturnType<typeof mount> | null = null;
let setGroupCollapsed: ReturnType<typeof vi.fn>;

function button(label: string): HTMLButtonElement | null {
  return [...document.querySelectorAll<HTMLButtonElement>("[data-project-sidebar] button")]
    .find((candidate) => candidate.getAttribute("aria-label") === label) ?? null;
}

function rows(): string[] {
  return [...document.querySelectorAll("[data-project-sidebar] .explorer-row span[dir='auto']")].map((row) => row.textContent?.trim() ?? "");
}

describe("the groups of the phone's project sidebar", () => {
  beforeEach(() => {
    const group = $state({ id: "studies", name: "Studies", color: null, image: null, icon: null, collapsed: false });
    setGroupCollapsed = vi.fn(async (_id: string, collapsed: boolean) => { group.collapsed = collapsed; });
    const projectsOf = (groupId: string | null) => groupId === group.id ? [grouped] : [ungrouped];
    state.store = {
      projects: [grouped, ungrouped],
      selectedProjectId: grouped.id,
      loaded: true,
      loading: false,
      loadError: null,
      showInactiveProjects: false,
      visibleGroups: () => [group],
      groupById: (id: string) => id === group.id ? group : undefined,
      projectById: (id: string) => [grouped, ungrouped].find((project) => project.id === id),
      projectsForGroup: projectsOf,
      projectsForGroupIncludingInactive: projectsOf,
      isProjectStarred: () => false,
      setGroupCollapsed,
    };
    mounted = mount(ProjectSidebarPanel, { target: document.body, props: { open: true } });
    flushSync();
  });

  afterEach(async () => {
    if (mounted) await unmount(mounted);
    mounted = null;
    document.body.replaceChildren();
  });

  it("saves a pressed group as collapsed and hides only its projects", () => {
    expect(rows()).toEqual(expect.arrayContaining(["Thesis", "Errands"]));
    button("Collapse Studies")!.click();
    flushSync();
    expect(setGroupCollapsed).toHaveBeenCalledWith("studies", true);
    expect(rows()).toEqual(["Errands"]);

    button("Expand Studies")!.click();
    flushSync();
    expect(rows()).toContain("Thesis");
  });

  it("collapses the projects outside every group without a stored group", () => {
    button("Collapse No group")!.click();
    flushSync();
    expect(setGroupCollapsed).not.toHaveBeenCalled();
    expect(rows()).toEqual(["Thesis"]);
  });

  it("shows the matches of a search inside a collapsed group", () => {
    button("Collapse Studies")!.click();
    flushSync();
    const search = document.querySelector<HTMLInputElement>("input")!;
    search.value = "thes";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(rows()).toEqual(["Thesis"]);
  });
});
