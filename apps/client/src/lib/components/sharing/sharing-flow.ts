import type { UtcTimestamp } from "$lib/chat/contracts";
import type { CollaborationErrorCode, ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The lifecycle of one Share dialog. Every move goes through `transition`; the store only dispatches events and the
 * dialog renders the current variant. Each phase that starts work carries a token, so a late result for an earlier
 * phase or another scope never lands (docs/architecture/decisions/state-machines.md).
 */

/** The scope the dialog is open for, with the name the invitee sees before joining. */
export interface ShareTarget {
  scope: ScopeRef;
  title: string;
}

/** A change the dialog asks for. Each is one command, followed by a reload of the access list. */
export type ShareRequest =
  | { kind: "share" }
  | { kind: "invite"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  | { kind: "setLevel"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  | { kind: "setEndDate"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  | { kind: "remove"; personKey: string }
  | { kind: "withdraw"; invitationId: string }
  | { kind: "setRestricted"; restricted: boolean }
  | { kind: "stopSharing" };

/** Why a load or a change failed; the dialog localizes it by code. */
export interface ShareFailure {
  code: CollaborationErrorCode;
}

export type ShareState =
  | { phase: "closed" }
  | { phase: "loading"; target: ShareTarget; token: number }
  | { phase: "ready"; target: ShareTarget; token: number; access: ScopeAccess }
  | { phase: "submitting"; target: ShareTarget; token: number; access: ScopeAccess; request: ShareRequest }
  | {
      phase: "failed";
      target: ShareTarget;
      token: number;
      /** The list as it was before the failed change; null when the first load failed. */
      access: ScopeAccess | null;
      /** The change to run again, or null to load the list again. */
      retry: ShareRequest | null;
      error: ShareFailure;
    };

export type ShareEvent =
  | { type: "open"; target: ShareTarget; token: number }
  | { type: "loaded"; token: number; access: ScopeAccess }
  | { type: "refreshed"; token: number; access: ScopeAccess }
  | { type: "submit"; token: number; request: ShareRequest }
  | { type: "submitted"; token: number; access: ScopeAccess }
  | { type: "failed"; token: number; error: ShareFailure }
  | { type: "retry"; token: number }
  | { type: "dismissError" }
  | { type: "close" };

export const CLOSED_SHARE_STATE: ShareState = { phase: "closed" };

/** Whether a command or load is running, derived from the phase. */
export function isShareBusy(state: ShareState): boolean {
  return state.phase === "loading" || state.phase === "submitting";
}

/** The access list the dialog shows, whichever phase holds one. */
export function shareAccess(state: ShareState): ScopeAccess | null {
  switch (state.phase) {
    case "ready":
    case "submitting":
      return state.access;
    case "failed":
      return state.access;
    default:
      return null;
  }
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
      return { phase: "ready", target: state.target, token: state.token, access: event.access };
    case "refreshed":
      if (state.phase !== "ready" || state.token !== event.token) return state;
      return { ...state, access: event.access };
    case "submit":
      if (state.phase === "ready" || (state.phase === "failed" && state.access !== null)) {
        const access = state.access;
        if (access === null) return state;
        return { phase: "submitting", target: state.target, token: event.token, access, request: event.request };
      }
      return state;
    case "submitted":
      if (state.phase !== "submitting" || state.token !== event.token) return state;
      return { phase: "ready", target: state.target, token: state.token, access: event.access };
    case "failed":
      if (state.phase === "loading" && state.token === event.token) {
        return { phase: "failed", target: state.target, token: state.token, access: null, retry: null, error: event.error };
      }
      if (state.phase === "submitting" && state.token === event.token) {
        return {
          phase: "failed",
          target: state.target,
          token: state.token,
          access: state.access,
          retry: state.request,
          error: event.error,
        };
      }
      return state;
    case "retry":
      if (state.phase !== "failed") return state;
      if (state.retry === null) return { phase: "loading", target: state.target, token: event.token };
      if (state.access === null) return state;
      return { phase: "submitting", target: state.target, token: event.token, access: state.access, request: state.retry };
    case "dismissError":
      if (state.phase !== "failed" || state.access === null) return state;
      return { phase: "ready", target: state.target, token: state.token, access: state.access };
  }
}
