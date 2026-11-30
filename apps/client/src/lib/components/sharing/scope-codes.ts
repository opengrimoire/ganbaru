import type { CollaborationErrorCode, ScopeCode, ScopeRef } from "$lib/api/collaboration";

/**
 * The outstanding invitation codes this device issued for the item the Share dialog shows, and the one revoke that can
 * run on them. Every read and revoke carries the token it started with, so a late answer for an earlier item, an
 * earlier read, or an earlier revoke changes nothing.
 */

/** The list read: the first load, a loaded list that may be quietly refreshing, or a first load that failed. */
export type ScopeCodeList =
  | { kind: "loading"; token: number }
  | { kind: "loaded"; codes: readonly ScopeCode[]; refreshToken: number | null }
  | { kind: "failed"; error: CollaborationErrorCode };

/** The revoke for one code: none, running, or failed on that code's row. */
export type ScopeCodeRevoke =
  | { kind: "idle" }
  | { kind: "revoking"; token: number; codeId: string }
  | { kind: "failed"; codeId: string; error: CollaborationErrorCode };

export type ScopeCodesState =
  | { phase: "closed" }
  | { phase: "open"; scope: ScopeRef; list: ScopeCodeList; revoke: ScopeCodeRevoke };

export const CLOSED_SCOPE_CODES: ScopeCodesState = { phase: "closed" };

export type ScopeCodesEvent =
  | { type: "open"; scope: ScopeRef; token: number }
  | { type: "close" }
  | { type: "refresh"; token: number }
  | { type: "listed"; token: number; codes: readonly ScopeCode[] }
  | { type: "listFailed"; token: number; error: CollaborationErrorCode }
  | { type: "revokeStarted"; token: number; codeId: string }
  | { type: "revoked"; token: number }
  | { type: "revokeFailed"; token: number; error: CollaborationErrorCode }
  | { type: "dismissRevoke" };

/** Whether two scope references name the same item. */
export function sameScope(a: ScopeRef, b: ScopeRef): boolean {
  return a.kind === b.kind && a.rootKey === b.rootKey;
}

/** The token of the read the list waits on, or null when none runs. */
export function pendingReadToken(list: ScopeCodeList): number | null {
  if (list.kind === "loading") return list.token;
  if (list.kind === "loaded") return list.refreshToken;
  return null;
}

function nextList(list: ScopeCodeList, event: ScopeCodesEvent): ScopeCodeList {
  switch (event.type) {
    case "refresh":
      // A newer read replaces the one running; a failed first load loads again.
      return list.kind === "loaded" ? { ...list, refreshToken: event.token } : { kind: "loading", token: event.token };
    case "listed":
      return pendingReadToken(list) === event.token ? { kind: "loaded", codes: event.codes, refreshToken: null } : list;
    case "listFailed":
      if (pendingReadToken(list) !== event.token) return list;
      // A refresh that fails keeps the list on screen; the next change reads it again.
      return list.kind === "loaded" ? { ...list, refreshToken: null } : { kind: "failed", error: event.error };
    default:
      return list;
  }
}

function nextRevoke(revoke: ScopeCodeRevoke, list: ScopeCodeList, event: ScopeCodesEvent): ScopeCodeRevoke {
  switch (event.type) {
    case "revokeStarted": {
      if (revoke.kind === "revoking" || list.kind !== "loaded") return revoke;
      const listed = list.codes.some((code) => code.id === event.codeId);
      return listed ? { kind: "revoking", token: event.token, codeId: event.codeId } : revoke;
    }
    case "revoked":
      return revoke.kind === "revoking" && revoke.token === event.token ? { kind: "idle" } : revoke;
    case "revokeFailed":
      return revoke.kind === "revoking" && revoke.token === event.token
        ? { kind: "failed", codeId: revoke.codeId, error: event.error }
        : revoke;
    case "dismissRevoke":
      return revoke.kind === "failed" ? { kind: "idle" } : revoke;
    default:
      return revoke;
  }
}

/**
 * The next state for an event. Opening another item starts over; every other event applies only while the dialog
 * shows codes, and only when its token is the one in flight.
 *
 * @param state The current state.
 * @param event What happened.
 * @returns The next state, or `state` itself when the event changes nothing.
 */
export function scopeCodesReducer(state: ScopeCodesState, event: ScopeCodesEvent): ScopeCodesState {
  if (event.type === "open") {
    if (state.phase === "open" && sameScope(state.scope, event.scope)) return state;
    return { phase: "open", scope: event.scope, list: { kind: "loading", token: event.token }, revoke: { kind: "idle" } };
  }
  if (event.type === "close") return CLOSED_SCOPE_CODES;
  if (state.phase !== "open") return state;
  const list = nextList(state.list, event);
  const revoke = nextRevoke(state.revoke, state.list, event);
  if (list === state.list && revoke === state.revoke) return state;
  return { ...state, list, revoke };
}

/** The codes to show, empty until the first read lands. */
export function listedScopeCodes(state: ScopeCodesState): readonly ScopeCode[] {
  return state.phase === "open" && state.list.kind === "loaded" ? state.list.codes : [];
}
