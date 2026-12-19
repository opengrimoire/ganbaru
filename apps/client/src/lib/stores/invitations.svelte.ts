import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  acceptInvitation,
  answerCodeRedemption,
  answerTransferOffer,
  declineInvitation,
  emptyOffDesktop,
  leaveSharedSpace,
  listInvitations,
  listPendingApprovals,
  listTransferOffers,
  normalizeCollaborationError,
  onCollaborationChanged,
  withdrawTransferOffer,
  hideInvitations,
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
import {
  attentionKeys,
  diffInbox,
  nextExpiryMs,
  type InboxNotification,
  type InboxSnapshot,
} from "$lib/components/invitations/inbox-model";
import {
  EMPTY_READ_SEQUENCE,
  applyRead,
  markSeen,
  openInbox,
  parseSeen,
  resetReads,
  serializeSeen,
  startRead,
  unseenCount,
  type ReadSequence,
  type SeenState,
} from "$lib/components/invitations/inbox-reads";
import { activeVaultIdentity, onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of the invitations inbox. The inbox is one `InboxState` value whose every move goes through
 * `transition`; each read or action carries a token, so a late result for an earlier phase never lands. Started once
 * per window, it keeps listening for changes so the launcher badge and notifications stay current.
 *
 * Every read of the lists (first load, after an action, or quiet) takes the next number of one read sequence, and only
 * the newest read that finished is compared with the previous one, so an older read never brings back an invitation
 * that was already announced. A change reported while no quiet read can run is remembered and read once the inbox is
 * ready again.
 */

type NotificationHandler = (notification: InboxNotification) => void;
/** The two lists of the invitations inbox. */
export type InboxDirection = "received" | "sent";

/** The longest delay `setTimeout` accepts; a later expiry is checked again when this one fires. */
const MAX_TIMER_DELAY_MS = 2_147_483_647;

/** Where each vault keeps what the person has seen in its inbox on this device, so the badge survives a restart. */
const SEEN_STORAGE_PREFIX = "ganbaru:invitations-seen";

function seenStorageKey(): string | null {
  const vaultId = activeVaultIdentity();
  return vaultId === null ? null : `${SEEN_STORAGE_PREFIX}:${vaultId}`;
}

/** What the active vault's inbox showed before; nothing seen when storage is unavailable. */
function readStoredSeen(): SeenState {
  const key = seenStorageKey();
  if (key === null || typeof localStorage === "undefined") return parseSeen(null);
  try {
    return parseSeen(localStorage.getItem(key));
  } catch (error) {
    console.warn("Couldn't read the seen invitations", error);
    return parseSeen(null);
  }
}

/** Sets what was seen and stores the keys still waiting in `data`. */
function updateSeen(next: SeenState, data: InboxData | null): void {
  if (next === seenState) return;
  seenState = next;
  const key = seenStorageKey();
  if (key === null || data === null || typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(key, serializeSeen(next, currentKeys(data)));
  } catch (error) {
    console.warn("Couldn't save the seen invitations", error);
  }
}


let state = $state.raw<InboxState>(IDLE_INBOX_STATE);
/** The clock the badge and the rows count against; moved by reads, the expiry timer, and opening the inbox. */
let nowMs = $state(Date.now());
/** What the person has seen in the open inbox and what was new when it opened; the badge counts the rest. */
let seenState = $state.raw<SeenState>(readStoredSeen());
/** The invitation a notification opened, marked in the inbox until it is cleared. */
let highlightedId = $state<string | null>(null);
/** The inbox list a caller asked to open on, taken once by the inbox. */
let requestedDirection = $state<InboxDirection | null>(null);
let inboxVisible = false;
let nextToken = 0;
let reads: ReadSequence = EMPTY_READ_SEQUENCE;
/** A change event arrived after the last read started, and no quiet read could run then. */
let changedSinceRead = false;
let expiryTimer: ReturnType<typeof setTimeout> | null = null;
let changeListener: Promise<UnlistenFn> | null = null;
let snapshot: InboxSnapshot | null = null;
let started = false;
const notificationHandlers = new Set<NotificationHandler>();

onActiveVaultIdentityChange(() => {
  const wasStarted = started;
  dispatch({ type: "reset" });
  snapshot = null;
  reads = resetReads(reads);
  changedSinceRead = false;
  seenState = readStoredSeen();
  highlightedId = null;
  requestedDirection = null;
  clearExpiryTimer();
  if (wasStarted) start();
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function dispatch(event: InboxEvent): void {
  state = transition(state, event);
  if (state.phase === "ready" && changedSinceRead) {
    changedSinceRead = false;
    void refreshQuietly();
  }
}

function toFailure(error: unknown): InboxFailure {
  return { code: normalizeCollaborationError(error).code };
}

/** Reads every list under the next sequence number. */
async function readAll(): Promise<{ number: number; data: InboxData }> {
  const read = startRead(reads);
  reads = read.sequence;
  changedSinceRead = false;
  // A phone lists and declines invitations; approvals and ownership offers stay on a computer.
  const [invitations, approvals, transfers] = await Promise.all([listInvitations(), emptyOffDesktop(listPendingApprovals()), emptyOffDesktop(listTransferOffers())]);
  return { number: read.number, data: { invitations, approvals, transfers } };
}

/**
 * Takes a finished read. Returns its data when it is the newest read, or null when a newer read landed first or the
 * vault changed since it started; only an applied read is compared with the last one, so nothing is announced twice.
 */
function observe(number: number, data: InboxData): InboxData | null {
  const result = applyRead(reads, number);
  reads = result.sequence;
  if (!result.applied) return null;
  nowMs = Date.now();
  const diff = diffInbox(snapshot, data.invitations, nowMs);
  snapshot = diff.snapshot;
  for (const notification of diff.notifications) {
    // A join the person watches finish in the open inbox needs no notification.
    if (notification.kind === "joined" && inboxVisible) continue;
    for (const handler of notificationHandlers) handler(notification);
  }
  scheduleExpiry(data);
  if (inboxVisible) updateSeen(markSeen(seenState, currentKeys(data)), data);
  return data;
}

/** The data a finished read leaves on screen: the read itself, or what is shown when the read was stale. */
function landed(number: number, data: InboxData): InboxData | null {
  return observe(number, data) ?? inboxData(state);
}

function clearExpiryTimer(): void {
  if (expiryTimer !== null) clearTimeout(expiryTimer);
  expiryTimer = null;
}

/** Moves the clock when the next open item expires, so the badge and the Accept buttons never outlive it. */
function scheduleExpiry(data: InboxData): void {
  clearExpiryTimer();
  const next = nextExpiryMs(data.invitations, data.transfers, Date.now());
  if (next === null) return;
  expiryTimer = setTimeout(() => {
    expiryTimer = null;
    nowMs = Date.now();
    const shown = inboxData(state);
    if (shown !== null) scheduleExpiry(shown);
  }, Math.min(Math.max(next - Date.now(), 0) + 1, MAX_TIMER_DELAY_MS));
}

function currentKeys(data: InboxData): string[] {
  return attentionKeys(data.invitations, data.approvals, data.transfers, nowMs);
}

async function load(token: number): Promise<void> {
  try {
    const { number, data } = await readAll();
    const shown = landed(number, data);
    // A stale first read with nothing on screen belongs to a previous vault, whose token no longer lands anyway.
    if (shown !== null) dispatch({ type: "loaded", token, data: shown });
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
      await leaveSharedSpace(action.id, action.successors);
      return;
    case "answerCode":
      // An invitation that did not reach the person stays on its approval row, which the next read lists.
      await answerCodeRedemption(action.codeId, action.approve);
      return;
    case "answerTransfer":
      await answerTransferOffer(action.offerId, action.accept);
      return;
    case "withdrawTransfer":
      await withdrawTransferOffer(action.offerId);
      return;
    case "clearPast":
      await hideInvitations(action.ids);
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
    const { number, data } = await readAll();
    const shown = landed(number, data);
    if (shown !== null) dispatch({ type: "loaded", token, data: shown });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error), retry: { kind: "reload" } });
  }
}

