import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  adoptEarlierShare,
  createInvitationCode,
  issueInvitation,
  loadScopeAccess,
  normalizeCollaborationError,
  onCollaborationChanged,
  removeMember,
  sendLapsedAgain,
  setMemberAccess,
  setScopeRestricted,
  shareScope,
  shareSummary,
  stopSharingScope,
  transferOwnership,
  withdrawInvitation,
  type EarlierShare,
  type ScopeAccess,
  type ScopeRef,
  type ShareSummary,
} from "$lib/api/collaboration";
import { syncNow } from "$lib/api/sync";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { capabilitiesForLevel } from "$lib/components/contacts/model";
import { defaultCodeExpiry } from "$lib/components/sharing/code-expiry";
import {
  BUSY_REVEAL_DELAY_MS,
  CLOSED_SHARE_STATE,
  SHARE_FINISH_TIMEOUT_MS,
  canRetry,
  changeFailure,
  foundingChoice,
  isShareBusy,
  pendingRequest,
  shareAccess,
  shareKeepSeparate,
  shareMembership,
  shareSummaryOf,
  shownEarlierShares,
  transition,
  type ChildMembership,
  type FirstShare,
  type FoundingChoice,
  type ShareEvent,
  type ShareFailure,
  type ShareOutcome,
  type ShareRequest,
  type ShareResult,
  type ShareState,
  type ShareTarget,
  earlierShareKey,
  showsFinishing,
  mergeEarlierAnswers,
  withEarlierAnswers,
  type EarlierAnswers,
  type ShownEarlierShare,
} from "$lib/components/sharing/sharing-flow";
import {
  NO_REQUESTED_CHANGES,
  settleRequestedChanges,
  withRequestedChange,
  type RequestedChanges,
} from "$lib/components/sharing/requested-changes";
import { writeTextToClipboard } from "$lib/utils/clipboard";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of the Share dialog. One scope is open at a time; the state is one `ShareState` value whose every
 * move goes through `transition`, and each load or change carries a token so a late result for an earlier phase or
 * another scope never lands.
 */

/** A short confirmation shown after a change, which can outlive the dialog (leaving closes it). */
export type ShareToast =
  | { id: number; kind: "left"; title: string }
  | { id: number; kind: "codeCopied"; expiresAt: UtcTimestamp | null }
  | { id: number; kind: "ownershipOffered"; personKey: string; name: string | null }
  | { id: number; kind: "agentsRemoved"; count: number };

/** How a submitted change ended for the dialog that asked for it. */
export type SubmitResult = "ignored" | "done" | "left";

/** Distributes `Omit` over each toast variant, so the kind still picks its fields. */
type ToastDraft = ShareToast extends infer Toast ? (Toast extends ShareToast ? Omit<Toast, "id"> : never) : never;

let state = $state.raw<ShareState>(CLOSED_SHARE_STATE);
let toast = $state.raw<ShareToast | null>(null);
let nextToken = 0;
let nextToastId = 0;
/** The token of the summary read started last, so a ready phase never starts the same read twice. */
let startedSummary = 0;
/** Set when a change event arrives while a load or change is running, so the list is read again once it settles. */
let staleWhileBusy = false;
/** Orders quiet refreshes against each other: only the latest one started may land. */
let latestRefresh = 0;
let changeListener: Promise<UnlistenFn> | null = null;
/**
 * The member changes this dialog asked for that the list does not show yet, for the scope it shows; each is dropped once
 * a read reflects it, and all of them when the dialog opens another scope or closes.
 */
let requested = $state.raw<RequestedChanges>(NO_REQUESTED_CHANGES);
/**
 * The token of a load or change that ran past `BUSY_REVEAL_DELAY_MS`, so the controls it holds show as disabled; a
 * change that ends sooner never dims the rows it does not touch.
 */
let slowToken = $state<number | null>(null);
let slowTimer: { token: number; handle: ReturnType<typeof setTimeout> } | null = null;
/**
 * The latest answer the share and ask-again commands gave for each earlier share, by project scope key, kept while the
 * app runs so a join still waiting for its anchor reads as waiting each time the dialog opens.
 */
let earlierAnswers = $state.raw<Record<string, EarlierAnswers>>({});

function recordEarlierAnswers(scope: ScopeRef, earlier: readonly EarlierShare[]): void {
  const key = earlierShareKey(scope);
  earlierAnswers = { ...earlierAnswers, [key]: mergeEarlierAnswers(earlierAnswers[key] ?? {}, earlier) };
}

function shownEarlier(): ShownEarlierShare[] {
  if (state.phase === "closed") return [];
  return withEarlierAnswers(shownEarlierShares(state), earlierAnswers[earlierShareKey(state.target.scope)] ?? {});
}

