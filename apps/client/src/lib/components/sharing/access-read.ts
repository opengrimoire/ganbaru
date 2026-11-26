import type { CollaborationErrorCode, ScopeAccess, ScopeMember, ScopeRef } from "$lib/api/collaboration";
import { sameScope } from "./scope-codes";
import { offersShareEntry } from "./sharing-flow";

/** What a reload of the same scope keeps on screen while it runs: the last answer, or the failure being retried. */
export type AccessReadPrevious = { kind: "access"; access: ScopeAccess } | { kind: "failure"; code: CollaborationErrorCode };

/**
 * One read of a scope's access for a Share entry, keyed by the scope and a token so a late answer never lands on
 * another scope or a newer read. A reload of the same scope keeps showing the last answer, or the failure it retries,
 * while it runs, so the entry and its retry stay in place.
 */
export type AccessRead =
  | { phase: "idle" }
  | { phase: "loading"; scope: ScopeRef; token: number; previous: AccessReadPrevious | null }
  | { phase: "loaded"; scope: ScopeRef; access: ScopeAccess }
  | { phase: "failed"; scope: ScopeRef; code: CollaborationErrorCode };

export const IDLE_ACCESS_READ: AccessRead = { phase: "idle" };

/** Starts reading `scope` under `token`, keeping the last answer or failure for the same scope on screen. */
export function beginAccessRead(read: AccessRead, scope: ScopeRef, token: number): AccessRead {
  if (read.phase === "idle" || !sameScope(read.scope, scope)) return { phase: "loading", scope, token, previous: null };
  const previous: AccessReadPrevious | null = read.phase === "loaded" ? { kind: "access", access: read.access }
    : read.phase === "failed" ? { kind: "failure", code: read.code }
    : read.previous;
  return { phase: "loading", scope, token, previous };
}

export type AccessOutcome = { ok: true; access: ScopeAccess } | { ok: false; code: CollaborationErrorCode };

/** Lands the answer of the read for `scope` under `token`, or keeps `read` when a newer read or another scope took over. */
export function settleAccessRead(read: AccessRead, scope: ScopeRef, token: number, outcome: AccessOutcome): AccessRead {
  if (read.phase !== "loading" || read.token !== token || !sameScope(read.scope, scope)) return read;
  return outcome.ok ? { phase: "loaded", scope, access: outcome.access } : { phase: "failed", scope, code: outcome.code };
}

/** What a Share entry shows for a read. */
export interface ShareEntryView {
  /** The access on screen: the loaded one, or the last one while the same scope reloads. */
  access: ScopeAccess | null;
  /** Whether the Share button shows: the scope is shared or finishing, or nothing blocks a first share here. */
  showButton: boolean;
  /** A failed read to show with a retry, kept while that retry runs; null when there is none or when this device never shares. */
  failure: CollaborationErrorCode | null;
  /** Whether a retry of `failure` is running. */
  retrying: boolean;
  /** Up to `limit` other people with active access, for the avatar stack. */
  people: ScopeMember[];
  /** How many other people with active access the stack leaves out. */
  morePeople: number;
}

/** The default number of avatars a stack shows before it counts the rest. */
export const AVATAR_STACK_LIMIT = 3;

function shownFailure(code: CollaborationErrorCode): CollaborationErrorCode | null {
  return code === "desktop_only" ? null : code;
}

/** Presents a read. A `desktop_only` failure means this device never shares, so the entry hides instead of failing. */
export function shareEntryView(read: AccessRead, limit = AVATAR_STACK_LIMIT): ShareEntryView {
  const previous = read.phase === "loading" ? read.previous : null;
  const access = read.phase === "loaded" ? read.access : previous?.kind === "access" ? previous.access : null;
  const failure = read.phase === "failed" ? shownFailure(read.code) : previous?.kind === "failure" ? shownFailure(previous.code) : null;
  const others = access?.sharing === "shared" ? access.members.filter((member) => !member.isSelf && member.status === "active") : [];
  return {
    access,
    showButton: access !== null && offersShareEntry(access),
    failure,
    retrying: failure !== null && read.phase === "loading",
    people: others.slice(0, limit),
    morePeople: Math.max(others.length - limit, 0),
  };
}
