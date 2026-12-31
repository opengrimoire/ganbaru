import { describe, expect, it } from "vitest";
import { channelPrivacy } from "./channel-privacy";

const open = { isDefault: false, audience: "project" } as const;
const unshared = { sharing: "private", privateBlock: null, channelPrivacy: null } as const;
const closed = { sharing: "shared", privateBlock: null, channelPrivacy: { opened: false, block: null } } as const;
const opened = { sharing: "shared", privateBlock: null, channelPrivacy: { opened: true, block: null } } as const;

describe("channelPrivacy", () => {
  it("lets an open channel of a shared project become private", () => {
    expect(channelPrivacy(open, true, unshared)).toEqual({ phase: "open" });
  });

  it("keeps the default channel open whatever else is known", () => {
    expect(channelPrivacy({ ...open, isDefault: true }, null, null)).toEqual({ phase: "fixed", reason: { kind: "general" } });
    expect(channelPrivacy({ ...open, isDefault: true }, true, unshared)).toEqual({ phase: "fixed", reason: { kind: "general" } });
  });

  it("lets a private channel open once its access is read, whatever is known of the project", () => {
    const channel = { ...open, audience: "private" } as const;
    expect(channelPrivacy(channel, null, null)).toEqual({ phase: "loading" });
    expect(channelPrivacy(channel, null, closed)).toEqual({ phase: "private" });
    expect(channelPrivacy(channel, true, closed)).toEqual({ phase: "private" });
  });

  it("lets an opened channel become private again", () => {
    expect(channelPrivacy(open, true, opened)).toEqual({ phase: "open" });
  });

  it("waits while the channel and its access disagree about who reads it", () => {
    expect(channelPrivacy({ ...open, audience: "private" }, true, opened)).toEqual({ phase: "loading" });
    expect(channelPrivacy(open, true, closed)).toEqual({ phase: "loading" });
  });

  it("keeps a private channel closed until its setup finishes", () => {
    expect(channelPrivacy({ ...open, audience: "held" }, true, null)).toEqual({ phase: "fixed", reason: { kind: "settingUp" } });
    expect(channelPrivacy({ ...open, audience: "private" }, true, { ...unshared, sharing: "pending" })).toEqual({
      phase: "fixed",
      reason: { kind: "settingUp" },
    });
  });

  it("passes on why this device or person can't open a private channel or close an opened one", () => {
    expect(
      channelPrivacy({ ...open, audience: "private" }, true, { ...closed, channelPrivacy: { opened: false, block: "not_admin" } }),
    ).toEqual({ phase: "fixed", reason: { kind: "channelBlocked", block: "not_admin" } });
    expect(channelPrivacy(open, true, { ...opened, channelPrivacy: { opened: true, block: "not_owner" } })).toEqual({
      phase: "fixed",
      reason: { kind: "channelBlocked", block: "not_owner" },
    });
  });

  it("names the unshared project before any other reason", () => {
    expect(channelPrivacy(open, false, null)).toEqual({ phase: "fixed", reason: { kind: "notShared" } });
    expect(channelPrivacy(open, false, { ...unshared, privateBlock: "desktop_only" })).toEqual({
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
      expect(channelPrivacy(open, true, { ...unshared, sharing })).toEqual({
        phase: "fixed",
        reason: { kind: "sharedSeparately" },
      });
    }
  });

  it("passes on why this device or person can't make it private", () => {
    expect(channelPrivacy(open, true, { ...unshared, privateBlock: "not_parent_owner" })).toEqual({
      phase: "fixed",
      reason: { kind: "blocked", block: "not_parent_owner" },
    });
  });
});
