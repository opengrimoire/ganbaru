import {
  CollaborationError,
  createPersonMailbox,
  createPersonMailboxOnVaultRelay,
  onCollaborationChanged,
  type CollaborationErrorCode,
} from "$lib/api/collaboration";
import { SyncCompanionError, turnOnSyncCompanion } from "$lib/api/sync";
import { latestMailboxRead, readMailboxSetup } from "$lib/components/invitations/mailbox-read";
import {
  INITIAL_MAILBOX_SETUP,
  openingMailboxSetup,
  transitionMailboxSetup,
  type MailboxCreated,
  type MailboxCreateError,
  type MailboxCreateRequest,
  type MailboxSetupEvent,
  type MailboxSetupState,
} from "$lib/components/invitations/mailbox-setup";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The invitation server of this desktop: the person mailbox on a relay that invitations travel through. The Contacts
 * row and the setup dialog show the same state, and any surface that needs the server opens the one dialog, which the
 * main window hosts above whatever is open. Desktop only, because a phone neither polls a mailbox nor sends
 * invitations.
 */

/** How long opening the dialog may wait for the first read, so it opens complete instead of filling in. */
const OPEN_WAIT_MS = 500;

let setup = $state.raw<MailboxSetupState>(openingMailboxSetup(latestMailboxRead()));
let dialogOpen = $state(false);
let tokens = 0;
/** Orders the open requests, so a close or a vault change drops one that still waits. */
let openRequests = 0;
let followers = 0;
/** The newest read, which a caller that arrives while it runs waits for too. */
let reading: Promise<void> = Promise.resolve();
let stopListening: (() => void) | null = null;

onActiveVaultIdentityChange(() => {
  tokens += 1;
  openRequests += 1;
  setup = INITIAL_MAILBOX_SETUP;
  dialogOpen = false;
  if (followers > 0) void read();
});

function dispatch(event: MailboxSetupEvent): MailboxSetupState {
  setup = transitionMailboxSetup(setup, event);
  return setup;
}

function errorCode(cause: unknown): CollaborationErrorCode {
  return cause instanceof CollaborationError ? cause.code : "failed";
}

/** Runs the read that `token` started and settles it, in the background or in place of the view. */
async function settleRead(token: number, background: boolean): Promise<void> {
  try {
    const found = await readMailboxSetup();
    dispatch({ type: background ? "refreshSucceeded" : "readSucceeded", token, read: found });
  } catch (cause: unknown) {
    console.warn("[invitation server] reading the server failed:", cause);
    dispatch(background ? { type: "refreshFailed", token } : { type: "readFailed", token, error: errorCode(cause) });
  }
}

/** Reads the server; a newer read or a running create makes this read's result land nowhere. */
async function read(): Promise<void> {
  const token = ++tokens;
  const started = dispatch({ type: "read", token });
  if (started.phase === "loading" && started.token === token) reading = settleRead(token, false);
  await reading;
}

/**
 * Reads the server again. A settled view stays on screen while the read runs, so a change never clears a failure
 * notice; a view without an answer yet reads as usual.
 */
async function refresh(): Promise<void> {
  if (setup.phase === "loading" && setup.token === INITIAL_MAILBOX_SETUP.token) return read();
  const token = ++tokens;
  const started = dispatch({ type: "refresh", token });
  if ("refreshing" in started && started.refreshing === token) reading = settleRead(token, true);
  else if (started.phase === "loading" && started.token === token) reading = settleRead(token, false);
  await reading;
}

function createError(cause: unknown): MailboxCreateError {
  return cause instanceof SyncCompanionError
    ? { from: "fullCopy", problem: cause.problem }
    : { from: "mailbox", code: errorCode(cause) };
}

/**
 * Runs what `request` asks. The mailbox on a full copy needs its delivery on first, which a repeat finds done. A
 * mailbox that already exists on another server stays there, and the full copy delivers only shared items.
 */
async function runCreate(
  request: MailboxCreateRequest,
  before: string | null,
): Promise<{ created: MailboxCreated } | { error: MailboxCreateError }> {
  let addressChecked = true;
  if (request.kind === "code") {
    await createPersonMailbox(request.code);
    return { created: { addressChecked, before } };
  }
  if (request.kind === "fullCopy") {
    const on = await turnOnSyncCompanion(request.address);
    if (on.step === "waitingForAnchor") return { error: { from: "fullCopy", problem: "waitingForMainDevice" } };
    addressChecked = on.addressAnswered;
  }
  try {
    await createPersonMailboxOnVaultRelay();
  } catch (cause: unknown) {
    if (before === null || errorCode(cause) !== "mailbox_exists") throw cause;
  }
  return { created: { addressChecked, before } };
}

/** Creates the mailbox as `request` asks, then reads it, since the command returns nothing. */
async function create(request: MailboxCreateRequest): Promise<void> {
  const token = ++tokens;
  const started = dispatch({ type: "create", token, request });
  if (started.phase !== "creating" || started.token !== token) return;
  const outcome = await runCreate(started.request, started.mailbox).catch((cause: unknown) => {
    console.warn("[invitation server] setting up the server failed:", cause);
    return { error: createError(cause) };
  });
  if ("error" in outcome) {
    dispatch({ type: "createFailed", token, error: outcome.error });
    return;
  }
  const readToken = ++tokens;
  const created = dispatch({ type: "createSucceeded", token, readToken, created: outcome.created });
  if (created.phase === "loading" && created.token === readToken) reading = settleRead(readToken, false);
  await reading;
}

function listen(): void {
  onCollaborationChanged(() => { void refresh(); })
    .then((unlisten) => {
      if (followers === 0 || stopListening !== null) unlisten();
      else stopListening = unlisten;
    })
    .catch((cause: unknown) => console.warn("[invitation server] following changes failed:", cause));
}

async function openDialog(): Promise<void> {
  const request = ++openRequests;
  let limit: ReturnType<typeof setTimeout> | undefined;
  const reached = new Promise<void>((resolve) => { limit = setTimeout(resolve, OPEN_WAIT_MS); });
  await Promise.race([refresh(), reached]);
  clearTimeout(limit);
  if (request === openRequests) dialogOpen = true;
}

/** State and actions of this desktop's invitation server. */
export function getInvitationServer() {
  return {
    get setup(): MailboxSetupState { return setup; },
    /** Whether the setup dialog is open. */
    get dialogOpen(): boolean { return dialogOpen; },
    /** Opens the setup dialog above the current surface, once the server was read or the wait reached its limit. */
    openDialog(): void { void openDialog(); },
    closeDialog(): void {
      openRequests += 1;
      dialogOpen = false;
      dispatch({ type: "edited" });
    },
    /** Reads the server again in place of the current view, as a retry does. */
    read,
    refresh,
    create,
    /** The person changed the code, so a failure about the earlier one no longer applies. */
    edited(): void { dispatch({ type: "edited" }); },
    /** Keeps the state current while a view shows it; returns the end of that. */
    follow(): () => void {
      followers += 1;
      if (followers === 1) listen();
      let following = true;
      return () => {
        if (!following) return;
        following = false;
        followers -= 1;
        if (followers > 0) return;
        stopListening?.();
        stopListening = null;
      };
    },
  };
}
