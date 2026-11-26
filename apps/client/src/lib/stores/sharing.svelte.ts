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
  stopSharingScope,
  withdrawInvitation,
  type ScopeAccess,
} from "$lib/api/collaboration";
import { capabilitiesForLevel } from "$lib/components/contacts/model";
import {
  CLOSED_SHARE_STATE,
  isShareBusy,
  shareAccess,
  transition,
  type ShareEvent,
  type ShareFailure,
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
let changeListener: Promise<UnlistenFn> | null = null;

onActiveVaultIdentityChange(() => close());

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

function dispatch(event: ShareEvent): void {
  state = transition(state, event);
}

function toFailure(error: unknown): ShareFailure {
  return { code: normalizeCollaborationError(error).code };
}

/** Runs one request and returns the scope's access afterwards. */
async function execute(target: ShareTarget, request: ShareRequest): Promise<ScopeAccess> {
  const { scope, title } = target;
  switch (request.kind) {
    case "share":
      await shareScope(scope);
      break;
    case "invite":
      await issueInvitation(scope, request.personKey, {
        title,
        capabilities: capabilitiesForLevel(request.level),
        accessEndsAt: request.accessEndsAt,
      });
      break;
    case "setLevel":
    case "setEndDate":
      await setMemberAccess(scope, request.personKey, capabilitiesForLevel(request.level), request.accessEndsAt);
      break;
    case "remove":
      await removeMember(scope, request.personKey);
      break;
    case "withdraw":
      await withdrawInvitation(scope, request.invitationId);
      break;
    case "setRestricted":
      return setScopeRestricted(scope, request.restricted);
    case "stopSharing":
      await stopSharingScope(scope);
      break;
  }
  return loadScopeAccess(scope);
}

async function load(target: ShareTarget, token: number): Promise<void> {
  try {
    dispatch({ type: "loaded", token, access: await loadScopeAccess(target.scope) });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
  }
}

async function run(target: ShareTarget, token: number, request: ShareRequest): Promise<void> {
  try {
    dispatch({ type: "submitted", token, access: await execute(target, request) });
  } catch (error) {
    dispatch({ type: "failed", token, error: toFailure(error) });
  }
}

/** Reads the list again after another device or the anchor changed it, without a loading phase. */
async function refreshQuietly(): Promise<void> {
  if (state.phase !== "ready") return;
  const { target, token } = state;
  try {
    dispatch({ type: "refreshed", token, access: await loadScopeAccess(target.scope) });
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
    open,
    close,
    submit,
    retry,
    dismissError,
  };
}
