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

/** The agents Chat knows and those whose account does not offer their model. */
const chat = vi.hoisted(() => ({
  agentIdentities: [] as ChatAiAgentRead[],
  agentsWithoutModel: new Set<string>(),
}));
vi.mock("$lib/stores/chat.svelte", () => ({ getChat: () => chat, useChat: () => chat }));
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

/** An agent of this person as Chat reads it. */
function ownAgent(name: string, agentKind: ChatAiAgentRead["agentKind"]): ChatAiAgentRead {
  return {
    participant: { id: `agent:${name}`, kind: "ai_agent", displayName: name, avatar: { schemaVersion: 1, value: {} }, revision: 1, archivedAt: null },
    providerFamilyId: "claude",
    agentKind,
    localProviderInstanceId: "claude",
    configurationState: "healthy",
    latestPolicy: null,
    channelCount: 0,
    activeAssignmentCount: 0,
    hiddenAt: null,
    deviceProviderStatus: null,
  };
}

/** A roster row, of this person's agent when `localAgentId` names it. */
function rosterAgent(name: string, localAgentId: string | null): ProjectRosterAgent {
  return {
    participantId: localAgentId ?? `published:${name}`,
    name,
    hue: null,
    ownerPersonId: null,
    localAgentId,
    available: true,
    removable: true,
    addedAt: "2026-12-30T12:00:00Z",
  };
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
  chat.agentIdentities = [];
  chat.agentsWithoutModel = new Set();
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

  it("marks this person's line agents and those their account has no model for, on the roster and in the picker", async () => {
    const opus = ownAgent("Opus", "line");
    const sonnet = ownAgent("Sonnet 5", "model");
    chat.agentIdentities = [opus, sonnet];
    chat.agentsWithoutModel = new Set([opus.participant.id]);
    api.listChatAgents.mockResolvedValue([opus, sonnet]);
    api.loadAgentAccess.mockResolvedValue({ home: "personal", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] });
    const roster = [rosterAgent("Opus", opus.participant.id), rosterAgent("Sonnet 5", sonnet.participant.id), rosterAgent("Fable", null)];
    api.loadProjectAgents.mockResolvedValue(roster);
    getProjectRoster().land("project-marks", roster);

    const target = setup("project-marks");

    const marks = (row: Element) => [...row.querySelectorAll("[role=img][data-app-tooltip]")].map((mark) => mark.getAttribute("aria-label"));
    const opusMarks = ["Latest", "Not available on your account"];
    expect([...target.querySelectorAll("li")].map(marks)).toEqual([opusMarks, [], []]);

    getProjectRoster().land("project-marks", []);
    const add = target.querySelector<HTMLButtonElement>("[data-project-agents-add]");
    await vi.waitFor(() => expect(add?.disabled).toBe(false));
    add?.click();
    flushSync();
    expect([...document.querySelectorAll("[role=dialog] label.menu-item")].map(marks)).toEqual([opusMarks, []]);
  });

  it("opens Add agents with the search field focused and nothing scrolled to reveal it", async () => {
    api.listChatAgents.mockResolvedValue([ownAgent("Opus", "line")]);
    api.loadAgentAccess.mockResolvedValue({ home: "personal", spaceId: null, spaceTitle: null, canManage: false, published: [], members: [] });
    const target = setup("project-focus");
    const add = target.querySelector<HTMLButtonElement>("[data-project-agents-add]");
    await vi.waitFor(() => expect(add?.disabled).toBe(false));
    const focus = vi.spyOn(HTMLElement.prototype, "focus");

    add?.click();
    flushSync();
    await tick();

    const search = document.querySelector<HTMLInputElement>("[role=dialog] input[type=search]");
    expect(search).not.toBeNull();
    expect(document.activeElement).toBe(search);
    expect(focus.mock.calls.every(([options]) => options?.preventScroll === true)).toBe(true);
    focus.mockRestore();
  });
});
