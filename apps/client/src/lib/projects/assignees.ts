import type { CollaborationCapability, CollaborationErrorCode, ScopeAccess } from "$lib/api/collaboration";
import { projectsRefusalCode } from "./refusals";
import type { AccessRead } from "$lib/components/sharing/access-read";
import type {
  ProjectCustomField,
  ProjectCustomFieldPersonEntry,
  ProjectCustomFieldValueUpdate,
  ProjectParticipantKind,
  ProjectTaskAgent,
  ProjectTaskPersonRole,
} from "$lib/projects/types";

/** A person a task in the project can be assigned to. */
export interface AssignablePerson {
  personId: string;
  /** The public key text avatars derive their look from. */
  personKey: string;
  /** Null when no source names the person, so the interface supplies the localized text. */
  name: string | null;
  /** Hue in degrees, 0 to 359. */
  hue: number;
  isSelf: boolean;
}

/** Why the viewer cannot change who a task is assigned to. */
export type AssigneeBlock = "no_identity" | "no_edit_access";

/** Who a project's tasks can be assigned to, and whether the viewer may change assignees at all. */
export interface AssigneeCandidates {
  /** People a task can be assigned to now, the viewer first. */
  people: AssignablePerson[];
  /** Everyone the project's access names, including people whose access ended, so a former member keeps a name. */
  known: AssignablePerson[];
  /**
   * The Chat agents the project's agent listing names: the ones a task can name now, then the ones its tasks name
   * that it no longer offers, so a removed agent keeps a name.
   */
  agents: readonly ProjectTaskAgent[];
  /** Why people cannot change; agents follow only `no_edit_access`, since naming one needs no person identity. */
  block: AssigneeBlock | null;
}

/** Hue the viewer's own row carries in a private project, where no member entry names one. */
const OWN_HUE = 0;

/** The viewer's own person, from the local identity. */
export interface OwnPerson {
  personId: string;
  personKey: string;
}

/** The read of the viewer's own person: `person` is null once the read says no identity exists yet. */
export type OwnPersonRead = { phase: "loading" } | { phase: "failed" } | { phase: "ready"; person: OwnPerson | null };

/** A settled read of a project's agent listing. */
export type ProjectAgentsSettled = { phase: "loaded"; agents: readonly ProjectTaskAgent[] } | { phase: "failed" };

/** The read of a project's agent listing; a reload keeps the last settled answer on screen. */
export type ProjectAgentsRead =
  | { phase: "idle" }
  | { phase: "loading"; token: number; previous: ProjectAgentsSettled | null }
  | ProjectAgentsSettled;

export const IDLE_AGENTS_READ: ProjectAgentsRead = { phase: "idle" };

/** Starts a read of the agent listing under `token`, keeping what `current` last settled on. */
export function beginAgentsRead(current: ProjectAgentsRead, token: number): ProjectAgentsRead {
  const previous = current.phase === "loading" ? current.previous : current.phase === "idle" ? null : current;
  return { phase: "loading", token, previous };
}

/** Lands the answer of the read under `token`, or keeps `current` when a newer read took over. */
export function settleAgentsRead(current: ProjectAgentsRead, token: number, settled: ProjectAgentsSettled): ProjectAgentsRead {
  return current.phase === "loading" && current.token === token ? settled : current;
}

/**
 * The people a task of a project with access `access` can be assigned to, as the native guard checks them: in a
 * shared project every active member, and otherwise only the viewer, who needs a person identity first (`own` is
 * null before one exists). Changing assignees in a shared project needs `editCapability`, the task editing
 * capability unless another surface names its own. `agents` is the project's agent listing, which the native side
 * already narrows to the agents the project can use.
 */
export function assigneeCandidates(
  access: ScopeAccess,
  own: OwnPerson | null,
  agents: readonly ProjectTaskAgent[] = [],
  editCapability: CollaborationCapability = "edit_tasks",
): AssigneeCandidates {
  if (access.sharing === "shared") {
    const known = access.members.map((member): AssignablePerson => ({
      personId: member.personId,
      personKey: member.personKey,
      name: member.name,
      hue: member.hue,
      isSelf: member.isSelf,
    }));
    const active = new Set(access.members.filter((member) => member.status === "active").map((member) => member.personId));
    const people = selfFirst(known.filter((person) => active.has(person.personId)));
    return { people, known, agents, block: access.ownCapabilities.includes(editCapability) ? null : "no_edit_access" };
  }
  return ownCandidates(own, agents);
}

/**
 * The people a record outside any shared space can name: only the viewer, who needs a person identity first (`own`
 * is null before one exists), and `agents`.
 */
