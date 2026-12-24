/**
 * Reference picker candidates in the Chat composer: their shape, grouping, keyboard navigation over
 * enabled entries, conversion to message references, and the assignment target that a post's
 * execution environment references select.
 */
import type {
  ChatAiAgentRead,
  ChatAssignmentTargetRead,
  ChatChannelRead,
  ChatConversationPersonRead,
  ChatMessageReference,
  ChatParticipantRead,
  ChatReferenceItemRead,
  ChatReferenceItemsRead,
  ProjectWorkingFolderPathRead,
} from "$lib/chat/contracts";
import { listsAmongProjectChannels } from "$lib/chat/private-conversations";

/** One entry the reference picker offers for an `@` or `#` trigger. */
export type ReferenceCandidate =
  | {
      key: string;
      kind: "participant";
      group: string;
      label: string;
      description: string;
      participant: ChatParticipantRead;
      agent: ChatAiAgentRead | null;
    }
  | {
      key: string;
      kind: "person";
      group: string;
      label: string;
      description: string;
      participantId: string;
      /** The person's public key as text, which picks their contact color, when known. */
      personKey: string | null;
      /** The hue the person shows in, when known. */
      hue: number | null;
      isSelf: boolean;
    }
  | {
      key: string;
      kind: "channel";
      group: string;
      label: string;
      description: string;
      channel: ChatChannelRead;
    }
  | {
      key: string;
      kind: "task";
      group: string;
      label: string;
      description: string;
      taskId: string;
    }
  | {
      key: string;
      kind: "notesPage";
      group: string;
      label: string;
      description: string;
      pageId: string;
    }
  | {
      key: string;
      kind: "workingFolder";
      group: string;
      label: string;
      description: string;
      workingFolderId: string;
    }
  | {
      key: string;
      kind: "workspacePath";
      group: string;
      label: string;
      description: string;
      workingFolderId: string;
      path: ProjectWorkingFolderPathRead;
    }
  | {
      key: string;
      kind: "executionEnvironment";
      group: string;
      label: string;
      description: string;
      target: ChatAssignmentTargetRead;
    };

/** A run of consecutive candidates that share a group label, with each candidate's flat index. */
export interface ReferenceCandidateGroup {
  label: string;
  entries: Array<{ candidate: ReferenceCandidate; index: number }>;
}

/** Whether any value contains the lowercase query; an empty query matches everything. */
export function matchesQuery(query: string, ...values: string[]): boolean {
  return !query || values.some((value) => value.toLocaleLowerCase().includes(query));
}

/** Groups consecutive candidates by their group label, keeping the picker order. */
export function groupReferenceCandidates(candidates: readonly ReferenceCandidate[]): ReferenceCandidateGroup[] {
  const groups: ReferenceCandidateGroup[] = [];
  candidates.forEach((candidate, index) => {
    const group = groups.at(-1);
    if (group?.label === candidate.group) group.entries.push({ candidate, index });
    else groups.push({ label: candidate.group, entries: [{ candidate, index }] });
  });
  return groups;
}

/** How channel candidates are labeled and ordered for one composer. */
export interface ChannelCandidateOptions {
  /** The project the composer writes in, whose channels list first under `currentProjectGroup`. */
  currentProjectId: string | null;
  currentProjectGroup: string;
  /** The group and project a channel belongs to, shown as its description and matched by the query. */
  ancestry: (channel: ChatChannelRead) => string;
}

/**
 * The `#` candidates among `channels` that match `query`: open channels everyone in their project reads,
 * the current project's first, then by group and name.
 */
export function channelReferenceCandidates(
  channels: readonly ChatChannelRead[],
  query: string,
  options: ChannelCandidateOptions,
): ReferenceCandidate[] {
  const normalized = query.trim().toLocaleLowerCase();
  return channels
    .filter((channel) => channel.archivedAt === null && listsAmongProjectChannels(channel))
    .filter((channel) => matchesQuery(normalized, channel.name, options.ancestry(channel)))
    .map((channel): ReferenceCandidate & { kind: "channel" } => {
      const ancestry = options.ancestry(channel);
      return {
        key: `channel:${channel.id}`,
        kind: "channel",
        group: channel.projectId === options.currentProjectId ? options.currentProjectGroup : ancestry,
        label: `#${channel.name}`,
        description: ancestry,
        channel,
      };
    })
    .sort((left, right) => Number(left.channel.projectId !== options.currentProjectId)
      - Number(right.channel.projectId !== options.currentProjectId)
      || left.group.localeCompare(right.group)
      || left.label.localeCompare(right.label));
}

