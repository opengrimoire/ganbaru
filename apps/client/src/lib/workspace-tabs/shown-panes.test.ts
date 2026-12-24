import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import type { WorkspacePaneScope } from "./model";
import { workspaceShownPanes, type WorkspaceShownPaneSources } from "./shown-panes";

function sources(
  secondaryTabId: string | null,
  open: Partial<Record<WorkspacePaneScope, View>>,
): WorkspaceShownPaneSources {
  return {
    scopeOf: (tabId) => (tabId === secondaryTabId ? "secondary" : "primary"),
    contentViewIn: (scope) => open[scope] ?? null,
  };
}

describe("workspaceShownPanes", () => {
  it("shows an empty pane for a new tab, even beside a tab that shares its scope", () => {
    expect(workspaceShownPanes({ id: "a", kind: null }, { id: "b", kind: "notes" }, false, sources("b", {}))).toEqual([
      { tabId: "a", view: null, scope: "primary", inProject: false },
      { tabId: "b", view: "notes", scope: "secondary", inProject: false },
    ]);
    expect(workspaceShownPanes({ id: "a", kind: null }, { id: "b", kind: null }, false, sources(null, {}))).toEqual([
      { tabId: "a", view: null, scope: "primary", inProject: false },
      { tabId: "b", view: null, scope: "primary", inProject: false },
    ]);
  });

  it("shows a lone tab through the primary stores, with the view its Projects store opened", () => {
    expect(workspaceShownPanes({ id: "a", kind: "projects" }, null, false, sources(null, { primary: "notes" }))).toEqual([
      { tabId: "a", view: "notes", scope: "primary", inProject: true },
    ]);
    expect(workspaceShownPanes({ id: "a", kind: "projects" }, null, false, sources(null, {}))).toEqual([
      { tabId: "a", view: "projects", scope: "primary", inProject: false },
    ]);
  });

  it("shows each of two project tabs with the view its own pane opened", () => {
    const panes = workspaceShownPanes(
      { id: "a", kind: "projects" },
      { id: "b", kind: "projects" },
      false,
      sources("b", { primary: "notes", secondary: "chat" }),
    );
    expect(panes).toEqual([
      { tabId: "a", view: "notes", scope: "primary", inProject: true },
      { tabId: "b", view: "chat", scope: "secondary", inProject: true },
    ]);
  });

  it("keeps a project on a task view while the pane beside it shows Chat", () => {
    const panes = workspaceShownPanes(
      { id: "b", kind: "projects" },
      { id: "a", kind: "projects" },
      true,
      sources("b", { primary: "chat" }),
    );
    expect(panes).toEqual([
      { tabId: "a", view: "chat", scope: "primary", inProject: true },
      { tabId: "b", view: "projects", scope: "secondary", inProject: false },
    ]);
  });

  it("shows Notes outside a project without the projects sidebar beside a project's own Notes", () => {
    const panes = workspaceShownPanes(
      { id: "n", kind: "notes" },
      { id: "p", kind: "projects" },
      false,
      sources("p", { primary: "notes", secondary: "notes" }),
    );
    expect(panes).toEqual([
      { tabId: "n", view: "notes", scope: "primary", inProject: false },
      { tabId: "p", view: "notes", scope: "secondary", inProject: true },
    ]);
  });

  it("shows one pane when both tabs would show the same view through the same stores", () => {
    const panes = workspaceShownPanes(
      { id: "c", kind: "calendar" },
      { id: "p", kind: "projects" },
      false,
      sources(null, { primary: "calendar" }),
    );
    expect(panes).toEqual([{ tabId: "c", view: "calendar", scope: "primary", inProject: false }]);
  });
});
