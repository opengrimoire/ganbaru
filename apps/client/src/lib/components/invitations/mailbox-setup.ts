import type { CollaborationErrorCode, PersonMailboxStatus } from "$lib/api/collaboration";
import type { SyncCompanionProblem } from "$lib/api/sync";
import { SERVER_DELIVERY_PORT } from "$lib/sync/server-update";

/**
 * How a mailbox is created: with a relay setup code, on the relay the vault already has, or on the vault's full copy
 * once it delivers to other people at `address`. The last two need no code.
 */
export type MailboxCreateRequest =
  | { kind: "code"; code: string }
  | { kind: "vaultRelay" }
  | { kind: "fullCopy"; address: string };

/**
 * The server of the vault that could hold the mailbox: a relay that is ready at `address`, or a full copy at `host`
 * that does not deliver to other people yet.
 */
export type VaultServerOffer = { state: "ready"; address: string } | { state: "off"; host: string };

/** Why the vault's full copy could not deliver to other people yet. */
export type FullCopyProblem = SyncCompanionProblem | "waitingForMainDevice";

/** Why a create failed: the mailbox itself, or turning on the delivery of the vault's full copy before it. */
export type MailboxCreateError =
  | { from: "mailbox"; code: CollaborationErrorCode }
  | { from: "fullCopy"; problem: FullCopyProblem };

/**
 * What a finished create leaves to say. `addressChecked` is false when this desktop could not reach the address, and
 * `before` is the server the mailbox was already on, or null for a new mailbox.
 */
export interface MailboxCreated {
  addressChecked: boolean;
  before: string | null;
}

/** What one read of the mailbox setup found: the mailbox this desktop polls, and the vault's server. */
export interface MailboxSetupRead {
  mailbox: PersonMailboxStatus | null;
  /** The vault's server when this desktop can use it without a code, otherwise null. */
  vaultServer: VaultServerOffer | null;
}

/**
 * The person mailbox setup on this desktop: reading whether a mailbox exists, then creating one on the vault's server or
 * from a relay setup code. A create failure keeps the request it was sent with so a retry repeats the same request,
 * until the person edits the code field. The settled phases carry the token of a background refresh in `refreshing`,
 * so a change event checks the mailbox again without replacing what the person sees or types. `afterCreate` and
 * `created` mark a read that follows a create in this view, so only then does the mailbox ask the person to share
 * their contact code again. `vaultServer` is the server the last read offered, kept while a create runs.
 *
 * A mailbox outlives the delivery of the vault's full copy, so `exists` may offer to turn that on. Such a create keeps
 * the server of that mailbox in `mailbox`, which is null while there is none.
 */
export type MailboxSetupState =
  | { phase: "loading"; token: number; afterCreate: MailboxCreated | null }
  | { phase: "loadFailed"; error: CollaborationErrorCode }
  | { phase: "none"; vaultServer: VaultServerOffer | null; refreshing: number | null }
  | {
    phase: "creating";
    token: number;
    request: MailboxCreateRequest;
    vaultServer: VaultServerOffer | null;
    mailbox: string | null;
  }
  | {
    phase: "createFailed";
    request: MailboxCreateRequest;
    error: MailboxCreateError;
    vaultServer: VaultServerOffer | null;
    mailbox: string | null;
    refreshing: number | null;
  }
  | {
    phase: "exists";
    relayAddress: string;
    created: MailboxCreated | null;
    vaultServer: VaultServerOffer | null;
    refreshing: number | null;
  };

export type MailboxSetupEvent =
  /** The person asked to read the mailbox again. Ignored while a create runs, whose own end reads again. */
  | { type: "read"; token: number }
  | { type: "readSucceeded"; token: number; read: MailboxSetupRead }
  | { type: "readFailed"; token: number; error: CollaborationErrorCode }
  /** Something in collaboration changed; the mailbox is read in the background, keeping the current view. */
  | { type: "refresh"; token: number }
  | { type: "refreshSucceeded"; token: number; read: MailboxSetupRead }
  | { type: "refreshFailed"; token: number }
  /** The person changed a field or closed the view, so what it said about an earlier request no longer applies. */
  | { type: "edited" }
  /**
   * The person asked to create a mailbox; accepted only while nothing runs and the request can be sent. A mailbox that
   * exists only takes the delivery of the vault's full copy.
   */
  | { type: "create"; token: number; request: MailboxCreateRequest }
  /** The create finished; the mailbox is read again under `readToken` because the command returns nothing. */
  | { type: "createSucceeded"; token: number; readToken: number; created: MailboxCreated }
  | { type: "createFailed"; token: number; error: MailboxCreateError };

export const INITIAL_MAILBOX_SETUP = { phase: "loading", token: 0, afterCreate: null } as const satisfies MailboxSetupState;

