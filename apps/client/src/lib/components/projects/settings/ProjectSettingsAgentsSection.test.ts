// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentAccess } from "$lib/api/agent-grants";
import type { ProjectRosterAgent } from "$lib/api/project-agents";
import type { ChatAiAgentRead } from "$lib/chat/contracts";
import ProjectSettingsAgentsSection from "$lib/components/projects/settings/ProjectSettingsAgentsSection.svelte";
import { getProjectRoster } from "$lib/stores/project-roster.svelte";

const api = vi.hoisted(() => ({
  loadProjectAgents: vi.fn<(projectId: string) => Promise<ProjectRosterAgent[]>>(),
  listChatAgents: vi.fn<(includeArchived: boolean) => Promise<ChatAiAgentRead[]>>(),
  loadAgentAccess: vi.fn<() => Promise<AgentAccess>>(),
}));

vi.mock("$lib/api/project-agents", () => ({
  loadProjectAgents: api.loadProjectAgents,
  addProjectAgent: vi.fn(),
  previewProjectAgentRemoval: vi.fn(),
  removeProjectAgent: vi.fn(),
}));
vi.mock("$lib/api/chat/coordination", () => ({ listChatAgents: api.listChatAgents }));
vi.mock("$lib/api/chat/settings", () => ({ readChatSettings: () => Promise.resolve({ providerFamilies: [] }) }));
vi.mock("$lib/api/agent-grants", () => ({ loadAgentAccess: api.loadAgentAccess, publishAgent: vi.fn() }));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  onCollaborationChanged: () => Promise.resolve(() => {}),
}));
vi.mock("$lib/components/people/agent-avatar-loader", () => ({ loadChatParticipantAvatar: () => new Promise(() => {}) }));
vi.mock("$lib/stores/project-people.svelte", () => ({
  getProjectPeople: () => ({ labels: () => () => null, ensure: () => {}, refreshAgents: () => {} }),
}));
vi.mock("$lib/stores/settings-launcher.svelte", () => ({ getSettingsLauncher: () => ({ open: () => {} }) }));

/** A promise that stays pending until the test settles it. */
function pending<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

let component: ReturnType<typeof mount> | null = null;

function setup(projectId: string): HTMLElement {
  const target = document.createElement("div");
  document.body.append(target);
  component = mount(ProjectSettingsAgentsSection, { target, props: { projectId, canEdit: true, onClose: () => {} } });
  flushSync();
  return target;
}

beforeEach(() => {
  api.loadProjectAgents.mockReset().mockResolvedValue([]);
  api.listChatAgents.mockReset();
  api.loadAgentAccess.mockReset();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = null;
  document.body.replaceChildren();
});

describe("project settings agents", () => {
  it("shows a roster read before the section opened at once, with Add agents waiting for its offer", async () => {
    const agents = pending<ChatAiAgentRead[]>();
    api.listChatAgents.mockReturnValue(agents.promise);
    api.loadAgentAccess.mockReturnValue(new Promise(() => {}));
    getProjectRoster().land("project-read", []);

    const target = setup("project-read");

    expect(target.textContent).toContain("No agents in this project yet");
    const add = target.querySelector<HTMLButtonElement>("[data-project-agents-add]");
    expect(add).not.toBeNull();
    expect(add?.disabled).toBe(true);
    await tick();
  });

  it("enables Add agents once the agents it offers are read", async () => {
    api.listChatAgents.mockResolvedValue([]);
    api.loadAgentAccess.mockResolvedValue({ home: "personal", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] });

    const target = setup("project-offer");
    await vi.waitFor(() => {
      expect(target.querySelector<HTMLButtonElement>("[data-project-agents-add]")?.disabled).toBe(false);
    });
    expect(target.textContent).toContain("No agents in this project yet");
  });
});
