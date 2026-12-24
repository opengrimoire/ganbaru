import type { ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/** The most items whose last answer is kept, dropping the one answered longest ago. */
export const ACCESS_MEMORY_LIMIT = 64;

/**
 * The last access answer per item, so a Share entry opened on an item seen before shows at once while it reads the
 * item again. It belongs to the active vault.
 */
const answers = new Map<string, ScopeAccess>();
/** Whether the last answered item of each kind offered the Share entry, which the next item of the kind likely does too. */
const offered = new Map<ScopeRef["kind"], boolean>();
let generation = 0;

onActiveVaultIdentityChange(() => {
  generation += 1;
  answers.clear();
  offered.clear();
});

function scopeKey(scope: ScopeRef): string {
  return `${scope.kind}:${scope.rootKey}`;
}

/** The last answer for `scope`, or null when this session has none. */
export function recallScopeAccess(scope: ScopeRef): ScopeAccess | null {
  return answers.get(scopeKey(scope)) ?? null;
}

/** Whether an item of `kind` likely offers the Share entry, or `fallback` before any item of the kind answered. */
export function expectsShareEntry(kind: ScopeRef["kind"], fallback: boolean): boolean {
  return offered.get(kind) ?? fallback;
}

/**
 * Starts a read of `scope` and returns the function that keeps its answer. An answer that lands after the vault
 * changed is dropped.
 */
export function rememberScopeAccess(scope: ScopeRef): (access: ScopeAccess, showsEntry: boolean) => void {
  const expected = generation;
  return (access, showsEntry) => {
    if (expected !== generation) return;
    const key = scopeKey(scope);
    answers.delete(key);
    answers.set(key, access);
    offered.set(scope.kind, showsEntry);
    const oldest = answers.keys().next();
    if (answers.size > ACCESS_MEMORY_LIMIT && !oldest.done) answers.delete(oldest.value);
  };
}
