import { describe, expect, it } from "vitest";
import type { EarlierShare, ScopeAccess, ScopeRef } from "$lib/api/collaboration";
import {
  offersShareEntry,
  CLOSED_SHARE_STATE,
  canRetry,
  changeFailure,
  foundingChoice,
  isShareBusy,
  mayAdopt,
  pendingRequest,
  requestPlace,
  samePlace,
  shareAccess,
  shareMembership,
  mergeEarlierAnswers,
  shownEarlierShares,
  transition,
  withEarlierAnswers,
  type ShareEvent,
  type ShareRequest,
  type ShareState,
  type ShareTarget,
} from "./sharing-flow";

const target: ShareTarget = { scope: { kind: "project", rootKey: "p1" }, title: "Garden" };
const otherTarget: ShareTarget = { scope: { kind: "project", rootKey: "p2" }, title: "Kitchen" };
const insideFoundable: ShareTarget = { ...target, parent: { title: "Garden", foundable: true } };
const insideBlocked: ShareTarget = { ...target, parent: { title: "Garden", foundable: false } };

function shared(overrides: Partial<ScopeAccess> = {}): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: [],
    isOwner: true,
    members: [],
    invitations: [],
    restricted: false,
    anchoredHere: true,
    childSpacesOpen: true,
    invitationsReady: true,
    isChild: false,
    shareBlock: null,
    privateBlock: null,
    channelPrivacy: null,
    earlierShares: [],
    channelFrozen: false,
    ...overrides,
  };
}

const privateAccess = shared({ sharing: "private" });

function run(state: ShareState, ...events: ShareEvent[]): ShareState {
  return events.reduce(transition, state);
}

function opened(shown: ShareTarget, loaded: ScopeAccess): ShareState {
  return run(CLOSED_SHARE_STATE, { type: "open", target: shown, token: 1 }, { type: "loaded", token: 1, access: loaded });
}

function privateReady(shown: ShareTarget = target, loaded: ScopeAccess = privateAccess): ShareState {
  return opened(shown, loaded);
}

const invite = (membership: "inherit" | "restricted" | null): ShareRequest => ({
  kind: "invite",
  personKey: "k",
  level: "can_edit",
  accessEndsAt: null,
  share: membership,
});
const remove: ShareRequest = { kind: "remove", personKey: "k" };