/** What a retry after a create failure does: create again with the held request, read the mailbox again, or nothing. */
export type MailboxRetry = "create" | "read" | "none";

type SettledState = Extract<MailboxSetupState, { refreshing: number | null }>;

function isSettled(state: MailboxSetupState): state is SettledState {
  return state.phase === "none" || state.phase === "createFailed" || state.phase === "exists";
}

/** The phase the setup opens in: settled on the latest answer, or loading before there is one. */
export function openingMailboxSetup(latest: MailboxSetupRead | null): MailboxSetupState {
  return latest === null ? INITIAL_MAILBOX_SETUP : settledFromRead(latest, null);
}

function settledFromRead(read: MailboxSetupRead, created: MailboxCreated | null): MailboxSetupState {
  const { mailbox, vaultServer } = read;
  return mailbox === null
    ? { phase: "none", vaultServer, refreshing: null }
    : { phase: "exists", relayAddress: mailbox.relayAddress, created, vaultServer, refreshing: null };
}

/**
 * The view a background refresh settles into. A mailbox that appeared or disappeared replaces the view; an unchanged
 * answer keeps the form, its failure notice, and the relay line as they are, and takes the vault server it found.
 */
function settledFromRefresh(state: SettledState, read: MailboxSetupRead): MailboxSetupState {
  const { mailbox, vaultServer } = read;
  if (mailbox === null) {
    if (state.phase !== "createFailed") return settledFromRead(read, null);
    return { ...state, vaultServer, mailbox: null, refreshing: null };
  }
  if (state.phase === "exists") return settledFromRead(read, state.created);
  if (state.phase === "createFailed" && state.mailbox !== null) {
    return { ...state, vaultServer, mailbox: mailbox.relayAddress, refreshing: null };
  }
  return settledFromRead(read, null);
}

/** The server of the mailbox that exists in `state`, or null while there is none. */
function existingMailbox(state: MailboxSetupState): string | null {
  switch (state.phase) {
    case "exists":
      return state.relayAddress;
    case "creating":
    case "createFailed":
      return state.mailbox;
    default:
      return null;
  }
}

/** The request to send, with its text trimmed, or null when it cannot be sent while the vault offers `offer`. */
function sendable(request: MailboxCreateRequest, offer: VaultServerOffer | null): MailboxCreateRequest | null {
  switch (request.kind) {
    case "vaultRelay":
      return offer?.state === "ready" ? request : null;
    case "fullCopy": {
      // Turning on works again on a full copy that already delivers, so a retry may find the offer ready.
      const address = request.address.trim();
      return offer === null || address.length === 0 ? null : { kind: "fullCopy", address };
    }
    case "code": {
      const code = request.code.trim();
      return code.length === 0 ? null : { kind: "code", code };
    }
  }
}

/**
 * Apply one event. An ignored event, such as a late result for an older request or a start the current phase does
 * not allow, returns the same state object.
 */
export function transitionMailboxSetup(state: MailboxSetupState, event: MailboxSetupEvent): MailboxSetupState {
  switch (event.type) {
    case "read":
      if (state.phase === "creating") return state;
      return { phase: "loading", token: event.token, afterCreate: null };
    case "readSucceeded":
      if (state.phase !== "loading" || state.token !== event.token) return state;
      return settledFromRead(event.read, state.afterCreate);
    case "readFailed":
      if (state.phase !== "loading" || state.token !== event.token) return state;
      return { phase: "loadFailed", error: event.error };
    case "refresh":
      if (state.phase === "loadFailed") return { phase: "loading", token: event.token, afterCreate: null };
      if (!isSettled(state)) return state;
      return { ...state, refreshing: event.token };
    case "edited": {
      if (state.phase === "exists") return state.created === null ? state : { ...state, created: null };
      if (state.phase !== "createFailed") return state;
      const { vaultServer, mailbox, refreshing } = state;
      return mailbox === null
        ? { phase: "none", vaultServer, refreshing }
        : { phase: "exists", relayAddress: mailbox, created: null, vaultServer, refreshing };
    }
    case "refreshSucceeded":
      if (!isSettled(state) || state.refreshing !== event.token) return state;
      return settledFromRefresh(state, event.read);
    case "refreshFailed":
      if (!isSettled(state) || state.refreshing !== event.token) return state;
      return { ...state, refreshing: null };
    case "create": {
      if (!isSettled(state)) return state;
      const mailbox = existingMailbox(state);
      const request = sendable(event.request, state.vaultServer);
      if (request === null || (mailbox !== null && request.kind !== "fullCopy")) return state;
      return { phase: "creating", token: event.token, request, vaultServer: state.vaultServer, mailbox };
    }
    case "createSucceeded":
      if (state.phase !== "creating" || state.token !== event.token) return state;
      return { phase: "loading", token: event.readToken, afterCreate: event.created };
    case "createFailed":
      if (state.phase !== "creating" || state.token !== event.token) return state;
      return {
        phase: "createFailed",
        request: state.request,
        error: event.error,
        vaultServer: state.vaultServer,
        mailbox: state.mailbox,
        refreshing: null,
      };
  }
}

