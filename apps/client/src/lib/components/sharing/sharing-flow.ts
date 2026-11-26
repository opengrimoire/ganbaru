import type { UtcTimestamp } from "$lib/chat/contracts";
import type { CollaborationCapability, CollaborationErrorCode, ScopeAccess, ScopeRef, ShareSummary } from "$lib/api/collaboration";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The lifecycle of one Share dialog. Every move goes through `transition`; the store only dispatches events and the
 * dialog renders the current variant. Each phase that starts work carries a token, so a late result for an earlier
 * phase or another scope never lands (docs/architecture/decisions/state-machines.md).
 *
 * A scope that is not shared yet passes through `summarizing` and `summary`: the dialog shows what sharing would share
 * before the Share action becomes active.
 */

/** The scope the dialog is open for, with the name the invitee sees before joining. */
export interface ShareTarget {
  scope: ScopeRef;
  title: string;
  /** The shared space the scope sits in; absent or null for a scope that is not inside one. */
  parent?: ShareParent | null;
}

/**
 * Who can open a scope founded inside a shared space: everyone in that space (`inherit`) or only people added to it
 * (`restricted`). The choice is made once, when sharing, and never changes afterwards.
 */
export type ChildMembership = "inherit" | "restricted";

/** The shared space a scope sits in, as the surface that opens the dialog knows it. */
export interface ShareParent {
  /** The parent space's title, when known. */
  title: string | null;
  /** Whether the viewer owns the parent and this device anchors it, which founding a child space requires. */
  foundable: boolean;
}

