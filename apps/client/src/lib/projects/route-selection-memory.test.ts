import { afterEach, describe, expect, it } from "vitest";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import {
  forgetProjectRouteSelections,
  recallProjectRouteSelection,
  rememberProjectRouteSelection,
} from "./route-selection-memory";

const loaded = new Set(["task-1", "task-2", "task-3"]);
const isLoaded = (taskId: string) => loaded.has(taskId);

describe("Projects route selection memory", () => {
  afterEach(() => {
    forgetProjectRouteSelections();
    setActiveVaultIdentity(null);
  });

  it("brings back the open task and the selected tasks when the view is rebuilt on the same project", () => {
    setActiveVaultIdentity("vault-a");
    rememberProjectRouteSelection("primary", "project-a", { taskId: "task-1", taskIds: ["task-2", "task-3"] });

    expect(recallProjectRouteSelection("primary", "project-a", isLoaded))
      .toEqual({ taskId: "task-1", taskIds: ["task-2", "task-3"] });
    expect(recallProjectRouteSelection("secondary", "project-a", isLoaded)).toBeNull();
  });

  it("starts with nothing selected on another project or in another vault", () => {
    setActiveVaultIdentity("vault-a");
    rememberProjectRouteSelection("primary", "project-a", { taskId: "task-1", taskIds: [] });

    expect(recallProjectRouteSelection("primary", "project-b", isLoaded)).toBeNull();
    setActiveVaultIdentity("vault-b");
    expect(recallProjectRouteSelection("primary", "project-a", isLoaded)).toBeNull();
  });

  it("leaves out tasks that are no longer loaded", () => {
    setActiveVaultIdentity("vault-a");
    rememberProjectRouteSelection("primary", "project-a", { taskId: "gone", taskIds: ["task-2", "gone-too"] });

    expect(recallProjectRouteSelection("primary", "project-a", isLoaded)).toEqual({ taskId: null, taskIds: ["task-2"] });
    rememberProjectRouteSelection("primary", "project-a", { taskId: "gone", taskIds: ["gone-too"] });
    expect(recallProjectRouteSelection("primary", "project-a", isLoaded)).toBeNull();
  });

  it("forgets the selection once the view is taken down with nothing selected", () => {
    setActiveVaultIdentity("vault-a");
    rememberProjectRouteSelection("primary", "project-a", { taskId: "task-1", taskIds: [] });
    rememberProjectRouteSelection("primary", "project-a", { taskId: null, taskIds: [] });

    expect(recallProjectRouteSelection("primary", "project-a", isLoaded)).toBeNull();
  });

  it("does not share the saved ids with the view that changes them later", () => {
    setActiveVaultIdentity("vault-a");
    const taskIds = ["task-2"];
    rememberProjectRouteSelection("primary", "project-a", { taskId: null, taskIds });
    taskIds.push("task-3");

    expect(recallProjectRouteSelection("primary", "project-a", isLoaded)?.taskIds).toEqual(["task-2"]);
  });
});
