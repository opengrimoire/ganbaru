import { describe, expect, it } from "vitest";
import { calendarProjectShown, withCalendarProjectsShown, type HiddenCalendarProjects } from "./project-visibility";

const hidden: HiddenCalendarProjects = { projectIds: new Set(["work"]), withoutProject: false };

describe("Calendar project visibility", () => {
  it("shows every project that is not hidden, new ones included", () => {
    expect(calendarProjectShown(hidden, "work")).toBe(false);
    expect(calendarProjectShown(hidden, "new")).toBe(true);
  });

  it("treats events without a project on their own", () => {
    expect(calendarProjectShown(hidden, null)).toBe(true);
    expect(calendarProjectShown({ ...hidden, withoutProject: true }, undefined)).toBe(false);
    expect(calendarProjectShown({ ...hidden, withoutProject: true }, "new")).toBe(true);
  });

  it("hides and shows several projects at once", () => {
    const known = new Set(["work", "novel", "garden"]);
    const both = withCalendarProjectsShown(hidden, ["novel", "garden"], false, known);
    expect([...both.projectIds]).toEqual(["work", "novel", "garden"]);
    expect([...withCalendarProjectsShown(both, ["work", "novel"], true, known).projectIds]).toEqual(["garden"]);
  });

  it("forgets projects that no longer exist and keeps the choice for events without a project", () => {
    const next = withCalendarProjectsShown({ ...hidden, withoutProject: true }, ["novel"], false, new Set(["novel"]));
    expect([...next.projectIds]).toEqual(["novel"]);
    expect(next.withoutProject).toBe(true);
  });
});