/** The bound on a finishing share, keyed by the phase token it was armed for. */
let finishTimer: { token: number; handle: ReturnType<typeof setTimeout> } | null = null;

function disarmFinishTimer(): void {
  if (finishTimer === null) return;
  clearTimeout(finishTimer.handle);
  finishTimer = null;
}

/**
 * Arms the bound while a ready phase shows a finishing share, whatever else it shows, and disarms it once that phase
 * moves on or the finishing share failed in its own place.
 */
function syncFinishTimer(): void {
  const current = state;
  if (current.phase !== "ready" || !showsFinishing(current)) {
    disarmFinishTimer();
    return;
  }
  if (finishTimer?.token === current.token) return;
  disarmFinishTimer();
  const token = current.token;
  finishTimer = {
    token,
    handle: setTimeout(() => {
      finishTimer = null;
      dispatch({ type: "finishStalled", token });
    }, SHARE_FINISH_TIMEOUT_MS),
  };
}

/**
 * Marks the running load or change as slow once it outlasts `BUSY_REVEAL_DELAY_MS`, and forgets the mark when the
 * phase moves on.
 */
function syncSlowTimer(): void {
  const current = state;
  const token = current.phase === "loading" || current.phase === "submitting" ? current.token : null;
  if (token !== null && (slowToken === token || slowTimer?.token === token)) return;
  if (slowTimer !== null) clearTimeout(slowTimer.handle);
  slowTimer = null;
  slowToken = null;
  if (token === null) return;
  slowTimer = {
    token,
    handle: setTimeout(() => {
      slowTimer = null;
      slowToken = token;
    }, BUSY_REVEAL_DELAY_MS),
  };
}