/** A change the dialog asks for. Each is one command, followed by a reload of the access list. */
export type ShareRequest =
  | { kind: "share"; membership: ChildMembership }
  | { kind: "invite"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  | { kind: "setLevel"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  /** Carries the capabilities the person holds now, so a custom set is never rewritten to a preset. */
  | { kind: "setEndDate"; personKey: string; capabilities: readonly CollaborationCapability[]; accessEndsAt: UtcTimestamp | null }
  | { kind: "remove"; personKey: string }
  | { kind: "withdraw"; invitationId: string }
  | { kind: "transferOwnership"; personKey: string }
  | { kind: "stopSharing" }
  /** Reads the list again after a command already succeeded; never repeats the command. */
  | { kind: "reload" };

/** What the dialog tells the viewer after a change succeeded. */
export type ShareNotice = { kind: "ownershipOffered"; personKey: string };

/** Why a load or a change failed; the dialog localizes it by code. */
export interface ShareFailure {
  code: CollaborationErrorCode;
}

export type ShareState =
  | { phase: "closed" }
  | { phase: "loading"; target: ShareTarget; token: number }
  /** A private scope's access is known and the summary of what sharing would share is being read. */
  | { phase: "summarizing"; target: ShareTarget; token: number; access: ScopeAccess }
  /** A private scope with its summary shown; the Share action is active. */
  | { phase: "summary"; target: ShareTarget; token: number; access: ScopeAccess; summary: ShareSummary; membership: ChildMembership }
  | { phase: "ready"; target: ShareTarget; token: number; access: ScopeAccess; notice: ShareNotice | null }
  | {
      phase: "submitting";
      target: ShareTarget;
      token: number;
      access: ScopeAccess;
      summary: ShareSummary | null;
      request: ShareRequest;
    }
  | {
      phase: "failed";
      target: ShareTarget;
      token: number;
      /** The list as it was before the failed change; null when the first load failed. */
      access: ScopeAccess | null;
      /** The summary shown before a failed first share, kept so it stays on screen. */
      summary: ShareSummary | null;
      /** The change to run again, or null to load the list again. */
      retry: ShareRequest | null;
      error: ShareFailure;
    };

export type ShareEvent =
  | { type: "open"; target: ShareTarget; token: number }
  | { type: "loaded"; token: number; access: ScopeAccess }
  | { type: "summarized"; token: number; summary: ShareSummary }
  /** Picks who can open the scope once it is shared; legal only where the dialog offers the choice. */
  | { type: "chooseMembership"; token: number; membership: ChildMembership }
  | { type: "refreshed"; token: number; access: ScopeAccess }
  | { type: "submit"; token: number; request: ShareRequest }
  | { type: "submitted"; token: number; access: ScopeAccess }
  /** `retry` replaces the failed request's own retry, for a change whose command succeeded and whose reload failed. */
  | { type: "failed"; token: number; error: ShareFailure; retry?: ShareRequest }
  | { type: "retry"; token: number }
  | { type: "dismissError" }
  | { type: "close" };

export const CLOSED_SHARE_STATE: ShareState = { phase: "closed" };

/** Whether a command or load is running, derived from the phase. */
export function isShareBusy(state: ShareState): boolean {
  return state.phase === "loading" || state.phase === "summarizing" || state.phase === "submitting";
}

/** The access list the dialog shows, whichever phase holds one. */
export function shareAccess(state: ShareState): ScopeAccess | null {
  switch (state.phase) {
    case "summarizing":
    case "summary":
    case "ready":
    case "submitting":
    case "failed":
      return state.access;
    default:
      return null;
  }
}

/** The first-share summary the dialog shows, whichever phase holds one. */
export function shareSummaryOf(state: ShareState): ShareSummary | null {
  switch (state.phase) {
    case "summary":
    case "submitting":
    case "failed":
      return state.summary;
    default:
      return null;
  }
}

/** The notice to show after a successful change, if any. */
export function shareNotice(state: ShareState): ShareNotice | null {
  return state.phase === "ready" ? state.notice : null;
}

/** What the dialog offers for who can open a scope that is not shared yet. */
export type FoundingChoice =
  /** The scope is not inside a shared space, so sharing it makes a top-level space. */
  | { kind: "none" }
  /** The scope sits in a shared space and this build does not found child spaces, so it already follows that space. */
  | { kind: "closed" }
  /** The viewer may pick between everyone in the parent space and only people added. */
  | { kind: "choose"; parentTitle: string | null }
  /** The scope sits in a shared space this viewer cannot found a child of from this device. */
  | { kind: "blocked"; parentTitle: string | null };

/** What the dialog offers for a scope, from the surface's view of its parent and the backend's founding switch. */
export function foundingChoice(target: ShareTarget, access: ScopeAccess | null): FoundingChoice {
  const parent = target.parent ?? null;
  if (parent === null) return { kind: "none" };
  if (access === null || !access.childSpacesOpen) return { kind: "closed" };
  return parent.foundable ? { kind: "choose", parentTitle: parent.title } : { kind: "blocked", parentTitle: parent.title };
}

/** Whether a request may start for this target; sharing follows the founding choice and no request ever flips a child's membership. */
function isAllowed(target: ShareTarget, access: ScopeAccess | null, request: ShareRequest): boolean {
  if (request.kind !== "share") return true;
  switch (foundingChoice(target, access).kind) {
    case "none":
      return request.membership === "inherit";
    case "choose":
      return true;
    case "closed":
    case "blocked":
      return false;
  }
}

/** The membership the viewer picked, or the default when no choice is on offer. */
export function shareMembership(state: ShareState): ChildMembership {
  return state.phase === "summary" ? state.membership : "inherit";
}

function isShared(access: ScopeAccess): boolean {
  return access.sharing === "shared";
}

/** The phase that follows a read of the access list: a shared scope is ready, a private one needs its summary. */
function settled(target: ShareTarget, token: number, access: ScopeAccess): ShareState {
  return isShared(access)
    ? { phase: "ready", target, token, access, notice: null }
    : { phase: "summarizing", target, token, access };
}

function noticeFor(request: ShareRequest): ShareNotice | null {
  return request.kind === "transferOwnership" ? { kind: "ownershipOffered", personKey: request.personKey } : null;
}

/**
 * The next state for an event. A result whose token is not the current phase's token, and any move that is not legal
 * from the current phase, leave the state unchanged.
 */
export function transition(state: ShareState, event: ShareEvent): ShareState {
  switch (event.type) {
    case "open":
      return { phase: "loading", target: event.target, token: event.token };
    case "close":
      return CLOSED_SHARE_STATE;
    case "loaded":
      if (state.phase !== "loading" || state.token !== event.token) return state;
      return settled(state.target, state.token, event.access);
    case "summarized":
      if (state.phase !== "summarizing" || state.token !== event.token) return state;
      return { phase: "summary", target: state.target, token: state.token, access: state.access, summary: event.summary, membership: "inherit" };
    case "chooseMembership":
      if (state.phase !== "summary" || state.token !== event.token) return state;
      if (event.membership === "restricted" && foundingChoice(state.target, state.access).kind !== "choose") return state;
      return { ...state, membership: event.membership };
    case "refreshed":
      if (state.phase === "ready" && state.token === event.token) {
        return isShared(event.access) ? { ...state, access: event.access } : settled(state.target, state.token, event.access);
      }
      if (state.phase === "summary" && state.token === event.token) {
        return isShared(event.access)
          ? { phase: "ready", target: state.target, token: state.token, access: event.access, notice: null }
          : { ...state, access: event.access };
      }
      return state;
    case "submit": {
      if (state.phase === "closed" || !isAllowed(state.target, shareAccess(state), event.request)) return state;
      if (state.phase === "ready") {
        return { phase: "submitting", target: state.target, token: event.token, access: state.access, summary: null, request: event.request };
      }
      if (state.phase === "summary") {
        return { phase: "submitting", target: state.target, token: event.token, access: state.access, summary: state.summary, request: event.request };
      }
      if (state.phase === "failed" && state.access !== null && (isShared(state.access) || state.summary !== null)) {
        return { phase: "submitting", target: state.target, token: event.token, access: state.access, summary: state.summary, request: event.request };
      }
      return state;
    }
    case "submitted":
      if (state.phase !== "submitting" || state.token !== event.token) return state;
      if (!isShared(event.access)) return settled(state.target, state.token, event.access);
      return { phase: "ready", target: state.target, token: state.token, access: event.access, notice: noticeFor(state.request) };
    case "failed":
      if (state.phase === "loading" && state.token === event.token) {
        return { phase: "failed", target: state.target, token: state.token, access: null, summary: null, retry: null, error: event.error };
      }
      if (state.phase === "summarizing" && state.token === event.token) {
        return { phase: "failed", target: state.target, token: state.token, access: state.access, summary: null, retry: null, error: event.error };
      }
      if (state.phase === "submitting" && state.token === event.token) {
        return {
          phase: "failed",
          target: state.target,
          token: state.token,
          access: state.access,
          summary: state.summary,
          retry: event.retry ?? state.request,
          error: event.error,
        };
      }
      return state;
    case "retry":
      if (state.phase !== "failed") return state;
      if (state.retry === null) return { phase: "loading", target: state.target, token: event.token };
      if (state.access === null) return state;
      return {
        phase: "submitting",
        target: state.target,
        token: event.token,
        access: state.access,
        summary: state.summary,
        request: state.retry,
      };
    case "dismissError":
      if (state.phase !== "failed" || state.access === null) return state;
      if (isShared(state.access)) {
        return { phase: "ready", target: state.target, token: state.token, access: state.access, notice: null };
      }
      return state.summary === null
        ? state
        : {
            phase: "summary",
            target: state.target,
            token: state.token,
            access: state.access,
            summary: state.summary,
            membership: state.retry?.kind === "share" ? state.retry.membership : "inherit",
          };
  }
}
