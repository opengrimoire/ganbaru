import { describe, expect, it } from "vitest";
import type { ScopeCode, ScopeRef } from "$lib/api/collaboration";
import { changeRenewsCode, CLOSED_SCOPE_CODES, codeRowKey, listedScopeCodes, scopeCodesReducer, shownCodeAccess, type ScopeCodesEvent, type ScopeCodesState } from "./scope-codes";

const PLAN: ScopeRef = { kind: "project", rootKey: "plan" };
const NOTES: ScopeRef = { kind: "notes_page", rootKey: "notes" };

function code(id: string): ScopeCode {
  return { id: id.repeat(32), state: "issued", issuedAt: "2026-11-20T10:00:00Z", expiresAt: "2026-11-27T10:00:00Z", redeemerName: null, capabilities: ["comment"], text: "GANBC-x" } as ScopeCode;
}

function run(events: readonly ScopeCodesEvent[], from: ScopeCodesState = CLOSED_SCOPE_CODES): ScopeCodesState {
  return events.reduce(scopeCodesReducer, from);
}

const loaded = run([{ type: "open", scope: PLAN, token: 1 }, { type: "listed", token: 1, codes: [code("a"), code("b")] }]);

describe("scopeCodesReducer", () => {
  it("lists the codes the first read returns", () => {
    expect(listedScopeCodes(loaded).map((entry) => entry.id[0])).toEqual(["a", "b"]);
  });

  it("ignores a read that lands after another item opened", () => {
    const state = run([{ type: "open", scope: NOTES, token: 2 }, { type: "listed", token: 1, codes: [code("a")] }], loaded);
    expect(state).toMatchObject({ phase: "open", scope: NOTES, list: { kind: "loading", token: 2 } });
  });

  it("keeps the open item when it is opened again", () => {
    expect(scopeCodesReducer(loaded, { type: "open", scope: { ...PLAN }, token: 9 })).toBe(loaded);
  });

  it("applies only the newest refresh", () => {
    const state = run([
      { type: "refresh", token: 2 },
      { type: "refresh", token: 3 },
      { type: "listed", token: 2, codes: [] },
    ], loaded);
    expect(listedScopeCodes(state)).toHaveLength(2);
    expect(listedScopeCodes(scopeCodesReducer(state, { type: "listed", token: 3, codes: [] }))).toHaveLength(0);
  });

  it("keeps the list on screen when a refresh fails", () => {
    const state = run([{ type: "refresh", token: 2 }, { type: "listFailed", token: 2, error: "failed" }], loaded);
    expect(state).toMatchObject({ list: { kind: "loaded", refreshToken: null } });
    expect(listedScopeCodes(state)).toHaveLength(2);
  });

  it("shows a failed first read and loads again on refresh", () => {
    const failed = run([{ type: "open", scope: PLAN, token: 1 }, { type: "listFailed", token: 1, error: "failed" }]);
    expect(failed).toMatchObject({ list: { kind: "failed", error: "failed" } });
    expect(scopeCodesReducer(failed, { type: "refresh", token: 2 })).toMatchObject({ list: { kind: "loading", token: 2 } });
  });

  const revoke = { kind: "revoke" } as const;

  it("runs one change at a time and only on a listed code", () => {
    const revoking = scopeCodesReducer(loaded, { type: "changeStarted", token: 2, codeId: code("a").id, action: revoke });
    expect(revoking).toMatchObject({ change: { kind: "running", codeId: code("a").id, action: revoke } });
    expect(scopeCodesReducer(revoking, { type: "changeStarted", token: 3, codeId: code("b").id, action: revoke })).toBe(revoking);
    expect(scopeCodesReducer(loaded, { type: "changeStarted", token: 2, codeId: code("z").id, action: revoke })).toBe(loaded);
  });

  it("changes only an unused code's access or expiry, but revokes a used one", () => {
    const used = { ...code("c"), state: "redeemed", redeemerName: "Ada", text: null } as ScopeCode;
    const listed = scopeCodesReducer(loaded, { type: "refresh", token: 2 });
    const withUsed = scopeCodesReducer(listed, { type: "listed", token: 2, codes: [used] });
    const access = { kind: "setAccess", capabilities: ["comment", "edit_notes"], renew: null } as const;
    expect(scopeCodesReducer(withUsed, { type: "changeStarted", token: 3, codeId: used.id, action: access })).toBe(withUsed);
    expect(scopeCodesReducer(withUsed, { type: "changeStarted", token: 3, codeId: used.id, action: { kind: "reissue", expiresAt: null } })).toBe(withUsed);
    expect(scopeCodesReducer(withUsed, { type: "changeStarted", token: 3, codeId: used.id, action: revoke })).toMatchObject({ change: { kind: "running" } });
  });

  it("shows the asked access while it changes and keeps it once it lands", () => {
    const access = { kind: "setAccess", capabilities: ["comment", "edit_notes"], renew: null } as const;
    const running = scopeCodesReducer(loaded, { type: "changeStarted", token: 2, codeId: code("a").id, action: access });
    if (running.phase !== "open") throw new Error("open");
    expect(shownCodeAccess(running, code("a"))).toEqual(["comment", "edit_notes"]);
    expect(shownCodeAccess(running, code("b"))).toEqual(["comment"]);
    const changed = scopeCodesReducer(running, { type: "changed", token: 2 });
    expect(listedScopeCodes(changed).find((entry) => entry.id === code("a").id)?.capabilities).toEqual(["comment", "edit_notes"]);
    expect(changed).toMatchObject({ change: { kind: "idle" }, renewed: null });
  });

  it("marks the code a reissue made until another change starts", () => {
    const reissued = run([
      { type: "changeStarted", token: 2, codeId: code("a").id, action: { kind: "reissue", expiresAt: "2026-11-21T10:00:00Z" } },
      { type: "changed", token: 2, renewedId: code("n").id },
    ], loaded);
    expect(reissued).toMatchObject({ renewed: code("n").id });
    expect(listedScopeCodes(reissued).map((entry) => entry.id[0])).toEqual(["b"]);
    expect(scopeCodesReducer(reissued, { type: "changeStarted", token: 3, codeId: code("b").id, action: revoke })).toMatchObject({ renewed: null });
  });

  it("marks the code that replaced one whose new level brought a new default expiry", () => {
    const action = { kind: "setAccess", capabilities: ["comment", "edit_notes"], renew: { expiresAt: "2026-11-21T10:00:00Z" } } as const;
    expect(changeRenewsCode(action)).toBe(true);
    expect(changeRenewsCode({ ...action, renew: null })).toBe(false);
    const renewed = run([
      { type: "changeStarted", token: 2, codeId: code("a").id, action },
      { type: "changed", token: 2, renewedId: code("n").id },
    ], loaded);
    expect(renewed).toMatchObject({ renewed: code("n").id });
    expect(listedScopeCodes(renewed).map((entry) => entry.id[0])).toEqual(["b"]);
  });

  it("puts a failed change on its row until it is dismissed", () => {
    const failed = run([
      { type: "changeStarted", token: 2, codeId: code("a").id, action: revoke },
      { type: "changeFailed", token: 2, error: "refused" },
    ], loaded);
    expect(failed).toMatchObject({ change: { kind: "failed", codeId: code("a").id, action: revoke, error: "refused" } });
    expect(scopeCodesReducer(failed, { type: "dismissChange" })).toMatchObject({ change: { kind: "idle" } });
  });

  it("ignores a change answer from before the item changed", () => {
    const state = run([
      { type: "changeStarted", token: 2, codeId: code("a").id, action: revoke },
      { type: "open", scope: NOTES, token: 3 },
      { type: "changeFailed", token: 2, error: "failed" },
    ], loaded);
    expect(state).toMatchObject({ scope: NOTES, change: { kind: "idle" } });
  });

  it("drops everything on close", () => {
    expect(scopeCodesReducer(loaded, { type: "close" })).toBe(CLOSED_SCOPE_CODES);
    expect(scopeCodesReducer(CLOSED_SCOPE_CODES, { type: "listed", token: 1, codes: [code("a")] })).toBe(CLOSED_SCOPE_CODES);
  });
});

describe("codeRowKey", () => {
  it("keeps code menus apart from people rows and from each other", () => {
    expect(codeRowKey("a")).not.toBe(codeRowKey("b"));
    expect(codeRowKey("a")).not.toBe("member:a");
    expect(codeRowKey("a")).not.toBe("invitation:a");
  });
});
