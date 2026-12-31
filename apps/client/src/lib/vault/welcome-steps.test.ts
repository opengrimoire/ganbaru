import { describe, expect, it } from "vitest";
import { platformProfileFor } from "$lib/platform";
import {
  WELCOME_DATA_STEP,
  WELCOME_SETUP_STEPS,
  welcomeProgress,
  welcomeStepAt,
  welcomeTourSteps,
} from "./welcome-steps";

const desktop = platformProfileFor("linux");
const android = platformProfileFor("android");

describe("welcome steps", () => {
  it("chooses the language and then the vault before any feature screen", () => {
    expect(WELCOME_SETUP_STEPS).toEqual(["language", "data"]);
    expect(welcomeStepAt("setup", WELCOME_DATA_STEP)).toBe("data");
  });

  it("tours the features from the Calendar, checks the coding agents after Chat on desktop, then sets up the person, the websites to block and the daily limits, the desktop browser extension, and its YouTube music, and ends on the app's credentials", () => {
    expect(welcomeTourSteps(desktop)).toEqual([
      "calendar", "blocking", "limits", "music", "projects", "tasks", "notes", "quickNotes", "chat", "agents", "profile", "ownProjects", "websites", "ownLimits", "extension", "musicTabs", "about",
    ]);
    expect(welcomeTourSteps(platformProfileFor("windows"))).toContain("agents");
  });

  it("leaves the coding agents screen out where the device does not run agents", () => {
    expect(welcomeTourSteps(android)).not.toContain("agents");
    expect(welcomeTourSteps(android).slice(-4)).toEqual(["ownProjects", "apps", "ownLimits", "about"]);
    expect(welcomeStepAt("tour", 13, android)).toBe("about");
  });

  it("leaves the websites, browser extension, and YouTube music screens out where browsers take no extension", () => {
    expect(welcomeTourSteps(android)).not.toContain("websites");
    expect(welcomeTourSteps(android)).not.toContain("extension");
    expect(welcomeTourSteps(android)).not.toContain("musicTabs");
    expect(welcomeTourSteps(desktop).slice(-5)).toEqual(["websites", "ownLimits", "extension", "musicTabs", "about"]);
  });

  it("asks a phone for its apps, and a computer only once a phone in sync shared its own", () => {
    expect(welcomeTourSteps(android)).toContain("apps");
    expect(welcomeTourSteps(android, true)).toEqual(welcomeTourSteps(android));
    expect(welcomeTourSteps(desktop)).not.toContain("apps");
    expect(welcomeTourSteps(desktop, true).slice(-6)).toEqual(["websites", "apps", "ownLimits", "extension", "musicTabs", "about"]);
  });

  it("keeps every screen up to the websites in place when the apps screen joins the tour", () => {
    const websites = welcomeTourSteps(desktop).indexOf("websites");
    expect(welcomeTourSteps(desktop, true).slice(0, websites + 1)).toEqual(welcomeTourSteps(desktop).slice(0, websites + 1));
    expect(welcomeProgress("tour", websites, desktop, true)).toEqual({
      index: welcomeProgress("tour", websites, desktop).index,
      count: welcomeProgress("tour", websites, desktop).count + 1,
    });
  });

  it("clamps out of range and fractional positions to a real screen of the stage", () => {
    expect(welcomeStepAt("setup", -3)).toBe("language");
    expect(welcomeStepAt("setup", 99)).toBe("data");
    expect(welcomeStepAt("tour", 99, desktop)).toBe("about");
    expect(welcomeStepAt("tour", 0.7, desktop)).toBe("calendar");
    expect(welcomeStepAt("tour", Number.NaN, desktop)).toBe("calendar");
  });

  it("counts progress across the setup screens, then the add device screen, then the tour of the platform", () => {
    for (const profile of [desktop, android]) {
      const count = WELCOME_SETUP_STEPS.length + 1 + welcomeTourSteps(profile).length;
      expect(welcomeProgress("setup", 0, profile)).toEqual({ index: 0, count });
      expect(welcomeProgress("setup", 99, profile)).toEqual({ index: WELCOME_DATA_STEP, count });
      expect(welcomeProgress("addDevice", 0, profile)).toEqual({ index: WELCOME_SETUP_STEPS.length, count });
      expect(welcomeProgress("tour", 0, profile)).toEqual({ index: WELCOME_SETUP_STEPS.length + 1, count });
      expect(welcomeProgress("tour", 99, profile)).toEqual({ index: count - 1, count });
    }
    expect(welcomeProgress("tour", 0, desktop).count).toBe(welcomeProgress("tour", 0, android).count + 3);
  });
});
