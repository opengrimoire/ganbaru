// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AcpRegistryAgentRead, AcpRegistryRead } from "$lib/chat/contracts";
import AcpRegistryDialog from "./AcpRegistryDialog.svelte";

const chatApi = vi.hoisted(() => ({
  readAcpRegistry: vi.fn<() => Promise<unknown>>(),
  readAcpRegistryIcons: vi.fn<() => Promise<Record<string, string>>>(),
  openChatExternalUrl: vi.fn(async (): Promise<void> => undefined),
}));

vi.mock("$lib/api/chat", () => chatApi);

function agent(overrides: Partial<AcpRegistryAgentRead>): AcpRegistryAgentRead {
  return {
    id: "packaged",
    name: "Packaged",
    version: "1.2.3",
    description: "Writes code.",
    authors: ["Example"],
    license: "MIT",
    pageUrl: "https://example.com/agent",
    installedPath: null,
    program: "packaged",
    launchArguments: ["acp"],
    environment: {},
    installCommand: "npm install --global --ignore-scripts packaged@1.2.3",
    ...overrides,
  };
}

const registry: AcpRegistryRead = {
  fetchedAtMs: Date.UTC(2026, 0, 2, 12),
  stale: false,
  agents: [agent({}), agent({ id: "archived", name: "Archived", installCommand: null })],
  familyAgents: [{ id: "claude-acp", name: "Claude Agent", familyId: "claude" }],
};

let mounted: ReturnType<typeof mount> | null = null;
const onPick = vi.fn();
const onOpenFamily = vi.fn();

async function open(): Promise<void> {
  mounted = mount(AcpRegistryDialog, {
    target: document.body,
    props: {
      familyName: (familyId: string) => (familyId === "claude" ? "Anthropic" : null),
      onPick,
      onOpenFamily,
      onClose: vi.fn(),
    },
  });
  await settle();
}

async function settle(): Promise<void> {
  for (let index = 0; index < 8; index += 1) await Promise.resolve();
  flushSync();
}

function button(text: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((entry) => entry.textContent?.includes(text));
  if (!found) throw new Error(`No button contains ${text}`);
  return found;
}

function press(text: string): void {
  button(text).click();
  flushSync();
}

afterEach(async () => {
  if (mounted) await unmount(mounted);
  mounted = null;
  document.body.innerHTML = "";
  vi.resetAllMocks();
});

describe("ACP registry dialog", () => {
  it("shows the exact install command and hands the agent to the setup form", async () => {
    chatApi.readAcpRegistry.mockResolvedValue(registry);
    chatApi.readAcpRegistryIcons.mockResolvedValue({});
    await open();
    press("Packaged");
    expect(document.body.textContent).toContain("npm install --global --ignore-scripts packaged@1.2.3");
    press("Set up Packaged");
    expect(onPick).toHaveBeenCalledWith(registry.agents[0]);
  });

  it("leads to the vendor's page for a download", async () => {
    chatApi.readAcpRegistry.mockResolvedValue(registry);
    chatApi.readAcpRegistryIcons.mockResolvedValue({});
    await open();
    press("Archived");
    expect(document.body.textContent).not.toContain("npm install");
    press("example.com/agent");
    expect(chatApi.openChatExternalUrl).toHaveBeenCalledWith("https://example.com/agent");
  });

  it("leads a search for a supported agent to its own provider", async () => {
    chatApi.readAcpRegistry.mockResolvedValue(registry);
    chatApi.readAcpRegistryIcons.mockResolvedValue({});
    await open();
    expect(document.body.textContent).not.toContain("Claude Agent");
    const search = document.querySelector<HTMLInputElement>("input[type=search]");
    if (!search) throw new Error("The search field is missing");
    search.value = "claude";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    press("Claude Agent");
    expect(onOpenFamily).toHaveBeenCalledWith("claude");
  });

  it("keeps the list when the icons cannot be read", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    chatApi.readAcpRegistry.mockResolvedValue(registry);
    chatApi.readAcpRegistryIcons.mockRejectedValue(new Error("offline"));
    await open();
    expect(button("Packaged")).toBeTruthy();
    warn.mockRestore();
  });

  it("shows a failure in place of the list and retries it", async () => {
    chatApi.readAcpRegistry.mockRejectedValueOnce(new Error("offline")).mockResolvedValue(registry);
    chatApi.readAcpRegistryIcons.mockResolvedValue({});
    await open();
    const retry = document.querySelector<HTMLButtonElement>("[role=alert] button");
    if (!retry) throw new Error("The failure offers no retry");
    retry.click();
    await settle();
    expect(button("Packaged")).toBeTruthy();
  });

  it("says when the list is from an earlier day", async () => {
    chatApi.readAcpRegistry.mockResolvedValue({ ...registry, stale: true });
    chatApi.readAcpRegistryIcons.mockResolvedValue({});
    await open();
    expect(document.querySelector("[role=status]")?.textContent).toContain("2026");
  });
});
