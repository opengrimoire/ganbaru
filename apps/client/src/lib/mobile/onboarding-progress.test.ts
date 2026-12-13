import { describe, expect, it } from "vitest";
import { WELCOME_DATA_STEP, WELCOME_SETUP_STEPS, WELCOME_TOUR_STEPS } from "$lib/vault/welcome-steps";
import { onboardingScreenCount, onboardingScreenPosition, onboardingSegmentFills } from "./onboarding-progress";

const PERMISSIONS = 4;
const setupCount = WELCOME_SETUP_STEPS.length;
const tourCount = WELCOME_TOUR_STEPS.length;
/** Where the tour starts: after the setup screens and the add device screen. */
const tourStart = setupCount + 1;
const permissionStart = tourStart + tourCount;

describe("mobile onboarding progress", () => {
  it("has one segment for the language and vault screens, adding a device, every tour screen, and every permission to ask for", () => {
    expect(onboardingScreenCount(PERMISSIONS)).toBe(setupCount + 1 + tourCount + PERMISSIONS);
    expect(onboardingSegmentFills("setup", 0, PERMISSIONS)).toHaveLength(onboardingScreenCount(PERMISSIONS));
  });

  it("places the add device screen right after the vault choice, then the tour, then the permissions", () => {
    expect(onboardingScreenPosition("setup", 0, PERMISSIONS)).toBe(0);
    expect(onboardingScreenPosition("setup", WELCOME_DATA_STEP, PERMISSIONS)).toBe(WELCOME_DATA_STEP);
    expect(onboardingScreenPosition("addDevice", 0, PERMISSIONS)).toBe(setupCount);
    expect(onboardingScreenPosition("tour", 0, PERMISSIONS)).toBe(tourStart);
    expect(onboardingScreenPosition("tour", tourCount - 1, PERMISSIONS)).toBe(permissionStart - 1);
    expect(onboardingScreenPosition("permissions", 0, PERMISSIONS)).toBe(permissionStart);
  });

  it("fills every screen up to and including the current one", () => {
    const fills = onboardingSegmentFills("tour", 1, PERMISSIONS);
    expect(fills.slice(0, tourStart + 2).every(Boolean)).toBe(true);
    expect(fills.slice(tourStart + 2).every((fill) => !fill)).toBe(true);
  });

  it("advances one segment per permission and ends full however many the phone asks for", () => {
    for (const permissions of [1, 3, 6]) {
      const filled = Array.from({ length: permissions }, (_, screen) =>
        onboardingSegmentFills("permissions", screen, permissions).filter(Boolean).length);
      expect(filled).toEqual(Array.from({ length: permissions }, (_, screen) => permissionStart + screen + 1));
      expect(onboardingSegmentFills("permissions", permissions - 1, permissions).every(Boolean)).toBe(true);
    }
  });

  it("ends full on the last tour screen when no permission is left to ask for", () => {
    expect(onboardingSegmentFills("tour", tourCount - 1, 0).every(Boolean)).toBe(true);
    expect(onboardingScreenPosition("permissions", 0, 0)).toBe(permissionStart - 1);
  });

  it("keeps the screen within its stage when it is out of range or not a number", () => {
    expect(onboardingScreenPosition("setup", 99, PERMISSIONS)).toBe(setupCount - 1);
    expect(onboardingScreenPosition("addDevice", 5, PERMISSIONS)).toBe(setupCount);
    expect(onboardingScreenPosition("tour", 99, PERMISSIONS)).toBe(permissionStart - 1);
    expect(onboardingScreenPosition("permissions", -1, PERMISSIONS)).toBe(permissionStart);
    expect(onboardingScreenPosition("permissions", Number.NaN, PERMISSIONS)).toBe(permissionStart);
  });
});
