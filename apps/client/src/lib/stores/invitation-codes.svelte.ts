import {
  createInvitationCode,
  normalizeCollaborationError,
  redeemInvitationCode,
  type ScopeRef,
} from "$lib/api/collaboration";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { capabilitiesForLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
import {
  CLOSED_REDEEM_STATE,
  IDLE_ISSUE_STATE,
  canRedeem,
  issueStateFor,
  issueTransition,
  redeemTransition,
  scopeId,
  type IssueRequest,
  type CodeFailure,
  type IssueEvent,
  type IssueState,
  type RedeemEvent,
  type RedeemState,
} from "$lib/components/invitations/code-flows";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of the two invitation code flows: redeeming a pasted code, and issuing a code for the scope the Share
 * dialog shows. Each is one state value moved only by its transition function, and every request carries a token so
 * a late result never lands on a newer request.
 */

let redeemState = $state.raw<RedeemState>(CLOSED_REDEEM_STATE);
let issueState = $state.raw<IssueState>(IDLE_ISSUE_STATE);
let nextToken = 0;

onActiveVaultIdentityChange(() => {
  redeemState = CLOSED_REDEEM_STATE;
  issueState = IDLE_ISSUE_STATE;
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

function dispatchIssue(event: IssueEvent): void {
  issueState = issueTransition(issueState, event);
}

async function runRedeem(token: number, text: string): Promise<void> {
  try {
    dispatchRedeem({ type: "redeemed", token, result: await redeemInvitationCode(text) });
  } catch (error) {
    dispatchRedeem({ type: "failed", token, error: toFailure(error) });
  }
}

async function runIssue(token: number, request: IssueRequest): Promise<void> {
  try {
    const code = await createInvitationCode(request.scope, {
      title: request.title,
      capabilities: capabilitiesForLevel(request.level),
      accessEndsAt: request.accessEndsAt,
    });
    dispatchIssue({ type: "issued", token, code });
  } catch (error) {
    dispatchIssue({ type: "failed", token, error: toFailure(error) });
  }
}

/** State and actions of the invitation code flows. */
export function getInvitationCodes() {
  return {
    get redeem(): RedeemState { return redeemState; },
    get canRedeem(): boolean { return canRedeem(redeemState); },
    /** The issue state as the scope sees it. */
    issueFor(scope: ScopeRef): IssueState { return issueStateFor(issueState, scopeId(scope)); },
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
    /** Issues a code for the scope at the level; ignored while one is being issued. */
    issue(scope: ScopeRef, title: string, level: GrantableAccessLevel, accessEndsAt: UtcTimestamp | null): void {
      const before = issueState;
      const token = newToken();
      dispatchIssue({ type: "issue", token, request: { scope, title, level, accessEndsAt } });
      if (issueState === before || issueState.phase !== "issuing") return;
      void runIssue(token, issueState.request);
    },
    /** Runs a failed issue request again in the same place. */
    retryIssue(): void {
      const failed = issueState;
      if (failed.phase !== "failed") return;
      const token = newToken();
      dispatchIssue({ type: "retry", token });
      if (issueState.phase === "issuing") void runIssue(token, issueState.request);
    },
    dismissIssue(): void { dispatchIssue({ type: "dismiss" }); },
  };
}
