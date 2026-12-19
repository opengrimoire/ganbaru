import type { CollaborationCapability, ScopeAccess, ScopeMember } from "$lib/api/collaboration";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { capabilitiesForLevel, levelForCapabilities } from "$lib/components/contacts/model";
import type { ShareRequest } from "./sharing-flow";

/**
 * Member changes the viewer asked for that the access list does not show yet. A change of access or a removal is a
 * proposal the space's anchor applies later, so the list read right after the command can still show the person as
 * before. The dialog shows what was asked for instead, so the row neither snaps back nor reads as broken, and drops
 * each change once the list reflects it.
 */

/** One asked-for change to a person: a new access with its end, or their removal. */
export type RequestedChange =
  | { kind: "access"; capabilities: readonly CollaborationCapability[]; accessEndsAt: UtcTimestamp | null }
  | { kind: "remove" };

/** The asked-for changes by person key; a later change to the same person replaces the earlier one. */
export type RequestedChanges = Readonly<Record<string, RequestedChange>>;

export const NO_REQUESTED_CHANGES: RequestedChanges = {};

/**
 * The person a request changes and what it asks for, or null for a request that is not a member change.
 *
 * @param request The request the dialog runs.
 * @returns The person key and the change, or null.
 */
export function requestedChangeOf(request: ShareRequest): { personKey: string; change: RequestedChange } | null {
  switch (request.kind) {
    case "setLevel":
      return { personKey: request.personKey, change: { kind: "access", capabilities: capabilitiesForLevel(request.level), accessEndsAt: request.accessEndsAt } };
    case "setEndDate":
      return { personKey: request.personKey, change: { kind: "access", capabilities: request.capabilities, accessEndsAt: request.accessEndsAt } };
    case "remove":
      return { personKey: request.personKey, change: { kind: "remove" } };
    default:
      return null;
  }
}

/**
 * `changes` with the change `request` asks for laid over the person's earlier one.
 *
 * @param changes The changes asked for so far.
 * @param request The request that just ran or is running.
 * @returns The changes including this one, or `changes` itself when the request changes no member.
 */
export function withRequestedChange(changes: RequestedChanges, request: ShareRequest): RequestedChanges {
  const requested = requestedChangeOf(request);
  return requested === null ? changes : { ...changes, [requested.personKey]: requested.change };
}

function sameInstant(left: UtcTimestamp | null, right: UtcTimestamp | null): boolean {
  if (left === null || right === null) return left === right;
  return Date.parse(left) === Date.parse(right);
}

function sameCapabilities(left: readonly CollaborationCapability[], right: readonly CollaborationCapability[]): boolean {
  const held = new Set(left);
  return held.size === new Set(right).size && right.every((capability) => held.has(capability));
}

/** Whether the list shows `change` done for the person, or leaves nothing it could still change. */
function settled(member: ScopeMember | undefined, change: RequestedChange): boolean {
  if (member === undefined || member.status === "removed") return true;
  if (change.kind === "remove") return false;
  return member.status !== "expired"
    && sameCapabilities(member.capabilities, change.capabilities)
    && sameInstant(member.accessEndsAt, change.accessEndsAt);
}

/**
 * Drops the changes the access list reflects: an access it lists with the same capabilities and end, a removal it no
 * longer lists the person for, and any change to a person it no longer lists.
 *
 * @param changes The changes asked for.
 * @param access The access list as read.
 * @returns The changes still waiting, or `changes` itself when none settled.
 */
export function settleRequestedChanges(changes: RequestedChanges, access: ScopeAccess): RequestedChanges {
  const waiting = Object.entries(changes).filter(([personKey, change]) => (
    !settled(access.members.find((member) => member.personKey === personKey), change)
  ));
  return waiting.length === Object.keys(changes).length ? changes : Object.fromEntries(waiting);
}

/**
 * The member as the list will show it once an asked-for access applies: the new capabilities, the level they name, and
 * the new end, active again when that end has not passed.
 *
 * @param member The member as read.
 * @param change The access asked for.
 * @param nowMs The current time in Unix milliseconds.
 * @returns The member with the change applied.
 */
export function memberWithAccess(member: ScopeMember, change: Extract<RequestedChange, { kind: "access" }>, nowMs: number): ScopeMember {
  const ended = change.accessEndsAt !== null && Date.parse(change.accessEndsAt) <= nowMs;
  return {
    ...member,
    capabilities: [...change.capabilities],
    level: levelForCapabilities(change.capabilities),
    accessEndsAt: change.accessEndsAt,
    status: member.status === "expired" && !ended ? "active" : member.status,
  };
}
