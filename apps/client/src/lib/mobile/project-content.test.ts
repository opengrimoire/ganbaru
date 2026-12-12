import { describe, expect, it } from "vitest";
import { mobileWorkspaceSurface } from "./project-content";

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