describe("share dialog transitions", () => {
  it("opens into loading and replaces whatever was open", () => {
    const state = transition(opened(target, shared()), { type: "open", target: otherTarget, token: 2 });
    expect(state).toEqual({ phase: "loading", target: otherTarget, token: 2 });
  });

  it("opens a scope ready", () => {
    expect(opened(target, shared())).toMatchObject({ phase: "ready", result: { kind: "none" } });
  });

  it("shares nothing until invitations can travel", () => {
    const state = privateReady(target, shared({ sharing: "private", invitationsReady: false }));
    expect(transition(state, { type: "submit", token: 2, request: invite("inherit") })).toBe(state);
    expect(transition(state, { type: "submit", token: 2, request: { kind: "issueCode", level: "can_edit", accessEndsAt: null, share: "inherit", delivery: "list" } })).toBe(state);
    expect(transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") }).phase).toBe("submitting");
  });

  it("refuses a plain invite on a private scope and a sharing invite on a shared one", () => {
    const priv = privateReady();
    expect(transition(priv, { type: "submit", token: 2, request: invite(null) })).toBe(priv);
    const pub = opened(target, shared());
    expect(transition(pub, { type: "submit", token: 2, request: invite("inherit") })).toBe(pub);
    expect(transition(pub, { type: "submit", token: 2, request: invite(null) }).phase).toBe("submitting");
  });

  it("allows nothing but a reload while sharing is finishing", () => {
    const pending = opened(target, shared({ sharing: "pending" }));
    expect(transition(pending, { type: "submit", token: 2, request: invite(null) })).toBe(pending);
    expect(transition(pending, { type: "submit", token: 2, request: invite("inherit") })).toBe(pending);
    expect(transition(pending, { type: "submit", token: 2, request: { kind: "reload" } }).phase).toBe("submitting");
  });

  it("moves a finishing share to shared on a refresh without a private detour", () => {
    const pending = opened(target, shared({ sharing: "pending" }));
    expect(transition(pending, { type: "refreshed", token: 1, access: shared() })).toMatchObject({ phase: "ready", access: { sharing: "shared" } });
  });

  it("lands a first invite whose list comes back pending as finishing, not private", () => {
    const submitting = transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") });
    const after = transition(submitting, { type: "submitted", token: 2, access: shared({ sharing: "pending" }) });
    expect(after).toMatchObject({ phase: "ready", access: { sharing: "pending" } });
  });

  it("offers the restricted membership only where founding a child is open", () => {
    expect(transition(privateReady(), { type: "chooseMembership", membership: "restricted" })).toMatchObject({ membership: "inherit" });
    const inside = privateReady(insideFoundable);
    const chosen = transition(inside, { type: "chooseMembership", membership: "restricted" });
    expect(shareMembership(chosen)).toBe("restricted");
    expect(transition(chosen, { type: "submit", token: 2, request: invite("restricted") }).phase).toBe("submitting");
    const blocked = privateReady(insideBlocked);
    expect(transition(blocked, { type: "submit", token: 2, request: invite("inherit") })).toBe(blocked);
    const closed = privateReady(insideFoundable, shared({ sharing: "private", childSpacesOpen: false }));
    expect(transition(closed, { type: "submit", token: 2, request: invite("inherit") })).toBe(closed);
  });

  it("starts no first invite or code for a scope the backend says cannot be shared here", () => {
    for (const shareBlock of ["not_shareable", "desktop_only", "child_spaces_closed", "not_parent_owner", "parent_anchored_elsewhere", "holds_others_rows"] as const) {
      const blocked = privateReady(target, shared({ sharing: "private", shareBlock }));
      expect(transition(blocked, { type: "submit", token: 2, request: invite("inherit") })).toBe(blocked);
      expect(transition(blocked, { type: "submit", token: 2, request: { kind: "issueCode", level: "can_edit", accessEndsAt: null, share: "inherit", delivery: "copy" } })).toBe(blocked);
    }
    expect(transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") }).phase).toBe("submitting");
  });

  it("ignores a second change while one runs", () => {
    const submitting = transition(opened(target, shared()), { type: "submit", token: 2, request: remove });
    expect(isShareBusy(submitting)).toBe(true);
    expect(pendingRequest(submitting)).toEqual(remove);
    expect(transition(submitting, { type: "submit", token: 3, request: { kind: "stopSharing" } })).toBe(submitting);
  });

  it("keeps the list on a failed change and places the error on the request", () => {
    const before = shared({ restricted: true });
    const submitting = transition(opened(target, before), { type: "submit", token: 2, request: remove });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "relay_unavailable" } });
    expect(shareAccess(failed)).toBe(before);
    expect(changeFailure(failed)).toEqual({ kind: "failed", request: remove, retry: remove, error: { code: "relay_unavailable" } });
    expect(canRetry(failed)).toBe(true);
    expect(transition(failed, { type: "retry", token: 3 })).toMatchObject({ phase: "submitting", token: 3, request: remove });
  });

  it("offers no retry for a refusal that would fail again", () => {
    const submitting = transition(opened(target, shared()), { type: "submit", token: 2, request: remove });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "not_permitted" } });
    expect(canRetry(failed)).toBe(false);
    expect(transition(failed, { type: "retry", token: 3 })).toBe(failed);
    expect(transition(failed, { type: "dismissResult" })).toMatchObject({ phase: "ready", result: { kind: "none" } });
  });

  it("keeps the original request for placement when only the reload failed", () => {
    const submitting = transition(opened(target, shared()), { type: "submit", token: 2, request: remove });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "failed" }, retry: { kind: "reload" } });
    expect(changeFailure(failed)).toMatchObject({ request: remove, retry: { kind: "reload" } });
  });

  it("shows the list read after a first share whose invite failed, and retries without sharing again", () => {
    const submitting = transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "failed" }, retry: invite(null), access: shared() });
    expect(failed).toMatchObject({ phase: "ready", access: { sharing: "shared" } });
    expect(transition(failed, { type: "retry", token: 3 })).toMatchObject({ phase: "submitting", request: invite(null) });
  });

  it("retries a failed first load only for transient failures", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const failed = transition(loading, { type: "failed", token: 1, error: { code: "failed" } });
    expect(failed).toEqual({ phase: "loadFailed", target, token: 1, error: { code: "failed" } });
    expect(transition(failed, { type: "retry", token: 2 })).toEqual({ phase: "loading", target, token: 2 });
    const refused = transition(loading, { type: "failed", token: 1, error: { code: "not_permitted" } });
    expect(transition(refused, { type: "retry", token: 2 })).toBe(refused);
  });

  it("drops results for a replaced scope or an earlier change", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const replaced = transition(loading, { type: "open", target: otherTarget, token: 2 });
    expect(transition(replaced, { type: "loaded", token: 1, access: shared() })).toBe(replaced);
    const submitting = transition(opened(target, shared()), { type: "submit", token: 3, request: remove });
    expect(transition(submitting, { type: "submitted", token: 2, access: shared() })).toBe(submitting);
    expect(transition(submitting, { type: "refreshed", token: 1, access: shared() })).toBe(submitting);
  });

  it("refreshes a ready list only for the current phase", () => {
    const ready = opened(target, shared());
    expect(transition(ready, { type: "refreshed", token: 1, access: shared({ restricted: true }) })).toMatchObject({ access: { restricted: true } });
    expect(transition(ready, { type: "refreshed", token: 5, access: shared({ restricted: true }) })).toBe(ready);
  });

  it("keeps a code that could not reach the clipboard on screen until dismissed", () => {
    const submitting = transition(opened(target, shared()), { type: "submit", token: 2, request: { kind: "issueCode", level: "can_view", accessEndsAt: null, share: null, delivery: "copy" } });
    const shown = transition(submitting, { type: "submitted", token: 2, access: shared(), outcome: { kind: "codeShown", text: "code", expiresAt: null } });
    expect(shown).toMatchObject({ result: { kind: "codeShown", text: "code" } });
    expect(transition(shown, { type: "dismissResult" })).toMatchObject({ result: { kind: "none" } });
  });

  it("closes from any phase", () => {
    expect(transition(opened(target, shared()), { type: "close" })).toBe(CLOSED_SHARE_STATE);
  });
});

