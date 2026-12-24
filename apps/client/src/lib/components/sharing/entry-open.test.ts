import { describe, expect, it } from "vitest";
import type { ScopeRef } from "$lib/api/collaboration";
import {
  ENTRY_CLOSED,
  ENTRY_FAILURE,
  openShareDialog,
  settleShareDialog,
  showsDialogLoadFailure,
  type EntryOpen,
} from "./entry-open";

type Dialog = { name: string };

const page: ScopeRef = { kind: "notes_page", rootKey: "page-1" };
const otherPage: ScopeRef = { kind: "notes_page", rootKey: "page-2" };
const dialog: Dialog = { name: "share" };

function requestIdOf(open: EntryOpen<Dialog>): number {
  if (open.kind !== "dialog") throw new Error("expected the dialog to be open");
  return open.load.requestId;
}

describe("openShareDialog", () => {
  it("opens at once when the dialog is already loaded", () => {
    const open = openShareDialog<Dialog>(ENTRY_CLOSED, page, dialog);
    expect(open).toMatchObject({ kind: "dialog", scope: page, retrying: false, load: { status: "ready", component: dialog } });
  });

  it("waits on a first load from a closed entry or a failed access read notice", () => {
    for (const from of [ENTRY_CLOSED, ENTRY_FAILURE]) {
      const open = openShareDialog<Dialog>(from, page, null);
      expect(open).toMatchObject({ kind: "dialog", retrying: false, load: { status: "loading" } });
    }
  });

  it("marks a retry of a failed load for the same item so its notice stays in place", () => {
    const loading = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const failed = settleShareDialog(loading, page, requestIdOf(loading), { ok: false, error: new Error("offline") });
    const retry = openShareDialog(failed, page, null);
    expect(retry).toMatchObject({ kind: "dialog", retrying: true, load: { status: "loading" } });
    expect(requestIdOf(retry)).toBeGreaterThan(requestIdOf(failed));
    expect(showsDialogLoadFailure(retry)).toBe(true);
  });

  it("does not carry a failure over to another item", () => {
    const loading = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const failed = settleShareDialog(loading, page, requestIdOf(loading), { ok: false, error: new Error("offline") });
    const other = openShareDialog(failed, otherPage, null);
    expect(other).toMatchObject({ scope: otherPage, retrying: false });
    expect(showsDialogLoadFailure(other)).toBe(false);
  });

  it("copies the scope so a later change of the caller's object cannot move the request", () => {
    const scope: ScopeRef = { kind: "notes_page", rootKey: "page-1" };
    const open = openShareDialog<Dialog>(ENTRY_CLOSED, scope, null);
    scope.rootKey = "page-2";
    expect(open).toMatchObject({ scope: { rootKey: "page-1" } });
  });
});

describe("settleShareDialog", () => {
  it("opens the dialog when the current request lands", () => {
    const loading = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const ready = settleShareDialog(loading, page, requestIdOf(loading), { ok: true, component: dialog });
    expect(ready).toMatchObject({ kind: "dialog", load: { status: "ready", component: dialog } });
    expect(showsDialogLoadFailure(ready)).toBe(false);
  });

  it("shows the failure of the current request", () => {
    const loading = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const failed = settleShareDialog(loading, page, requestIdOf(loading), { ok: false, error: new Error("offline") });
    expect(failed).toMatchObject({ retrying: false, load: { status: "failed" } });
    expect(showsDialogLoadFailure(failed)).toBe(true);
  });

  it("drops a load that lands after the entry closed", () => {
    const loading = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    expect(settleShareDialog(ENTRY_CLOSED, page, requestIdOf(loading), { ok: true, component: dialog })).toBe(ENTRY_CLOSED);
  });

  it("drops a load for an item the entry no longer shows", () => {
    const first = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const second = openShareDialog<Dialog>(ENTRY_CLOSED, otherPage, null);
    expect(settleShareDialog(second, page, requestIdOf(first), { ok: true, component: dialog })).toBe(second);
  });

  it("drops an older request of the same item", () => {
    const first = openShareDialog<Dialog>(ENTRY_CLOSED, page, null);
    const failed = settleShareDialog(first, page, requestIdOf(first), { ok: false, error: new Error("offline") });
    const retry = openShareDialog(failed, page, null);
    expect(settleShareDialog(retry, page, requestIdOf(first), { ok: true, component: dialog })).toBe(retry);
  });

  it("keeps an open dialog when a duplicate answer arrives", () => {
    const ready = openShareDialog<Dialog>(ENTRY_CLOSED, page, dialog);
    expect(settleShareDialog(ready, page, requestIdOf(ready), { ok: false, error: new Error("late") })).toBe(ready);
  });
});
