import type { UnlistenFn } from "@tauri-apps/api/event";
import type { UtcTimestamp } from "$lib/chat/contracts";
import {
  listScopeCodes,
  normalizeCollaborationError,
  onCollaborationChanged,
  reissueInvitationCode,
  revokeInvitationCode,
  setInvitationCodeAccess,
  type CollaborationCapability,
  type ScopeCode,
  type ScopeRef,
} from "$lib/api/collaboration";
import {
  CLOSED_SCOPE_CODES,
  listedScopeCodes,
  sameScope,
  scopeCodesReducer,
  type ScopeCodeAction,
  type ScopeCodesEvent,
  type ScopeCodesState,
} from "$lib/components/sharing/scope-codes";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The outstanding invitation codes of the item a sharing surface shows. The surface opens it for one item and closes it
 * when it closes; a collaboration change, a newly issued code, and every change to a code read the list again. Codes exist only
 * on a computer, so a phone never opens this store.
 */

let state = $state.raw<ScopeCodesState>(CLOSED_SCOPE_CODES);
let nextToken = 0;
let changeListener: Promise<UnlistenFn> | null = null;

onActiveVaultIdentityChange(() => close());

function dispatch(event: ScopeCodesEvent): void {
  state = scopeCodesReducer(state, event);
}

function token(): number {
  nextToken += 1;
  return nextToken;
}

async function read(scope: ScopeRef, readToken: number): Promise<void> {
  try {
    const codes = await listScopeCodes(scope);
    dispatch({ type: "listed", token: readToken, codes });
  } catch (error) {
    dispatch({ type: "listFailed", token: readToken, error: normalizeCollaborationError(error).code });
  }
}

/** Reads the list again for the item still open; does nothing while closed. */
function refresh(): void {
  if (state.phase !== "open") return;
  const readToken = token();
  dispatch({ type: "refresh", token: readToken });
  void read(state.scope, readToken);
}

function listenForChanges(): void {
  if (changeListener) return;
  changeListener = onCollaborationChanged(() => refresh());
  changeListener.catch((error: unknown) => {
    console.warn("[scope codes] change listener failed:", error);
    changeListener = null;
  });
}

/** Shows the codes of `scope`, reading them unless that item is already open. */
function open(scope: ScopeRef): void {
  if (state.phase === "open" && sameScope(state.scope, scope)) return;
  const readToken = token();
  dispatch({ type: "open", scope, token: readToken });
  listenForChanges();
  void read(scope, readToken);
}

function close(): void {
  dispatch({ type: "close" });
  const listener = changeListener;
  changeListener = null;
  void listener?.then((unlisten) => unlisten()).catch(() => undefined);
}

/**
 * Runs one change on a listed code, then reads the list again. A refusal means the code is no longer outstanding, so
 * the fresh list shows what happened to it.
 */
async function change(codeId: string, action: ScopeCodeAction): Promise<void> {
  if (state.phase !== "open") return;
  const changeToken = token();
  dispatch({ type: "changeStarted", token: changeToken, codeId, action });
  if (state.phase !== "open" || state.change.kind !== "running" || state.change.token !== changeToken) return;
  try {
    const renewedId = await runChange(codeId, action);
    dispatch({ type: "changed", token: changeToken, renewedId });
  } catch (error) {
    dispatch({ type: "changeFailed", token: changeToken, error: normalizeCollaborationError(error).code });
  }
  refresh();
}

/** Runs the command of one change; a reissue returns the id of the code that replaced the old one. */
async function runChange(codeId: string, action: ScopeCodeAction): Promise<string | undefined> {
  switch (action.kind) {
    case "revoke":
      await revokeInvitationCode(codeId);
      return undefined;
    case "setAccess":
      await setInvitationCodeAccess(codeId, action.capabilities);
      return undefined;
    case "reissue":
      return (await reissueInvitationCode(codeId, action.expiresAt)).id;
  }
}

/** Runs the failed change again, without asking twice. */
function retryChange(): void {
  if (state.phase !== "open" || state.change.kind !== "failed") return;
  void change(state.change.codeId, state.change.action);
}

/** The open item's code list and its actions. */
export function getScopeCodes() {
  return {
    get state(): ScopeCodesState { return state; },
    get codes(): readonly ScopeCode[] { return listedScopeCodes(state); },
    open,
    close,
    refresh,
    revoke: (codeId: string) => change(codeId, { kind: "revoke" }),
    setAccess: (codeId: string, capabilities: readonly CollaborationCapability[]) => change(codeId, { kind: "setAccess", capabilities }),
    reissue: (codeId: string, expiresAt: UtcTimestamp | null) => change(codeId, { kind: "reissue", expiresAt }),
    retryChange,
    dismissChange: () => dispatch({ type: "dismissChange" }),
  };
}