/** Reads the lists again after the native side reported a change, without a loading phase. */
async function refreshQuietly(): Promise<void> {
  if (state.phase !== "ready") {
    changedSinceRead = true;
    return;
  }
  const { token } = state;
  try {
    const { number, data } = await readAll();
    const shown = landed(number, data);
    if (shown !== null) dispatch({ type: "refreshed", token, data: shown });
  } catch (error) {
    // The lists on screen stay; the next change event or an explicit action reads them again.
    console.warn("[invitations] quiet refresh failed:", error);
  }
}

function startListening(): void {
  if (changeListener) return;
  changeListener = onCollaborationChanged(() => void refreshQuietly());
  changeListener.catch((error: unknown) => {
    console.warn("[invitations] change listener failed:", error);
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

/**
 * Tells the store whether the inbox is on screen. Opening it moves the clock, clears the badge, and marks what was new;
 * while it stays open, a join that finishes is not notified.
 */
function setInboxVisible(visible: boolean): void {
  inboxVisible = visible;
  if (!visible) return;
  nowMs = Date.now();
  const data = inboxData(state);
  updateSeen(openInbox(seenState, data === null ? null : currentKeys(data)), data);
}

/** Calls `handler` for every join that finishes on this device after the first read. Returns a function that stops it. */
function onNotification(handler: NotificationHandler): () => void {
  notificationHandlers.add(handler);
  return () => notificationHandlers.delete(handler);
}

/** Marks the invitation a notification opened, so the inbox shows it on the received list. */
function highlight(id: string): void {
  highlightedId = id;
}

/** Clears the mark, but only while it still names `id`, so a newer notification keeps its own. */
function clearHighlight(id: string): void {
  if (highlightedId === id) highlightedId = null;
}

/** Asks the inbox to open on `direction` the next time it shows, for example after the Share dialog sends someone to Sent. */
function showDirection(direction: InboxDirection): void {
  requestedDirection = direction;
}

/** Takes the requested list, so it applies once. */
function takeRequestedDirection(): InboxDirection | null {
  const direction = requestedDirection;
  requestedDirection = null;
  return direction;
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
    /** What the launcher badge counts: waiting items the person has not seen in the inbox. */
    get attention(): number {
      const data = inboxData(state);
      return data === null ? 0 : unseenCount(seenState, currentKeys(data));
    },
    /** Whether the person saw the item with this badge key in the inbox. */
    isSeen(key: string): boolean { return seenState.seen.has(key); },
    /** Whether the row with this badge key was new when the inbox opened. */
    isUnread(key: string): boolean { return seenState.unread.has(key); },
    /** The invitation a notification opened, or null. */
    get highlightedId(): string | null { return highlightedId; },
    /** The list a caller asked the inbox to open on, or null. */
    get requestedDirection(): InboxDirection | null { return requestedDirection; },
    start,
    act,
    retry,
    dismissError,
    setInboxVisible,
    onNotification,
    highlight,
    clearHighlight,
    showDirection,
    takeRequestedDirection,
  };
}
