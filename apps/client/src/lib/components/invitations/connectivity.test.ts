import { describe, expect, it } from "vitest";
import { RELAY_UNNAMED_REASONS, type ScopeRelay } from "$lib/api/collaboration";
import { SYNC_RELAY_PROBLEMS, type SyncAuthorityDevice } from "$lib/api/sync";
import { connectivityLine, retryOutcome, type ConnectivityViewer } from "./connectivity";

function authority(...devices: Pick<SyncAuthorityDevice, "kind" | "removedRevision">[]) {
  return { devices: devices as SyncAuthorityDevice[] };
}

const DESKTOP = { kind: "desktop", removedRevision: null } as const;
const SERVER = { kind: "server", removedRevision: null } as const;
const OWNER: ConnectivityViewer = { isOwner: true, authority: authority(DESKTOP), paused: false, desktop: true };

const NONE: ScopeRelay = { kind: "none", ownServer: false };
const CARRIED: ScopeRelay = { kind: "carried", passAtMs: 1 };

function line(relay: ScopeRelay, viewer: Partial<ConnectivityViewer> = {}) {
  return connectivityLine({ relay, lapsed: [] }, { ...OWNER, ...viewer });
}

const failing = (passAtMs: number): ScopeRelay => ({ kind: "failing", problem: "unreachable", passAtMs });

describe("connectivityLine", () => {
  it("is hidden for an item that is not shared", () => {
    expect(connectivityLine(undefined, OWNER)).toBeNull();
  });

  it("says changes travel through the server only after this run used it", () => {
    expect(line(CARRIED)).toEqual({ kind: "server", own: true });
    expect(line(CARRIED, { isOwner: false })).toEqual({ kind: "server", own: false });
    expect(line({ kind: "unknown" })).toEqual({ kind: "unknown" });
    expect(line(CARRIED, { paused: null })).toEqual({ kind: "unknown" });
  });

  it("says sync is paused whatever the last pass found of the server", () => {
    const relays: ScopeRelay[] = [CARRIED, { kind: "unknown" }, failing(1), { kind: "unnamed", reason: "failed" }];
    for (const relay of relays) expect(line(relay, { paused: true })).toEqual({ kind: "paused" });
    expect(line(NONE, { paused: true })).toEqual({ kind: "direct", canSetUp: true });
  });

  it("offers the setup to an owner without a server, on a computer", () => {
    expect(line(NONE)).toEqual({ kind: "direct", canSetUp: true });
    expect(line(NONE, { isOwner: false })).toEqual({ kind: "direct", canSetUp: false });
    expect(line(NONE, { desktop: false })).toEqual({ kind: "direct", canSetUp: false });
  });

  it("never offers the setup to an owner whose devices already use a server", () => {
    for (const devices of [null, authority(DESKTOP)]) {
      expect(line({ kind: "none", ownServer: true }, { authority: devices })).toEqual({ kind: "direct", canSetUp: false });
    }
  });

  it("is hidden from an owner whose devices are unread or include an always-on server", () => {
    expect(line(NONE, { authority: null })).toBeNull();
    expect(line(NONE, { authority: authority(DESKTOP, SERVER) })).toBeNull();
  });

  it("ignores a removed server and the viewer's own server on another person's item", () => {
    expect(line(NONE, { authority: authority(DESKTOP, { kind: "server", removedRevision: 7 }) })).toEqual({ kind: "direct", canSetUp: true });
    expect(line(NONE, { isOwner: false, authority: authority(DESKTOP, SERVER) })).toEqual({ kind: "direct", canSetUp: false });
  });

  it("says the exchange stopped only for a problem that always stops it", () => {
    const stopped = SYNC_RELAY_PROBLEMS.filter((problem) => {
      const shown = line({ kind: "failing", problem, passAtMs: 1 });
      return shown?.kind === "stalled" && shown.problem === "stopped";
    });
    expect(stopped).toEqual([
      "incompatible",
      "notClaimed",
      "alreadyClaimed",
      "setupCodeRefused",
      "accessRefused",
      "writerLimit",
      "claimLimit",
      "mailboxFull",
      "noKeys",
      "epochUnsettled",
      "gap",
      "trimmed",
      "fork",
      "failed",
    ]);
    expect(line({ kind: "failing", problem: "assetRefused", passAtMs: 1 }, { isOwner: false })).toEqual({ kind: "stalled", problem: "partial", own: false });
  });

  it("tells a busy server from one that does not answer", () => {
    for (const problem of ["busy", "unreachable"] as const) {
      expect(line({ kind: "failing", problem, passAtMs: 1 })).toEqual({ kind: "stalled", problem, own: true });
      expect(line({ kind: "unnamed", reason: problem })).toEqual({ kind: "stalled", problem, own: true });
    }
  });

  it("says why the owner's server did not take the item, with the review on a computer", () => {
    for (const reason of RELAY_UNNAMED_REASONS) {
      expect(line({ kind: "unnamed", reason }, { isOwner: false })).toEqual({ kind: "direct", canSetUp: false });
      if (reason === "unreachable" || reason === "busy") continue;
      for (const desktop of [true, false]) {
        expect(line({ kind: "unnamed", reason }, { desktop })).toEqual({ kind: "refused", reason, canReview: desktop });
      }
    }
  });
});

describe("retryOutcome", () => {
  it("waits until a pass reports", () => {
    expect(retryOutcome(failing(1), failing(1))).toBeNull();
    expect(retryOutcome({ kind: "unnamed", reason: "claimLimit" }, { kind: "unnamed", reason: "claimLimit" })).toBeNull();
    expect(retryOutcome(failing(1), { kind: "unknown" })).toBeNull();
    expect(retryOutcome(failing(1), undefined)).toBeNull();
  });

  it("fails when the pass that reported failed too", () => {
    expect(retryOutcome(failing(1), failing(2))).toBe(false);
    expect(retryOutcome({ kind: "unnamed", reason: "busy" }, { kind: "unnamed", reason: "failed" })).toBe(false);
  });

  it("succeeds once the server carries the item or none is due", () => {
    expect(retryOutcome(failing(1), { kind: "carried", passAtMs: 2 })).toBe(true);
    expect(retryOutcome({ kind: "unnamed", reason: "failed" }, NONE)).toBe(true);
  });
});