/** The host of the vault's full copy while it does not deliver to other people and this desktop can turn that on. */
export function deliveryOffHost(state: MailboxSetupState): string | null {
  return "vaultServer" in state && state.vaultServer?.state === "off" ? state.vaultServer.host : null;
}

/** The end of the address of a full copy that delivers to other people, whose port no other server uses. */
const DELIVERY_PORT_SUFFIX = `:${SERVER_DELIVERY_PORT}`;

/**
 * Where people reached the vault's full copy before its delivery was turned off, or null when `state` holds no
 * mailbox there or it still delivers.
 */
export function stoppedDeliveryHost(state: MailboxSetupState): string | null {
  const mailbox = existingMailbox(state);
  if (mailbox === null || deliveryOffHost(state) === null || !mailbox.endsWith(DELIVERY_PORT_SUFFIX)) return null;
  return mailbox.slice(0, -DELIVERY_PORT_SUFFIX.length);
}

/** Whether `state` holds a mailbox, so the only thing left to set up is the delivery of the vault's full copy. */
export function mailboxKept(state: MailboxSetupState): boolean {
  return existingMailbox(state) !== null;
}

/**
 * How a create failure recovers. A mailbox that exists, a create that another window already runs, or a vault
 * server this desktop can no longer use settles by reading again; a code or an address that is not valid needs a new
 * one; every other failure repeats the create.
 */
export function mailboxRetryFor(error: MailboxCreateError): MailboxRetry {
  if (error.from === "fullCopy") {
    switch (error.problem) {
      case "invalidAddress":
        return "none";
      case "notSyncing":
      case "notAdmin":
      case "noServer":
        return "read";
      default:
        return "create";
    }
  }
  switch (error.code) {
    case "invalid_code":
      return "none";
    case "mailbox_exists":
    case "refused":
    case "no_vault_relay":
    case "not_permitted":
      return "read";
    default:
      return "create";
  }
}

/** The create failures the mailbox setup names on its own; every other code reads as a plain failure. */
export const MAILBOX_ERROR_MESSAGES = [
  "invalid_code",
  "mailbox_exists",
  "refused",
  "relay_unavailable",
  "vault_relay_unavailable",
  "no_vault_relay",
  "not_permitted",
  "key_unavailable",
  "address_invalid",
  "address_unknown",
  "address_closed",
  "address_of_another",
  "server_unreachable",
  "server_needs_update",
  "device_needs_update",
  "unsupported",
  "port_taken",
  "no_space",
  "main_device_waiting",
  "failed",
] as const;
export type MailboxErrorMessage = (typeof MAILBOX_ERROR_MESSAGES)[number];

/** The message for each reason the vault's full copy does not deliver to other people. */
const FULL_COPY_MESSAGES: Record<FullCopyProblem, MailboxErrorMessage> = {
  invalidAddress: "address_invalid",
  addressUnknown: "address_unknown",
  addressClosed: "address_closed",
  addressOfAnother: "address_of_another",
  serverUnreachable: "server_unreachable",
  serverNeedsUpdate: "server_needs_update",
  deviceNeedsUpdate: "device_needs_update",
  unsupported: "unsupported",
  portTaken: "port_taken",
  noSpace: "no_space",
  waitingForMainDevice: "main_device_waiting",
  notAdmin: "not_permitted",
  noServer: "no_vault_relay",
  notSyncing: "no_vault_relay",
  wrongIdentity: "failed",
  failed: "failed",
};

/** The message a create failure shows, chosen by its code and by whether it was sent to the vault's server. */
export function mailboxErrorMessage(error: MailboxCreateError, request: MailboxCreateRequest): MailboxErrorMessage {
  if (error.from === "fullCopy") return FULL_COPY_MESSAGES[error.problem];
  if (error.code === "relay_unavailable" && request.kind !== "code") return "vault_relay_unavailable";
  return isMailboxErrorMessage(error.code) ? error.code : "failed";
}

function isMailboxErrorMessage(code: CollaborationErrorCode): code is CollaborationErrorCode & MailboxErrorMessage {
  return (MAILBOX_ERROR_MESSAGES as readonly string[]).includes(code);
}

/** Whether a request runs, so the form disables its inputs. */
export function mailboxSetupBusy(state: MailboxSetupState): boolean {
  return state.phase === "loading" || state.phase === "creating";
}