/** How the task and page candidates of one `#` query are grouped and described. */
export interface ItemCandidateOptions {
  taskGroup: string;
  pageGroup: string;
  /** The project the items belong to, shown under each title. */
  description: string;
}

/**
 * The `#` candidates for the tasks and Notes pages a search returned, tasks first, each kept in
 * the order the search ranked it. Items with a blank title are left out, since a link needs a label.
 */
export function itemReferenceCandidates(
  items: ChatReferenceItemsRead,
  options: ItemCandidateOptions,
): ReferenceCandidate[] {
  const titled = (entries: readonly ChatReferenceItemRead[]) => entries
    .map((entry) => ({ id: entry.id, title: entry.title.trim() }))
    .filter((entry) => entry.title.length > 0);
  return [
    ...titled(items.tasks).map((task): ReferenceCandidate => ({
      key: `task:${task.id}`,
      kind: "task",
      group: options.taskGroup,
      label: `#${task.title}`,
      description: options.description,
      taskId: task.id,
    })),
    ...titled(items.pages).map((page): ReferenceCandidate => ({
      key: `notes-page:${page.id}`,
      kind: "notesPage",
      group: options.pageGroup,
      label: `#${page.title}`,
      description: options.description,
      pageId: page.id,
    })),
  ];
}

/**
 * Orders the `#` picker: the current project's channels, then its tasks and pages, then the
 * channels of other projects.
 *
 * @param channels Channel candidates as `channelReferenceCandidates` ordered them.
 * @param items Task and page candidates of the current project.
 * @param currentProjectGroup The group label of the current project's channels.
 */
export function hashReferenceCandidates(
  channels: readonly ReferenceCandidate[],
  items: readonly ReferenceCandidate[],
  currentProjectGroup: string,
): ReferenceCandidate[] {
  const current = channels.filter((candidate) => candidate.group === currentProjectGroup);
  const other = channels.filter((candidate) => candidate.group !== currentProjectGroup);
  return [...current, ...items, ...other];
}

/** Candidate kinds a `#` trigger offers, whose links read as `#label`. */
const HASH_CANDIDATE_KINDS: ReadonlySet<ReferenceCandidate["kind"]> = new Set(["channel", "task", "notesPage"]);

/** Whether the picker shows the candidate without letting it be chosen. */
export function candidateIsDisabled(candidate: ReferenceCandidate): boolean {
  return candidate.kind === "executionEnvironment" && !candidate.target.eligible;
}

/** Index of the first enabled candidate, or 0 when none is enabled. */
export function firstPickerIndex(candidates: readonly ReferenceCandidate[]): number {
  const index = candidates.findIndex((candidate) => !candidateIsDisabled(candidate));
  return index < 0 ? 0 : index;
}

/** Index of the last enabled candidate, or 0 when none is enabled. */
export function lastPickerIndex(candidates: readonly ReferenceCandidate[]): number {
  for (let index = candidates.length - 1; index >= 0; index -= 1) {
    if (!candidateIsDisabled(candidates[index]!)) return index;
  }
  return 0;
}

/** Next enabled index in the direction, wrapping around; the current index when no other is enabled. */
export function nextPickerIndex(
  candidates: readonly ReferenceCandidate[],
  current: number,
  direction: 1 | -1,
): number {
  if (candidates.length === 0) return 0;
  let index = current;
  for (let attempts = 0; attempts < candidates.length; attempts += 1) {
    index = (index + direction + candidates.length) % candidates.length;
    if (!candidateIsDisabled(candidates[index]!)) return index;
  }
  return current;
}

