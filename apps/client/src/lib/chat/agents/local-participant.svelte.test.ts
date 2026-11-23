import { describe, expect, it } from "vitest";
import { localChatParticipant } from "./local-participant.svelte";

const FIRST = "person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC";

describe("local chat participant", () => {
  it("knows no local person until an id is applied", () => {
    localChatParticipant.clear();
    expect(localChatParticipant.isLocal(FIRST)).toBe(false);
    localChatParticipant.apply(FIRST);
    expect(localChatParticipant.isLocal(FIRST)).toBe(true);
    expect(localChatParticipant.isLocal("participant:other")).toBe(false);
  });

  it("forgets the id when the vault changes", () => {
    localChatParticipant.apply(FIRST);
    localChatParticipant.clear();
    expect(localChatParticipant.id).toBeNull();
    expect(localChatParticipant.isLocal(FIRST)).toBe(false);
  });
});