export function ownCandidates(own: OwnPerson | null, agents: readonly ProjectTaskAgent[] = []): AssigneeCandidates {
  if (own === null) return { people: [], known: [], agents, block: "no_identity" };
  const self: AssignablePerson = { personId: own.personId, personKey: own.personKey, name: null, hue: OWN_HUE, isSelf: true };
  return { people: [self], known: [self], agents, block: null };
}

function selfFirst(people: AssignablePerson[]): AssignablePerson[] {
  return [...people.filter((person) => person.isSelf), ...people.filter((person) => !person.isSelf)];
}

/** A person or an agent a task names in a role or a person field, as a picker matches it to the project's people. */
export interface PersonHolder {
  kind: ProjectParticipantKind;
  participantId: string;
}

/** One person or agent a task names, as the interface shows it. */
export type AssigneeEntry =
  | {
      kind: "person";
      participantId: string;
      /** The person as the project's access names them; null when it no longer names them at all. */
      person: AssignablePerson | null;
      /** Whether the person still holds access; someone who does not can only be taken off. */
      assignable: boolean;
    }
  | {
      kind: "agent";
      participantId: string;
      /** The agent as the project's agent listing names it; null when the listing does not name it. */
      agent: ProjectTaskAgent | null;
      /** Whether the project can still use the agent; an agent it no longer offers can only be taken off. */
      assignable: boolean;
    };

/** The people and agents a task names, matched to what the project's reads name, in the order they were named. */
export function assigneeEntries(
  holders: readonly PersonHolder[],
  candidates: AssigneeCandidates,
): AssigneeEntry[] {
  const known = new Map(candidates.known.map((person) => [person.personId, person]));
  const active = new Set(candidates.people.map((person) => person.personId));
  const agents = new Map(candidates.agents.map((agent) => [agent.participantId, agent]));
  return holders.map((holder): AssigneeEntry => {
    if (holder.kind === "agent") {
      const agent = agents.get(holder.participantId) ?? null;
      return { kind: "agent", participantId: holder.participantId, agent, assignable: agent?.assignable ?? false };
    }
    return {
      kind: "person",
      participantId: holder.participantId,
      person: known.get(holder.participantId) ?? null,
      assignable: active.has(holder.participantId),
    };
  });
}

/**
 * What an assignee trigger shows for a task: the entries once the project's people are read, or, while the read waits
 * or after it failed, only how many assignees there are, since no source can name them yet.
 */
export type AssigneeTrigger =
  | { phase: "ready"; entries: AssigneeEntry[] }
  | { phase: "loading"; count: number }
  | { phase: "failed"; count: number };

/** The trigger view of a task's assignees for the people read `people`. */
export function assigneeTrigger(people: AssigneePeople, holders: readonly PersonHolder[]): AssigneeTrigger {
  if (people.phase === "ready") return { phase: "ready", entries: assigneeEntries(holders, people.candidates) };
  return { phase: people.phase, count: holders.length };
}

/**
 * The people and agents named that can no longer be added, which a picker lists after the candidates of their kind so
 * they can be taken off.
 */
export function formerAssignees(entries: readonly AssigneeEntry[]): AssigneeEntry[] {
  return entries.filter((entry) => !entry.assignable);
}

/** The change toggling `participantId` makes on a task that names `holders`. */
export function assigneeToggle(
  holders: readonly PersonHolder[],
  participantId: string,
): "assign" | "unassign" {
  return holders.some((holder) => holder.participantId === participantId) ? "unassign" : "assign";
}

/** What an assignee surface shows for its project's access and agent reads. */
export type AssigneePeople =
  | { phase: "loading" }
  | { phase: "failed"; failure: AssigneePeopleFailure }
  | { phase: "ready"; candidates: AssigneeCandidates };

/** What a failed assignee read could not read: the project's access, the viewer's own identity, or its agents. */
export type AssigneePeopleFailure =
  | { source: "access"; code: CollaborationErrorCode }
  | { source: "identity" }
  | { source: "agents" };

/**
 * Presents a project access read and agent read for an assignee surface. A reload keeps the last answer, or the
 * failure it retries, on screen, so the list and its retry stay in place. A project that is not shared waits for the
 * read of the viewer's own identity, since only the viewer can be assigned there, and fails with it.
 */
export function assigneePeople(
  read: AccessRead,
  own: OwnPersonRead,
  agentsRead: ProjectAgentsRead = { phase: "loaded", agents: [] },
  editCapability: CollaborationCapability = "edit_tasks",
): AssigneePeople {
  return withAgents(accessPeople(read, own, editCapability), agentsRead);
}

/**
 * Presents the viewer's own identity read and an agent read for a record outside any shared space, which names only
 * the viewer and the agents; it waits for, and fails with, the identity read.
 */
export function ownPeople(own: OwnPersonRead, agentsRead: ProjectAgentsRead): AssigneePeople {
  if (own.phase === "loading") return { phase: "loading" };
  if (own.phase === "failed") return { phase: "failed", failure: { source: "identity" } };
  return withAgents({ phase: "ready", candidates: ownCandidates(own.person) }, agentsRead);
}

