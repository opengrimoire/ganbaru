import { describe, expect, it } from "vitest";
import type { AgentAccess, AgentAccessMember, PublishedAgent } from "$lib/api/agent-grants";
import { buildAgentGrantsView, type LocalAgentChoice } from "./agent-grants-model";

function personId(letter: string): string {
  return `person:${letter.repeat(32)}`;
}

function member(letter: string, overrides: Partial<AgentAccessMember> = {}): AgentAccessMember {
  return { personKey: `key-${letter}`, personId: personId(letter), name: letter.toUpperCase(), hue: 10, status: "active", isSelf: false, ...overrides };
}

function published(agentId: string, grants: PublishedAgent["grants"] = []): PublishedAgent {
  return { agentId, publishedId: `agent-of:${"B".repeat(32)}:${agentId}`, name: `Published ${agentId}`, hue: 1, providerLabel: "Codex", grants };
}

function local(agentId: string, name = agentId, ownerOnly = false): LocalAgentChoice {
  return { agentId, name, providerLabel: "Claude", ownerOnly };
}

function shared(overrides: Partial<AgentAccess> = {}): AgentAccess {
  return {
    home: "shared",
    spaceId: "ab".repeat(16),
    spaceTitle: "Garden",
    canManage: true,
    published: [],
    members: [member("s", { isSelf: true }), member("b"), member("a")],
    ...overrides,
  };
}

describe("agent grants view", () => {
  it("says why nothing is granted in the personal space, a space still binding, or without active access", () => {
    expect(buildAgentGrantsView({ home: "personal", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] }, [local("x")]))
      .toEqual({ kind: "blocked", block: "personal" });
    expect(buildAgentGrantsView({ home: "pending", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] }, []))
      .toEqual({ kind: "blocked", block: "pending" });
    expect(buildAgentGrantsView(shared({ canManage: false }), [local("x")])).toEqual({ kind: "blocked", block: "notMember" });
  });

  it("keeps the grants of an agent on a personal account and offers no new one", () => {
    const view = buildAgentGrantsView(
      shared({ published: [published("agent:one", [{ grantee: personId("b"), ceiling: "read" }])] }),
      [local("agent:one", "Helper", true), local("agent:two", "Zed", true)],
    );
    if (view.kind !== "agents") throw new Error("A shared space lists agents");
    expect(view.agents.map((agent) => [agent.agentId, agent.ownerOnly, agent.grants.length, agent.candidates.length]))
      .toEqual([["agent:one", true, 1, 0], ["agent:two", true, 0, 0]]);
  });

  it("claims nothing about the account of a published agent this device does not hold", () => {
    const view = buildAgentGrantsView(shared({ published: [published("agent:far")] }), []);
    if (view.kind !== "agents") throw new Error("A shared space lists agents");
    expect(view.agents[0]).toMatchObject({ ownerOnly: false });
    expect(view.agents[0]?.candidates).not.toHaveLength(0);
  });

  it("lists published agents first with everyone before people and offers only active others not yet granted", () => {
    const view = buildAgentGrantsView(
      shared({
        published: [published("agent:one", [{ grantee: personId("b"), ceiling: "read" }, { grantee: "everyone", ceiling: "talk" }])],
        members: [member("s", { isSelf: true }), member("b"), member("a"), member("c", { status: "expired" })],
      }),
      [local("agent:two", "Zed"), local("agent:one", "Helper")],
    );
    if (view.kind !== "agents") throw new Error("A shared space lists agents");
    expect(view.agents.map((agent) => [agent.agentId, agent.published])).toEqual([["agent:one", true], ["agent:two", false]]);
    const [first, second] = view.agents;
    expect(first?.name).toBe("Helper");
    expect(first?.grants.map((grant) => [grant.key, grant.requestGrantee, grant.editable])).toEqual([
      ["everyone", "everyone", true],
      [personId("b"), "key-b", true],
    ]);
    expect(first?.candidates.map((candidate) => candidate.grantee)).toEqual(["key-a"]);
    expect(second?.candidates.map((candidate) => candidate.grantee)).toEqual(["everyone", "key-a", "key-b"]);
  });

  it("keeps grants to people without active access revocable by the id the grant lists", () => {
    const view = buildAgentGrantsView(
      shared({
        published: [published("agent:one", [{ grantee: personId("r"), ceiling: "ask" }, { grantee: personId("g"), ceiling: "talk" }])],
        members: [member("s", { isSelf: true }), member("r", { status: "removed" })],
      }),
      [local("agent:one")],
    );
    if (view.kind !== "agents") throw new Error("A shared space lists agents");
    expect(view.agents[0]?.grants.map((grant) => [grant.status, grant.requestGrantee, grant.editable])).toEqual([
      ["removed", "key-r", false],
      ["unlisted", personId("g"), false],
    ]);
  });

  it("stops offering unpublished agents once this person publishes the most a space holds", () => {
    const eight = Array.from({ length: 8 }, (_, index) => published(`agent:${index}`));
    const view = buildAgentGrantsView(shared({ published: eight }), [local("agent:new")]);
    if (view.kind !== "agents") throw new Error("A shared space lists agents");
    expect(view.capReached).toBe(true);
    expect(view.agents.some((agent) => agent.agentId === "agent:new")).toBe(false);
  });
});