describe("request places", () => {
  it("puts each request beside the control that asked for it", () => {
    expect(requestPlace(remove)).toEqual({ kind: "row", key: "member:k" });
    expect(requestPlace({ kind: "withdraw", invitationId: "i" })).toEqual({ kind: "row", key: "invitation:i" });
    expect(requestPlace(invite(null))).toEqual({ kind: "invite" });
    expect(requestPlace({ kind: "issueCode", level: "can_view", accessEndsAt: null, share: null, delivery: "copy" })).toEqual({ kind: "code" });
    expect(requestPlace({ kind: "stopSharing" })).toEqual({ kind: "stop" });
    expect(requestPlace({ kind: "reload" })).toEqual({ kind: "list" });
    expect(requestPlace({ kind: "sendAgain", personKey: "k" })).toEqual({ kind: "lapsed", personKey: "k" });
  });

  it("compares rows by key", () => {
    expect(samePlace({ kind: "row", key: "a" }, { kind: "row", key: "a" })).toBe(true);
    expect(samePlace({ kind: "row", key: "a" }, { kind: "row", key: "b" })).toBe(false);
    expect(samePlace({ kind: "lapsed", personKey: "a" }, { kind: "lapsed", personKey: "a" })).toBe(true);
    expect(samePlace({ kind: "lapsed", personKey: "a" }, { kind: "lapsed", personKey: "b" })).toBe(false);
    expect(samePlace({ kind: "lapsed", personKey: "a" }, { kind: "row", key: "a" })).toBe(false);
    expect(samePlace({ kind: "invite" }, { kind: "code" })).toBe(false);
  });
});

