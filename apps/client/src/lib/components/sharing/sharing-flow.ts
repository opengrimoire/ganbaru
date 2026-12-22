import type { UtcTimestamp } from "$lib/chat/contracts";
import {
  isRetryableCollaborationError,
  type CollaborationCapability,
  type CollaborationErrorCode,
  type EarlierShare,
  type ScopeAccess,
  type ScopeRef,
} from "$lib/api/collaboration";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The lifecycle of one Share dialog. Every move goes through `transition`; the store only dispatches events and the
 * dialog renders the current variant. Each phase that starts work carries a token, so a late result for an earlier
 * phase or another scope never lands (docs/architecture/decisions/state-machines.md).
 *
 * A scope that is not shared yet opens straight into the invite picker: the first invite, or the first invite code,
 * shares the scope and invites in one request. Neither starts until this vault can deliver an invitation, so nothing
 * is shared without anybody to share it with.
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

/** The key an earlier share goes by in the dialog, unique per scope. */
export function earlierShareKey(share: Pick<ScopeRef, "kind" | "rootKey">): string {
  return `${share.kind}:${share.rootKey}`;
}

/** The shared space a scope sits in, as the surface that opens the dialog knows it. */
export interface ShareParent {
  /** The parent space's title, when known. */
  title: string | null;
  /** Whether the viewer owns the parent and this device anchors it, which founding a child space requires. */
  foundable: boolean;
}

/** Where a new invite code goes: to the clipboard, or only into the list of codes, whose row copies it. */
export type CodeDelivery = "copy" | "list";

/**
 * A change the dialog asks for. Each is one command, or two for a first share, followed by a reload of the access
 * list. `share` on an invite or a code is the membership to found the scope with when it is not shared yet, and null
 * once it is.
 */
export type ShareRequest =
  | { kind: "invite"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null; share: ChildMembership | null }
  /**
   * Issues a one-time invitation code at the level chosen in the invite row. `delivery` copies it to the clipboard, or
   * leaves it to the list of codes, where its row offers the copy.
   */
  | { kind: "issueCode"; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null; share: ChildMembership | null; delivery: CodeDelivery }
  | { kind: "setLevel"; personKey: string; level: GrantableAccessLevel; accessEndsAt: UtcTimestamp | null }
  /** Carries the capabilities the person holds now, so a custom set is never rewritten to a preset. */
  | { kind: "setEndDate"; personKey: string; capabilities: readonly CollaborationCapability[]; accessEndsAt: UtcTimestamp | null }
  | { kind: "remove"; personKey: string }
  | { kind: "withdraw"; invitationId: string }
  | { kind: "transferOwnership"; personKey: string }
  | { kind: "stopSharing" }
  /** Asks again for an earlier share inside a shared project to join it, after the project share left it out. */
  | { kind: "adoptEarlier"; share: ScopeRef }
  /** Makes again a people change of this device that waited too long to be accepted, when it still fits the scope. */
  | { kind: "sendAgain"; personKey: string }
  /** Reads the list again after a command already succeeded; never repeats the command. */
  | { kind: "reload" }
  /** Asks sync to run now and reads the list again, after sharing took too long to finish. */
  | { kind: "finishSharing" };

/**
 * How long a load or change runs before the controls it holds show as disabled. A change that ends sooner, as most do,
 * leaves the rows it does not touch as they were instead of dimming them all for a moment.
 */
export const BUSY_REVEAL_DELAY_MS = 300;

/** How long a share may stay finishing before the dialog says it didn't finish and offers a retry. */
export const SHARE_FINISH_TIMEOUT_MS = 30_000;

/** Why a load or a change failed; the dialog localizes it by code. */
export interface ShareFailure {
  code: CollaborationErrorCode;
}

/** What the last change left on screen, beside the list. */
export type ShareResult =
  | { kind: "none" }
  /**
   * A change failed. `request` places the error at the row or control that asked for it; `retry` is what runs again,
   * which is a reload when the command succeeded and only the read failed, and a plain invite when the share half of a
   * first invite succeeded.
   */
  | { kind: "failed"; request: ShareRequest; retry: ShareRequest; error: ShareFailure }
  /** An issued code that could not reach the clipboard, shown so the viewer can copy it by hand. */
  | { kind: "codeShown"; text: string; expiresAt: UtcTimestamp | null }
  /** Sharing stayed unfinished past `SHARE_FINISH_TIMEOUT_MS`; the dialog says so where the spinner was. */
  | { kind: "finishStalled" };