/**
 * Builds the message reference a chosen candidate inserts, with a fresh reference ID. Offsets are set
 * when the reference is inserted. Returns null for an execution environment without an execution target.
 */
export function candidateReference(candidate: ReferenceCandidate): ChatMessageReference | null {
  const metadata = {
    referenceId: crypto.randomUUID(),
    labelSnapshot: candidate.label.replace(/^[@#]/u, ""),
    startOffset: 0,
    endOffset: 0,
    plainTextProjection: HASH_CANDIDATE_KINDS.has(candidate.kind)
      ? candidate.label
      : `@${candidate.label.replace(/^@/u, "")}`,
  };
  switch (candidate.kind) {
    case "participant":
      return {
        kind: "participant",
        metadata,
        participantId: candidate.participant.id,
        participantKind: candidate.participant.kind,
      };
    case "person":
      return {
        kind: "participant",
        metadata,
        participantId: candidate.participantId,
        participantKind: candidate.isSelf ? "local_user" : "human",
      };
    case "channel":
      return { kind: "channel", metadata, channelId: candidate.channel.id };
    case "task":
      return { kind: "task", metadata, taskId: candidate.taskId };
    case "notesPage":
      return { kind: "notesPage", metadata, pageId: candidate.pageId };
    case "workingFolder":
      return { kind: "workingFolder", metadata, workingFolderId: candidate.workingFolderId };
    case "workspacePath":
      return {
        kind: "workspacePath",
        metadata,
        workingFolderId: candidate.workingFolderId,
        pathKind: candidate.path.kind === "directory" ? "folder" : "file",
        relativePath: candidate.path.relativePath,
      };
    case "executionEnvironment":
      return candidate.target.executionTarget ? {
        kind: "executionEnvironment",
        metadata,
        executionEnvironmentId: candidate.target.executionTarget.executionEnvironmentId,
      } : null;
  }
}

/**
 * Picks the eligible target for the single execution environment the references name, else the
 * eligible default target, else null.
 */
export function inferAssignmentTarget(
  references: readonly ChatMessageReference[],
  targets: readonly ChatAssignmentTargetRead[],
): ChatAssignmentTargetRead | null {
  const referencedEnvironmentIds = new Set(references.flatMap((reference) => (
    reference.kind === "executionEnvironment" ? [reference.executionEnvironmentId] : []
  )));
  if (referencedEnvironmentIds.size === 1) {
    const environmentId = [...referencedEnvironmentIds][0];
    const target = targets.find((candidate) => (
      candidate.executionTarget?.executionEnvironmentId === environmentId && candidate.eligible
    ));
    if (target) return target;
  }
  return targets.find((target) => target.isDefault && target.eligible) ?? null;
}

/** Labels for the people a conversation's `@` picker offers. */
export interface PersonCandidateLabels {
  /** The group the people show under. */
  group: string;
  /** The line under another person's name. */
  description: string;
  /** The line under the local person's name. */
  selfDescription: string;
  /** The local person's display name. */
  selfName: string;
  /** The name for a person this device knows no name for. */
  unknownName: string;
}

/**
 * Builds the `@` candidates for the people who can read a conversation, in the order given, keeping those whose
 * name matches `query` and skipping participant IDs in `excluded`, such as people the channel roster already offers.
 */
export function personReferenceCandidates(
  people: readonly ChatConversationPersonRead[],
  query: string,
  labels: PersonCandidateLabels,
  excluded: ReadonlySet<string> = new Set(),
): ReferenceCandidate[] {
  const normalized = query.trim().toLocaleLowerCase();
  return people.flatMap((person): ReferenceCandidate[] => {
    if (excluded.has(person.participantId)) return [];
    const label = person.isSelf ? labels.selfName : person.displayName?.trim() || labels.unknownName;
    if (normalized && !label.toLocaleLowerCase().includes(normalized)) return [];
    return [{
      key: `participant:${person.participantId}`,
      kind: "person",
      group: labels.group,
      label,
      description: person.isSelf ? labels.selfDescription : labels.description,
      participantId: person.participantId,
      personKey: person.personKey,
      hue: person.hue,
      isSelf: person.isSelf,
    }];
  });
}
