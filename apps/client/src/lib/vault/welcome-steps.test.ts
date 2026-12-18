import { describe, expect, it } from "vitest";
import { platformProfileFor } from "$lib/platform";
import {
  WELCOME_DATA_STEP,
  WELCOME_SETUP_STEPS,
  welcomeProgress,
  welcomeReplaySteps,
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

  it("tours the features from the Calendar, sets up the browser extension and the coding agents on desktop, then sets up the person, and ends on the app's credentials", () => {
    expect(welcomeTourSteps(desktop)).toEqual([
      "calendar", "blocking", "limits", "extension", "music", "projects", "tasks", "notes", "quickNotes", "chat", "agents", "profile", "ownProjects", "about",
    ]);
    expect(welcomeTourSteps(platformProfileFor("windows"))).toContain("agents");
  });

  it("leaves the coding agents screen out where the device does not run agents", () => {
    expect(welcomeTourSteps(android)).not.toContain("agents");
    expect(welcomeTourSteps(android).slice(-4)).toEqual(["chat", "profile", "ownProjects", "about"]);
    expect(welcomeStepAt("tour", 11, android)).toBe("about");
  });

  it("leaves the browser extension screen out where browsers take no extension", () => {
    expect(welcomeTourSteps(android)).not.toContain("extension");
    expect(welcomeTourSteps(android).slice(0, 4)).toEqual(["calendar", "blocking", "limits", "music"]);
  });

  it("replays every tour screen in order without the coding agents or setup screens", () => {
    expect(welcomeReplaySteps(desktop)).toEqual([
      "calendar", "blocking", "limits", "extension", "music", "projects", "tasks", "notes", "quickNotes", "chat", "profile", "ownProjects", "about",
    ]);
    expect(welcomeReplaySteps(android)).toEqual(welcomeTourSteps(android));
    for (const profile of [desktop, android]) {
      const replay = welcomeReplaySteps(profile);
      expect(replay).not.toContain("agents");
      for (const setup of WELCOME_SETUP_STEPS) expect(replay).not.toContain(setup);
    }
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
    expect(welcomeProgress("tour", 0, desktop).count).toBe(welcomeProgress("tour", 0, android).count + 2);
  });
});
