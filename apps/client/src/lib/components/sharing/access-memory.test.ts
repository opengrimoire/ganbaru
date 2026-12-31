import { beforeEach, describe, expect, it } from "vitest";
import type { ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { ACCESS_MEMORY_LIMIT, expectsShareEntry, recallScopeAccess, rememberScopeAccess } from "./access-memory";

const access: ScopeAccess = {
  sharing: "private",
  ownCapabilities: [],
  isOwner: true,
  members: [],
  invitations: [],
  restricted: false,
  anchoredHere: true,
  childSpacesOpen: false,
  invitationsReady: true,
  isChild: false,
  shareBlock: null,
  privateBlock: null,
  channelPrivacy: null,
  earlierShares: [],
  channelFrozen: false,
};

function channel(rootKey: string): ScopeRef {
  return { kind: "chat_channel", rootKey };
}

describe("access memory", () => {
  beforeEach(() => {
    setActiveVaultIdentity(null);
    setActiveVaultIdentity("vault:test");
  });

  it("recalls the last answer of the same item only", () => {
    rememberScopeAccess(channel("a"))(access, true);
    expect(recallScopeAccess(channel("a"))).toBe(access);
    expect(recallScopeAccess(channel("b"))).toBeNull();
    expect(recallScopeAccess({ kind: "notes_page", rootKey: "a" })).toBeNull();
  });

  it("expects the next item of a kind to offer the entry as the last one did", () => {
    expect(expectsShareEntry("chat_channel", true)).toBe(true);
    rememberScopeAccess(channel("a"))(access, false);
    expect(expectsShareEntry("chat_channel", true)).toBe(false);
    expect(expectsShareEntry("notes_page", true)).toBe(true);
  });

  it("forgets everything with the vault, including an answer still on its way", () => {
    rememberScopeAccess(channel("a"))(access, true);
    const late = rememberScopeAccess(channel("b"));
    setActiveVaultIdentity("vault:other");
    late(access, true);
    expect(recallScopeAccess(channel("a"))).toBeNull();
    expect(recallScopeAccess(channel("b"))).toBeNull();
  });

  it("drops the item answered longest ago once it is full", () => {
    for (let index = 0; index <= ACCESS_MEMORY_LIMIT; index += 1) rememberScopeAccess(channel(String(index)))(access, true);
    expect(recallScopeAccess(channel("0"))).toBeNull();
    expect(recallScopeAccess(channel("1"))).toBe(access);
  });
});
