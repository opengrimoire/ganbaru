import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  listScopeCodes,
  normalizeCollaborationError,
  onCollaborationChanged,
  revokeInvitationCode,
  type ScopeCode,
  type ScopeRef,
} from "$lib/api/collaboration";
import {
  CLOSED_SCOPE_CODES,
  listedScopeCodes,
  sameScope,
  scopeCodesReducer,
  type ScopeCodesEvent,
  type ScopeCodesState,
} from "$lib/components/sharing/scope-codes";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The outstanding invitation codes of the item the Share dialog shows. The dialog opens it for one item and closes it
 * when it closes; a collaboration change, a newly issued code, and every revoke read the list again. Codes exist only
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
 * Revokes one listed code, then reads the list again. A refusal means the code is no longer outstanding, so the
 * fresh list shows what happened to it.
 */
async function revoke(codeId: string): Promise<void> {
  if (state.phase !== "open") return;
  const revokeToken = token();
  dispatch({ type: "revokeStarted", token: revokeToken, codeId });
  if (state.phase !== "open" || state.revoke.kind !== "revoking" || state.revoke.token !== revokeToken) return;
  try {
    await revokeInvitationCode(codeId);
    dispatch({ type: "revoked", token: revokeToken });
  } catch (error) {
    dispatch({ type: "revokeFailed", token: revokeToken, error: normalizeCollaborationError(error).code });
  }
  refresh();
}

/** The open item's code list and its actions. */
export function getScopeCodes() {
  return {
    get state(): ScopeCodesState { return state; },
    get codes(): readonly ScopeCode[] { return listedScopeCodes(state); },
    open,
    close,
    refresh,
    revoke,
    dismissRevoke: () => dispatch({ type: "dismissRevoke" }),
  };
}
