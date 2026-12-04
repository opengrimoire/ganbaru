import type { UtcTimestamp } from "$lib/chat/contracts";
import type { CollaborationCapability, CollaborationErrorCode, ScopeCode, ScopeRef } from "$lib/api/collaboration";

/**
 * The outstanding invitation codes this device issued for the item a sharing surface shows, and the one change that
 * can run on them. Every read and change carries the token it started with, so a late answer for an earlier item, an
 * earlier read, or an earlier change changes nothing.
 */

/** The list read: the first load, a loaded list that may be quietly refreshing, or a first load that failed. */
export type ScopeCodeList =
  | { kind: "loading"; token: number }
  | { kind: "loaded"; codes: readonly ScopeCode[]; refreshToken: number | null }
  | { kind: "failed"; error: CollaborationErrorCode };

/**
 * What a change does to one code: revoke it, change the access it offers in place, or replace it with a new code that
 * expires at another time, since the expiry is signed into the code. A change of access whose default expiry differs
 * also replaces the code under `renew`.
 */
export type ScopeCodeAction =
  | { kind: "revoke" }
  | { kind: "setAccess"; capabilities: readonly CollaborationCapability[]; renew: { expiresAt: UtcTimestamp | null } | null }
  | { kind: "reissue"; expiresAt: UtcTimestamp | null };

/** Whether a change replaces the code with a new one, so its text changes. */
export function changeRenewsCode(action: ScopeCodeAction): boolean {
  return action.kind === "reissue" || (action.kind === "setAccess" && action.renew !== null);
}

/** The change on one code: none, running, or failed on that code's row. */
export type ScopeCodeChange =
  | { kind: "idle" }
  | { kind: "running"; token: number; codeId: string; action: ScopeCodeAction }
  | { kind: "failed"; codeId: string; action: ScopeCodeAction; error: CollaborationErrorCode };

export type ScopeCodesState =
  | { phase: "closed" }
  | {
    phase: "open";
    scope: ScopeRef;
    list: ScopeCodeList;
    change: ScopeCodeChange;
    /** The code a reissue just made, so its row says the text changed; cleared when another change starts. */
    renewed: string | null;
  };

export const CLOSED_SCOPE_CODES: ScopeCodesState = { phase: "closed" };

export type ScopeCodesEvent =
  | { type: "open"; scope: ScopeRef; token: number }
  | { type: "close" }
  | { type: "refresh"; token: number }
  | { type: "listed"; token: number; codes: readonly ScopeCode[] }
  | { type: "listFailed"; token: number; error: CollaborationErrorCode }
  | { type: "changeStarted"; token: number; codeId: string; action: ScopeCodeAction }
  /** A reissue names the code that replaced the old one. */
  | { type: "changed"; token: number; renewedId?: string }
  | { type: "changeFailed"; token: number; error: CollaborationErrorCode }
  | { type: "dismissChange" };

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

/** The listed codes after a change landed, so the row shows it before the next read returns. */
function listAfterChange(list: ScopeCodeList, codeId: string, action: ScopeCodeAction): ScopeCodeList {
  if (list.kind !== "loaded") return list;
  switch (action.kind) {
    case "revoke":
    case "reissue":
      return { ...list, codes: list.codes.filter((code) => code.id !== codeId) };
    case "setAccess":
      if (action.renew !== null) return { ...list, codes: list.codes.filter((code) => code.id !== codeId) };
      return { ...list, codes: list.codes.map((code) => (code.id === codeId ? { ...code, capabilities: [...action.capabilities] } : code)) };
  }
}

function startChange(state: Extract<ScopeCodesState, { phase: "open" }>, event: Extract<ScopeCodesEvent, { type: "changeStarted" }>): ScopeCodesState {
  if (state.change.kind === "running" || state.list.kind !== "loaded") return state;
  const code = state.list.codes.find((entry) => entry.id === event.codeId);
  // Only an unused code changes its access or expiry; a code someone used can still be revoked.
  if (code === undefined || (event.action.kind !== "revoke" && code.state !== "issued")) return state;
  return { ...state, change: { kind: "running", token: event.token, codeId: event.codeId, action: event.action }, renewed: null };
}

function nextChange(state: Extract<ScopeCodesState, { phase: "open" }>, event: ScopeCodesEvent): ScopeCodesState {
  const change = state.change;
  switch (event.type) {
    case "changeStarted":
      return startChange(state, event);
    case "changed":
      if (change.kind !== "running" || change.token !== event.token) return state;
      return {
        ...state,
        list: listAfterChange(state.list, change.codeId, change.action),
        change: { kind: "idle" },
        renewed: changeRenewsCode(change.action) ? (event.renewedId ?? null) : state.renewed,
      };
    case "changeFailed":
      if (change.kind !== "running" || change.token !== event.token) return state;
      return { ...state, change: { kind: "failed", codeId: change.codeId, action: change.action, error: event.error } };
    case "dismissChange":
      return change.kind === "failed" ? { ...state, change: { kind: "idle" } } : state;
    default:
      return state;
  }
}

/**
 * The next state for an event. Opening another item starts over; every other event applies only while the surface
 * shows codes, and only when its token is the one in flight.
 *
 * @param state The current state.
 * @param event What happened.
 * @returns The next state, or `state` itself when the event changes nothing.
 */
export function scopeCodesReducer(state: ScopeCodesState, event: ScopeCodesEvent): ScopeCodesState {
  if (event.type === "open") {
    if (state.phase === "open" && sameScope(state.scope, event.scope)) return state;
    return { phase: "open", scope: event.scope, list: { kind: "loading", token: event.token }, change: { kind: "idle" }, renewed: null };
  }
  if (event.type === "close") return CLOSED_SCOPE_CODES;
  if (state.phase !== "open") return state;
  const list = nextList(state.list, event);
  const next = list === state.list ? state : { ...state, list };
  return nextChange(next, event);
}

/** The codes to show, empty until the first read lands. */
export function listedScopeCodes(state: ScopeCodesState): readonly ScopeCode[] {
  return state.phase === "open" && state.list.kind === "loaded" ? state.list.codes : [];
}

/**
 * The access a code's row shows: the access a running change asks for, so the picker does not jump back while the
 * change runs, or the access the code offers.
 *
 * @param state The open codes.
 * @param code The listed code.
 * @returns The capabilities to show for the code.
 */
export function shownCodeAccess(state: Extract<ScopeCodesState, { phase: "open" }>, code: ScopeCode): readonly CollaborationCapability[] {
  const change = state.change;
  if (change.kind === "running" && change.codeId === code.id && change.action.kind === "setAccess") return change.action.capabilities;
  return code.capabilities;
}

/** The row key a code's menu uses in a sharing surface's row editor state, apart from every person's row key. */
export function codeRowKey(codeId: string): string {
  return `code:${codeId}`;
}
