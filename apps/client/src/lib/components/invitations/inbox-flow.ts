import type { ChannelSuccessor, CollaborationErrorCode, PendingApproval, ReceivedInvitation, TransferOffer } from "$lib/api/collaboration";

/**
 * The lifecycle of the invitations inbox. Every move goes through `transition`; the store only dispatches events.
 * Each phase that starts work carries a token, so a late result for an earlier phase never lands
 * (docs/architecture/decisions/state-machines.md). The action in flight stays inside its phase, so a failure and its
 * retry name the same invitation, redemption, or offer that was acted on.
 */

/** Everything the inbox lists. */
export interface InboxData {
  invitations: ReceivedInvitation[];
  /** Redemptions of codes this device issued. */
  approvals: PendingApproval[];
  transfers: TransferOffer[];
}

export const EMPTY_INBOX_DATA: InboxData = { invitations: [], approvals: [], transfers: [] };

/** A change one row asks for. */
export type InboxAction =
  | { kind: "accept"; id: string }
  | { kind: "decline"; id: string }
  /** Leaves a joined space, naming the next admin of each private channel in it the person is the last admin of. */
  | { kind: "leave"; id: string; successors: readonly ChannelSuccessor[] }
  /** Approving again re-drives an approval whose invitation was not issued. */
  | { kind: "answerCode"; codeId: string; approve: boolean }
  | { kind: "answerTransfer"; offerId: string; accept: boolean }
  /** Withdraws an open ownership offer this device sent. */
  | { kind: "withdrawTransfer"; offerId: string }
  /** Clears the finished invitations `ids` from the inbox on this device. */
  | { kind: "clearPast"; ids: readonly string[] };

/** What a failed phase runs again: the action, or only the read after an action that already succeeded. */
export type InboxRetry = { kind: "load" } | { kind: "reload" } | { kind: "action"; action: InboxAction };

export interface InboxFailure {
  code: CollaborationErrorCode;
}

export type InboxState =
  | { phase: "idle" }
  /** Reading the lists; `data` is what was shown before, or null on the first read. */
  | { phase: "loading"; token: number; data: InboxData | null }
  | { phase: "ready"; token: number; data: InboxData }
  | { phase: "acting"; token: number; data: InboxData; action: InboxAction }
  | {
      phase: "failed";
      token: number;
      /** What was shown before the failure; null when the first read failed. */
      data: InboxData | null;
      retry: InboxRetry;
      /** The row the failure belongs to, when an action failed. */
      action: InboxAction | null;
      error: InboxFailure;
    };

export type InboxEvent =
  | { type: "start"; token: number }
  /** The lists read after a start, a retry, or an action that succeeded. */
  | { type: "loaded"; token: number; data: InboxData }
  /** A quiet read after the native side reported a change; lands only on a ready inbox. */
  | { type: "refreshed"; token: number; data: InboxData }
  | { type: "act"; token: number; action: InboxAction }
  | { type: "failed"; token: number; error: InboxFailure; retry?: InboxRetry }
  | { type: "retry"; token: number }
  | { type: "dismissError" }
  | { type: "reset" };

export const IDLE_INBOX_STATE: InboxState = { phase: "idle" };

/** The lists shown, whichever phase holds them. */
export function inboxData(state: InboxState): InboxData | null {
  return state.phase === "idle" ? null : state.data;
}

/** Whether a read or an action is running. */
export function isInboxBusy(state: InboxState): boolean {
  return state.phase === "loading" || state.phase === "acting";
}

/** The action in flight, or null. */
export function inboxActionInFlight(state: InboxState): InboxAction | null {
  return state.phase === "acting" ? state.action : null;
}

/** The failure to show in place, with the action it belongs to. */
export function inboxFailure(state: InboxState): { error: InboxFailure; action: InboxAction | null } | null {
  return state.phase === "failed" ? { error: state.error, action: state.action } : null;
}

/** Whether two actions act on the same row. */
export function sameActionTarget(first: InboxAction, second: InboxAction): boolean {
  switch (first.kind) {
    case "accept":
    case "decline":
    case "leave":
      return (second.kind === "accept" || second.kind === "decline" || second.kind === "leave") && second.id === first.id;
    case "answerCode":
      return second.kind === "answerCode" && second.codeId === first.codeId;
    case "answerTransfer":
      return second.kind === "answerTransfer" && second.offerId === first.offerId;
    case "withdrawTransfer":
      return second.kind === "withdrawTransfer" && second.offerId === first.offerId;
    case "clearPast":
      return second.kind === "clearPast" && first.ids.some((id) => second.ids.includes(id));
  }
}

/** The one place the inbox changes phase. An event that does not fit the current phase or token leaves the state as it is. */
export function transition(state: InboxState, event: InboxEvent): InboxState {
  switch (event.type) {
    case "reset":
      return IDLE_INBOX_STATE;
    case "start":
      if (state.phase === "idle") return { phase: "loading", token: event.token, data: null };
      return state;
    case "loaded":
      if ((state.phase === "loading" || state.phase === "acting") && state.token === event.token) return { phase: "ready", token: state.token, data: event.data };
      return state;
    case "refreshed":
      if (state.phase === "ready" && state.token === event.token) return { phase: "ready", token: state.token, data: event.data };
      return state;
    case "act":
      // A new action from a failed inbox with lists on screen replaces the old failure, so no row stays silently dead.
      if (state.phase === "failed" && state.data !== null) return { phase: "acting", token: event.token, data: state.data, action: event.action };
      if (state.phase !== "ready") return state;
      return { phase: "acting", token: event.token, data: state.data, action: event.action };
    case "failed": {
      if (state.phase !== "loading" && state.phase !== "acting") return state;
      if (state.token !== event.token) return state;
      if (state.phase === "loading") {
        return { phase: "failed", token: state.token, data: state.data, retry: event.retry ?? { kind: "load" }, action: null, error: event.error };
      }
      return {
        phase: "failed",
        token: state.token,
        data: state.data,
        retry: event.retry ?? { kind: "action", action: state.action },
        action: state.action,
        error: event.error,
      };
    }
    case "retry": {
      if (state.phase !== "failed") return state;
      const { retry, data } = state;
      if (retry.kind === "action") {
        if (data === null) return state;
        return { phase: "acting", token: event.token, data, action: retry.action };
      }
      return { phase: "loading", token: event.token, data };
    }
    case "dismissError":
      if (state.phase === "failed" && state.data !== null) return { phase: "ready", token: state.token, data: state.data };
      return state;
  }
}
