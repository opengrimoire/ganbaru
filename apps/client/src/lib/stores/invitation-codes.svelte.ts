import { normalizeCollaborationError, redeemInvitationCode, type RedeemedCode } from "$lib/api/collaboration";
import { getInvitations } from "$lib/stores/invitations.svelte";
import {
  CLOSED_REDEEM_STATE,
  canRedeem,
  isCodeTextTooLong,
  redeemTransition,
  type CodeFailure,
  type RedeemEvent,
  type RedeemState,
  type WaitingCode,
} from "$lib/components/invitations/code-flows";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of redeeming a pasted invitation code. The state is one value moved only by `redeemTransition`, and
 * every request carries a token so a late result never lands on a newer request. Each code redeemed in this window
 * stays listed as waiting for approval, with its verification code, until the person removes it, a new invitation from
 * that inviter arrives, or the vault changes.
 */

let redeemState = $state.raw<RedeemState>(CLOSED_REDEEM_STATE);
let waiting = $state.raw<readonly WaitingCode[]>([]);
let nextToken = 0;

onActiveVaultIdentityChange(() => {
  redeemState = CLOSED_REDEEM_STATE;
  waiting = [];
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function toFailure(error: unknown): CodeFailure {
  return { code: normalizeCollaborationError(error).code };
}

function dispatchRedeem(event: RedeemEvent): void {
  const before = redeemState;
  redeemState = redeemTransition(redeemState, event);
  if (event.type === "redeemed" && redeemState !== before && redeemState.phase === "redeemed") keepWaiting(event.result);
}

/** Lists a redeemed code as waiting with the invitations listed now, replacing an earlier one from the same inviter. */
function keepWaiting(result: RedeemedCode): void {
  const known = getInvitations().data?.invitations.map((invitation) => invitation.id) ?? null;
  waiting = [...waiting.filter((entry) => entry.result.inviterKey !== result.inviterKey), { result, knownInvitationIds: known }];
}

async function runRedeem(token: number, text: string): Promise<void> {
  try {
    dispatchRedeem({ type: "redeemed", token, result: await redeemInvitationCode(text) });
  } catch (error) {
    dispatchRedeem({ type: "failed", token, error: toFailure(error) });
  }
}

/** State and actions of redeeming an invitation code. */
export function getInvitationCodes() {
  return {
    get redeem(): RedeemState { return redeemState; },
    get canRedeem(): boolean { return canRedeem(redeemState); },
    /** The entered text is longer than any code. */
    get tooLong(): boolean { return redeemState.phase === "entering" && isCodeTextTooLong(redeemState.text); },
    /** Codes redeemed in this window whose inviter has not approved yet, as far as this window knows. */
    get waiting(): readonly WaitingCode[] { return waiting; },
    openRedeem(): void { dispatchRedeem({ type: "open" }); },
    closeRedeem(): void { dispatchRedeem({ type: "close" }); },
    editRedeem(text: string): void { dispatchRedeem({ type: "edit", text }); },
    /** Redeems the entered text; ignored unless there is text and no redemption is running. */
    submitRedeem(): void {
      const before = redeemState;
      const token = newToken();
      dispatchRedeem({ type: "submit", token });
      if (redeemState !== before && redeemState.phase === "redeeming") void runRedeem(token, redeemState.text);
    },
    removeWaiting(inviterKey: string): void {
      waiting = waiting.filter((entry) => entry.result.inviterKey !== inviterKey);
    },
  };
}
