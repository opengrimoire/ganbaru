import { describe, expect, it } from "vitest";
import type { View } from "$lib/navigation";
import { EMPTY_KEPT_PANES, nextKeptPanes, type KeptPanesState } from "./kept-panes";
import type { WorkspaceShownPane } from "./shown-panes";

function pane(view: View | null, tabId = "tab-a"): WorkspaceShownPane {
  return { tabId, view, scope: "primary", inProject: false };
}

let generation = 0;
const keyOf = (shown: WorkspaceShownPane): string =>
  shown.view === null ? `new:${shown.tabId}` : `${shown.scope}:${shown.view}:${generation}`;

/** Shows each list of panes in turn and returns the kept view names after the last one. */
function keptAfter(steps: readonly WorkspaceShownPane[][], limit: number): (View | null)[] {
  let state: KeptPanesState = EMPTY_KEPT_PANES;
  for (const shown of steps) state = nextKeptPanes(state, shown, limit, keyOf);
  return state.kept.map((entry) => entry.pane.view);
}

describe("nextKeptPanes", () => {
  it("keeps the view that left the screen", () => {
    generation = 0;
    expect(keptAfter([[pane("calendar")], [pane("projects")]], 3)).toEqual(["calendar"]);
  });

  it("orders kept views from the most recently shown and drops the oldest past the limit", () => {
    generation = 0;
    const steps = [[pane("calendar")], [pane("projects")], [pane("notes")], [pane("chat")]];
    expect(keptAfter(steps, 2)).toEqual(["notes", "projects"]);
  });

  it("does not keep a view that is shown again", () => {
    generation = 0;
    const steps = [[pane("calendar")], [pane("projects")], [pane("calendar")]];
    expect(keptAfter(steps, 3)).toEqual(["projects"]);
  });

  it("keeps nothing with a zero or negative limit", () => {
    generation = 0;
    expect(keptAfter([[pane("calendar")], [pane("projects")]], 0)).toEqual([]);
    expect(keptAfter([[pane("calendar")], [pane("projects")]], -1)).toEqual([]);
  });

  it("never keeps the empty area of a new tab", () => {
    generation = 0;
    expect(keptAfter([[pane(null)], [pane("projects")]], 3)).toEqual([]);
  });

  it("keeps both panes of a closed split", () => {
    generation = 0;
    const split = [pane("calendar"), { ...pane("notes", "tab-b"), scope: "secondary" as const }];
    expect(keptAfter([split, [pane("chat")]], 3)).toEqual(["calendar", "notes"]);
  });

  it("drops a kept view whose key changed, as a pane reload does", () => {
    generation = 0;
    let state = nextKeptPanes(EMPTY_KEPT_PANES, [pane("calendar")], 3, keyOf);
    state = nextKeptPanes(state, [pane("projects")], 3, keyOf);
    generation = 1;
    state = nextKeptPanes(state, [pane("projects")], 3, keyOf);
    expect(state.kept).toEqual([]);
  });
});
