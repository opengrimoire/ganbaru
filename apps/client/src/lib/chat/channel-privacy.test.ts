import { describe, expect, it } from "vitest";
import { channelPrivacy } from "./channel-privacy";

const open = { isDefault: false, audience: "project" } as const;
const unshared = { sharing: "private", privateBlock: null } as const;

describe("channelPrivacy", () => {
  it("lets an open channel of a shared project become private", () => {
    expect(channelPrivacy(open, true, unshared)).toEqual({ phase: "open" });
  });

  it("keeps the default channel open whatever else is known", () => {
    expect(channelPrivacy({ ...open, isDefault: true }, null, null)).toEqual({ phase: "fixed", reason: { kind: "general" } });
    expect(channelPrivacy({ ...open, isDefault: true }, true, unshared)).toEqual({ phase: "fixed", reason: { kind: "general" } });
  });

  it("keeps a private channel private before its access is read", () => {
    expect(channelPrivacy({ ...open, audience: "private" }, null, null)).toEqual({ phase: "fixed", reason: { kind: "private" } });
  });

  it("names the unshared project before any other reason", () => {
    expect(channelPrivacy(open, false, null)).toEqual({ phase: "fixed", reason: { kind: "notShared" } });
    expect(channelPrivacy(open, false, { sharing: "private", privateBlock: "desktop_only" })).toEqual({
      phase: "fixed",
      reason: { kind: "notShared" },
    });
  });

  it("waits until both the project and the channel are read", () => {
    expect(channelPrivacy(open, null, unshared)).toEqual({ phase: "loading" });
    expect(channelPrivacy(open, true, null)).toEqual({ phase: "loading" });
  });

  it("refuses a channel already shared on its own, also while that share is starting", () => {
    for (const sharing of ["pending", "shared"] as const) {
      expect(channelPrivacy(open, true, { sharing, privateBlock: null })).toEqual({
        phase: "fixed",
        reason: { kind: "sharedSeparately" },
      });
    }
  });

  it("passes on why this device or person can't make it private", () => {
    expect(channelPrivacy(open, true, { sharing: "private", privateBlock: "not_parent_owner" })).toEqual({
      phase: "fixed",
      reason: { kind: "blocked", block: "not_parent_owner" },
    });
  });
});
