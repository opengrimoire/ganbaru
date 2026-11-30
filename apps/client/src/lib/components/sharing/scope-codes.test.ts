import { describe, expect, it } from "vitest";
import type { ScopeCode, ScopeRef } from "$lib/api/collaboration";
import { CLOSED_SCOPE_CODES, listedScopeCodes, scopeCodesReducer, type ScopeCodesEvent, type ScopeCodesState } from "./scope-codes";

const PLAN: ScopeRef = { kind: "project", rootKey: "plan" };
const NOTES: ScopeRef = { kind: "notes_page", rootKey: "notes" };

function code(id: string): ScopeCode {
  return { id: id.repeat(32), state: "issued", issuedAt: "2026-11-20T10:00:00Z", expiresAt: "2026-11-27T10:00:00Z", redeemerName: null } as ScopeCode;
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

  it("runs one revoke at a time and only on a listed code", () => {
    const revoking = scopeCodesReducer(loaded, { type: "revokeStarted", token: 2, codeId: code("a").id });
    expect(revoking).toMatchObject({ revoke: { kind: "revoking", codeId: code("a").id } });
    expect(scopeCodesReducer(revoking, { type: "revokeStarted", token: 3, codeId: code("b").id })).toBe(revoking);
    expect(scopeCodesReducer(loaded, { type: "revokeStarted", token: 2, codeId: code("z").id })).toBe(loaded);
  });

  it("puts a failed revoke on its row until it is dismissed", () => {
    const failed = run([
      { type: "revokeStarted", token: 2, codeId: code("a").id },
      { type: "revokeFailed", token: 2, error: "refused" },
    ], loaded);
    expect(failed).toMatchObject({ revoke: { kind: "failed", codeId: code("a").id, error: "refused" } });
    expect(scopeCodesReducer(failed, { type: "dismissRevoke" })).toMatchObject({ revoke: { kind: "idle" } });
  });

  it("ignores a revoke answer from before the item changed", () => {
    const state = run([
      { type: "revokeStarted", token: 2, codeId: code("a").id },
      { type: "open", scope: NOTES, token: 3 },
      { type: "revokeFailed", token: 2, error: "failed" },
    ], loaded);
    expect(state).toMatchObject({ scope: NOTES, revoke: { kind: "idle" } });
  });

  it("drops everything on close", () => {
    expect(scopeCodesReducer(loaded, { type: "close" })).toBe(CLOSED_SCOPE_CODES);
    expect(scopeCodesReducer(CLOSED_SCOPE_CODES, { type: "listed", token: 1, codes: [code("a")] })).toBe(CLOSED_SCOPE_CODES);
  });
});
