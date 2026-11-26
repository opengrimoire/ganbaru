import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  acceptInvitation,
  answerCodeRedemption,
  answerTransferOffer,
  declineInvitation,
  leaveSharedSpace,
  listInvitations,
  listPendingApprovals,
  listTransferOffers,
  normalizeCollaborationError,
  onCollaborationChanged,
} from "$lib/api/collaboration";
import {
  IDLE_INBOX_STATE,
  inboxActionInFlight,
  inboxData,
  inboxFailure,
  isInboxBusy,
  transition,
  type InboxAction,
  type InboxData,
  type InboxEvent,
  type InboxFailure,
  type InboxState,
} from "$lib/components/invitations/inbox-flow";
import { attentionCount, diffInbox, type InboxNotification, type InboxSnapshot } from "$lib/components/invitations/inbox-model";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of the invitations inbox. The inbox is one `InboxState` value whose every move goes through
 * `transition`; each read or action carries a token, so a late result for an earlier phase never lands. Started once
 * per window, it keeps listening for changes so the launcher badge and notifications stay current.
 */

type NotificationHandler = (notification: InboxNotification) => void;

let state = $state.raw<InboxState>(IDLE_INBOX_STATE);
/** The clock the badge counts against; moved forward by the listener and by every read. */
let nowMs = $state(Date.now());
let nextToken = 0;
let latestRefresh = 0;
let changeListener: Promise<UnlistenFn> | null = null;
let snapshot: InboxSnapshot | null = null;
let started = false;
const notificationHandlers = new Set<NotificationHandler>();

onActiveVaultIdentityChange(() => {
  const wasStarted = started;
  dispatch({ type: "reset" });
  snapshot = null;
  if (wasStarted) start();
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function dispatch(event: InboxEvent): void {
  state = transition(state, event);
}

function toFailure(error: unknown): InboxFailure {
  return { code: normalizeCollaborationError(error).code };
}

async function readAll(): Promise<InboxData> {
  const [invitations, approvals, transfers] = await Promise.all([listInvitations(), listPendingApprovals(), listTransferOffers()]);
  return { invitations, approvals, transfers };
}

/** Compares a read with the one before it and tells the handlers what is new. */
function observe(data: InboxData): void {
  nowMs = Date.now();
  const result = diffInbox(snapshot, data.invitations, nowMs);
  snapshot = result.snapshot;
  for (const notification of result.notifications) {
    for (const handler of notificationHandlers) handler(notification);
  }
}

async function load(token: number): Promise<void> {
  try {
    const data = await readAll();
    observe(data);
    dispatch({ type: "loaded", token, data });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
  }
}

async function runCommand(action: InboxAction): Promise<void> {
  switch (action.kind) {
    case "accept":
      await acceptInvitation(action.id);
      return;
    case "decline":
      await declineInvitation(action.id);
      return;
    case "leave":
      await leaveSharedSpace(action.id);
      return;
    case "answerCode":
      await answerCodeRedemption(action.codeId, action.approve);
      return;
    case "answerTransfer":
      await answerTransferOffer(action.offerId, action.accept);
      return;
  }
}

/** Runs one action, then reads the lists. A command that succeeded is never repeated: when only the read fails, the retry is a reload. */
async function run(token: number, action: InboxAction): Promise<void> {
  try {
    await runCommand(action);
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
    return;
  }
  try {
    const data = await readAll();
    observe(data);
    dispatch({ type: "loaded", token, data });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error), retry: { kind: "reload" } });
  }
}

/** Reads the lists again after the native side reported a change, without a loading phase. */
async function refreshQuietly(): Promise<void> {
  if (state.phase !== "ready") return;
  const { token } = state;
  latestRefresh += 1;
  const refresh = latestRefresh;
  try {
    const data = await readAll();
    if (refresh !== latestRefresh) return;
    observe(data);
    dispatch({ type: "refreshed", token, data });
  } catch {
    // The lists on screen stay; the next change event or an explicit action reads them again.
  }
}

function startListening(): void {
  if (changeListener) return;
  changeListener = onCollaborationChanged(() => void refreshQuietly());
  changeListener.catch(() => {
    changeListener = null;
  });
}

/** Reads the inbox and keeps it current; calling it again while started changes nothing. */
function start(): void {
  started = true;
  startListening();
  if (state.phase !== "idle") return;
  const token = newToken();
  dispatch({ type: "start", token });
  void load(token);
}

/** Starts an action; ignored unless the inbox is loaded and no other action is running. */
function act(action: InboxAction): void {
  const before = state;
  const token = newToken();
  dispatch({ type: "act", token, action });
  if (state === before || state.phase !== "acting") return;
  void run(token, action);
}

/** Runs the failed read or action again in the same place. */
function retry(): void {
  const failed = state;
  if (failed.phase !== "failed") return;
  const token = newToken();
  dispatch({ type: "retry", token });
  if (state.phase === "loading") void load(token);
  else if (state.phase === "acting") void run(token, state.action);
}

function dismissError(): void {
  dispatch({ type: "dismissError" });
}

/** Moves the badge clock; the inbox calls it when it opens so an invitation that lapsed since the last read stops counting. */
function refreshClock(): void {
  nowMs = Date.now();
}

/** Calls `handler` for every invitation that arrives or finishes joining after the first read. Returns a function that stops it. */
function onNotification(handler: NotificationHandler): () => void {
  notificationHandlers.add(handler);
  return () => notificationHandlers.delete(handler);
}

/** Invitations inbox state and the actions that change it. */
export function getInvitations() {
  return {
    get state(): InboxState { return state; },
    get data(): InboxData | null { return inboxData(state); },
    get busy(): boolean { return isInboxBusy(state); },
    get action(): InboxAction | null { return inboxActionInFlight(state); },
    get failure(): { error: InboxFailure; action: InboxAction | null } | null { return inboxFailure(state); },
    get now(): number { return nowMs; },
    /** What the launcher badge counts. */
    get attention(): number {
      const data = inboxData(state);
      return data === null ? 0 : attentionCount(data.invitations, data.approvals, data.transfers, nowMs);
    },
    start,
    act,
    retry,
    dismissError,
    refreshClock,
    onNotification,
  };
}
