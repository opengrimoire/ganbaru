import type { CollaborationErrorCode, IssuedCode, RedeemedCode, ScopeRef } from "$lib/api/collaboration";
import type { UtcTimestamp } from "$lib/chat/contracts";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The two invitation code lifecycles: redeeming a code someone handed over, and issuing one for a scope. Each is one
 * state type with one transition function, and every request carries a token so a late result never lands on a
 * newer request (docs/architecture/decisions/state-machines.md).
 */

/** The longest code text the field accepts, so a pasted document never fills the field. */
export const MAX_CODE_TEXT_LENGTH = 512;

/** A code text with the whitespace a paste or a line break adds removed. */
export function normalizeCodeText(text: string): string {
  return text.replace(/\s+/g, "").slice(0, MAX_CODE_TEXT_LENGTH);
}

export interface CodeFailure {
  code: CollaborationErrorCode;
}

/** Redeeming a code: the text is kept through a failure so the person can fix it or try again. */
export type RedeemState =
  | { phase: "closed" }
  | { phase: "entering"; text: string; error: CodeFailure | null }
  | { phase: "redeeming"; token: number; text: string }
  /** The inviter now sees the redemption; `result.verificationCode` is the one both people compare. */
  | { phase: "redeemed"; result: RedeemedCode };

export type RedeemEvent =
  | { type: "open" }
  | { type: "edit"; text: string }
  | { type: "submit"; token: number }
  | { type: "redeemed"; token: number; result: RedeemedCode }
  | { type: "failed"; token: number; error: CodeFailure }
  | { type: "close" };

export const CLOSED_REDEEM_STATE: RedeemState = { phase: "closed" };

/** Whether the entered text can be submitted. */
export function canRedeem(state: RedeemState): boolean {
  return state.phase === "entering" && normalizeCodeText(state.text).length > 0;
}

/** The one place redeeming changes phase. */
export function redeemTransition(state: RedeemState, event: RedeemEvent): RedeemState {
  switch (event.type) {
    case "open":
      return state.phase === "closed" ? { phase: "entering", text: "", error: null } : state;
    case "close":
      return CLOSED_REDEEM_STATE;
    case "edit":
      return state.phase === "entering" ? { phase: "entering", text: event.text, error: null } : state;
    case "submit":
      if (!canRedeem(state) || state.phase !== "entering") return state;
      return { phase: "redeeming", token: event.token, text: normalizeCodeText(state.text) };
    case "redeemed":
      return state.phase === "redeeming" && state.token === event.token ? { phase: "redeemed", result: event.result } : state;
    case "failed":
      return state.phase === "redeeming" && state.token === event.token ? { phase: "entering", text: state.text, error: event.error } : state;
  }
}

/** What an issued code offers, for the scope the Share dialog shows. */
export interface IssueRequest {
  scope: ScopeRef;
  title: string;
  level: GrantableAccessLevel;
  accessEndsAt: UtcTimestamp | null;
}

/** The key that tells one scope's issue state from another's. */
export function scopeId(scope: ScopeRef): string {
  return `${scope.kind}:${scope.rootKey}`;
}

/** Issuing a code for the open scope. */
export type IssueState =
  | { phase: "idle" }
  | { phase: "issuing"; token: number; request: IssueRequest }
  | { phase: "issued"; request: IssueRequest; code: IssuedCode }
  | { phase: "failed"; token: number; request: IssueRequest; error: CodeFailure };

export type IssueEvent =
  | { type: "issue"; token: number; request: IssueRequest }
  | { type: "issued"; token: number; code: IssuedCode }
  | { type: "failed"; token: number; error: CodeFailure }
  | { type: "retry"; token: number }
  | { type: "dismiss" }
  | { type: "reset" };

export const IDLE_ISSUE_STATE: IssueState = { phase: "idle" };

/** The one place issuing changes phase. */
export function issueTransition(state: IssueState, event: IssueEvent): IssueState {
  switch (event.type) {
    case "reset":
      return IDLE_ISSUE_STATE;
    case "dismiss":
      return state.phase === "issued" || state.phase === "failed" ? IDLE_ISSUE_STATE : state;
    case "issue":
      return state.phase === "issuing" ? state : { phase: "issuing", token: event.token, request: event.request };
    case "issued":
      return state.phase === "issuing" && state.token === event.token
        ? { phase: "issued", request: state.request, code: event.code }
        : state;
    case "failed":
      return state.phase === "issuing" && state.token === event.token
        ? { phase: "failed", token: state.token, request: state.request, error: event.error }
        : state;
    case "retry":
      return state.phase === "failed" ? { phase: "issuing", token: event.token, request: state.request } : state;
  }
}

/** The issue state as the scope `id` sees it: a result for another scope reads as idle. */
export function issueStateFor(state: IssueState, id: string): IssueState {
  if (state.phase === "idle") return state;
  return scopeId(state.request.scope) === id ? state : IDLE_ISSUE_STATE;
}
