import type { CollaborationErrorCode, ReceivedInvitation, RedeemedCode, WaitingRedemptionState } from "$lib/api/collaboration";

/**
 * Redeeming an invitation code someone handed over: one state type with one transition function, and every request
 * carries a token so a late result never lands on a newer request (docs/architecture/decisions/state-machines.md).
 * Issuing a code belongs to the Share dialog's own flow.
 */

/**
 * The longest text a real invitation code can be: its six-character prefix and the URL-safe base64 of the largest code
 * encoding (627 bytes). A longer paste carries something besides the code, so the field says so instead of cutting it.
 */
export const MAX_CODE_TEXT_LENGTH = 842;

const CODE_PREFIX = "GANBC-";

/**
 * A code text with the whitespace a paste, a line break, or a chat app's wrapping adds removed, and the prefix in its
 * written case. The rest stays as typed: the code is case-sensitive base64, where a hyphen is also a code character.
 */
export function normalizeCodeText(text: string): string {
  const compact = text.replace(/\s+/g, "");
  return compact.slice(0, CODE_PREFIX.length).toUpperCase() === CODE_PREFIX ? CODE_PREFIX + compact.slice(CODE_PREFIX.length) : compact;
}

/** Whether the text is an invitation code, rather than the contact code of a person. */
export function isInvitationCodeText(text: string): boolean {
  return normalizeCodeText(text).startsWith(CODE_PREFIX);
}

/** Whether the entered text is longer than any code, so the person can fix the paste before submitting. */
export function isCodeTextTooLong(text: string): boolean {
  return normalizeCodeText(text).length > MAX_CODE_TEXT_LENGTH;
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
  return state.phase === "entering" && normalizeCodeText(state.text).length > 0 && !isCodeTextTooLong(state.text);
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

/** A redeemed code that waits for the inviter's approval, with the invitations that were listed when it was redeemed. */
export interface WaitingCode {
  result: RedeemedCode;
  /** Invitation ids listed at redeem time, or null when the inbox had not loaded yet. */
  knownInvitationIds: readonly string[] | null;
  /** Whether the inviter revoked the code, so the row says so instead of waiting. */
  state: WaitingRedemptionState;
}

/**
 * The waiting codes still worth listing: one disappears once a new invitation from its inviter arrives. An invitation
 * that was already listed when the code was redeemed, such as an old declined one, does not count; when nothing was
 * listed yet, only an open invitation does.
 */
export function stillWaiting(waiting: readonly WaitingCode[], invitations: readonly ReceivedInvitation[]): WaitingCode[] {
  return waiting.filter(
    (entry) =>
      !invitations.some(
        (invitation) =>
          invitation.inviterKey === entry.result.inviterKey &&
          (entry.knownInvitationIds === null ? invitation.state === "pending" : !entry.knownInvitationIds.includes(invitation.id)),
      ),
  );
}