onActiveVaultIdentityChange(() => {
  close();
  earlierAnswers = {};
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function showToast(draft: ToastDraft): void {
  nextToastId += 1;
  toast = { ...draft, id: nextToastId };
}

function dispatch(event: ShareEvent): void {
  state = transition(state, event);
  syncFinishTimer();
  syncSlowTimer();
  const access = shareAccess(state);
  if (access !== null) requested = settleRequestedChanges(requested, access);
  if ((state.phase === "ready" || state.phase === "submitting") && state.summary.status === "loading" && state.summary.token !== startedSummary) {
    startedSummary = state.summary.token;
    void loadSummary(state.target, state.summary.token);
  }
  if (state.phase === "ready" && staleWhileBusy) {
    staleWhileBusy = false;
    void refreshQuietly();
  }
}

function toFailure(error: unknown): ShareFailure {
  return { code: normalizeCollaborationError(error).code };
}

/** Reads what sharing a private scope would share. */
async function loadSummary(target: ShareTarget, token: number): Promise<void> {
  let summary: ShareSummary;
  try {
    summary = await shareSummary(target.scope);
  } catch (error) {
    dispatch({ type: "summaryFailed", token, error: toFailure(error) });
    return;
  }
  dispatch({ type: "summarized", token, summary });
}

/**
 * Shares a private scope: a restricted child is founded through the restricted command, everything else through share,
 * which for a project keeps out the earlier shares the viewer chose and answers what it did to each of the others. A
 * share that took local Chat agents off the project's tasks says how many.
 */
async function shareFirst(target: ShareTarget, share: FirstShare): Promise<readonly EarlierShare[]> {
  if (share.membership === "restricted") {
    await setScopeRestricted(target.scope, true);
    return [];
  }
  const { earlierShares, removedAgents } = await shareScope(target.scope, share.keepSeparate);
  recordEarlierAnswers(target.scope, earlierShares);
  if (removedAgents > 0) showToast({ kind: "agentsRemoved", count: removedAgents });
  return earlierShares;
}

/** What a command hands back: a code to copy, or nothing. A code left to the list of codes hands back nothing. */
type CommandOutcome = { kind: "code"; text: string; expiresAt: UtcTimestamp | null } | null;

/** Runs the command of one request after any first share. */
async function runCommand(target: ShareTarget, request: ShareRequest): Promise<CommandOutcome> {
  const { scope, title } = target;
  switch (request.kind) {
    case "invite":
      await issueInvitation(scope, request.personKey, {
        title,
        capabilities: capabilitiesForLevel(request.level),
        accessEndsAt: request.accessEndsAt,
      });
      return null;
    case "issueCode": {
      const code = await createInvitationCode(scope, {
        title,
        capabilities: capabilitiesForLevel(request.level),
        accessEndsAt: request.accessEndsAt,
      }, defaultCodeExpiry(request.level, Date.now()));
      return request.delivery === "copy" ? { kind: "code", text: code.text, expiresAt: code.expiresAt } : null;
    }
    case "setLevel":
      await setMemberAccess(scope, request.personKey, capabilitiesForLevel(request.level), request.accessEndsAt);
      return null;
    case "setEndDate":
      await setMemberAccess(scope, request.personKey, [...request.capabilities], request.accessEndsAt);
      return null;
    case "remove":
      await removeMember(scope, request.personKey);
      return null;
    case "sendAgain":
      await sendLapsedAgain(scope, request.personKey);
      return null;
    case "withdraw":
      await withdrawInvitation(scope, request.invitationId);
      return null;
    case "adoptEarlier":
      recordEarlierAnswers(scope, [await adoptEarlierShare(scope, request.share)]);
      return null;
    case "transferOwnership":
      await transferOwnership(scope, request.personKey);
      return null;
    case "stopSharing":
      await stopSharingScope(scope);
      return null;
    case "finishSharing":
      await syncNow();
      return null;
    case "reload":
      return null;
  }
}

/** The same request once its scope is shared, so a retry after a successful first share never shares again. */
function withoutShare(request: ShareRequest): ShareRequest {
  return request.kind === "invite" || request.kind === "issueCode" ? { ...request, share: null } : request;
}

function firstShareOf(request: ShareRequest): FirstShare | null {
  return request.kind === "invite" || request.kind === "issueCode" ? request.share : null;
}

function isSelfRemoval(access: ScopeAccess, request: ShareRequest): boolean {
  return request.kind === "remove" && access.members.some((member) => member.isSelf && member.personKey === request.personKey);
}

/** Copies an issued code; a code that cannot reach the clipboard stays on screen instead. */
async function deliverCode(text: string, expiresAt: UtcTimestamp | null): Promise<ShareOutcome> {
  try {
    await writeTextToClipboard(text);
  } catch {
    return { kind: "codeShown", text, expiresAt };
  }
  showToast({ kind: "codeCopied", expiresAt });
  return null;
}

async function load(target: ShareTarget, token: number): Promise<void> {
  let access: ScopeAccess;
  try {
    access = await loadScopeAccess(target.scope);
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
    return;
  }
  dispatch({ type: "loaded", token, access });
}

/**
 * Runs one request, then reads the list. A command that succeeded is never repeated: when only the read fails, the
 * retry is a reload, and when the first share succeeded but the invite did not, the retry invites without sharing.
 */
async function run(target: ShareTarget, token: number, request: ShareRequest, before: ScopeAccess): Promise<SubmitResult> {
  const share = firstShareOf(request);
  let shared = false;
  let earlier: readonly EarlierShare[] | undefined;
  let outcome: CommandOutcome;
  try {
    if (share !== null) {
      earlier = await shareFirst(target, share);
      shared = true;
    }
    outcome = await runCommand(target, shared ? withoutShare(request) : request);
  } catch (error) {
    const failure = toFailure(error);
    if (!shared) {
      dispatch({ type: "failed", token, error: failure });
      return "done";
    }
    const after = await loadScopeAccess(target.scope).catch(() => undefined);
    dispatch({ type: "failed", token, error: failure, retry: withoutShare(request), access: after, earlier });
    return "done";
  }
  if (!isSelfRemoval(before, request)) requested = withRequestedChange(requested, request);
  if (isSelfRemoval(before, request)) {
    if (state.phase === "submitting" && state.token === token) {
      close();
      showToast({ kind: "left", title: target.title });
      return "left";
    }
    return "done";
  }
  if (request.kind === "transferOwnership") {
    const name = before.members.find((member) => member.personKey === request.personKey)?.name ?? null;
    showToast({ kind: "ownershipOffered", personKey: request.personKey, name });
  }
  const shown = outcome === null ? null : await deliverCode(outcome.text, outcome.expiresAt);
  try {
    dispatch({ type: "submitted", token, access: await loadScopeAccess(target.scope), outcome: shown, earlier });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error), retry: { kind: "reload" }, earlier });
  }
  return "done";
}

/**
 * Reads the list again after another device or the anchor changed it, without a loading phase. The read carries the
 * phase's token, so it never lands after a change started later; an event during a load or change waits for it.
 */
async function refreshQuietly(): Promise<void> {
  if (state.phase === "loading" || state.phase === "submitting") {
    staleWhileBusy = true;
    return;
  }
  if (state.phase !== "ready") return;
  const { target, token } = state;
  latestRefresh += 1;
  const refresh = latestRefresh;
  try {
    const access = await loadScopeAccess(target.scope);
    if (refresh === latestRefresh) dispatch({ type: "refreshed", token, access });
  } catch {
    // The list on screen stays; the next change event or an explicit action reads it again.
  }
}

function startListening(): void {
  if (changeListener) return;
  changeListener = onCollaborationChanged(() => void refreshQuietly());
  changeListener.catch(() => {
    changeListener = null;
  });
}

