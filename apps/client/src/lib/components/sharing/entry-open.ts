import type { ScopeRef } from "$lib/api/collaboration";
import {
  beginLazyComponentLoad,
  rejectLazyComponentLoad,
  resolveLazyComponentLoad,
  type LazyComponentLoadState,
} from "$lib/lazy-component-loader";
import { sameScope } from "./scope-codes";

/** The loader key of the Share dialog import. */
export const SHARE_DIALOG_LOAD_KEY = "share-dialog";
export type ShareDialogLoadKey = typeof SHARE_DIALOG_LOAD_KEY;

/**
 * What a Share entry has open: nothing, the notice of a failed access read in a toolbar, or the Share dialog for one
 * scope with the state of its on-demand import. The dialog keeps the scope it was opened for and the import's request
 * id, so a late import never opens the dialog on a newer scope or after it closed. `retrying` marks a wait that retries
 * a failed import, so the failure notice and its retry stay in place while it runs.
 */
export type EntryOpen<Dialog> =
  | { kind: "none" }
  | { kind: "failure" }
  | {
      kind: "dialog";
      scope: ScopeRef;
      retrying: boolean;
      load: LazyComponentLoadState<ShareDialogLoadKey, Dialog>;
    };

export const ENTRY_CLOSED: EntryOpen<never> = { kind: "none" };
export const ENTRY_FAILURE: EntryOpen<never> = { kind: "failure" };

/**
 * Opens the Share dialog for `scope`, or retries its failed import when `cached` is null and the dialog failed for the
 * same scope. A cached constructor opens it at once; otherwise it waits on a new request whose id follows the previous
 * one, so the answer of an older request is ignored.
 */
export function openShareDialog<Dialog>(
  current: EntryOpen<Dialog>,
  scope: ScopeRef,
  cached: Dialog | null,
): EntryOpen<Dialog> {
  const previous = current.kind === "dialog" ? current.load : null;
  const loading = beginLazyComponentLoad(previous, SHARE_DIALOG_LOAD_KEY);
  const target: ScopeRef = { kind: scope.kind, rootKey: scope.rootKey };
  if (cached !== null) {
    const load = resolveLazyComponentLoad<ShareDialogLoadKey, Dialog>(loading, SHARE_DIALOG_LOAD_KEY, loading.requestId, cached);
    return { kind: "dialog", scope: target, retrying: false, load };
  }
  const retrying = current.kind === "dialog" && current.load.status === "failed" && sameScope(current.scope, target);
  return { kind: "dialog", scope: target, retrying, load: loading };
}

/** The outcome of one Share dialog import. */
export type ShareDialogLoadOutcome<Dialog> = { ok: true; component: Dialog } | { ok: false; error: unknown };

/** Lands an import outcome only on the dialog still waiting for `scope` under `requestId`. */
export function settleShareDialog<Dialog>(
  current: EntryOpen<Dialog>,
  scope: ScopeRef,
  requestId: number,
  outcome: ShareDialogLoadOutcome<Dialog>,
): EntryOpen<Dialog> {
  if (current.kind !== "dialog" || current.load.status !== "loading" || !sameScope(current.scope, scope)) return current;
  const load: LazyComponentLoadState<ShareDialogLoadKey, Dialog> = outcome.ok
    ? resolveLazyComponentLoad<ShareDialogLoadKey, Dialog>(current.load, SHARE_DIALOG_LOAD_KEY, requestId, outcome.component)
    : rejectLazyComponentLoad<ShareDialogLoadKey, Dialog>(current.load, SHARE_DIALOG_LOAD_KEY, requestId, outcome.error);
  return load === current.load ? current : { kind: "dialog", scope: current.scope, retrying: false, load };
}

/** Whether the entry shows the failed import's notice: after a failure, and while its retry runs. */
export function showsDialogLoadFailure<Dialog>(open: EntryOpen<Dialog>): boolean {
  return open.kind === "dialog" && (open.load.status === "failed" || (open.load.status === "loading" && open.retrying));
}
