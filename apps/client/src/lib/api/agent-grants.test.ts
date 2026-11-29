import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

const notifyMock = vi.fn();

vi.mock("$lib/api/collaboration-events", () => ({
  COLLABORATION_CHANGED_EVENT: "collaboration://changed",
  onCollaborationChanged: vi.fn(),
  notifyCollaborationChanged: () => notifyMock(),
}));

beforeEach(() => {
  invokeMock.mockReset();
  notifyMock.mockReset();
});

const member = `person:${"A".repeat(32)}`;
const agent = {
  agentId: "agent:helper",
  publishedId: `agent-of:${"B".repeat(32)}:${"0".repeat(32)}`,
  name: "Helper",
  hue: 200,
  providerLabel: "Codex",
  grants: [
    { grantee: "everyone", ceiling: "talk" },
    { grantee: member, ceiling: "read" },
  ],
};

describe("agent grants client", () => {
  it("lists published agents as a read", async () => {
    invokeMock.mockResolvedValue([agent]);
    const { listPublishedAgents } = await import("./agent-grants");
    const listed = await listPublishedAgents("ab".repeat(16));
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_agent_grants", { request: { spaceId: "ab".repeat(16) } });
    expect(notifyMock).not.toHaveBeenCalled();
    expect(listed[0]?.grants).toEqual(agent.grants);
  });

  it("publishes, grants, and revokes as changes", async () => {
    const { publishAgent, setAgentGrant, revokeAgentGrant } = await import("./agent-grants");
    invokeMock.mockResolvedValue(agent);
    const input = { spaceId: "s", agentId: "agent:helper", name: "Helper", hue: 200, providerLabel: "Codex" };
    expect((await publishAgent(input)).publishedId).toBe(agent.publishedId);
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_publish_agent", { request: input });
    invokeMock.mockResolvedValue(null);
    await setAgentGrant("s", "agent:helper", "everyone", "ask");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_set_agent_grant", {
      request: { spaceId: "s", agentId: "agent:helper", grantee: "everyone", ceiling: "ask" },
    });
    await revokeAgentGrant("s", "agent:helper", "everyone");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_revoke_agent_grant", {
      request: { spaceId: "s", agentId: "agent:helper", grantee: "everyone" },
    });
    expect(notifyMock).toHaveBeenCalledTimes(3);
  });

  it.each([
    ["an own ceiling", { ...agent, grants: [{ grantee: "everyone", ceiling: "own" }] }],
    ["a grantee that is neither a person nor everyone", { ...agent, grants: [{ grantee: "Everyone", ceiling: "talk" }] }],
    ["a local id in place of the published id", { ...agent, publishedId: "agent:helper" }],
    ["a hue past 359", { ...agent, hue: 360 }],
  ])("refuses %s", async (_label, value) => {
    const { parsePublishedAgent } = await import("./agent-grants");
    expect(() => parsePublishedAgent(value)).toThrow();
  });

  it("refuses more agents than one person publishes", async () => {
    const { parsePublishedAgents, MAX_PUBLISHED_AGENTS_PER_PERSON } = await import("./agent-grants");
    expect(parsePublishedAgents(Array(MAX_PUBLISHED_AGENTS_PER_PERSON).fill(agent))).toHaveLength(8);
    expect(() => parsePublishedAgents(Array(MAX_PUBLISHED_AGENTS_PER_PERSON + 1).fill(agent))).toThrow();
  });
});
