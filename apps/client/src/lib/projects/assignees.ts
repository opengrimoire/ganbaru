import type { CollaborationErrorCode, ScopeAccess } from "$lib/api/collaboration";
import { projectsRefusalCode } from "./refusals";
import type { AccessRead } from "$lib/components/sharing/access-read";
import type {
  ProjectCustomField,
  ProjectCustomFieldPersonEntry,
  ProjectCustomFieldValueUpdate,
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

/**
 * The people a task of a project with access `access` can be assigned to, as the native guard checks them: in a
 * shared project every active member, and otherwise only the viewer, who needs a person identity first (`own` is
 * null before one exists). Changing assignees in a shared project needs the task editing capability.
 */
export function assigneeCandidates(access: ScopeAccess, own: OwnPerson | null): AssigneeCandidates {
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
    return { people, known, block: access.ownCapabilities.includes("edit_tasks") ? null : "no_edit_access" };
  }
  if (own === null) return { people: [], known: [], block: "no_identity" };
  const self: AssignablePerson = { personId: own.personId, personKey: own.personKey, name: null, hue: OWN_HUE, isSelf: true };
  return { people: [self], known: [self], block: null };
}

function selfFirst(people: AssignablePerson[]): AssignablePerson[] {
  return [...people.filter((person) => person.isSelf), ...people.filter((person) => !person.isSelf)];
}

/** A person a task names in a role or a person field, as a picker matches it to the project's people. */
export interface PersonHolder {
  personId: string;
}

/** One assignee of a task as the interface shows it. */
export interface AssigneeEntry {
  personId: string;
  /** The person as the project's access names them; null when it no longer names them at all. */
  person: AssignablePerson | null;
  /** Whether the person still holds access; someone who does not can only be taken off. */
  assignable: boolean;
}

