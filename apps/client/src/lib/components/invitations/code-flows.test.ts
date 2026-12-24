import { describe, expect, it } from "vitest";
import type { ReceivedInvitation, RedeemedCode } from "$lib/api/collaboration";
import {
  CLOSED_REDEEM_STATE,
  MAX_CODE_TEXT_LENGTH,
  canRedeem,
  isCodeTextTooLong,
  normalizeCodeText,
  redeemTransition,
  stillWaiting,
  type RedeemState,
} from "./code-flows";

const RESULT: RedeemedCode = { inviterKey: "k", inviterName: "Ana", verificationCode: "123456" };

function entering(text: string): RedeemState {
  return { phase: "entering", text, error: null };
}

describe("normalizeCodeText", () => {
  it("removes spaces and line breaks a paste adds", () => {
    expect(normalizeCodeText("  GANBC-AB CD\nEF\t")).toBe("GANBC-ABCDEF");
  });

  it("keeps the case of the code and writes the prefix in capitals", () => {
    expect(normalizeCodeText("ganbc-aBc-D_e")).toBe("GANBC-aBc-D_e");
    expect(normalizeCodeText("xyz")).toBe("xyz");
  });

  it("keeps a too long paste whole so the field can say so", () => {
    const long = `GANBC-${"a".repeat(MAX_CODE_TEXT_LENGTH)}`;
    expect(normalizeCodeText(long)).toBe(long);
    expect(isCodeTextTooLong(long)).toBe(true);
    expect(isCodeTextTooLong(`GANBC-${"a".repeat(MAX_CODE_TEXT_LENGTH - 6)}`)).toBe(false);
    expect(canRedeem(entering(long))).toBe(false);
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

describe("stillWaiting", () => {
  const ANA: RedeemedCode = { inviterKey: "ana", inviterName: "Ana", verificationCode: "111111" };

  function received(id: string, state: ReceivedInvitation["state"]): ReceivedInvitation {
    return {
      id,
      title: "Garden",
      inviterKey: "ana",
      inviterName: "Ana",
      scopeKind: "project",
      capabilities: ["comment"],
      accessEndsAt: null,
      expiresAt: "2026-12-01T00:00:00.000Z",
      state,
      held: false,
      verificationCode: null,
      join: null,
    };
  }

  it("keeps a code waiting while only invitations listed at redeem time exist", () => {
    const waiting = [{ result: ANA, knownInvitationIds: ["old"], state: "waiting" as const }];
    expect(stillWaiting(waiting, [received("old", "declined")])).toEqual(waiting);
    expect(stillWaiting(waiting, [received("old", "declined"), received("new", "pending")])).toEqual([]);
  });

  it("counts only an open invitation when nothing was listed at redeem time", () => {
    const waiting = [{ result: ANA, knownInvitationIds: null, state: "waiting" as const }];
    expect(stillWaiting(waiting, [received("old", "declined")])).toEqual(waiting);
    expect(stillWaiting(waiting, [received("new", "pending")])).toEqual([]);
  });

  it("ignores invitations from someone else", () => {
    const waiting = [{ result: ANA, knownInvitationIds: [], state: "waiting" as const }];
    expect(stillWaiting(waiting, [{ ...received("x", "pending"), inviterKey: "bob" }])).toEqual(waiting);
  });
});
