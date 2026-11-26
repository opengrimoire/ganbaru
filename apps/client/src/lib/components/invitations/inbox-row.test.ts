import { describe, expect, it } from "vitest";
import { pendingCodeAnswer, pendingInvitationAnswer, pendingTransferAnswer } from "./inbox-row";

describe("pending answers", () => {
  it("names the answer running for one invitation only", () => {
    expect(pendingInvitationAnswer({ kind: "decline", id: "a" }, "a")).toBe("decline");
    expect(pendingInvitationAnswer({ kind: "leave", id: "a" }, "a")).toBe("leave");
    expect(pendingInvitationAnswer({ kind: "accept", id: "a" }, "b")).toBeNull();
    expect(pendingInvitationAnswer({ kind: "answerTransfer", offerId: "a", accept: true }, "a")).toBeNull();
    expect(pendingInvitationAnswer(null, "a")).toBeNull();
  });

  it("tells approving from declining a code and accepting from declining an offer", () => {
    expect(pendingCodeAnswer({ kind: "answerCode", codeId: "c", approve: false }, "c")).toBe(false);
    expect(pendingCodeAnswer({ kind: "answerCode", codeId: "c", approve: true }, "d")).toBeNull();
    expect(pendingTransferAnswer({ kind: "answerTransfer", offerId: "o", accept: true }, "o")).toBe(true);
    expect(pendingTransferAnswer({ kind: "answerCode", codeId: "o", approve: true }, "o")).toBeNull();
  });
});
