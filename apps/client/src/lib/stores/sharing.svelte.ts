import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  issueInvitation,
  loadScopeAccess,
  normalizeCollaborationError,
  onCollaborationChanged,
  removeMember,
  setMemberAccess,
  setScopeRestricted,
  shareScope,
  shareSummary,
  stopSharingScope,
  transferOwnership,
  withdrawInvitation,
  type ScopeAccess,
  type ShareSummary,
} from "$lib/api/collaboration";
import { capabilitiesForLevel } from "$lib/components/contacts/model";
import {
  CLOSED_SHARE_STATE,
  foundingChoice,
  isShareBusy,
  shareAccess,
  transition,
  shareMembership,
  shareNotice,
  shareSummaryOf,
  type ChildMembership,
  type FoundingChoice,
  type ShareEvent,
  type ShareFailure,
  type ShareNotice,
  type ShareRequest,
  type ShareState,
  type ShareTarget,
} from "$lib/components/sharing/sharing-flow";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * Runtime state of the Share dialog. One scope is open at a time; the state is one `ShareState` value whose every
 * move goes through `transition`, and each load or change carries a token so a late result for an earlier phase or
 * another scope never lands.
 */

let state = $state.raw<ShareState>(CLOSED_SHARE_STATE);
let nextToken = 0;
/** Orders quiet refreshes: only the latest one started may land, whatever order the reads finish in. */
let latestRefresh = 0;
let changeListener: Promise<UnlistenFn> | null = null;

onActiveVaultIdentityChange(() => close());

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function dispatch(event: ShareEvent): void {
  state = transition(state, event);
  if (state.phase === "summarizing") void loadSummary(state.target, state.token);
}

function toFailure(error: unknown): ShareFailure {
  return { code: normalizeCollaborationError(error).code };
}

/** Reads what sharing a private scope would share. */
async function loadSummary(target: ShareTarget, token: number): Promise<void> {
  try {
    dispatch({ type: "summarized", token, summary: await shareSummary(target.scope) });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
  }
}

/** Runs the command of one request. Returns the scope's access when the command itself returns it, otherwise null. */
async function runCommand(target: ShareTarget, request: ShareRequest): Promise<ScopeAccess | null> {
  const { scope, title } = target;
  switch (request.kind) {
    case "share":
      // A restricted child is founded through the restricted command, which returns the access it founded.
      if (request.membership === "restricted") return setScopeRestricted(scope, true);
      await shareScope(scope);
      return null;
    case "invite":
      await issueInvitation(scope, request.personKey, {
        title,
        capabilities: capabilitiesForLevel(request.level),
        accessEndsAt: request.accessEndsAt,
      });
      return null;
    case "setLevel":
      await setMemberAccess(scope, request.personKey, capabilitiesForLevel(request.level), request.accessEndsAt);
      return null;
    case "setEndDate":
      await setMemberAccess(scope, request.personKey, [...request.capabilities], request.accessEndsAt);
      return null;
    case "remove":
      await removeMember(scope, request.personKey);
      return null;
    case "withdraw":
      await withdrawInvitation(scope, request.invitationId);
      return null;
    case "transferOwnership":
      await transferOwnership(scope, request.personKey);
      return null;
    case "stopSharing":
      await stopSharingScope(scope);
      return null;
    case "reload":
      return null;
  }
}

async function load(target: ShareTarget, token: number): Promise<void> {
  try {
    dispatch({ type: "loaded", token, access: await loadScopeAccess(target.scope) });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
  }
}

/**
 * Runs one request, then reads the list. A command that succeeded is never repeated: when only the read fails, the
 * retry is a reload.
 */
async function run(target: ShareTarget, token: number, request: ShareRequest): Promise<void> {
  let returned: ScopeAccess | null;
  try {
    returned = await runCommand(target, request);
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
    return;
  }
  try {
    dispatch({ type: "submitted", token, access: returned ?? (await loadScopeAccess(target.scope)) });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error), retry: { kind: "reload" } });
  }
}

/** Reads the list again after another device or the anchor changed it, without a loading phase. */
async function refreshQuietly(): Promise<void> {
  if (state.phase !== "ready" && state.phase !== "summary") return;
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
  dispatch({ type: "open", target, token });
  startListening();
  void load(target, token);
}

function close(): void {
  dispatch({ type: "close" });
  stopListening();
}

/** Picks who can open the scope once it is shared, while the first-share summary is showing. */
function chooseMembership(membership: ChildMembership): void {
  if (state.phase === "summary") dispatch({ type: "chooseMembership", token: state.token, membership });
}

/** Starts a change; ignored unless the list is loaded and no other change is running. */
function submit(request: ShareRequest): void {
  const before = state;
  const token = newToken();
  dispatch({ type: "submit", token, request });
  if (state === before || state.phase !== "submitting") return;
  void run(state.target, token, request);
}

/** Runs the failed load or change again in the same place. */
function retry(): void {
  const token = newToken();
  dispatch({ type: "retry", token });
  if (state.phase === "loading") void load(state.target, token);
  else if (state.phase === "submitting") void run(state.target, token, state.request);
}

function dismissError(): void {
  dispatch({ type: "dismissError" });
}

/** Share dialog state and the actions that change it. */
export function getSharing() {
  return {
    get state(): ShareState { return state; },
    get access(): ScopeAccess | null { return shareAccess(state); },
    get busy(): boolean { return isShareBusy(state); },
    get summary(): ShareSummary | null { return shareSummaryOf(state); },
    get notice(): ShareNotice | null { return shareNotice(state); },
    get membership(): ChildMembership { return shareMembership(state); },
    get choice(): FoundingChoice | null { return state.phase === "closed" ? null : foundingChoice(state.target, shareAccess(state)); },
    open,
    close,
    submit,
    chooseMembership,
    retry,
    dismissError,
  };
}
