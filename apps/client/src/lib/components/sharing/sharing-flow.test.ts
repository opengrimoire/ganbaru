import { describe, expect, it } from "vitest";
import type { ScopeAccess, ShareSummary } from "$lib/api/collaboration";
import {
  CLOSED_SHARE_STATE,
  foundingChoice,
  isShareBusy,
  shareMembership,
  shareAccess,
  shareNotice,
  shareSummaryOf,
  transition,
  type ShareRequest,
  type ShareState,
  type ShareTarget,
} from "./sharing-flow";

const target: ShareTarget = { scope: { kind: "project", rootKey: "p1" }, title: "Garden" };
const otherTarget: ShareTarget = { scope: { kind: "project", rootKey: "p2" }, title: "Kitchen" };

function access(label: string): ScopeAccess {
  return {
    sharing: "shared",
    ownCapabilities: [],
    isOwner: true,
    members: [],
    invitations: [],
    restricted: label === "restricted",
    anchoredHere: true,
    childSpacesOpen: true,
    isChild: false,
  };
}

function privateAccess(): ScopeAccess {
  return { ...access("a"), sharing: "private", isOwner: false };
}

const summary: ShareSummary = { pages: 2, tasks: 5, channels: 1, files: 0, assetBytes: 0 };

const share: ShareRequest = { kind: "share", membership: "inherit" };
const shareRestricted: ShareRequest = { kind: "share", membership: "restricted" };
const insideFoundable: ShareTarget = { ...target, parent: { title: "Garden", foundable: true } };
const insideBlocked: ShareTarget = { ...target, parent: { title: "Garden", foundable: false } };

function summaryOf(shown: ShareTarget, loaded: ScopeAccess = privateAccess()): ShareState {
  return transition(
    transition(transition(CLOSED_SHARE_STATE, { type: "open", target: shown, token: 1 }), { type: "loaded", token: 1, access: loaded }),
    { type: "summarized", token: 1, summary },
  );
}

const remove: ShareRequest = { kind: "remove", personKey: "k" };

function ready(token = 1, value = access("a")): ShareState {
  return { phase: "ready", target, token, access: value, notice: null };
}

