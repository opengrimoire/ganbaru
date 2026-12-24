import { describe, expect, it } from "vitest";
import { mobileProjectsStartSettled, mobileWorkspaceSurface } from "./project-content";

describe("mobileProjectsStartSettled", () => {
  it("waits for the projects and for the tab's own place", () => {
    expect(mobileProjectsStartSettled(null)).toBe(false);
    expect(mobileProjectsStartSettled({ loaded: false, loadFailed: false, restoring: true })).toBe(false);
    expect(mobileProjectsStartSettled({ loaded: false, loadFailed: false, restoring: false })).toBe(false);
    expect(mobileProjectsStartSettled({ loaded: true, loadFailed: false, restoring: true })).toBe(false);
    expect(mobileProjectsStartSettled({ loaded: true, loadFailed: false, restoring: false })).toBe(true);
  });

  it("shows the view at once when the projects fail to load, so the failure and its retry are visible", () => {
    expect(mobileProjectsStartSettled({ loaded: false, loadFailed: true, restoring: true })).toBe(true);
  });
});

describe("mobileWorkspaceSurface", () => {
  it("shows the selected project's open Notes or Chat view inside its project tab", () => {
    expect(mobileWorkspaceSurface("projects", { openContentView: "notes", projectSelected: true })).toBe("notes");
    expect(mobileWorkspaceSurface("projects", { openContentView: "chat", projectSelected: true })).toBe("chat");
  });

  it("keeps the Projects workspace while a task view is open or nothing scopes the content view", () => {
    expect(mobileWorkspaceSurface("projects", { openContentView: null, projectSelected: true })).toBe("projects");
    expect(mobileWorkspaceSurface("projects", { openContentView: "notes", projectSelected: false })).toBe("projects");
    expect(mobileWorkspaceSurface("projects", null)).toBe("projects");
  });

  it("leaves other tabs on their own workspace", () => {
    expect(mobileWorkspaceSurface("calendar", { openContentView: "chat", projectSelected: true })).toBe("calendar");
    expect(mobileWorkspaceSurface("notes", { openContentView: "chat", projectSelected: true })).toBe("notes");
    expect(mobileWorkspaceSurface("chat", { openContentView: "notes", projectSelected: true })).toBe("chat");
  });
});
