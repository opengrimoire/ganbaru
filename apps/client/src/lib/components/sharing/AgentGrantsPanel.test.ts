// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentAccess, AgentAccessPlace } from "$lib/api/agent-grants";
import type { ChatAiAgentRead } from "$lib/chat/contracts";
import AgentGrantsPanel from "./AgentGrantsPanel.svelte";

const api = vi.hoisted(() => ({
  loadAgentAccess: vi.fn<(place: AgentAccessPlace) => Promise<AgentAccess>>(),
  listChatAgents: vi.fn<(archived: boolean) => Promise<ChatAiAgentRead[]>>(),
  readChatSettings: vi.fn<() => Promise<unknown>>(),
}));
vi.mock("$lib/api/agent-grants", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/agent-grants")>()),
  loadAgentAccess: api.loadAgentAccess,
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));
vi.mock("$lib/api/chat/coordination", () => ({ listChatAgents: api.listChatAgents }));
vi.mock("$lib/api/chat/settings", () => ({ readChatSettings: api.readChatSettings }));

const shared: AgentAccess = {
  home: "shared",
  spaceId: "ab".repeat(16),
  spaceTitle: "Garden",
  canManage: true,
  published: [],
  members: [],
};

function localAgent(id: string, displayName: string): ChatAiAgentRead {
  return { participant: { id, displayName, archivedAt: null }, hiddenAt: null, providerFamilyId: "claude" } as unknown as ChatAiAgentRead;
}

function publishedAgent(agentId: string, name: string): AgentAccess["published"][number] {
  return { agentId, publishedId: `agent-of:${"B".repeat(32)}:${agentId}`, name, hue: 1, providerLabel: "Claude", grants: [{ grantee: "everyone", ceiling: "read" }] };
}

/** Settles the reads a mount starts and renders what they resolved to. */
async function settle(): Promise<void> {
  for (let round = 0; round < 4; round += 1) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

describe("AgentGrantsPanel", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    api.loadAgentAccess.mockReset().mockResolvedValue(shared);
    api.listChatAgents.mockReset().mockResolvedValue([localAgent("agent:one", "Helper")]);
    api.readChatSettings.mockReset().mockResolvedValue({ providerFamilies: [], ownerOnlyFamilies: [] });
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  function mountPanel(quietWhileLoading = false, channelAgentIds: ReadonlySet<string> | null = null): void {
    component = mount(AgentGrantsPanel, {
      target,
      props: { place: { kind: "channel", channelId: "channel:a" }, quietWhileLoading, channelAgentIds },
    });
    flushSync();
  }

  it("shows a loading state until the access read settles, then lists each agent as only its owner's", async () => {
    let resolve: (access: AgentAccess) => void = () => undefined;
    api.loadAgentAccess.mockReturnValue(new Promise((done) => { resolve = done; }));
    mountPanel();
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("true");

    resolve(shared);
    await settle();
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("false");
    expect(target.textContent).toContain("Helper");
    expect(target.textContent).toContain("Only you");
  });

  it("draws nothing during the first read where the host asks it to stay quiet", () => {
    api.loadAgentAccess.mockReturnValue(new Promise(() => undefined));
    mountPanel(true);
    expect(target.querySelector("section")).toBeNull();
  });

  it("shows a failed read with a retry that reads again and shows its progress", async () => {
    api.loadAgentAccess.mockRejectedValueOnce(new Error("offline"));
    mountPanel(true);
    await settle();
    const retry = target.querySelector<HTMLButtonElement>(`button[aria-label="Try again"]`);
    if (!retry) throw new Error("The failed read offers a retry");

    let resolve: (access: AgentAccess) => void = () => undefined;
    api.loadAgentAccess.mockReturnValue(new Promise((done) => { resolve = done; }));
    retry.click();
    flushSync();
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("true");

    resolve(shared);
    await settle();
    expect(api.loadAgentAccess).toHaveBeenCalledTimes(2);
    expect(target.textContent).toContain("Helper");
  });

  it("keeps the panel when provider names cannot be read", async () => {
    api.readChatSettings.mockRejectedValue(new Error("settings unavailable"));
    mountPanel();
    await settle();
    expect(target.textContent).toContain("Helper");
  });

  it("draws nothing without an agent to grant", async () => {
    api.listChatAgents.mockResolvedValue([]);
    mountPanel();
    await settle();
    expect(target.querySelector("section")).toBeNull();
  });

  it("lists only the channel's agents and the ones someone may already ask", async () => {
    api.listChatAgents.mockResolvedValue([localAgent("agent:one", "Helper"), localAgent("agent:two", "Writer"), localAgent("agent:three", "Reviewer")]);
    api.loadAgentAccess.mockResolvedValue({ ...shared, published: [publishedAgent("agent:three", "Reviewer")] });
    mountPanel(false, new Set(["agent:one"]));
    await settle();
    expect(target.textContent).toContain("Helper");
    expect(target.textContent).toContain("Reviewer");
    expect(target.textContent).not.toContain("Writer");
  });

  it("pauses the grants of an agent on a personal account and says why", async () => {
    api.readChatSettings.mockResolvedValue({ providerFamilies: [], ownerOnlyFamilies: ["claude"] });
    api.loadAgentAccess.mockResolvedValue({ ...shared, published: [publishedAgent("agent:one", "Helper")] });
    mountPanel();
    await settle();
    expect(target.textContent).toContain("Paused");
    expect(target.textContent).not.toContain("Add");
    expect(target.querySelector<HTMLButtonElement>(".grant-revoke")?.disabled).toBe(false);
    const paused = [...target.querySelectorAll("button")].find((button) => button.textContent === "Paused");
    expect(paused?.getAttribute("aria-disabled")).toBe("true");
    expect(document.getElementById(paused?.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Others can ask this agent only when it uses an API key");
  });

  it("draws nothing for a personal channel", async () => {
    api.loadAgentAccess.mockResolvedValue({ ...shared, home: "personal", spaceId: null, spaceTitle: null, canManage: false });
    mountPanel();
    await settle();
    expect(target.querySelector("section")).toBeNull();
  });
});
