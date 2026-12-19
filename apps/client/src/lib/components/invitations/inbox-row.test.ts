import { describe, expect, it } from "vitest";
import { OFF_SYNC_STATUS, SYNC_STATES, type SyncStatusView } from "$lib/api/sync";
import { calendarDaysUntil, isJoinPaused, pendingCodeAnswer, pendingInvitationAnswer, isTransferWithdrawing, pendingTransferAnswer, sentAttentionCount } from "./inbox-row";

describe("join pause", () => {
  const here = { kind: "joining", here: true } as const;
  const statuses = SYNC_STATES.map((state): SyncStatusView => ({ ...OFF_SYNC_STATUS, state, lastError: "another space failed" }));

  it("follows the pause itself, whatever the sync state is", () => {
    for (const status of statuses) expect(isJoinPaused(here, { ...status, paused: true })).toBe(true);
  });

  it("claims nothing from the state or error that every space shares", () => {
    for (const status of statuses) expect(isJoinPaused(here, status)).toBe(false);
  });

  it("says nothing about a join on another device or an invitation that is not joining", () => {
    expect(isJoinPaused({ kind: "joining", here: false }, { paused: true })).toBe(false);
    expect(isJoinPaused({ kind: "joined", here: true }, { paused: true })).toBe(false);
    expect(isJoinPaused({ kind: "offered" }, { paused: true })).toBe(false);
  });
});

describe("pending answers", () => {
  it("names the answer running for one invitation only", () => {
    expect(pendingInvitationAnswer({ kind: "decline", id: "a" }, "a")).toBe("decline");
    expect(pendingInvitationAnswer({ kind: "leave", id: "a", successors: [] }, "a")).toBe("leave");
    expect(pendingInvitationAnswer({ kind: "accept", id: "a" }, "b")).toBeNull();
    expect(pendingInvitationAnswer({ kind: "answerTransfer", offerId: "a", accept: true }, "a")).toBeNull();
    expect(pendingInvitationAnswer(null, "a")).toBeNull();
  });

  it("tells approving from declining a code and accepting from declining an offer", () => {
    expect(pendingCodeAnswer({ kind: "answerCode", codeId: "c", approve: false }, "c")).toBe(false);
    expect(pendingCodeAnswer({ kind: "answerCode", codeId: "c", approve: true }, "d")).toBeNull();
    expect(pendingTransferAnswer({ kind: "answerTransfer", offerId: "o", accept: true }, "o")).toBe(true);
    expect(pendingTransferAnswer({ kind: "answerCode", codeId: "o", approve: true }, "o")).toBeNull();
    expect(pendingTransferAnswer({ kind: "withdrawTransfer", offerId: "o" }, "o")).toBeNull();
    expect(isTransferWithdrawing({ kind: "withdrawTransfer", offerId: "o" }, "o")).toBe(true);
    expect(isTransferWithdrawing({ kind: "withdrawTransfer", offerId: "o" }, "p")).toBe(false);
    expect(isTransferWithdrawing({ kind: "answerTransfer", offerId: "o", accept: false }, "o")).toBe(false);
  });
});

describe("calendarDaysUntil", () => {
  it("counts calendar days, not 24 hour spans", () => {
    const evening = new Date(2026, 10, 20, 22, 0).getTime();
    expect(calendarDaysUntil(new Date(2026, 10, 20, 23, 30).getTime(), evening)).toBe(0);
    expect(calendarDaysUntil(new Date(2026, 10, 21, 8, 0).getTime(), evening)).toBe(1);
    expect(calendarDaysUntil(new Date(2026, 10, 23, 0, 30).getTime(), evening)).toBe(3);
  });

  it("crosses a month end", () => {
    expect(calendarDaysUntil(new Date(2026, 11, 1, 9).getTime(), new Date(2026, 10, 30, 9).getTime())).toBe(1);
  });
});

describe("sentAttentionCount", () => {
  it("counts redemptions to answer and approvals still to send", () => {
    const invitation = { id: "x", expiresAt: null, text: "code" };
    const approvals = [
      { state: "redeemed" },
      { state: "approved" },
      { state: "approved", invitation },
    ];
    expect(sentAttentionCount(approvals)).toBe(2);
    expect(sentAttentionCount([])).toBe(0);
  });
});
