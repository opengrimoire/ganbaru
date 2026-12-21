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
  openSettings: vi.fn<(section: string, options?: { agentsSubsection?: string; onClosed?: () => void }) => void>(),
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
vi.mock("$lib/stores/settings-launcher.svelte", () => ({ getSettingsLauncher: () => ({ open: api.openSettings }) }));

const shared: AgentAccess = {
  home: "shared",
  spaceId: "ab".repeat(16),
  spaceTitle: "Garden",
  canManage: true,
  published: [],
  members: [],
};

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
    api.listChatAgents.mockReset().mockResolvedValue([]);
    api.readChatSettings.mockReset().mockResolvedValue({ providerFamilies: [], ownerOnlyFamilies: [] });
    api.openSettings.mockReset();
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  function mountPanel(quietWhileLoading = false): void {
    component = mount(AgentGrantsPanel, {
      target,
      props: { place: { kind: "channel", channelId: "channel:a" }, headingClass: "", quietWhileLoading },
    });
    flushSync();
  }

  it("shows a loading state until the access read settles, then names what a grant covers", async () => {
    let resolve: (access: AgentAccess) => void = () => undefined;
    api.loadAgentAccess.mockReturnValue(new Promise((done) => { resolve = done; }));
    mountPanel();
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("true");

    resolve(shared);
    await settle();
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("false");
    expect(target.textContent).toContain("Garden");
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
    expect(target.textContent).toContain("Garden");
  });

  it("keeps the panel when provider names cannot be read", async () => {
    api.readChatSettings.mockRejectedValue(new Error("settings unavailable"));
    mountPanel();
    await settle();
    expect(target.textContent).toContain("Garden");
  });

  it("links an empty agent list to agent settings", async () => {
    mountPanel();
    await settle();
    const link = [...target.querySelectorAll("button")].find((button) => button.textContent?.includes("Open agent settings"));
    if (!link) throw new Error("The empty list links to agent settings");
    link.click();
    expect(api.openSettings).toHaveBeenCalledWith("agents");
  });

  it("describes what each grant's level lets the agent do", async () => {
    api.loadAgentAccess.mockResolvedValue({
      ...shared,
      published: [{
        agentId: "agent:one",
        publishedId: `agent-of:${"B".repeat(32)}:agent:one`,
        name: "Helper",
        hue: 1,
        providerLabel: "Codex",
        grants: [{ grantee: "everyone", ceiling: "read" }],
      }],
    });
    mountPanel();
    await settle();
    expect(target.textContent).toContain("Agents read the project's folders but cannot change them.");
    expect(target.textContent).not.toContain("Nobody else can ask this agent yet.");
  });

  it("pauses the grants of an agent on a personal account until Settings gives it a key", async () => {
    api.listChatAgents.mockResolvedValue([{
      participant: { id: "agent:one", displayName: "Helper", archivedAt: null },
      hiddenAt: null,
      providerFamilyId: "claude",
    } as unknown as ChatAiAgentRead]);
    api.readChatSettings.mockResolvedValue({ providerFamilies: [], ownerOnlyFamilies: ["claude"] });
    api.loadAgentAccess.mockResolvedValue({
      ...shared,
      published: [{
        agentId: "agent:one",
        publishedId: `agent-of:${"B".repeat(32)}:agent:one`,
        name: "Helper",
        hue: 1,
        providerLabel: "Claude",
        grants: [{ grantee: "everyone", ceiling: "read" }],
      }],
    });
    mountPanel();
    await settle();
    expect(target.textContent).toContain("when it uses an API key from Anthropic, OpenAI, Google, xAI, or Meta.");
    expect(target.textContent).toContain("Paused");
    expect(target.textContent).not.toContain("Allow someone");
    expect(target.querySelector<HTMLButtonElement>(".grant-revoke")?.disabled).toBe(false);

    const link = [...target.querySelectorAll("button")].find((button) => button.textContent?.includes("Open provider settings"));
    link?.click();
    const options = api.openSettings.mock.calls[0]?.[1];
    expect(options?.agentsSubsection).toBe("providers");
    api.readChatSettings.mockResolvedValue({ providerFamilies: [], ownerOnlyFamilies: [] });
    options?.onClosed?.();
    await settle();
    expect(target.textContent).not.toContain("Paused");
  });

  it("explains a published agent that nobody is granted yet", async () => {
    api.loadAgentAccess.mockResolvedValue({
      ...shared,
      published: [{
        agentId: "agent:one",
        publishedId: `agent-of:${"B".repeat(32)}:agent:one`,
        name: "Helper",
        hue: 1,
        providerLabel: "Codex",
        grants: [],
      }],
    });
    mountPanel();
    await settle();
    expect(target.textContent).toContain("Nobody else can ask this agent yet.");
  });

  it("draws nothing for a personal channel", async () => {
    api.loadAgentAccess.mockResolvedValue({ ...shared, home: "personal", spaceId: null, spaceTitle: null, canManage: false });
    mountPanel();
    await settle();
    expect(target.querySelector("section")).toBeNull();
  });
});
