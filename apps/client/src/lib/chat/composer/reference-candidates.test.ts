import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ChatAssignmentTargetRead,
  ChatChannelRead,
  ChatConversationPersonRead,
  ChatMessageReference,
  ChatParticipantRead,
} from "$lib/chat/contracts";
import {
  candidateIsDisabled,
  candidateReference,
  channelReferenceCandidates,
  hashReferenceCandidates,
  itemReferenceCandidates,
  firstPickerIndex,
  groupReferenceCandidates,
  inferAssignmentTarget,
  lastPickerIndex,
  matchesQuery,
  nextPickerIndex,
  personReferenceCandidates,
  type ReferenceCandidate,
} from "./reference-candidates";

function target(
  environmentId: string | null,
  overrides: Partial<ChatAssignmentTargetRead> = {},
): ChatAssignmentTargetRead {
  return {
    executionTarget: environmentId
      ? { kind: "workingFolder", workingFolderId: "folder-1", executionEnvironmentId: environmentId }
      : null,
    kind: "currentFolder",
    displayName: environmentId ?? "none",
    folderCapability: null,
    effectiveRuntimeApproval: "ask",
    isDefault: false,
    bindingState: "ready",
    lifecycleState: "available",
    isBusy: false,
    isDirty: null,
    eligible: true,
    unavailableReason: null,
    ...overrides,
  };
}

function folder(key: string, group: string): ReferenceCandidate {
  return { key, kind: "workingFolder", group, label: key, description: "", workingFolderId: `id-${key}` };
}

function environment(key: string, eligible: boolean, group = "Environments"): ReferenceCandidate {
  return {
    key,
    kind: "executionEnvironment",
    group,
    label: key,
    description: "",
    target: target(`env-${key}`, { eligible }),
  };
}

function environmentReference(environmentId: string): ChatMessageReference {
  return {
    kind: "executionEnvironment",
    metadata: {
      referenceId: `reference-${environmentId}`,
      labelSnapshot: environmentId,
      startOffset: 0,
      endOffset: 0,
      plainTextProjection: `@${environmentId}`,
    },
    executionEnvironmentId: environmentId,
  };
}

const participant: ChatParticipantRead = {
  id: "participant-1",
  kind: "ai_agent",
  displayName: "Atlas",
  avatar: { schemaVersion: 1, value: null },
  revision: 1,
  archivedAt: null,
};

afterEach(() => {
  vi.restoreAllMocks();
});

describe("matchesQuery", () => {
  it("matches everything for an empty query", () => {
    expect(matchesQuery("", "Atlas")).toBe(true);
  });

  it("matches a lowercase query against any value case insensitively", () => {
    expect(matchesQuery("las", "Nova", "ATLAS")).toBe(true);
    expect(matchesQuery("zed", "Nova", "Atlas")).toBe(false);
  });
});

describe("groupReferenceCandidates", () => {
  it("groups consecutive candidates and keeps their flat indexes", () => {
    const groups = groupReferenceCandidates([folder("a", "One"), folder("b", "One"), folder("c", "Two")]);
    expect(groups.map((group) => group.label)).toEqual(["One", "Two"]);
    expect(groups[0]!.entries.map((entry) => entry.index)).toEqual([0, 1]);
    expect(groups[1]!.entries.map((entry) => [entry.candidate.key, entry.index])).toEqual([["c", 2]]);
  });

  it("starts a new group when a label returns after another group", () => {
    const groups = groupReferenceCandidates([folder("a", "One"), folder("b", "Two"), folder("c", "One")]);
    expect(groups.map((group) => group.label)).toEqual(["One", "Two", "One"]);
  });

  it("returns no groups for no candidates", () => {
    expect(groupReferenceCandidates([])).toEqual([]);
  });
});

