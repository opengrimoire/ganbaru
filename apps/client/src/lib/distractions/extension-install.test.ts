import { describe, expect, it } from "vitest";
import { extensionSetupView } from "./extension-install";

describe("browser extension setup view", () => {
  it("waits for the first status read before showing steps", () => {
    expect(extensionSetupView(null, false)).toBe("checking");
  });

  it("still offers the steps when the status cannot be read", () => {
    expect(extensionSetupView(null, true)).toBe("install");
  });

  it("shows the steps only while no extension has ever connected", () => {
    expect(extensionSetupView({ connected: false, lastSeenAt: null }, false)).toBe("install");
    expect(extensionSetupView({ connected: false, lastSeenAt: "2026-12-16T10:00:00Z" }, false)).toBe("returning");
  });

  it("keeps the last known state when a later read fails", () => {
    expect(extensionSetupView({ connected: true, lastSeenAt: "2026-12-17T10:00:00Z" }, true)).toBe("connected");
  });
});
