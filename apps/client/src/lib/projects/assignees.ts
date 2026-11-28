import type { CollaborationErrorCode, ScopeAccess } from "$lib/api/collaboration";
import type { AccessRead } from "$lib/components/sharing/access-read";
import type { ProjectTaskAssignee } from "$lib/projects/types";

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
  assignees: readonly ProjectTaskAssignee[],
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

/** The assignees who no longer hold access, which a picker lists after the candidates so they can be taken off. */
export function formerAssignees(entries: readonly AssigneeEntry[]): AssigneeEntry[] {
  return entries.filter((entry) => !entry.assignable);
}

/** The change toggling `personId` makes on a task whose assignees are `assignees`. */
export function assigneeToggle(
  assignees: readonly ProjectTaskAssignee[],
  personId: string,
): "assign" | "unassign" {
  return assignees.some((assignee) => assignee.personId === personId) ? "unassign" : "assign";
}

/** What an assignee surface shows for its project's access read. */
export type AssigneePeople =
  | { phase: "loading" }
  | { phase: "failed"; code: CollaborationErrorCode }
  | { phase: "ready"; candidates: AssigneeCandidates };

/**
 * Presents a project access read for an assignee surface. A reload keeps the last answer, or the failure it retries,
 * on screen, so the list and its retry stay in place. `own` is undefined while the local identity is still being read,
 * which a project that is not shared waits for, since only the viewer can be assigned there.
 */
export function assigneePeople(read: AccessRead, own: OwnPerson | null | undefined): AssigneePeople {
  const access = read.phase === "loaded" ? read.access : read.phase === "loading" && read.previous?.kind === "access" ? read.previous.access : null;
  if (access !== null) {
    if (access.sharing !== "shared" && own === undefined) return { phase: "loading" };
    return { phase: "ready", candidates: assigneeCandidates(access, own ?? null) };
  }
  if (read.phase === "failed") return { phase: "failed", code: read.code };
  if (read.phase === "loading" && read.previous?.kind === "failure") return { phase: "failed", code: read.previous.code };
  return { phase: "loading" };
}

/** Most avatars a compact assignee stack draws before it counts the rest. */
export const ASSIGNEE_STACK_LIMIT = 3;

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

/** Assigning or unassigning one person. */
export type AssigneeAction = "assign" | "unassign";

/**
 * The one assignee change a picker runs at a time, keyed by the task and a token so an answer that lands after a newer
 * change is dropped. A failed change keeps what it tried, for a retry.
 */
export type AssigneeChange =
  | { phase: "idle" }
  | { phase: "saving"; taskId: string; personId: string; action: AssigneeAction; token: number }
  | { phase: "failed"; taskId: string; personId: string; action: AssigneeAction };

export const IDLE_ASSIGNEE_CHANGE: AssigneeChange = { phase: "idle" };

/** Lands the answer of the change under `token`, or keeps `change` when a newer change took over. */
export function settleAssigneeChange(change: AssigneeChange, token: number, ok: boolean): AssigneeChange {
  if (change.phase !== "saving" || change.token !== token) return change;
  return ok ? IDLE_ASSIGNEE_CHANGE : { phase: "failed", taskId: change.taskId, personId: change.personId, action: change.action };
}

/** The change as task `taskId` sees it: a change made on another task reads as idle. */
export function assigneeChangeFor(change: AssigneeChange, taskId: string | null): AssigneeChange {
  return change.phase !== "idle" && change.taskId === taskId ? change : IDLE_ASSIGNEE_CHANGE;
}