/** The assignees of a task matched to the people its project's access names, in the order they were assigned. */
export function assigneeEntries(
  assignees: readonly PersonHolder[],
  candidates: AssigneeCandidates,
): AssigneeEntry[] {
  const known = new Map(candidates.known.map((person) => [person.personId, person]));
  const active = new Set(candidates.people.map((person) => person.personId));
  return assignees.map((assignee) => ({
    personId: assignee.personId,
    person: known.get(assignee.personId) ?? null,
    assignable: active.has(assignee.personId),
  }));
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
export function assigneeTrigger(people: AssigneePeople, assignees: readonly PersonHolder[]): AssigneeTrigger {
  if (people.phase === "ready") return { phase: "ready", entries: assigneeEntries(assignees, people.candidates) };
  return { phase: people.phase, count: assignees.length };
}

/** The assignees who no longer hold access, which a picker lists after the candidates so they can be taken off. */
export function formerAssignees(entries: readonly AssigneeEntry[]): AssigneeEntry[] {
  return entries.filter((entry) => !entry.assignable);
}

/** The change toggling `personId` makes on a task whose assignees are `assignees`. */
export function assigneeToggle(
  assignees: readonly PersonHolder[],
  personId: string,
): "assign" | "unassign" {
  return assignees.some((assignee) => assignee.personId === personId) ? "unassign" : "assign";
}

/** What an assignee surface shows for its project's access read. */
export type AssigneePeople =
  | { phase: "loading" }
  | { phase: "failed"; failure: AssigneePeopleFailure }
  | { phase: "ready"; candidates: AssigneeCandidates };

/** What a failed assignee read could not read: the project's access, or the viewer's own identity. */
export type AssigneePeopleFailure = { source: "access"; code: CollaborationErrorCode } | { source: "identity" };

/**
 * Presents a project access read for an assignee surface. A reload keeps the last answer, or the failure it retries,
 * on screen, so the list and its retry stay in place. A project that is not shared waits for the read of the viewer's
 * own identity, since only the viewer can be assigned there, and fails with it.
 */
export function assigneePeople(read: AccessRead, own: OwnPersonRead): AssigneePeople {
  const access = read.phase === "loaded" ? read.access : read.phase === "loading" && read.previous?.kind === "access" ? read.previous.access : null;
  if (access !== null) {
    const person = own.phase === "ready" ? own.person : null;
    if (access.sharing === "shared") return { phase: "ready", candidates: assigneeCandidates(access, person) };
    if (own.phase === "loading") return { phase: "loading" };
    if (own.phase === "failed") return { phase: "failed", failure: { source: "identity" } };
    return { phase: "ready", candidates: assigneeCandidates(access, person) };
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

/** How the interface names a person a task or its history refers to. */
export interface PersonLabel {
  /** Null when no source names the person, so the interface supplies the localized text. */
  name: string | null;
  isSelf: boolean;
}

/** The sources that can name a person: the viewer's own person id, the project's access, and the viewer's contacts. */
export interface PersonLabelSources {
  ownPersonId: string | null;
  known: readonly AssignablePerson[];
  contacts: readonly { id: string; displayName: string }[];
}

/**
 * Names person `personId`: the viewer reads as themselves, then the project's access names a member, then a contact's
 * display name fills in for someone the access no longer lists. Null when no source knows the person.
 */
export function personLabel(personId: string, sources: PersonLabelSources): PersonLabel | null {
  if (sources.ownPersonId !== null && personId === sources.ownPersonId) return { name: null, isSelf: true };
  const member = sources.known.find((person) => person.personId === personId);
  if (member?.isSelf) return { name: member.name, isSelf: true };
  if (member?.name) return { name: member.name, isSelf: false };
  const contact = sources.contacts.find((entry) => entry.id === personId);
  if (contact) return { name: contact.displayName, isSelf: false };
  return member ? { name: null, isSelf: false } : null;
}

/** Adding or taking off one person. */
export type AssigneeAction = "assign" | "unassign";

/**
 * One change of who a picker names: a project member by person id, or, on a person custom field, a person outside the
 * project by name.
 */
export type PeopleEdit =
  | { kind: "member"; personId: string; action: AssigneeAction }
  | { kind: "outside"; name: string; action: AssigneeAction };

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
 * project, which a retry cannot change until the person's access does, and `failed` for anything else.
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

/** Whether `edit` changes the member `personId`, so the picker can mark that row while it saves. */
export function peopleEditTouchesMember(edit: PeopleEdit, personId: string): boolean {
  return edit.kind === "member" && edit.personId === personId;
}

/** The members a person field value names, in order, as the holders a picker checks. */
export function personFieldMembers(entries: readonly ProjectCustomFieldPersonEntry[]): PersonHolder[] {
  return entries.flatMap((entry) => (entry.kind === "member" ? [{ personId: entry.personId }] : []));
}

/** The outside names a person field value holds, in order. */
export function personFieldOutsideNames(entries: readonly ProjectCustomFieldPersonEntry[]): string[] {
  return entries.flatMap((entry) => (entry.kind === "outside" ? [entry.name] : []));
}

/**
 * The entries of a person field value after `edit`: an added person goes last, and adding someone already listed or
 * a blank name changes nothing, matching how the native side trims and drops repeats.
 */
export function applyPeopleEdit(
  entries: readonly ProjectCustomFieldPersonEntry[],
  edit: PeopleEdit,
): ProjectCustomFieldPersonEntry[] {
  const matches = (entry: ProjectCustomFieldPersonEntry): boolean =>
    edit.kind === "member"
      ? entry.kind === "member" && entry.personId === edit.personId
      : entry.kind === "outside" && entry.name === edit.name.trim();
  if (edit.action === "unassign") return entries.filter((entry) => !matches(entry));
  if (entries.some(matches)) return [...entries];
  if (edit.kind === "member") return [...entries, { kind: "member", personId: edit.personId }];
  const name = edit.name.trim();
  return name ? [...entries, { kind: "outside", name }] : [...entries];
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