describe("share dialog transitions", () => {
  it("opens into loading and replaces whatever was open", () => {
    const state = transition(ready(), { type: "open", target: otherTarget, token: 2 });
    expect(state).toEqual({ phase: "loading", target: otherTarget, token: 2 });
  });

  it("applies a load result only for the current token", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 3 });
    expect(transition(loading, { type: "loaded", token: 2, access: access("a") })).toBe(loading);
    expect(transition(loading, { type: "loaded", token: 3, access: access("a") }).phase).toBe("ready");
  });

  it("ignores a late result for a scope the dialog no longer shows", () => {
    const first = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const second = transition(first, { type: "open", target: otherTarget, token: 2 });
    const late = transition(second, { type: "loaded", token: 1, access: access("a") });
    expect(late).toBe(second);
    const lateFailure = transition(second, { type: "failed", token: 1, error: { code: "failed" } });
    expect(lateFailure).toBe(second);
  });

  it("ignores results after the dialog closed", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const closed = transition(loading, { type: "close" });
    expect(transition(closed, { type: "loaded", token: 1, access: access("a") })).toBe(closed);
  });

  it("keeps the list visible while a change runs and returns to ready with the new list", () => {
    const submitting = transition(ready(1), { type: "submit", token: 2, request: remove });
    expect(submitting).toMatchObject({ phase: "submitting", token: 2, request: remove });
    expect(shareAccess(submitting)).not.toBeNull();
    expect(isShareBusy(submitting)).toBe(true);
    const done = transition(submitting, { type: "submitted", token: 2, access: access("restricted") });
    expect(done).toMatchObject({ phase: "ready", token: 2 });
    expect(shareAccess(done)?.restricted).toBe(true);
  });

  it("refuses to submit while another change is running or nothing is loaded", () => {
    const submitting = transition(ready(), { type: "submit", token: 2, request: remove });
    expect(transition(submitting, { type: "submit", token: 3, request: remove })).toBe(submitting);
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    expect(transition(loading, { type: "submit", token: 2, request: remove })).toBe(loading);
    expect(transition(CLOSED_SHARE_STATE, { type: "submit", token: 2, request: remove })).toBe(CLOSED_SHARE_STATE);
  });

  it("fails a load with nothing to show and retries it as a load", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const failed = transition(loading, { type: "failed", token: 1, error: { code: "relay_unavailable" } });
    expect(failed).toMatchObject({ phase: "failed", access: null, retry: null, error: { code: "relay_unavailable" } });
    expect(shareAccess(failed)).toBeNull();
    expect(transition(failed, { type: "retry", token: 2 })).toEqual({ phase: "loading", target, token: 2 });
  });

  it("fails a change with the old list kept and retries the same change", () => {
    const submitting = transition(ready(1), { type: "submit", token: 2, request: remove });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "not_permitted" } });
    expect(failed).toMatchObject({ phase: "failed", retry: remove });
    expect(shareAccess(failed)).not.toBeNull();
    const retried = transition(failed, { type: "retry", token: 3 });
    expect(retried).toMatchObject({ phase: "submitting", token: 3, request: remove });
  });

  it("lets a failed change be dismissed or replaced by another change", () => {
    const failed = transition(transition(ready(1), { type: "submit", token: 2, request: remove }), {
      type: "failed",
      token: 2,
      error: { code: "failed" },
    });
    expect(transition(failed, { type: "dismissError" }).phase).toBe("ready");
    expect(transition(failed, { type: "submit", token: 3, request: { kind: "stopSharing" } })).toMatchObject({
      phase: "submitting",
      request: { kind: "stopSharing" },
    });
  });

  it("cannot dismiss a failed first load or retry from a phase that did not fail", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const failed = transition(loading, { type: "failed", token: 1, error: { code: "failed" } });
    expect(transition(failed, { type: "dismissError" })).toBe(failed);
    expect(transition(failed, { type: "submit", token: 2, request: remove })).toBe(failed);
    expect(transition(ready(), { type: "retry", token: 2 })).toEqual(ready());
  });

  it("reads the summary of a private scope before the Share action is active", () => {
    const loading = transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 });
    const summarizing = transition(loading, { type: "loaded", token: 1, access: privateAccess() });
    expect(summarizing.phase).toBe("summarizing");
    expect(isShareBusy(summarizing)).toBe(true);
    expect(transition(summarizing, { type: "submit", token: 2, request: share })).toBe(summarizing);
    expect(transition(summarizing, { type: "summarized", token: 9, summary })).toBe(summarizing);
    const shown = transition(summarizing, { type: "summarized", token: 1, summary });
    expect(shown.phase).toBe("summary");
    expect(shareSummaryOf(shown)).toEqual(summary);
    const sharing = transition(shown, { type: "submit", token: 2, request: share });
    expect(sharing).toMatchObject({ phase: "submitting", summary });
    expect(transition(sharing, { type: "submitted", token: 2, access: access("a") }).phase).toBe("ready");
  });

  it("shows a failed summary in place and loads again on retry", () => {
    const summarizing = transition(transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 }), {
      type: "loaded",
      token: 1,
      access: privateAccess(),
    });
    const failed = transition(summarizing, { type: "failed", token: 1, error: { code: "failed" } });
    expect(failed).toMatchObject({ phase: "failed", retry: null, summary: null });
    expect(shareAccess(failed)).not.toBeNull();
    expect(transition(failed, { type: "submit", token: 2, request: share })).toBe(failed);
    expect(transition(failed, { type: "dismissError" })).toBe(failed);
    expect(transition(failed, { type: "retry", token: 2 }).phase).toBe("loading");
  });

  it("keeps the summary on screen when the first share fails and can dismiss back to it", () => {
    const shown = transition(
      transition(transition(CLOSED_SHARE_STATE, { type: "open", target, token: 1 }), { type: "loaded", token: 1, access: privateAccess() }),
      { type: "summarized", token: 1, summary },
    );
    const failed = transition(transition(shown, { type: "submit", token: 2, request: share }), {
      type: "failed",
      token: 2,
      error: { code: "not_shareable" },
    });
    expect(shareSummaryOf(failed)).toEqual(summary);
    expect(failed).toMatchObject({ retry: share });
    expect(transition(failed, { type: "dismissError" })).toMatchObject({ phase: "summary", summary });
  });

  it("returns to the summary when a change leaves the scope private again", () => {
    const submitting = transition(ready(1), { type: "submit", token: 2, request: { kind: "stopSharing" } });
    expect(transition(submitting, { type: "submitted", token: 2, access: privateAccess() }).phase).toBe("summarizing");
  });

  it("retries only the reload when the command already succeeded", () => {
    const submitting = transition(ready(1), { type: "submit", token: 2, request: { kind: "stopSharing" } });
    const failed = transition(submitting, { type: "failed", token: 2, error: { code: "relay_unavailable" }, retry: { kind: "reload" } });
    expect(failed).toMatchObject({ phase: "failed", retry: { kind: "reload" } });
    expect(transition(failed, { type: "retry", token: 3 })).toMatchObject({ phase: "submitting", request: { kind: "reload" } });
  });

  it("notes that an ownership offer was sent and clears the note on the next change", () => {
    const submitting = transition(ready(1), { type: "submit", token: 2, request: { kind: "transferOwnership", personKey: "k" } });
    const done = transition(submitting, { type: "submitted", token: 2, access: access("a") });
    expect(shareNotice(done)).toEqual({ kind: "ownershipOffered", personKey: "k" });
    expect(shareNotice(transition(done, { type: "refreshed", token: 2, access: access("a") }))).not.toBeNull();
    expect(shareNotice(transition(done, { type: "submit", token: 3, request: remove }))).toBeNull();
  });

  it("refreshes a ready list quietly and drops a refresh that started before a change", () => {
    const refreshed = transition(ready(1, access("a")), { type: "refreshed", token: 1, access: access("restricted") });
    expect(shareAccess(refreshed)?.restricted).toBe(true);
    const submitting = transition(ready(1), { type: "submit", token: 2, request: remove });
    expect(transition(submitting, { type: "refreshed", token: 1, access: access("restricted") })).toBe(submitting);
    const stale = ready(2);
    expect(transition(stale, { type: "refreshed", token: 1, access: access("restricted") })).toBe(stale);
  });
});



