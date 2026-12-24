import type { UnlistenFn } from "@tauri-apps/api/event";
import type { UtcTimestamp } from "$lib/chat/contracts";
import {
  listScopeCodes,
  normalizeCollaborationError,
  onCollaborationChanged,
  revokeInvitationCode,
  setInvitationCodeAccess,
  setInvitationCodeExpiry,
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
import { expiryAfterLevelChange } from "$lib/components/sharing/code-expiry";
import { levelForCapabilities } from "$lib/components/contacts/model";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The outstanding invitation codes of the item a sharing surface shows. The surface opens it for one item and closes it
 * when it closes; a collaboration change, a newly issued code, and every change to a code read the list again. Codes exist only
 * on a computer, so a phone never opens this store.
 */

let state = $state.raw<ScopeCodesState>(CLOSED_SCOPE_CODES);
let nextToken = 0;
let changeListener: Promise<UnlistenFn> | null = null;
/** Codes whose expiry the person picked, which stays when their level changes. */
const pickedExpiry = new Set<string>();
/** Codes whose expiry a level change set, which keeps following their level. */
const levelExpiry = new Set<string>();
const expiryChoices = { picked: pickedExpiry, setByLevel: levelExpiry };

onActiveVaultIdentityChange(() => {
  pickedExpiry.clear();
  levelExpiry.clear();
  close();
});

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
    await runChange(codeId, action);
    dispatch({ type: "changed", token: changeToken });
  } catch (error) {
    dispatch({ type: "changeFailed", token: changeToken, error: normalizeCollaborationError(error).code });
  }
  refresh();
}

/** Runs the command of one change. */
async function runChange(codeId: string, action: ScopeCodeAction): Promise<void> {
  switch (action.kind) {
    case "revoke":
      await revokeInvitationCode(codeId);
      return;
    case "setAccess":
      await setInvitationCodeAccess(codeId, action.capabilities, action.expiresAt);
      if (action.expiresAt !== null) levelExpiry.add(codeId);
      return;
    case "setExpiry":
      await setInvitationCodeExpiry(codeId, action.expiresAt);
      pickedExpiry.add(codeId);
      levelExpiry.delete(codeId);
      return;
  }
}

/**
 * Changes the access a code gives. A code whose expiry still follows its level moves to the new level's default
 * expiry, a day from now for Full access and the signed week otherwise; an expiry the person picked stays. The code itself stays the same.
 */
function setAccess(codeId: string, capabilities: readonly CollaborationCapability[]): Promise<void> {
  const code = listedScopeCodes(state).find((entry) => entry.id === codeId);
  const from = code === undefined ? null : levelForCapabilities(code.capabilities);
  const to = levelForCapabilities(capabilities);
  const expiry = code === undefined || from === null || to === null
    ? { kind: "keep" as const }
    : expiryAfterLevelChange(code, from, to, expiryChoices, Date.now());
  return change(codeId, { kind: "setAccess", capabilities, expiresAt: expiry.kind === "set" ? expiry.expiresAt : null });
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
    setAccess,
    setExpiry: (codeId: string, expiresAt: UtcTimestamp | null) => change(codeId, { kind: "setExpiry", expiresAt }),
    retryChange,
    dismissChange: () => dispatch({ type: "dismissChange" }),
  };
}