describe("picker navigation", () => {
  it("disables only ineligible execution environments", () => {
    expect(candidateIsDisabled(environment("off", false))).toBe(true);
    expect(candidateIsDisabled(environment("on", true))).toBe(false);
    expect(candidateIsDisabled(folder("a", "One"))).toBe(false);
  });

  it("skips disabled candidates at both ends", () => {
    const candidates = [environment("x", false), folder("a", "One"), folder("b", "One"), environment("y", false)];
    expect(firstPickerIndex(candidates)).toBe(1);
    expect(lastPickerIndex(candidates)).toBe(2);
  });

  it("falls back to the first index when every candidate is disabled", () => {
    const candidates = [environment("x", false), environment("y", false)];
    expect(firstPickerIndex(candidates)).toBe(0);
    expect(lastPickerIndex(candidates)).toBe(0);
    expect(nextPickerIndex(candidates, 1, 1)).toBe(1);
  });

  it("wraps over disabled candidates in both directions", () => {
    const candidates = [folder("a", "One"), environment("x", false), folder("b", "One")];
    expect(nextPickerIndex(candidates, 0, 1)).toBe(2);
    expect(nextPickerIndex(candidates, 2, 1)).toBe(0);
    expect(nextPickerIndex(candidates, 0, -1)).toBe(2);
    expect(nextPickerIndex(candidates, 2, -1)).toBe(0);
  });

  it("returns 0 for an empty list", () => {
    expect(nextPickerIndex([], 3, 1)).toBe(0);
  });
});

describe("candidateReference", () => {
  it("builds a participant reference with a fresh ID and an at-sign projection", () => {
    vi.spyOn(crypto, "randomUUID").mockReturnValue("00000000-0000-4000-8000-000000000001");
    const reference = candidateReference({
      key: "p",
      kind: "participant",
      group: "People",
      label: "@Atlas",
      description: "",
      participant,
      agent: null,
    });
    expect(reference).toEqual({
      kind: "participant",
      metadata: {
        referenceId: "00000000-0000-4000-8000-000000000001",
        labelSnapshot: "Atlas",
        startOffset: 0,
        endOffset: 0,
        plainTextProjection: "@Atlas",
      },
      participantId: "participant-1",
      participantKind: participant.kind,
    });
  });

  it("keeps a channel label as its projection", () => {
    const reference = candidateReference({
      key: "c",
      kind: "channel",
      group: "Channels",
      label: "#general",
      description: "",
      channel: { id: "channel-1" } as Extract<ReferenceCandidate, { kind: "channel" }>["channel"],
    });
    expect(reference?.kind).toBe("channel");
    expect(reference?.metadata.labelSnapshot).toBe("general");
    expect(reference?.metadata.plainTextProjection).toBe("#general");
  });

  it("maps a directory path to a folder reference", () => {
    const reference = candidateReference({
      key: "w",
      kind: "workspacePath",
      group: "Files",
      label: "src",
      description: "",
      workingFolderId: "folder-1",
      path: { kind: "directory", relativePath: "src", displayName: "src", ignored: false },
    });
    expect(reference).toMatchObject({
      kind: "workspacePath",
      workingFolderId: "folder-1",
      pathKind: "folder",
      relativePath: "src",
      metadata: { plainTextProjection: "@src" },
    });
  });

  it("returns null for an environment without an execution target", () => {
    const candidate: ReferenceCandidate = {
      key: "e",
      kind: "executionEnvironment",
      group: "Environments",
      label: "main",
      description: "",
      target: target(null),
    };
    expect(candidateReference(candidate)).toBeNull();
  });

  it("references the environment of an execution target", () => {
    expect(candidateReference(environment("main", true))).toMatchObject({
      kind: "executionEnvironment",
      executionEnvironmentId: "env-main",
    });
  });
});

