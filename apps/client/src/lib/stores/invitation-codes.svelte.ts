import {
  emptyOffDesktop,
  forgetWaitingRedemption,
  listWaitingRedemptions,
  normalizeCollaborationError,
  redeemInvitationCode,
} from "$lib/api/collaboration";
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
 * every request carries a token so a late result never lands on a newer request. The codes this device redeemed are
 * kept natively across restarts and listed as waiting for approval, with their verification code, until the person
 * removes one, a new invitation from that inviter arrives, or it lapses; each read of that list takes the next number,
 * and only the newest read lands.
 */

let redeemState = $state.raw<RedeemState>(CLOSED_REDEEM_STATE);
let waiting = $state.raw<readonly WaitingCode[]>([]);
let nextToken = 0;
let waitingRead = 0;
let firstWaitingRead: Promise<void> | null = null;

onActiveVaultIdentityChange(() => {
  redeemState = CLOSED_REDEEM_STATE;
  waiting = [];
  waitingRead += 1;
  if (firstWaitingRead !== null) firstWaitingRead = readWaiting();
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

/** Reads the waiting codes; a read that a newer read or a vault change overtook is dropped. */
async function readWaiting(): Promise<void> {
  waitingRead += 1;
  const number = waitingRead;
  try {
    const listed = await emptyOffDesktop(listWaitingRedemptions());
    if (number !== waitingRead) return;
    waiting = listed.map(({ result, knownInvitationIds, state }) => ({ result, knownInvitationIds, state }));
  } catch (error) {
    // The list on screen stays; the next redeem or removal reads it again.
    console.warn("[invitation codes] reading the waiting codes failed:", error);
  }
}

async function runRedeem(token: number, text: string): Promise<void> {
  try {
    dispatchRedeem({ type: "redeemed", token, result: await redeemInvitationCode(text) });
  } catch (error) {
    dispatchRedeem({ type: "failed", token, error: toFailure(error) });
    return;
  }
  await readWaiting();
}

async function forget(inviterKey: string): Promise<void> {
  try {
    await forgetWaitingRedemption(inviterKey);
  } catch (error) {
    console.warn("[invitation codes] removing a waiting code failed:", error);
  }
  await readWaiting();
}

/** State and actions of redeeming an invitation code. */
export function getInvitationCodes() {
  return {
    get redeem(): RedeemState { return redeemState; },
    get canRedeem(): boolean { return canRedeem(redeemState); },
    /** The entered text is longer than any code. */
    get tooLong(): boolean { return redeemState.phase === "entering" && isCodeTextTooLong(redeemState.text); },
    /** Codes this device redeemed whose inviter has not approved yet, as far as this device knows. */
    get waiting(): readonly WaitingCode[] { return waiting; },
    /** Reads the waiting codes once per window and vault, and resolves once that read ended. */
    startWaiting(): Promise<void> {
      firstWaitingRead ??= readWaiting();
      return firstWaitingRead;
    },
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
    /** Stops listing the code redeemed from `inviterKey`; it leaves the list at once and the native list is read again. */
    removeWaiting(inviterKey: string): void {
      waiting = waiting.filter((entry) => entry.result.inviterKey !== inviterKey);
      void forget(inviterKey);
    },
  };
}
