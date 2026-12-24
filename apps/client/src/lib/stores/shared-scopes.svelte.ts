import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  listSharedScopes,
  normalizeCollaborationError,
  onCollaborationChanged,
  type CollaborationCapability,
  type CollaborationErrorCode,
  type ScopeRef,
  type SharedScope,
} from "$lib/api/collaboration";
import {
  can,
  indexSharedScopes,
  sharedBadge,
  type CapabilityAnswer,
  type ScopeChain,
  type SharedBadge,
  type SharedScopeIndex,
} from "$lib/components/sharing/shared-scopes-model";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The shared roots this vault holds, for the shared badges, "Shared with me", and the capability guard. Started once
 * per window, it reads the list again whenever collaboration changes; every read carries a token and only the newest
 * one started may land, so a late answer never replaces a newer list. A failed first read shows its error with a
 * retry; a failed later read keeps the list on screen for the badges, reports the error with a retry in "Shared with
 * me", and makes the guard answer unknown until a read lands.
 */
export type SharedScopesState =
  | { phase: "idle" }
  | { phase: "loading"; token: number }
  | { phase: "ready"; token: number; roots: SharedScope[]; index: SharedScopeIndex; refreshError: CollaborationErrorCode | null }
  | { phase: "failed"; token: number; code: CollaborationErrorCode };

const EMPTY_INDEX: SharedScopeIndex = new Map();

let state = $state.raw<SharedScopesState>({ phase: "idle" });
let nextToken = 0;
let started = false;
let changeListener: Promise<UnlistenFn> | null = null;

onActiveVaultIdentityChange(() => {
  const wasStarted = started;
  // Moving the token forward drops every read still running for the previous vault.
  nextToken += 1;
  state = { phase: "idle" };
  if (wasStarted) read();
});

function newToken(): number {
  nextToken += 1;
  return nextToken;
}

/** Reads the list under a new token; the result lands only while that token is still the newest. */
function read(): void {
  const token = newToken();
  if (state.phase !== "ready") state = { phase: "loading", token };
  void listSharedScopes().then(
    (roots) => {
      if (token !== nextToken) return;
      state = { phase: "ready", token, roots, index: indexSharedScopes(roots), refreshError: null };
    },
    (error: unknown) => {
      if (token !== nextToken) return;
      const code = normalizeCollaborationError(error).code;
      state = state.phase === "ready" ? { ...state, token, refreshError: code } : { phase: "failed", token, code };
    },
  );
}

function startListening(): void {
  if (changeListener) return;
  changeListener = onCollaborationChanged(() => {
    if (started) read();
  });
  changeListener.catch((error: unknown) => {
    console.warn("[shared scopes] change listener failed:", error);
    changeListener = null;
  });
}

/** Reads the list and keeps it current; calling it again while started changes nothing. */
function start(): void {
  if (started) return;
  started = true;
  startListening();
  read();
}

/** Reads the list again after a failure, in the same place. */
function retry(): void {
  if (state.phase === "failed" || (state.phase === "ready" && state.refreshError !== null)) read();
}

function currentIndex(): SharedScopeIndex {
  return state.phase === "ready" ? state.index : EMPTY_INDEX;
}

/** The roots before a read lands, one array so readers that compare by reference see no change until one does. */
const NO_SHARED_SCOPES: readonly SharedScope[] = Object.freeze([]);

/** The list the guard may trust: the last read, only while it landed and no later read failed after a change. */
function trustedIndex(): SharedScopeIndex | null {
  return state.phase === "ready" && state.refreshError === null ? state.index : null;
}

/** Shared roots state and the reads over it. */
export function getSharedScopes() {
  return {
    get state(): SharedScopesState { return state; },
    /** The roots of the last read that landed, empty until one lands. */
    get roots(): readonly SharedScope[] { return state.phase === "ready" ? state.roots : NO_SHARED_SCOPES; },
    start,
    retry,
    /** The badge of a row, or null for a private root. */
    badge(scope: ScopeRef): SharedBadge | null { return sharedBadge(currentIndex(), scope); },
    /**
     * Whether this person may use `capability` on the item `chain` names. The answer is `unknown` until the caller has
     * started the store and a read landed, and again after a read following a change failed, so write controls fail
     * closed.
     */
    can(chain: ScopeChain, capability: CollaborationCapability): CapabilityAnswer { return can(trustedIndex(), chain, capability); },
  };
}