export type ShareState =
  | { phase: "closed" }
  | { phase: "loading"; target: ShareTarget; token: number }
  /** The first read of the access list failed; nothing else can be shown. */
  | { phase: "loadFailed"; target: ShareTarget; token: number; error: ShareFailure }
  | {
      phase: "ready";
      target: ShareTarget;
      token: number;
      access: ScopeAccess;
      /** Who can open the scope once shared, while the founding choice is on offer. */
      membership: ChildMembership;
      /** What the first share made here did to each earlier share, until the access list reports them itself. */
      shareOutcome: readonly EarlierShare[];
      result: ShareResult;
    }
  | {
      phase: "submitting";
      target: ShareTarget;
      token: number;
      access: ScopeAccess;
      membership: ChildMembership;
      shareOutcome: readonly EarlierShare[];
      request: ShareRequest;
    };

/** What a successful change hands back to the dialog. */
export type ShareOutcome = { kind: "codeShown"; text: string; expiresAt: UtcTimestamp | null } | null;

export type ShareEvent =
  | { type: "open"; target: ShareTarget; token: number }
  | { type: "loaded"; token: number; access: ScopeAccess }
  /** Picks who can open the scope once it is shared; legal only where the dialog offers the choice. */
  | { type: "chooseMembership"; membership: ChildMembership }
  | { type: "refreshed"; token: number; access: ScopeAccess }
  | { type: "submit"; token: number; request: ShareRequest }
  | { type: "submitted"; token: number; access: ScopeAccess; outcome?: ShareOutcome; earlier?: readonly EarlierShare[] }
  /**
   * `retry` replaces the failed request as what runs again, for a request whose first command already succeeded;
   * `access` is the list read after that first command, when one was read, and `earlier` what a first share did to the
   * earlier shares inside it.
   */
  | { type: "failed"; token: number; error: ShareFailure; retry?: ShareRequest; access?: ScopeAccess; earlier?: readonly EarlierShare[] }
  | { type: "retry"; token: number }
  /** The finishing share shown in phase `token` ran past its bound. */
  | { type: "finishStalled"; token: number }
  | { type: "dismissResult" }
  | { type: "close" };

export const CLOSED_SHARE_STATE: ShareState = { phase: "closed" };

/** Whether a command or load is running, derived from the phase. */
export function isShareBusy(state: ShareState): boolean {
  return state.phase === "loading" || state.phase === "submitting";
}

/** The access list the dialog shows, whichever phase holds one. */
export function shareAccess(state: ShareState): ScopeAccess | null {
  return state.phase === "ready" || state.phase === "submitting" ? state.access : null;
}

/** The membership the viewer picked, or the default when no choice is on offer. */
export function shareMembership(state: ShareState): ChildMembership {
  return state.phase === "ready" || state.phase === "submitting" ? state.membership : "inherit";
}

/** The request running now, if any. */
export function pendingRequest(state: ShareState): ShareRequest | null {
  return state.phase === "submitting" ? state.request : null;
}

/** The failure of the last change, if it is still on screen. */
export function changeFailure(state: ShareState): Extract<ShareResult, { kind: "failed" }> | null {
  return state.phase === "ready" && state.result.kind === "failed" ? state.result : null;
}

/** Where the dialog shows a request's spinner and error: beside the row, the invite row, the code button, or the stop button. */
export type RequestPlace =
  | { kind: "row"; key: string }
  | { kind: "invite" }
  | { kind: "code" }
  | { kind: "stop" }
  | { kind: "list" }
  | { kind: "lapsed"; personKey: string }
  | { kind: "finish" };

/**
 * The place a request belongs to. Row keys match `AccessRow.key` in access-list.ts: `member:{personKey}` and
 * `invitation:{id}`; an earlier share row is `earlier:{kind}:{rootKey}`.
 */
export function requestPlace(request: ShareRequest): RequestPlace {
  switch (request.kind) {
    case "invite":
      return { kind: "invite" };
    case "issueCode":
      return { kind: "code" };
    case "stopSharing":
      return { kind: "stop" };
    case "reload":
      return { kind: "list" };
    case "finishSharing":
      return { kind: "finish" };
    case "sendAgain":
      return { kind: "lapsed", personKey: request.personKey };
    case "withdraw":
      return { kind: "row", key: `invitation:${request.invitationId}` };
    case "adoptEarlier":
      return { kind: "row", key: `earlier:${earlierShareKey(request.share)}` };
    case "setLevel":
    case "setEndDate":
    case "remove":
    case "transferOwnership":
      return { kind: "row", key: `member:${request.personKey}` };
  }
}

/** Whether two places are the same, so a component can ask whether a spinner or error is its own. */
export function samePlace(left: RequestPlace, right: RequestPlace): boolean {
  if (left.kind !== right.kind) return false;
  if (left.kind === "row") return right.kind === "row" && left.key === right.key;
  if (left.kind === "lapsed") return right.kind === "lapsed" && left.personKey === right.personKey;
  return true;
}

