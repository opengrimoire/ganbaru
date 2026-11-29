import type { CollaborationErrorCode, PersonMailboxStatus } from "$lib/api/collaboration";

/**
 * The person mailbox setup on this desktop: reading whether a mailbox exists, then creating one from a relay setup
 * code. A create failure keeps the code it was sent with so a retry repeats the same request, until the person edits
 * the field. The settled phases carry the token of a background refresh in `refreshing`, so a change event checks the
 * mailbox again without replacing what the person sees or types. `afterCreate` and `created` mark a read that follows
 * a create in this view, so only then does the mailbox ask the person to share their contact code again.
 */
export type MailboxSetupState =
  | { phase: "loading"; token: number; afterCreate: boolean }
  | { phase: "loadFailed"; error: CollaborationErrorCode }
  | { phase: "none"; refreshing: number | null }
  | { phase: "creating"; token: number; code: string }
  | { phase: "createFailed"; code: string; error: CollaborationErrorCode; refreshing: number | null }
  | { phase: "exists"; relayAddress: string; created: boolean; refreshing: number | null };

export type MailboxSetupEvent =
  /** The person asked to read the mailbox again. Ignored while a create runs, whose own end reads again. */
  | { type: "read"; token: number }
  | { type: "readSucceeded"; token: number; mailbox: PersonMailboxStatus | null }
  | { type: "readFailed"; token: number; error: CollaborationErrorCode }
  /** Something in collaboration changed; the mailbox is read in the background, keeping the current view. */
  | { type: "refresh"; token: number }
  | { type: "refreshSucceeded"; token: number; mailbox: PersonMailboxStatus | null }
  | { type: "refreshFailed"; token: number }
  /** The person changed the code field, so a failure about the earlier code no longer applies. */
  | { type: "edited" }
  /** The person asked to create a mailbox with `code`; accepted only while none exists and nothing runs. */
  | { type: "create"; token: number; code: string }
  /** The create finished; the mailbox is read again under `readToken` because the command returns nothing. */
  | { type: "createSucceeded"; token: number; readToken: number }
  | { type: "createFailed"; token: number; error: CollaborationErrorCode };

export const INITIAL_MAILBOX_SETUP: MailboxSetupState = { phase: "loading", token: 0, afterCreate: false };

/** What a retry after a create failure does: create again with the held code, read the mailbox again, or nothing. */
export type MailboxRetry = "create" | "read" | "none";

type SettledState = Extract<MailboxSetupState, { refreshing: number | null }>;

function isSettled(state: MailboxSetupState): state is SettledState {
  return state.phase === "none" || state.phase === "createFailed" || state.phase === "exists";
}

function settledFromRead(mailbox: PersonMailboxStatus | null, created: boolean): MailboxSetupState {
  return mailbox === null
    ? { phase: "none", refreshing: null }
    : { phase: "exists", relayAddress: mailbox.relayAddress, created, refreshing: null };
}

/**
 * The view a background refresh settles into. A mailbox that appeared or disappeared replaces the view; an unchanged
 * answer keeps the form, its failure notice, and the relay line as they are.
 */
function settledFromRefresh(state: SettledState, mailbox: PersonMailboxStatus | null): MailboxSetupState {
  if (mailbox === null) return state.phase === "exists" ? { phase: "none", refreshing: null } : { ...state, refreshing: null };
  if (state.phase === "exists") return { ...state, relayAddress: mailbox.relayAddress, refreshing: null };
  return { phase: "exists", relayAddress: mailbox.relayAddress, created: false, refreshing: null };
}

/**
 * Apply one event. An ignored event, such as a late result for an older request or a start the current phase does
 * not allow, returns the same state object.
 */
export function transitionMailboxSetup(state: MailboxSetupState, event: MailboxSetupEvent): MailboxSetupState {
  switch (event.type) {
    case "read":
      if (state.phase === "creating") return state;
      return { phase: "loading", token: event.token, afterCreate: false };
    case "readSucceeded":
      if (state.phase !== "loading" || state.token !== event.token) return state;
      return settledFromRead(event.mailbox, state.afterCreate);
    case "readFailed":
      if (state.phase !== "loading" || state.token !== event.token) return state;
      return { phase: "loadFailed", error: event.error };
    case "refresh":
      if (state.phase === "loadFailed") return { phase: "loading", token: event.token, afterCreate: false };
      if (!isSettled(state)) return state;
      return { ...state, refreshing: event.token };
    case "edited":
      if (state.phase !== "createFailed") return state;
      return { phase: "none", refreshing: state.refreshing };
    case "refreshSucceeded":
      if (!isSettled(state) || state.refreshing !== event.token) return state;
      return settledFromRefresh(state, event.mailbox);
    case "refreshFailed":
      if (!isSettled(state) || state.refreshing !== event.token) return state;
      return { ...state, refreshing: null };
    case "create": {
      const code = event.code.trim();
      if ((state.phase !== "none" && state.phase !== "createFailed") || code.length === 0) return state;
      return { phase: "creating", token: event.token, code };
    }
    case "createSucceeded":
      if (state.phase !== "creating" || state.token !== event.token) return state;
      return { phase: "loading", token: event.readToken, afterCreate: true };
    case "createFailed":
      if (state.phase !== "creating" || state.token !== event.token) return state;
      return { phase: "createFailed", code: state.code, error: event.error, refreshing: null };
  }
}

/**
 * How a create failure recovers. A mailbox that exists, or a create that another window already runs, settles by
 * reading again; a code that does not decode needs a new code; every other failure repeats the create.
 */
export function mailboxRetryFor(error: CollaborationErrorCode): MailboxRetry {
  switch (error) {
    case "invalid_code":
      return "none";
    case "mailbox_exists":
    case "refused":
      return "read";
    default:
      return "create";
  }
}

/** The create failures the mailbox setup names on its own; every other code reads as a plain failure. */
export const MAILBOX_ERROR_MESSAGES = ["invalid_code", "mailbox_exists", "refused", "relay_unavailable", "key_unavailable", "failed"] as const;
export type MailboxErrorMessage = (typeof MAILBOX_ERROR_MESSAGES)[number];

/** The message a create failure shows, chosen by its code. */
export function mailboxErrorMessage(error: CollaborationErrorCode): MailboxErrorMessage {
  return isMailboxErrorMessage(error) ? error : "failed";
}

function isMailboxErrorMessage(code: CollaborationErrorCode): code is MailboxErrorMessage {
  return (MAILBOX_ERROR_MESSAGES as readonly string[]).includes(code);
}

/** Whether a request runs, so the form disables its inputs. */
export function mailboxSetupBusy(state: MailboxSetupState): boolean {
  return state.phase === "loading" || state.phase === "creating";
}
