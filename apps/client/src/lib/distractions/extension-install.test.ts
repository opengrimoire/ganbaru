import { describe, expect, it } from "vitest";
import { extensionSetupView, musicTabAccessView } from "./extension-install";

describe("music service access view", () => {
  const seen = "2026-12-25T10:00:00Z";
  const services = ["youtube", "spotify"] as const;

  function status(connected: boolean, lastSeenAt: string | null, access: boolean | null) {
    return { connected, lastSeenAt, youtubeAccess: access, spotifyAccess: access };
  }

  it.each(services)("waits for the first %s status read, and offers the setup when it cannot be read", (service) => {
    expect(musicTabAccessView(service, null, false)).toBe("checking");
    expect(musicTabAccessView(service, null, true)).toBe("install");
  });

  it.each(services)("follows what the extension reported about %s, also while its browser is closed", (service) => {
    for (const connected of [true, false]) {
      expect(musicTabAccessView(service, status(connected, seen, true), false)).toBe("granted");
      expect(musicTabAccessView(service, status(connected, seen, false), false)).toBe("turn-on");
    }
  });

  it("reads each service by its own access", () => {
    const youtubeOnly = { connected: true, lastSeenAt: seen, youtubeAccess: true, spotifyAccess: false };
    expect(musicTabAccessView("youtube", youtubeOnly, false)).toBe("granted");
    expect(musicTabAccessView("spotify", youtubeOnly, false)).toBe("turn-on");
    expect(musicTabAccessView("spotify", { ...youtubeOnly, spotifyAccess: null }, false)).toBe("reload");
  });

  it.each(services)("asks for a reload when an extension connected without reporting %s", (service) => {
    expect(musicTabAccessView(service, status(true, seen, null), false)).toBe("reload");
    expect(musicTabAccessView(service, status(false, seen, null), false)).toBe("reload");
  });

  it.each(services)("asks for the extension first when none has ever connected for %s", (service) => {
    expect(musicTabAccessView(service, status(false, null, null), false)).toBe("install");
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