/** Whether a ready dialog shows the finishing spinner, which must end in success, a stall, or a failure of its own. */
export function showsFinishing(state: Extract<ShareState, { phase: "ready" }>): boolean {
  if (state.access.sharing !== "pending" || state.result.kind === "finishStalled") return false;
  return state.result.kind !== "failed" || requestPlace(state.result.request).kind !== "finish";
}

/** Whether the failure on screen can be retried; a refusal that would fail again offers only dismissal. */
export function canRetry(state: ShareState): boolean {
  if (state.phase === "loadFailed") return isRetryableCollaborationError(state.error.code);
  if (state.phase === "ready" && state.result.kind === "finishStalled") return true;
  const failure = changeFailure(state);
  return failure !== null && isRetryableCollaborationError(failure.error.code);
}

/** What the dialog offers for who can open a scope that is not shared yet. */
export type FoundingChoice =
  /** The scope is not inside a shared space, so sharing it makes a top-level space. */
  | { kind: "none" }
  /** The scope sits in a shared space and this build does not found child spaces, so it already follows that space. */
  | { kind: "closed"; parentTitle: string | null }
  /** The viewer may pick between everyone in the parent space and only people added. */
  | { kind: "choose"; parentTitle: string | null }
  /** The scope sits in a shared space this viewer cannot found a child of from this device. */
  | { kind: "blocked"; parentTitle: string | null };

/** What the dialog offers for a scope, from the surface's view of its parent and the backend's founding switch. */
export function foundingChoice(target: ShareTarget, access: ScopeAccess | null): FoundingChoice {
  const parent = target.parent ?? null;
  if (parent === null) return { kind: "none" };
  if (access === null || !access.childSpacesOpen) return { kind: "closed", parentTitle: parent.title };
  return parent.foundable ? { kind: "choose", parentTitle: parent.title } : { kind: "blocked", parentTitle: parent.title };
}

/** Whether a first share may start: nothing blocks it here, invitations can travel, and it follows the founding choice. */
function mayShare(target: ShareTarget, access: ScopeAccess, membership: ChildMembership): boolean {
  if (access.sharing !== "private" || access.shareBlock !== null || !access.invitationsReady) return false;
  switch (foundingChoice(target, access).kind) {
    case "none":
      return membership === "inherit";
    case "choose":
      return true;
    case "closed":
    case "blocked":
      return false;
  }
}

/** Whether a request may start for the scope as it stands; nothing but a reload runs while sharing is finishing. */
function isAllowed(target: ShareTarget, access: ScopeAccess, request: ShareRequest): boolean {
  if (request.kind === "reload") return true;
  if (request.kind === "finishSharing") return access.sharing === "pending";
  if ((request.kind === "invite" || request.kind === "issueCode") && request.share !== null) {
    return mayShare(target, access, request.share);
  }
  if (request.kind === "adoptEarlier") return access.sharing === "shared" && mayAdopt(access, request.share);
  return access.sharing === "shared";
}

/** Whether the list says the project share left `share` out, so asking it to join again can help. */
export function mayAdopt(access: ScopeAccess, share: ScopeRef): boolean {
  const key = earlierShareKey(share);
  return access.earlierShares.some((earlier) => earlier.effect === "not_joined" && earlierShareKey(earlier) === key);
}

/** The earlier shares the dialog lists for a project the viewer shared: the list's own once it has them, the first share's answer until then. */
export function shownEarlierShares(state: ShareState): readonly EarlierShare[] {
  if (state.phase !== "ready" && state.phase !== "submitting") return [];
  if (state.access.sharing === "private") return [];
  return state.access.earlierShares.length > 0 ? state.access.earlierShares : state.shareOutcome;
}

/** The latest answer a share or ask-again command gave for each earlier share of one project, by `earlierShareKey`. */
export type EarlierAnswers = Readonly<Record<string, EarlierShare>>;

/** One earlier share as the dialog lists it, and whether the viewer asked it again and it still did not join. */
export interface ShownEarlierShare {
  share: EarlierShare;
  stillOut: boolean;
}

/**
 * Lays the commands' answers over the listed earlier shares. The list reads only the space logs, so it cannot tell a
 * join still waiting for its anchor from one that did not happen; while it says an item is not part of the project and
 * the latest answer for it was a placed request, the item shows that answer, so it reads as waiting and offers no
 * second request. An answer saying the item did not join marks it as still out.
 */
export function withEarlierAnswers(shares: readonly EarlierShare[], answers: EarlierAnswers): ShownEarlierShare[] {
  return shares.map((share) => {
    const answer = answers[earlierShareKey(share)];
    if (share.effect !== "not_joined" || answer === undefined) return { share, stillOut: false };
    if (answer.effect === "requested") return { share: { ...share, effect: "requested" }, stillOut: false };
    return { share, stillOut: answer.effect === "not_joined" };
  });
}