function withAgents(people: AssigneePeople, agentsRead: ProjectAgentsRead): AssigneePeople {
  if (people.phase !== "ready") return people;
  const agents = agentsRead.phase === "loading" ? agentsRead.previous : agentsRead.phase === "idle" ? null : agentsRead;
  if (agents === null) return { phase: "loading" };
  if (agents.phase === "failed") return { phase: "failed", failure: { source: "agents" } };
  return { phase: "ready", candidates: { ...people.candidates, agents: agents.agents } };
}

function accessPeople(read: AccessRead, own: OwnPersonRead, editCapability: CollaborationCapability): AssigneePeople {
  const access = read.phase === "loaded" ? read.access : read.phase === "loading" && read.previous?.kind === "access" ? read.previous.access : null;
  if (access !== null) {
    const person = own.phase === "ready" ? own.person : null;
    if (access.sharing === "shared") return { phase: "ready", candidates: assigneeCandidates(access, person, [], editCapability) };
    if (own.phase === "loading") return { phase: "loading" };
    if (own.phase === "failed") return { phase: "failed", failure: { source: "identity" } };
    return { phase: "ready", candidates: assigneeCandidates(access, person, [], editCapability) };
  }
  if (read.phase === "failed") return { phase: "failed", failure: { source: "access", code: read.code } };
  if (read.phase === "loading" && read.previous?.kind === "failure") {
    return { phase: "failed", failure: { source: "access", code: read.previous.code } };
  }
  return { phase: "loading" };
}

/** Most tiles a compact assignee stack draws; past it the last tile counts the people left out. */
export const ASSIGNEE_STACK_LIMIT = 4;

/** The avatars a compact stack draws, and how many it counts instead. */
export function assigneeStack<T>(entries: readonly T[], limit = ASSIGNEE_STACK_LIMIT): { shown: T[]; more: number } {
  const shown = entries.length > limit ? entries.slice(0, limit - 1) : [...entries];
  return { shown, more: entries.length - shown.length };
}

/** How the interface names a person or an agent a task or its history refers to. */
export interface PersonLabel {
  /** Null when no source names the person or agent, so the interface supplies the localized text. */
  name: string | null;
  isSelf: boolean;
}

/**
 * The sources that can name a person or an agent: the viewer's own person id, the project's access, the viewer's
 * contacts, and the project's agent listing.
 */
export interface PersonLabelSources {
  ownPersonId: string | null;
  known: readonly AssignablePerson[];
  contacts: readonly { id: string; displayName: string }[];
  agents?: readonly ProjectTaskAgent[];
}

/**
 * Names person or agent `participantId`: the viewer reads as themselves, then the project's access names a member,
 * then a contact's display name fills in for someone the access no longer lists, and the agent listing names an
 * agent. Null when no source knows the participant.
 */
export function personLabel(participantId: string, sources: PersonLabelSources): PersonLabel | null {
  if (sources.ownPersonId !== null && participantId === sources.ownPersonId) return { name: null, isSelf: true };
  const agent = sources.agents?.find((entry) => entry.participantId === participantId);
  if (agent) return { name: agent.name, isSelf: false };
  const member = sources.known.find((person) => person.personId === participantId);
  if (member?.isSelf) return { name: member.name, isSelf: true };
  if (member?.name) return { name: member.name, isSelf: false };
  const contact = sources.contacts.find((entry) => entry.id === participantId);
  if (contact) return { name: contact.displayName, isSelf: false };
  return member ? { name: null, isSelf: false } : null;
}

/** Adding or taking off one person. */
export type AssigneeAction = "assign" | "unassign";

/**
 * One change of who a picker names: a project member by person id, a Chat agent by participant id, or, on a person
 * custom field, a person outside the project by name.
 */
export type PeopleEdit =
  | { kind: "member"; personId: string; action: AssigneeAction }
  | { kind: "agent"; agentId: string; action: AssigneeAction }
  | { kind: "outside"; name: string; action: AssigneeAction };

/** The person or agent id `edit` changes, or null for an outside name. */
export function peopleEditParticipantId(edit: PeopleEdit): string | null {
  if (edit.kind === "member") return edit.personId;
  if (edit.kind === "agent") return edit.agentId;
  return null;
}

/**
 * The one people change a picker runs at a time, keyed by the task and a token so an answer that lands after a newer
 * change is dropped. A failed change keeps what it tried, for a retry, and why it failed.
 */
export type AssigneeChange =
  | { phase: "idle" }
  | { phase: "saving"; taskId: string; edit: PeopleEdit; token: number }
  | { phase: "failed"; taskId: string; edit: PeopleEdit; reason: AssigneeFailureReason };