describe("inferAssignmentTarget", () => {
  const defaultTarget = target("env-default", { isDefault: true });
  const other = target("env-other");

  it("picks the eligible target of the one referenced environment", () => {
    expect(inferAssignmentTarget([environmentReference("env-other")], [defaultTarget, other])).toBe(other);
  });

  it("falls back to the eligible default when the referenced target is ineligible", () => {
    const ineligible = target("env-other", { eligible: false });
    expect(inferAssignmentTarget([environmentReference("env-other")], [defaultTarget, ineligible])).toBe(defaultTarget);
  });

  it("ignores environment references when they name more than one environment", () => {
    const references = [environmentReference("env-other"), environmentReference("env-third")];
    expect(inferAssignmentTarget(references, [other, defaultTarget])).toBe(defaultTarget);
  });

  it("returns null when the default is ineligible and nothing is referenced", () => {
    expect(inferAssignmentTarget([], [target("env-default", { isDefault: true, eligible: false })])).toBeNull();
  });
});

describe("channelReferenceCandidates", () => {
  function channel(id: string, projectId: string, name: string, overrides: Partial<ChatChannelRead> = {}): ChatChannelRead {
    return {
      id,
      conversationId: `conversation:${id}`,
      projectId,
      name,
      topic: "",
      isDefault: false,
      memberships: [],
      messageCount: 0,
      unreadCount: 0,
      unreadReplyCount: 0,
      unseenFailure: false,
      audience: "project",
      latestPreview: null,
      lastActivityAt: "2026-08-02T08:00:00Z",
      attentionState: null,
      revision: 1,
      archivedAt: null,
      createdAt: "2026-08-02T08:00:00Z",
      updatedAt: "2026-08-02T08:00:00Z",
      ...overrides,
    };
  }

  const ancestry: Record<string, string> = { alpha: "Work / Alpha", beta: "Home / Beta" };
  const options = {
    currentProjectId: "beta",
    currentProjectGroup: "This project",
    ancestry: (entry: ChatChannelRead) => ancestry[entry.projectId] ?? entry.projectId,
  };

  it("lists the current project's channels first, then other projects by group and name", () => {
    const candidates = channelReferenceCandidates([
      channel("a2", "alpha", "release"),
      channel("b1", "beta", "general"),
      channel("a1", "alpha", "design"),
      channel("b0", "beta", "backlog"),
    ], "", options);

    expect(candidates.map((candidate) => [candidate.group, candidate.label])).toEqual([
      ["This project", "#backlog"],
      ["This project", "#general"],
      ["Work / Alpha", "#design"],
      ["Work / Alpha", "#release"],
    ]);
    expect(candidates[0]).toMatchObject({ kind: "channel", key: "channel:b0", description: "Home / Beta" });
  });

  it("leaves out archived channels and channels the whole project cannot read", () => {
    const candidates = channelReferenceCandidates([
      channel("open", "beta", "open"),
      channel("archived", "beta", "archived", { archivedAt: "2026-08-02T09:00:00Z" }),
      channel("private", "beta", "private", { audience: "private" }),
    ], "", options);

    expect(candidates.map((candidate) => candidate.key)).toEqual(["channel:open"]);
  });

  it("matches the query against the name and the group and project, ignoring case and spaces", () => {
    const channels = [channel("a1", "alpha", "Design"), channel("b1", "beta", "general")];

    expect(channelReferenceCandidates(channels, " DES ", options).map((candidate) => candidate.key))
      .toEqual(["channel:a1"]);
    expect(channelReferenceCandidates(channels, "home", options).map((candidate) => candidate.key))
      .toEqual(["channel:b1"]);
    expect(channelReferenceCandidates(channels, "missing", options)).toEqual([]);
  });
});