/** `answers` with each of `earlier` replacing the answer it had. */
export function mergeEarlierAnswers(answers: EarlierAnswers, earlier: readonly EarlierShare[]): EarlierAnswers {
  if (earlier.length === 0) return answers;
  const next: Record<string, EarlierShare> = { ...answers };
  for (const share of earlier) next[earlierShareKey(share)] = share;
  return next;
}

/** The choices a first share is made with, and what it answered, carried from phase to phase. */
type ShareChoices = Pick<Extract<ShareState, { phase: "ready" }>, "membership" | "shareOutcome">;

const INITIAL_CHOICES: ShareChoices = { membership: "inherit", shareOutcome: [] };

function choicesOf(state: Extract<ShareState, { phase: "ready" | "submitting" }>): ShareChoices {
  return { membership: state.membership, shareOutcome: state.shareOutcome };
}

/** The choices with a first share's answer, when the change carried one. */
function withOutcome(choices: ShareChoices, earlier: readonly EarlierShare[] | undefined): ShareChoices {
  return earlier === undefined ? choices : { ...choices, shareOutcome: earlier };
}

function readyState(
  target: ShareTarget,
  token: number,
  access: ScopeAccess,
  choices: ShareChoices,
  result: ShareResult,
): ShareState {
  const shown: ShareResult = result.kind === "finishStalled" && access.sharing !== "pending" ? { kind: "none" } : result;
  return {
    phase: "ready",
    target,
    token,
    access,
    membership: choices.membership,
    shareOutcome: access.sharing === "private" ? [] : choices.shareOutcome,
    result: shown,
  };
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
      return readyState(state.target, state.token, event.access, INITIAL_CHOICES, { kind: "none" });
    case "chooseMembership":
      if (state.phase !== "ready" || state.access.sharing !== "private") return state;
      if (event.membership === "restricted" && foundingChoice(state.target, state.access).kind !== "choose") return state;
      return { ...state, membership: event.membership };
    case "refreshed":
      if (state.phase !== "ready" || state.token !== event.token) return state;
      return readyState(state.target, state.token, event.access, choicesOf(state), state.result);
    case "submit":
      if (state.phase !== "ready" || !isAllowed(state.target, state.access, event.request)) return state;
      return {
        phase: "submitting",
        target: state.target,
        token: event.token,
        access: state.access,
        membership: state.membership,
        shareOutcome: state.shareOutcome,
        request: event.request,
      };
    case "submitted": {
      if (state.phase !== "submitting" || state.token !== event.token) return state;
      const outcome = event.outcome ?? null;
      const result: ShareResult = outcome === null ? { kind: "none" } : outcome;
      return readyState(state.target, state.token, event.access, withOutcome(choicesOf(state), event.earlier), result);
    }
    case "failed":
      if (state.phase === "loading" && state.token === event.token) {
        return { phase: "loadFailed", target: state.target, token: state.token, error: event.error };
      }
      if (state.phase === "submitting" && state.token === event.token) {
        const access = event.access ?? state.access;
        // A command that outran the share is answered by the finishing spinner: "not shared" would contradict it.
        const result: ShareResult = event.error.code === "not_shared" && access.sharing === "pending"
          ? { kind: "none" }
          : { kind: "failed", request: state.request, retry: event.retry ?? state.request, error: event.error };
        return readyState(state.target, state.token, access, withOutcome(choicesOf(state), event.earlier), result);
      }
      return state;
    case "retry":
      if (!canRetry(state)) return state;
      if (state.phase === "loadFailed") return { phase: "loading", target: state.target, token: event.token };
      if (state.phase !== "ready" || (state.result.kind !== "failed" && state.result.kind !== "finishStalled")) return state;
      return {
        phase: "submitting",
        target: state.target,
        token: event.token,
        access: state.access,
        membership: state.membership,
        shareOutcome: state.shareOutcome,
        request: state.result.kind === "failed" ? state.result.retry : { kind: "finishSharing" },
      };
    case "finishStalled":
      if (state.phase !== "ready" || state.token !== event.token || !showsFinishing(state)) return state;
      return { ...state, result: { kind: "finishStalled" } };
    case "dismissResult":
      if (state.phase !== "ready" || state.result.kind === "none") return state;
      return { ...state, result: { kind: "none" } };
  }
}

/** Whether a surface offers its Share entry for this access: the scope is shared or finishing, or nothing blocks a first share here. */
export function offersShareEntry(access: ScopeAccess): boolean {
  return access.sharing !== "private" || access.shareBlock === null;
}
