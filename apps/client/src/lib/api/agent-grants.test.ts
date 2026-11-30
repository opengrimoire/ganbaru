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

describe("agent access read", () => {
  const shared = {
    home: "shared",
    spaceId: "ab".repeat(16),
    spaceTitle: "Garden",
    canManage: true,
    published: [agent],
    members: [{ personKey: "key-a", personId: member, name: "Ana", hue: 10, status: "active", isSelf: false }],
  };

  it("reads a channel or a scope with exactly one of them named", async () => {
    const { loadAgentAccess } = await import("./agent-grants");
    invokeMock.mockResolvedValue(shared);
    expect((await loadAgentAccess({ kind: "channel", channelId: "channel:a" })).members[0]?.name).toBe("Ana");
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_agent_access", { request: { channelId: "channel:a" } });
    await loadAgentAccess({ kind: "scope", scope: { kind: "project", rootKey: "project:a" } });
    expect(invokeMock).toHaveBeenLastCalledWith("collaboration_agent_access", { request: { scope: { kind: "project", rootKey: "project:a" } } });
    expect(notifyMock).not.toHaveBeenCalled();
  });

  it("reads a personal home that lists nothing", async () => {
    const { parseAgentAccess } = await import("./agent-grants");
    expect(parseAgentAccess({ home: "personal", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] }).home).toBe("personal");
  });

  it.each([
    ["a shared home without its space", { ...shared, spaceId: null }],
    ["a pending home that lists agents", { ...shared, home: "pending", spaceId: null, spaceTitle: null, canManage: false, members: [] }],
    ["a member without a person id", { ...shared, members: [{ ...shared.members[0], personId: "ana" }] }],
    ["an unknown member status", { ...shared, members: [{ ...shared.members[0], status: "left" }] }],
  ])("refuses %s", async (_label, value) => {
    const { parseAgentAccess } = await import("./agent-grants");
    expect(() => parseAgentAccess(value)).toThrow();
  });
});