describe("closed child space founding", () => {
  const closedAccess: ScopeAccess = { ...privateAccess(), childSpacesOpen: false };

  it("explains instead of offering the choice for a scope inside a shared space", () => {
    expect(foundingChoice(insideFoundable, closedAccess)).toEqual({ kind: "closed" });
    expect(foundingChoice(insideBlocked, closedAccess)).toEqual({ kind: "closed" });
    expect(foundingChoice(insideFoundable, null)).toEqual({ kind: "closed" });
    expect(foundingChoice(target, closedAccess)).toEqual({ kind: "none" });
  });

  it("refuses to share or to choose while founding is closed", () => {
    const shown = summaryOf(insideFoundable, closedAccess);
    expect(transition(shown, { type: "submit", token: 2, request: share })).toBe(shown);
    expect(transition(shown, { type: "submit", token: 2, request: shareRestricted })).toBe(shown);
    expect(transition(shown, { type: "chooseMembership", token: 1, membership: "restricted" })).toBe(shown);
  });

  it("still shares a top-level scope", () => {
    expect(transition(summaryOf(target, closedAccess), { type: "submit", token: 2, request: share }).phase).toBe("submitting");
  });

  it("offers the choice again once the backend opens founding", () => {
    expect(foundingChoice(insideFoundable, { ...closedAccess, childSpacesOpen: true })).toEqual({ kind: "choose", parentTitle: "Garden" });
  });
});

describe("membership of a scope founded inside a shared space", () => {
  it("offers the choice only to a parent's owner on the anchoring device", () => {
    expect(foundingChoice(target, privateAccess())).toEqual({ kind: "none" });
    expect(foundingChoice({ ...target, parent: null }, privateAccess())).toEqual({ kind: "none" });
    expect(foundingChoice(insideFoundable, privateAccess())).toEqual({ kind: "choose", parentTitle: "Garden" });
    expect(foundingChoice(insideBlocked, privateAccess())).toEqual({ kind: "blocked", parentTitle: "Garden" });
  });

  it("starts as everyone in the parent and keeps the choice while the summary shows", () => {
    const shown = summaryOf(insideFoundable);
    expect(shareMembership(shown)).toBe("inherit");
    const chosen = transition(shown, { type: "chooseMembership", token: 1, membership: "restricted" });
    expect(shareMembership(chosen)).toBe("restricted");
    const refreshed = transition(chosen, { type: "refreshed", token: 1, access: privateAccess() });
    expect(shareMembership(refreshed)).toBe("restricted");
  });

  it("ignores a choice with a stale token, outside the summary, or where none is on offer", () => {
    const shown = summaryOf(insideFoundable);
    expect(transition(shown, { type: "chooseMembership", token: 9, membership: "restricted" })).toBe(shown);
    expect(transition(ready(), { type: "chooseMembership", token: 1, membership: "restricted" }).phase).toBe("ready");
    const top = summaryOf(target);
    expect(transition(top, { type: "chooseMembership", token: 1, membership: "restricted" })).toBe(top);
    const blocked = summaryOf(insideBlocked);
    expect(transition(blocked, { type: "chooseMembership", token: 1, membership: "restricted" })).toBe(blocked);
  });

  it("founds a restricted child only where the choice is on offer", () => {
    expect(transition(summaryOf(insideFoundable), { type: "submit", token: 2, request: shareRestricted })).toMatchObject({
      phase: "submitting",
      request: shareRestricted,
    });
    const top = summaryOf(target);
    expect(transition(top, { type: "submit", token: 2, request: shareRestricted })).toBe(top);
  });

  it("refuses to share from a device that cannot found the child", () => {
    const blocked = summaryOf(insideBlocked);
    expect(transition(blocked, { type: "submit", token: 2, request: share })).toBe(blocked);
    expect(transition(blocked, { type: "submit", token: 2, request: shareRestricted })).toBe(blocked);
  });

  it("returns to the summary with the restricted choice after a failed founding", () => {
    const failed = transition(transition(summaryOf(insideFoundable), { type: "submit", token: 2, request: shareRestricted }), {
      type: "failed",
      token: 2,
      error: { code: "not_permitted" },
    });
    expect(failed).toMatchObject({ phase: "failed", retry: shareRestricted });
    expect(transition(failed, { type: "dismissError" })).toMatchObject({ phase: "summary", membership: "restricted" });
  });
});