describe("task and page candidates", () => {
  const options = { taskGroup: "Project tasks", pageGroup: "Project pages", description: "Launch" };

  it("lists tasks before pages in search order, as hash labels, leaving out blank titles", () => {
    const candidates = itemReferenceCandidates({
      tasks: [{ id: "t2", title: "Write docs " }, { id: "t1", title: "  " }],
      pages: [{ id: "p1", title: "Plan" }],
    }, options);
    expect(candidates.map(({ key, group, label, description }) => ({ key, group, label, description }))).toEqual([
      { key: "task:t2", group: "Project tasks", label: "#Write docs", description: "Launch" },
      { key: "notes-page:p1", group: "Project pages", label: "#Plan", description: "Launch" },
    ]);
  });

  it("builds task and page references with a hash projection and a bare label", () => {
    const [task, page] = itemReferenceCandidates({
      tasks: [{ id: "t1", title: "Write docs" }],
      pages: [{ id: "p1", title: "Plan" }],
    }, options).map(candidateReference);
    expect(task).toMatchObject({
      kind: "task",
      taskId: "t1",
      metadata: { labelSnapshot: "Write docs", plainTextProjection: "#Write docs" },
    });
    expect(page).toMatchObject({
      kind: "notesPage",
      pageId: "p1",
      metadata: { labelSnapshot: "Plan", plainTextProjection: "#Plan" },
    });
  });

  it("places items after the current project's channels and before other projects", () => {
    const channel = (key: string, group: string): ReferenceCandidate => ({
      key,
      kind: "channel",
      group,
      label: `#${key}`,
      description: group,
      channel: { id: key } as Extract<ReferenceCandidate, { kind: "channel" }>["channel"],
    });
    const items = itemReferenceCandidates({ tasks: [{ id: "t1", title: "Task" }], pages: [] }, options);
    const ordered = hashReferenceCandidates(
      [channel("here", "Current project"), channel("there", "Other / Project")],
      items,
      "Current project",
    );
    expect(ordered.map((candidate) => candidate.key)).toEqual(["here", "task:t1", "there"]);
  });
});

describe("person reference candidates", () => {
  const people: ChatConversationPersonRead[] = [
    { participantId: "person:self", displayName: null, publishedName: null, fullName: null, personKey: null, hue: null, isSelf: true },
    { participantId: "person:ana", displayName: "Ana Ruiz", publishedName: null, fullName: null, personKey: "key-ana", hue: 210, isSelf: false },
    { participantId: "person:unknown", displayName: null, publishedName: null, fullName: null, personKey: null, hue: null, isSelf: false },
  ];
  const labels = {
    group: "People",
    description: "Team member",
    selfDescription: "You",
    selfName: "Victor",
    unknownName: "Unknown",
  };

  it("names the local person with their own name and others with the name this device knows", () => {
    const candidates = personReferenceCandidates(people, "", labels);
    expect(candidates.map((candidate) => [candidate.label, candidate.description])).toEqual([
      ["Victor", "You"],
      ["Ana Ruiz", "Team member"],
      ["Unknown", "Team member"],
    ]);
  });

  it("carries each person's key and hue so the picker draws them as messages do", () => {
    const candidates = personReferenceCandidates(people, "", labels);
    expect(candidates.map((candidate) => (
      candidate.kind === "person" ? [candidate.personKey, candidate.hue, candidate.isSelf] : null
    ))).toEqual([
      [null, null, true],
      ["key-ana", 210, false],
      [null, null, false],
    ]);
  });

  it("keeps names that contain the query, ignoring case and spaces around it", () => {
    expect(personReferenceCandidates(people, "  rUI ", labels).map((candidate) => candidate.key))
      .toEqual(["participant:person:ana"]);
    expect(personReferenceCandidates(people, "nobody", labels)).toEqual([]);
  });

  it("skips people the roster already offers", () => {
    const candidates = personReferenceCandidates(people, "", labels, new Set(["person:self"]));
    expect(candidates.map((candidate) => candidate.label)).toEqual(["Ana Ruiz", "Unknown"]);
  });

  it("mentions another person as a human and the local person as the local user", () => {
    const [self, ana] = personReferenceCandidates(people, "", labels);
    const selfReference = candidateReference(self);
    const anaReference = candidateReference(ana);
    expect(selfReference).toMatchObject({ kind: "participant", participantId: "person:self", participantKind: "local_user" });
    expect(anaReference).toMatchObject({
      kind: "participant",
      participantId: "person:ana",
      participantKind: "human",
      metadata: { labelSnapshot: "Ana Ruiz", plainTextProjection: "@Ana Ruiz" },
    });
  });
});