describe("founding choice", () => {
  it("follows the parent the surface knows and the founding switch", () => {
    expect(foundingChoice(target, privateAccess)).toEqual({ kind: "none" });
    expect(foundingChoice(insideFoundable, privateAccess)).toEqual({ kind: "choose", parentTitle: "Garden" });
    expect(foundingChoice(insideBlocked, privateAccess)).toEqual({ kind: "blocked", parentTitle: "Garden" });
    expect(foundingChoice(insideFoundable, shared({ sharing: "private", childSpacesOpen: false }))).toEqual({ kind: "closed", parentTitle: "Garden" });
  });
});

describe("offersShareEntry", () => {
  it("offers Share for a shared or finishing scope and for a private scope nothing blocks", () => {
    expect(offersShareEntry(shared())).toBe(true);
    expect(offersShareEntry(shared({ sharing: "pending" }))).toBe(true);
    expect(offersShareEntry(privateAccess)).toBe(true);
  });

  it("hides Share for a private scope the backend says cannot be shared here", () => {
    expect(offersShareEntry(shared({ sharing: "private", shareBlock: "desktop_only" }))).toBe(false);
    expect(offersShareEntry(shared({ sharing: "private", shareBlock: "not_shareable" }))).toBe(false);
  });
});

describe("a finishing share past its bound", () => {
  const pending = () => opened(target, shared({ sharing: "pending" }));

  it("marks only the current finishing phase as stalled and retries with a sync request", () => {
    const stalled = transition(pending(), { type: "finishStalled", token: 1 });
    expect(stalled).toMatchObject({ phase: "ready", result: { kind: "finishStalled" } });
    expect(canRetry(stalled)).toBe(true);
    expect(transition(pending(), { type: "finishStalled", token: 9 })).toEqual(pending());
    expect(transition(opened(target, shared()), { type: "finishStalled", token: 1 })).toMatchObject({ result: { kind: "none" } });
    const retried = transition(stalled, { type: "retry", token: 2 });
    expect(retried).toMatchObject({ phase: "submitting", request: { kind: "finishSharing" } });
    expect(requestPlace({ kind: "finishSharing" })).toEqual({ kind: "finish" });
  });

  it("drops the stall once a refresh shows the share finished", () => {
    const stalled = transition(pending(), { type: "finishStalled", token: 1 });
    expect(transition(stalled, { type: "refreshed", token: 1, access: shared() })).toMatchObject({ result: { kind: "none" }, access: { sharing: "shared" } });
    expect(transition(stalled, { type: "refreshed", token: 1, access: shared({ sharing: "pending" }) })).toMatchObject({ result: { kind: "finishStalled" } });
  });

  it("reports a command that outran the share as finishing, and still stalls beside another failure", () => {
    const invite: ShareRequest = { kind: "invite", personKey: "k1", level: "can_edit", accessEndsAt: null, share: "inherit" };
    const running = transition(privateReady(), { type: "submit", token: 2, request: invite });
    const failed = (code: "not_shared" | "no_mailbox") =>
      transition(running, { type: "failed", token: 2, error: { code }, retry: { ...invite, share: null }, access: shared({ sharing: "pending" }) });
    expect(failed("not_shared")).toMatchObject({ phase: "ready", access: { sharing: "pending" }, result: { kind: "none" } });
    const other = failed("no_mailbox");
    expect(other).toMatchObject({ result: { kind: "failed" } });
    expect(transition(other, { type: "finishStalled", token: 2 })).toMatchObject({ result: { kind: "finishStalled" } });
    const sync = transition(opened(target, shared({ sharing: "pending" })), { type: "submit", token: 2, request: { kind: "finishSharing" } });
    const own = transition(sync, { type: "failed", token: 2, error: { code: "failed" } });
    expect(transition(own, { type: "finishStalled", token: 2 })).toBe(own);
  });

  it("asks for sync only while sharing is finishing", () => {
    expect(transition(pending(), { type: "submit", token: 2, request: { kind: "finishSharing" } }).phase).toBe("submitting");
    const ready = opened(target, shared());
    expect(transition(ready, { type: "submit", token: 2, request: { kind: "finishSharing" } })).toBe(ready);
  });
});

