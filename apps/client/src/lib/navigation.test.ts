import { describe, expect, it } from "vitest";
import {
  APP_VIEWS,
  availableAppViews,
  isStandaloneView,
  isView,
  isViewAvailable,
  parseInitialViewSearch,
} from "./navigation";
import { platformProfileFor } from "./platform";

describe("navigation helpers", () => {
  it("accepts registered views only", () => {
    expect(isView("calendar")).toBe(true);
    expect(isView("chat")).toBe(true);
    expect(isView("quickNotes")).toBe(true);
    expect(isView("music")).toBe(true);
    expect(isView("settings")).toBe(false);
    expect(isView(null)).toBe(false);
  });

  it("tells views that show one thing for the whole app from project views", () => {
    expect(APP_VIEWS.filter(isStandaloneView)).toEqual(["calendar", "quickNotes", "music"]);
  });

  it("parses an initial view from the window search string", () => {
    for (const view of APP_VIEWS) {
      expect(parseInitialViewSearch(`?view=${view}`)).toBe(view);
    }
    expect(parseInitialViewSearch("?view=settings")).toBeUndefined();
    expect(parseInitialViewSearch("")).toBeUndefined();
  });

  it("exposes portable Android views without desktop window controls", () => {
    const android = platformProfileFor("android");

    expect(availableAppViews(android)).toEqual(["calendar", "projects", "notes", "chat"]);
    expect(isViewAvailable("quickNotes", android)).toBe(false);
    expect(isViewAvailable("music", android)).toBe(false);
    expect(parseInitialViewSearch("?view=quickNotes", android)).toBeUndefined();
    expect(parseInitialViewSearch("?view=music", android)).toBeUndefined();
    expect(isViewAvailable("notes", android)).toBe(true);
    expect(isViewAvailable("chat", android)).toBe(true);
    expect(parseInitialViewSearch("?view=notes", android)).toBe("notes");
    expect(parseInitialViewSearch("?view=chat", android)).toBe("chat");
  });
});
