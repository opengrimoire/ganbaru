import { describe, expect, it } from "vitest";
import {
  EMPTY_INBOX_DATA,
  IDLE_INBOX_STATE,
  inboxActionInFlight,
  inboxData,
  inboxFailure,
  isInboxBusy,
  sameActionTarget,
  transition,
  type InboxAction,
  type InboxData,
  type InboxState,
} from "./inbox-flow";

const DATA: InboxData = { ...EMPTY_INBOX_DATA };
const NEXT: InboxData = { invitations: [], approvals: [], transfers: [] };
const ACCEPT: InboxAction = { kind: "accept", id: "a" };

function ready(token = 1): InboxState {
  return { phase: "ready", token, data: DATA };
}

describe("inbox transitions", () => {
  it("starts from idle only and loads with the token of the start", () => {
    const loading = transition(IDLE_INBOX_STATE, { type: "start", token: 1 });
    expect(loading).toEqual({ phase: "loading", token: 1, data: null });
    expect(transition(ready(), { type: "start", token: 2 })).toEqual(ready());
    expect(transition(loading, { type: "loaded", token: 1, data: NEXT })).toEqual({ phase: "ready", token: 1, data: NEXT });
  });

  it("ignores a read for an earlier token", () => {
    const loading = transition(IDLE_INBOX_STATE, { type: "start", token: 2 });
    expect(transition(loading, { type: "loaded", token: 1, data: NEXT })).toBe(loading);
  });

  it("lets a quiet refresh land only on a ready inbox with its token", () => {
    expect(transition(ready(3), { type: "refreshed", token: 3, data: NEXT })).toEqual({ phase: "ready", token: 3, data: NEXT });
    expect(transition(ready(3), { type: "refreshed", token: 2, data: NEXT })).toEqual(ready(3));
    const acting = transition(ready(3), { type: "act", token: 4, action: ACCEPT });
    expect(transition(acting, { type: "refreshed", token: 4, data: NEXT })).toBe(acting);
  });

  it("starts an action only from a ready inbox and keeps the data on screen", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    expect(acting).toEqual({ phase: "acting", token: 2, data: DATA, action: ACCEPT });
    expect(transition(acting, { type: "act", token: 3, action: { kind: "decline", id: "b" } })).toBe(acting);
    expect(inboxActionInFlight(acting)).toEqual(ACCEPT);
    expect(isInboxBusy(acting)).toBe(true);
  });

  it("lands the read that follows a successful action and ignores one for another token", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    expect(transition(acting, { type: "loaded", token: 2, data: NEXT })).toEqual({ phase: "ready", token: 2, data: NEXT });
    expect(transition(acting, { type: "loaded", token: 1, data: NEXT })).toBe(acting);
  });

  it("fails an action in place with a retry of the same action", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    const failed = transition(acting, { type: "failed", token: 2, error: { code: "relay_unavailable" } });
    expect(failed).toMatchObject({ phase: "failed", data: DATA, action: ACCEPT, retry: { kind: "action", action: ACCEPT } });
    expect(inboxFailure(failed)).toEqual({ error: { code: "relay_unavailable" }, action: ACCEPT });
    expect(inboxData(failed)).toBe(DATA);
  });

  it("starts a new action from a failed inbox with lists, replacing the old failure", () => {
    const failed = transition(transition(ready(), { type: "act", token: 2, action: ACCEPT }), { type: "failed", token: 2, error: { code: "not_permitted" } });
    const decline = { kind: "decline", id: "b" } as const;
    expect(transition(failed, { type: "act", token: 3, action: decline })).toEqual({ phase: "acting", token: 3, data: DATA, action: decline });
  });

  it("ignores a failure for an earlier token", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    expect(transition(acting, { type: "failed", token: 1, error: { code: "relay_unavailable" } })).toBe(acting);
  });

  it("retries a failed action as the same action under a new token", () => {
    const failed = transition(transition(ready(), { type: "act", token: 2, action: ACCEPT }), {
      type: "failed",
      token: 2,
      error: { code: "relay_unavailable" },
    });
    expect(transition(failed, { type: "retry", token: 3 })).toEqual({ phase: "acting", token: 3, data: DATA, action: ACCEPT });
  });

  it("retries only the read after an action that already succeeded", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    const failed = transition(acting, { type: "failed", token: 2, error: { code: "relay_unavailable" }, retry: { kind: "reload" } });
    expect(transition(failed, { type: "retry", token: 3 })).toEqual({ phase: "loading", token: 3, data: DATA });
  });

  it("retries a failed first read as a read", () => {
    const failed = transition(transition(IDLE_INBOX_STATE, { type: "start", token: 1 }), {
      type: "failed",
      token: 1,
      error: { code: "relay_unavailable" },
    });
    expect(failed).toMatchObject({ phase: "failed", data: null, action: null, retry: { kind: "load" } });
    expect(transition(failed, { type: "retry", token: 2 })).toEqual({ phase: "loading", token: 2, data: null });
  });

  it("dismisses an error back to the data, and not when there is none", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    const failed = transition(acting, { type: "failed", token: 2, error: { code: "relay_unavailable" } });
    expect(transition(failed, { type: "dismissError" })).toEqual({ phase: "ready", token: 2, data: DATA });
    const firstReadFailed = transition(transition(IDLE_INBOX_STATE, { type: "start", token: 1 }), {
      type: "failed",
      token: 1,
      error: { code: "relay_unavailable" },
    });
    expect(transition(firstReadFailed, { type: "dismissError" })).toBe(firstReadFailed);
  });

  it("returns to idle on reset from any phase", () => {
    const acting = transition(ready(), { type: "act", token: 2, action: ACCEPT });
    expect(transition(acting, { type: "reset" })).toEqual(IDLE_INBOX_STATE);
  });
});

describe("sameActionTarget", () => {
  it("matches answers to one invitation, one code, and one offer", () => {
    expect(sameActionTarget({ kind: "accept", id: "a" }, { kind: "leave", id: "a", successors: [] })).toBe(true);
    expect(sameActionTarget({ kind: "accept", id: "a" }, { kind: "decline", id: "b" })).toBe(false);
    expect(sameActionTarget({ kind: "answerCode", codeId: "c", approve: true }, { kind: "answerCode", codeId: "c", approve: false })).toBe(true);
    expect(sameActionTarget({ kind: "answerTransfer", offerId: "o", accept: true }, { kind: "answerCode", codeId: "o", approve: true })).toBe(false);
    expect(sameActionTarget({ kind: "clearPast", ids: ["a", "b"] }, { kind: "clearPast", ids: ["b"] })).toBe(true);
    expect(sameActionTarget({ kind: "clearPast", ids: ["a"] }, { kind: "clearPast", ids: ["b"] })).toBe(false);
  });
});