describe("earlier shares inside a project", () => {
  const notes: EarlierShare = { kind: "notes_page", rootKey: "n1", title: "Plan", others: 2, effect: "not_joined" };
  const channel: EarlierShare = { kind: "chat_channel", rootKey: "c1", title: "Team", others: 1, effect: "not_owner" };
  const notesRef: ScopeRef = { kind: "notes_page", rootKey: "n1" };
  const channelRef: ScopeRef = { kind: "chat_channel", rootKey: "c1" };

  it("shows what the first share did until the list reports the earlier shares itself", () => {
    const answered: EarlierShare[] = [{ ...notes, effect: "requested" }, { ...channel }];
    const submitting = transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") });
    const pending = transition(submitting, { type: "submitted", token: 2, access: shared({ sharing: "pending" }), earlier: answered });
    expect(shownEarlierShares(pending)).toEqual(answered);
    const listed: EarlierShare[] = [{ ...notes, effect: "joined" }];
    expect(shownEarlierShares(transition(pending, { type: "refreshed", token: 2, access: shared({ earlierShares: listed }) }))).toEqual(listed);
    expect(shownEarlierShares(privateReady())).toEqual([]);
  });

  it("keeps the first share's answer when the invite after it fails", () => {
    const answered: EarlierShare[] = [{ ...notes, effect: "requested" }];
    const submitting = transition(privateReady(), { type: "submit", token: 2, request: invite("inherit") });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "failed" }, retry: invite(null), access: shared({ sharing: "pending" }), earlier: answered });
    expect(shownEarlierShares(failed)).toEqual(answered);
    expect(shownEarlierShares(transition(failed, { type: "retry", token: 3 }))).toEqual(answered);
  });

  it("asks again only for an earlier share the list says did not join", () => {
    const left = shared({ earlierShares: [{ ...notes, effect: "not_joined" }, { ...channel, effect: "requested" }] });
    const ready = opened(target, left);
    expect(mayAdopt(left, notesRef)).toBe(true);
    expect(mayAdopt(left, channelRef)).toBe(false);
    expect(transition(ready, { type: "submit", token: 2, request: { kind: "adoptEarlier", share: notesRef } }).phase).toBe("submitting");
    expect(transition(ready, { type: "submit", token: 2, request: { kind: "adoptEarlier", share: channelRef } })).toBe(ready);
    expect(requestPlace({ kind: "adoptEarlier", share: notesRef })).toEqual({ kind: "row", key: "earlier:notes_page:n1" });
  });

  it("shows a placed request as waiting while the list still says the share is not part of the project", () => {
    const listed: EarlierShare[] = [{ ...notes, effect: "not_joined" }, { ...channel, effect: "not_joined" }];
    const answers = mergeEarlierAnswers({}, [{ ...notes, effect: "requested" }, { ...channel, effect: "not_joined" }]);
    expect(withEarlierAnswers(listed, answers)).toEqual([
      { share: { ...notes, effect: "requested" }, stillOut: false },
      { share: { ...channel, effect: "not_joined" }, stillOut: true },
    ]);
  });

  it("lets the list win once it reports a join, and keeps the latest answer for each share", () => {
    const answers = mergeEarlierAnswers(mergeEarlierAnswers({}, [{ ...notes, effect: "requested" }]), [{ ...notes, effect: "not_joined" }]);
    expect(withEarlierAnswers([{ ...notes, effect: "joined" }], answers)).toEqual([{ share: { ...notes, effect: "joined" }, stillOut: false }]);
    expect(withEarlierAnswers([{ ...notes, effect: "not_joined" }], answers)).toEqual([{ share: { ...notes, effect: "not_joined" }, stillOut: true }]);
    expect(withEarlierAnswers([{ ...channel, effect: "not_joined" }], answers)).toEqual([{ share: { ...channel, effect: "not_joined" }, stillOut: false }]);
    expect(mergeEarlierAnswers(answers, [])).toBe(answers);
  });
});
