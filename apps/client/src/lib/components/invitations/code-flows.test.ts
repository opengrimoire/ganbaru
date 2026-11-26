import { describe, expect, it } from "vitest";
import type { IssuedCode, RedeemedCode } from "$lib/api/collaboration";
import {
  CLOSED_REDEEM_STATE,
  IDLE_ISSUE_STATE,
  scopeId,
  MAX_CODE_TEXT_LENGTH,
  canRedeem,
  issueStateFor,
  issueTransition,
  normalizeCodeText,
  redeemTransition,
  type IssueRequest,
  type IssueState,
  type RedeemState,
} from "./code-flows";

const RESULT: RedeemedCode = { inviterKey: "k", inviterName: "Ana", verificationCode: "123456" };
const CODE: IssuedCode = { id: "c", text: "ABCD-EFGH", expiresAt: null };

function entering(text: string): RedeemState {
  return { phase: "entering", text, error: null };
}

describe("normalizeCodeText", () => {
  it("removes spaces and line breaks a paste adds", () => {
    expect(normalizeCodeText("  AB CD\nEF\t")).toBe("ABCDEF");
  });

  it("caps the length", () => {
    expect(normalizeCodeText("a".repeat(MAX_CODE_TEXT_LENGTH + 20))).toHaveLength(MAX_CODE_TEXT_LENGTH);
  });
});

describe("redeemTransition", () => {
  it("opens once and closes from any phase", () => {
    const open = redeemTransition(CLOSED_REDEEM_STATE, { type: "open" });
    expect(open).toEqual(entering(""));
    expect(redeemTransition(entering("x"), { type: "open" })).toEqual(entering("x"));
    expect(redeemTransition({ phase: "redeeming", token: 1, text: "x" }, { type: "close" })).toEqual(CLOSED_REDEEM_STATE);
  });

  it("will not submit blank text", () => {
    expect(canRedeem(entering("  \n"))).toBe(false);
    expect(redeemTransition(entering("  "), { type: "submit", token: 1 })).toEqual(entering("  "));
  });

  it("submits the normalized text and lands the result of the same token", () => {
    const redeeming = redeemTransition(entering(" AB CD "), { type: "submit", token: 2 });
    expect(redeeming).toEqual({ phase: "redeeming", token: 2, text: "ABCD" });
    expect(redeemTransition(redeeming, { type: "redeemed", token: 2, result: RESULT })).toEqual({ phase: "redeemed", result: RESULT });
  });

  it("ignores a result for an earlier request or after closing", () => {
    const redeeming = redeemTransition(entering("AB"), { type: "submit", token: 2 });
    expect(redeemTransition(redeeming, { type: "redeemed", token: 1, result: RESULT })).toBe(redeeming);
    expect(redeemTransition(CLOSED_REDEEM_STATE, { type: "redeemed", token: 2, result: RESULT })).toBe(CLOSED_REDEEM_STATE);
  });

  it("returns to entering with the text and the error after a failure, and clears the error on edit", () => {
    const redeeming = redeemTransition(entering("AB"), { type: "submit", token: 2 });
    const failed = redeemTransition(redeeming, { type: "failed", token: 2, error: { code: "invalid_code" } });
    expect(failed).toEqual({ phase: "entering", text: "AB", error: { code: "invalid_code" } });
    expect(redeemTransition(failed, { type: "edit", text: "ABC" })).toEqual(entering("ABC"));
  });

  it("ignores edits while redeeming", () => {
    const redeeming = redeemTransition(entering("AB"), { type: "submit", token: 2 });
    expect(redeemTransition(redeeming, { type: "edit", text: "zz" })).toBe(redeeming);
  });
});

describe("issueTransition", () => {
  const request: IssueRequest = { scope: { kind: "project", rootKey: "p1" }, title: "Garden", level: "can_edit", accessEndsAt: null };

  it("issues and lands the code of the same token", () => {
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 1, request });
    expect(issueTransition(issuing, { type: "issued", token: 1, code: CODE })).toEqual({ phase: "issued", request, code: CODE });
    expect(scopeId(request.scope)).toBe("project:p1");
  });

  it("does not start a second request while one runs", () => {
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 1, request });
    expect(issueTransition(issuing, { type: "issue", token: 2, request })).toBe(issuing);
  });

  it("ignores a late result for an earlier token", () => {
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 2, request });
    expect(issueTransition(issuing, { type: "issued", token: 1, code: CODE })).toBe(issuing);
    expect(issueTransition(issuing, { type: "failed", token: 1, error: { code: "no_mailbox" } })).toBe(issuing);
  });

  it("fails in place and retries the same request", () => {
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 1, request });
    const failed = issueTransition(issuing, { type: "failed", token: 1, error: { code: "no_mailbox" } });
    expect(failed).toMatchObject({ phase: "failed", request, error: { code: "no_mailbox" } });
    expect(issueTransition(failed, { type: "retry", token: 2 })).toEqual({ phase: "issuing", token: 2, request });
  });

  it("dismisses an issued code or a failure but not a running request", () => {
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 1, request });
    expect(issueTransition(issuing, { type: "dismiss" })).toBe(issuing);
    const issued = issueTransition(issuing, { type: "issued", token: 1, code: CODE });
    expect(issueTransition(issued, { type: "dismiss" })).toEqual(IDLE_ISSUE_STATE);
  });

  it("shows a result only to the scope it was issued for", () => {
    const issued: IssueState = { phase: "issued", request, code: CODE };
    expect(issueStateFor(issued, "project:p1")).toBe(issued);
    expect(issueStateFor(issued, "project:p2")).toEqual(IDLE_ISSUE_STATE);
    const issuing = issueTransition(IDLE_ISSUE_STATE, { type: "issue", token: 1, request });
    expect(issueStateFor(issuing, "project:p2")).toEqual(IDLE_ISSUE_STATE);
  });
});
