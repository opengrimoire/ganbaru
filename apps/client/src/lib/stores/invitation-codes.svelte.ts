import { normalizeCollaborationError, redeemInvitationCode } from "$lib/api/collaboration";
import {
  CLOSED_REDEEM_STATE,
  canRedeem,
  redeemTransition,
  type CodeFailure,
  type RedeemEvent,
  type RedeemState,
} from "$lib/components/invitations/code-flows";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of redeeming a pasted invitation code. The state is one value moved only by `redeemTransition`, and
 * every request carries a token so a late result never lands on a newer request.
 */

let redeemState = $state.raw<RedeemState>(CLOSED_REDEEM_STATE);
let nextToken = 0;

onActiveVaultIdentityChange(() => {
  redeemState = CLOSED_REDEEM_STATE;
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function toFailure(error: unknown): CodeFailure {
  return { code: normalizeCollaborationError(error).code };
}

function dispatchRedeem(event: RedeemEvent): void {
  redeemState = redeemTransition(redeemState, event);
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
  };
}
