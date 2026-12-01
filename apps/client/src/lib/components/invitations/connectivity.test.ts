import { describe, expect, it } from "vitest";
import { RELAY_UNNAMED_REASONS, type ScopeRelay } from "$lib/api/collaboration";
import { SYNC_RELAY_PROBLEMS, type SyncAuthorityDevice } from "$lib/api/sync";
import { connectivityLine } from "./connectivity";

function authority(...devices: Pick<SyncAuthorityDevice, "kind" | "removedRevision">[]) {
  return { devices: devices as SyncAuthorityDevice[] };
}

const DESKTOP = { kind: "desktop", removedRevision: null } as const;
const SERVER = { kind: "server", removedRevision: null } as const;
const DEVICES = authority(DESKTOP);

function line(relay: ScopeRelay, isOwner = true, devices: ReturnType<typeof authority> | null = DEVICES) {
  return connectivityLine({ relay, lapsed: [] }, isOwner, devices);
}

describe("connectivityLine", () => {
  it("is hidden for an item that is not shared", () => {
    expect(connectivityLine(undefined, true, DEVICES)).toBeNull();
  });

  it("says changes travel through the server, also before this run used it", () => {
    for (const kind of ["carried", "unknown"] as const) {
      expect(line({ kind })).toEqual({ kind: "server", own: true });
      expect(line({ kind }, false)).toEqual({ kind: "server", own: false });
    }
  });

  it("offers the setup to the owner only", () => {
    expect(line({ kind: "none" })).toEqual({ kind: "direct", canSetUp: true });
    expect(line({ kind: "none" }, false)).toEqual({ kind: "direct", canSetUp: false });
  });

  it("is hidden from an owner whose devices are unread or include an always-on server", () => {
    expect(line({ kind: "none" }, true, null)).toBeNull();
    expect(line({ kind: "none" }, true, authority(DESKTOP, SERVER))).toBeNull();
  });

  it("ignores a removed server and the viewer's own server on another person's item", () => {
    expect(line({ kind: "none" }, true, authority(DESKTOP, { kind: "server", removedRevision: 7 }))).toEqual({ kind: "direct", canSetUp: true });
    expect(line({ kind: "none" }, false, authority(DESKTOP, SERVER))).toEqual({ kind: "direct", canSetUp: false });
  });

  it("tells a server that does not answer from one that stopped, for every problem", () => {
    for (const problem of SYNC_RELAY_PROBLEMS) {
      const expected = problem === "unreachable" || problem === "busy" ? "unreachable" : "stopped";
      expect(line({ kind: "failing", problem })).toEqual({ kind: "stalled", problem: expected, own: true });
      expect(line({ kind: "failing", problem }, false)).toEqual({ kind: "stalled", problem: expected, own: false });
    }
  });

  it("says why the owner's server did not take the item", () => {
    for (const reason of RELAY_UNNAMED_REASONS) {
      const expected = reason === "unreachable" ? { kind: "stalled", problem: "unreachable", own: true } : { kind: "refused", reason };
      expect(line({ kind: "unnamed", reason })).toEqual(expected);
      expect(line({ kind: "unnamed", reason }, false)).toEqual({ kind: "direct", canSetUp: false });
    }
  });
});