/**
 * Why a people change failed: `not_assignable` when the native guard refused a person without access to the
 * project or an agent it cannot use, which a retry cannot change until that does, and `failed` for anything else.
 */
export type AssigneeFailureReason = "not_assignable" | "failed";

/** The reason a rejected people change carries, from the Projects guard refusal code. */
export function assigneeFailureReason(error: unknown): AssigneeFailureReason {
  return projectsRefusalCode(error) === "not_assignable" ? "not_assignable" : "failed";
}

export const IDLE_ASSIGNEE_CHANGE: AssigneeChange = { phase: "idle" };

/**
 * Lands the answer of the change under `token`, or keeps `change` when a newer change took over.
 *
 * @param failure Null when the change landed, otherwise why it failed.
 */
export function settleAssigneeChange(change: AssigneeChange, token: number, failure: AssigneeFailureReason | null): AssigneeChange {
  if (change.phase !== "saving" || change.token !== token) return change;
  if (failure === null) return IDLE_ASSIGNEE_CHANGE;
  return { phase: "failed", taskId: change.taskId, edit: change.edit, reason: failure };
}

/** The change as task `taskId` sees it: a change made on another task reads as idle. */
export function assigneeChangeFor(change: AssigneeChange, taskId: string | null): AssigneeChange {
  return change.phase !== "idle" && change.taskId === taskId ? change : IDLE_ASSIGNEE_CHANGE;
}

/** Whether `edit` changes the person or agent `participantId`, so the picker can mark that row while it saves. */
export function peopleEditTouchesMember(edit: PeopleEdit, participantId: string): boolean {
  return peopleEditParticipantId(edit) === participantId;
}

/** The members and agents a person field value names, in order, as the holders a picker checks. */
export function personFieldMembers(entries: readonly ProjectCustomFieldPersonEntry[]): PersonHolder[] {
  return entries.flatMap((entry): PersonHolder[] => {
    if (entry.kind === "member") return [{ kind: "person", participantId: entry.personId }];
    if (entry.kind === "agent") return [{ kind: "agent", participantId: entry.agentId }];
    return [];
  });
}

/** The outside names a person field value holds, in order. */
export function personFieldOutsideNames(entries: readonly ProjectCustomFieldPersonEntry[]): string[] {
  return entries.flatMap((entry) => (entry.kind === "outside" ? [entry.name] : []));
}

/** Whether person field entry `entry` is the one `edit` changes. */
function entryMatchesEdit(entry: ProjectCustomFieldPersonEntry, edit: PeopleEdit): boolean {
  if (edit.kind === "member") return entry.kind === "member" && entry.personId === edit.personId;
  if (edit.kind === "agent") return entry.kind === "agent" && entry.agentId === edit.agentId;
  return entry.kind === "outside" && entry.name === edit.name.trim();
}

/** The person field entry `edit` adds, or null for a blank outside name. */
function entryOfEdit(edit: PeopleEdit): ProjectCustomFieldPersonEntry | null {
  if (edit.kind === "member") return { kind: "member", personId: edit.personId };
  if (edit.kind === "agent") return { kind: "agent", agentId: edit.agentId };
  const name = edit.name.trim();
  return name ? { kind: "outside", name } : null;
}

/**
 * The entries of a person field value after `edit`: an added person or agent goes last, and adding someone already
 * listed or a blank name changes nothing, matching how the native side trims and drops repeats.
 */
export function applyPeopleEdit(
  entries: readonly ProjectCustomFieldPersonEntry[],
  edit: PeopleEdit,
): ProjectCustomFieldPersonEntry[] {
  if (edit.action === "unassign") return entries.filter((entry) => !entryMatchesEdit(entry, edit));
  if (entries.some((entry) => entryMatchesEdit(entry, edit))) return [...entries];
  const added = entryOfEdit(edit);
  return added ? [...entries, added] : [...entries];
}

/** The value update that sets a person field of task `taskId` to `entries`; an empty list clears it. */
export function personFieldValueUpdate(
  taskId: string,
  fieldId: string,
  entries: readonly ProjectCustomFieldPersonEntry[],
): ProjectCustomFieldValueUpdate {
  return {
    taskId,
    fieldId,
    textValue: null,
    numberValue: null,
    dateValue: null,
    checkboxValue: null,
    personEntries: [...entries],
    optionIds: [],
  };
}

/** Longest outside name a person field keeps, in characters, matching the native limit. */
export const PERSON_FIELD_NAME_MAX_CHARS = 200;

/** What a people picker edits: a built-in task role, or a person custom field. */
export type PeopleTarget =
  | { kind: "role"; role: ProjectTaskPersonRole }
  | { kind: "field"; field: Pick<ProjectCustomField, "id" | "name"> };