function stopListening(): void {
  const listener = changeListener;
  changeListener = null;
  void listener?.then((unlisten) => unlisten()).catch(() => undefined);
}

/** Opens the dialog for a scope, replacing any scope shown before. */
function open(target: ShareTarget): void {
  const token = newToken();
  staleWhileBusy = false;
  requested = NO_REQUESTED_CHANGES;
  dispatch({ type: "open", target, token });
  startListening();
  void load(target, token);
}

function close(): void {
  staleWhileBusy = false;
  requested = NO_REQUESTED_CHANGES;
  dispatch({ type: "close" });
  stopListening();
}

/** Picks who can open the scope once it is shared, before the first invite. */
function chooseMembership(membership: ChildMembership): void {
  dispatch({ type: "chooseMembership", membership });
}

/** Keeps an earlier share out of the first project share, or lets it be asked to join. */
function setKeepSeparate(share: ScopeRef, separate: boolean): void {
  dispatch({ type: "keepSeparate", share, separate });
}

/** Whether the dialog still offers to ask `share` again: no answer says its request is waiting. */
function askableAgain(share: ScopeRef): boolean {
  const key = earlierShareKey(share);
  return !shownEarlier().some((shown) => earlierShareKey(shown.share) === key && shown.share.effect === "requested");
}

/**
 * Starts a change; ignored unless the list is loaded, no other change is running, and the scope allows it.
 *
 * @returns How the change ended: `left` when the viewer removed themselves, so the dialog closes.
 */
function submit(request: ShareRequest): Promise<SubmitResult> {
  if (request.kind === "adoptEarlier" && !askableAgain(request.share)) return Promise.resolve("ignored");
  const before = state;
  const token = newToken();
  dispatch({ type: "submit", token, request });
  if (state === before || state.phase !== "submitting" || before.phase !== "ready") return Promise.resolve("ignored");
  return run(state.target, token, request, before.access);
}

/** Runs the failed load or change again in the same place; ignored for failures that would fail again. */
function retry(): void {
  const before = state;
  const token = newToken();
  dispatch({ type: "retry", token });
  if (state === before) return;
  if (state.phase === "loading") void load(state.target, token);
  else if (state.phase === "submitting" && before.phase === "ready") void run(state.target, token, state.request, before.access);
}

/** Reads the first-share summary again after a retryable failure. */
function retrySummary(): void {
  dispatch({ type: "retrySummary", token: newToken() });
}

function dismissResult(): void {
  dispatch({ type: "dismissResult" });
}

/** Share dialog state and the actions that change it. */
export function getSharing() {
  return {
    get state(): ShareState { return state; },
    get access(): ScopeAccess | null { return shareAccess(state); },
    get busy(): boolean { return isShareBusy(state); },
    /**
     * Whether the running load or change has lasted long enough that the controls it holds show as disabled. Until
     * then they look as they were, and a change asked for meanwhile is ignored like any other while one runs.
     */
    get blocked(): boolean {
      return state.phase === "loading" || (state.phase === "submitting" && slowToken === state.token);
    },
    /** The member changes to show as asked for: those the list does not reflect yet, and the one running now. */
    get requested(): RequestedChanges {
      return state.phase === "submitting" ? withRequestedChange(requested, state.request) : requested;
    },
    get summary(): ShareSummary | null { return shareSummaryOf(state); },
    get membership(): ChildMembership { return shareMembership(state); },
    get keepSeparate(): readonly ScopeRef[] { return shareKeepSeparate(state); },
    /** The earlier shares the dialog lists, with the commands' answers laid over what the list cannot see. */
    get earlierShares(): EarlierShare[] { return shownEarlier().map((shown) => shown.share); },
    /** The `earlierShareKey` of each earlier share asked again that still did not join. */
    get earlierStillOut(): string[] {
      return shownEarlier().filter((shown) => shown.stillOut).map((shown) => earlierShareKey(shown.share));
    },
    get pending(): ShareRequest | null { return pendingRequest(state); },
    get failure(): Extract<ShareResult, { kind: "failed" }> | null { return changeFailure(state); },
    get canRetry(): boolean { return canRetry(state); },
    get choice(): FoundingChoice | null {
      return state.phase === "closed" ? null : foundingChoice(state.target, shareAccess(state));
    },
    get toast(): ShareToast | null { return toast; },
    open,
    close,
    /** Reads the list again without a loading phase. */
    refresh: refreshQuietly,
    submit,
    chooseMembership,
    setKeepSeparate,
    retry,
    retrySummary,
    dismissResult,
    dismissToast(id: number): void {
      if (toast?.id === id) toast = null;
    },
  };
}
