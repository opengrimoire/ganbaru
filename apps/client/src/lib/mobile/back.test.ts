import { describe, expect, it } from "vitest";
import {
  MobileBackListenerController,
  resolveMobileBackAction,
  type MobileBackListener,
  type MobileBackState,
} from "./back";

function projectsState(overrides: Partial<MobileBackState> = {}): MobileBackState {
  return {
    featureLayerOpen: false,
    firstTabActive: true,
    section: "projects",
    ...overrides,
  };
}

describe("resolveMobileBackAction", () => {
  it("closes the active visual layer before changing tabs", () => {
    expect(resolveMobileBackAction(projectsState({
      featureLayerOpen: true,
      firstTabActive: false,
    }))).toBe("consume-feature-layer");
    expect(resolveMobileBackAction(projectsState({ featureLayerOpen: true, section: "calendar" })))
      .toBe("consume-feature-layer");
  });

  it("returns to the first tab, then to the Calendar, before leaving Projects", () => {
    expect(resolveMobileBackAction(projectsState({ firstTabActive: false }))).toBe("activate-first-tab");
    expect(resolveMobileBackAction(projectsState())).toBe("show-calendar");
  });

  it("releases Back to Android from the Calendar even when another tab stays open behind it", () => {
    expect(resolveMobileBackAction(projectsState({
      section: "calendar",
      firstTabActive: false,
    }))).toBe("release-to-system");
  });
});

describe("MobileBackListenerController", () => {
  it("registers only while the app can consume Back", async () => {
    let registrations = 0;
    let removals = 0;
    const listener: MobileBackListener = {
      async unregister() {
        removals += 1;
      },
    };
    const controller = new MobileBackListenerController(
      async () => {
        registrations += 1;
        return listener;
      },
      () => undefined,
      (error) => {
        throw error;
      },
    );

    await controller.setEnabled(false);
    expect(registrations).toBe(0);
    await controller.setEnabled(true);
    await controller.setEnabled(true);
    expect(registrations).toBe(1);
    await controller.setEnabled(false);
    expect(removals).toBe(1);
  });

  it("releases a listener created during a transition back to the root", async () => {
    let markRegistrationStarted!: () => void;
    let resolveRegistration!: (listener: MobileBackListener) => void;
    const registrationStarted = new Promise<void>((resolve) => {
      markRegistrationStarted = resolve;
    });
    const registration = new Promise<MobileBackListener>((resolve) => {
      resolveRegistration = resolve;
    });
    let removals = 0;
    const controller = new MobileBackListenerController(
      () => {
        markRegistrationStarted();
        return registration;
      },
      () => undefined,
      (error) => {
        throw error;
      },
    );

    const enabling = controller.setEnabled(true);
    await registrationStarted;
    const disabling = controller.setEnabled(false);
    resolveRegistration({
      async unregister() {
        removals += 1;
      },
    });
    await enabling;
    await disabling;

    expect(removals).toBe(1);
  });
});
