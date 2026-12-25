import { describe, expect, it } from "vitest";
import { extensionSetupView, youtubeAccessView } from "./extension-install";

describe("YouTube access view", () => {
  const seen = "2026-12-25T10:00:00Z";

  it("waits for the first status read, and offers the setup when it cannot be read", () => {
    expect(youtubeAccessView(null, false)).toBe("checking");
    expect(youtubeAccessView(null, true)).toBe("install");
  });

  it("follows what the extension reported, also while its browser is closed", () => {
    for (const connected of [true, false]) {
      expect(youtubeAccessView({ connected, lastSeenAt: seen, youtubeAccess: true }, false)).toBe("granted");
      expect(youtubeAccessView({ connected, lastSeenAt: seen, youtubeAccess: false }, false)).toBe("turn-on");
    }
  });

  it("asks for a reload when an extension connected without reporting access", () => {
    expect(youtubeAccessView({ connected: true, lastSeenAt: seen, youtubeAccess: null }, false)).toBe("reload");
    expect(youtubeAccessView({ connected: false, lastSeenAt: seen, youtubeAccess: null }, false)).toBe("reload");
  });

  it("asks for the extension first when none has ever connected", () => {
    expect(youtubeAccessView({ connected: false, lastSeenAt: null, youtubeAccess: null }, false)).toBe("install");
  });
});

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
