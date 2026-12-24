import { describe, expect, it } from "vitest";
import { networkAccessOpen, syncHalt, type SyncHaltInput } from "./halt";

const running: SyncHaltInput = { syncing: true, paused: false, networkAccess: "granted", hasServer: false };

describe("syncHalt", () => {
  it("runs while the vault syncs with access granted", () => {
    expect(syncHalt(running)).toBeNull();
  });

  it("never halts a vault that syncs with nothing", () => {
    expect(syncHalt({ ...running, syncing: false, paused: true, networkAccess: "authorizationRequired" })).toBeNull();
  });

  it("reports a pause before closed network access", () => {
    expect(syncHalt({ ...running, paused: true, networkAccess: "authorizationRequired" })).toBe("paused");
  });

  it("halts when the network is closed and no server carries the changes", () => {
    expect(syncHalt({ ...running, networkAccess: "authorizationRequired" })).toBe("networkClosed");
    expect(syncHalt({ ...running, networkAccess: "networkConfirmationRequired" })).toBe("networkClosed");
  });

  it("keeps running through a server when the network is closed", () => {
    expect(syncHalt({ ...running, networkAccess: "authorizationRequired", hasServer: true })).toBeNull();
  });

  it("treats a platform without network access reports as open", () => {
    expect(syncHalt({ ...running, networkAccess: null })).toBeNull();
    expect(networkAccessOpen("notRequired")).toBe(true);
    expect(networkAccessOpen("manualActionRequired")).toBe(false);
  });
});
