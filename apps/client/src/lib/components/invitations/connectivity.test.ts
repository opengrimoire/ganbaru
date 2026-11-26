import { describe, expect, it } from "vitest";
import type { SyncAuthorityDevice, SyncRelayDelivery } from "$lib/api/sync";
import { hasAlwaysOnDevice } from "./connectivity";

function device(kind: SyncAuthorityDevice["kind"], removedRevision: number | null = null): Pick<SyncAuthorityDevice, "kind" | "removedRevision"> {
  return { kind, removedRevision };
}

const RELAY = {} as SyncRelayDelivery;

function authority(...devices: Pick<SyncAuthorityDevice, "kind" | "removedRevision">[]) {
  return { devices: devices as SyncAuthorityDevice[] };
}

describe("hasAlwaysOnDevice", () => {
  it("is unknown until the status and the authorization state have loaded", () => {
    expect(hasAlwaysOnDevice(null, authority())).toBeNull();
    expect(hasAlwaysOnDevice({ relay: null }, null)).toBeNull();
  });

  it("is true while a relay carries the changes", () => {
    expect(hasAlwaysOnDevice({ relay: RELAY }, authority(device("desktop")))).toBe(true);
  });

  it("is true with an enrolled server device", () => {
    expect(hasAlwaysOnDevice({ relay: null }, authority(device("desktop"), device("server")))).toBe(true);
  });

  it("ignores a removed server device", () => {
    expect(hasAlwaysOnDevice({ relay: null }, authority(device("desktop"), device("server", 7)))).toBe(false);
  });

  it("is false with only desktops and phones", () => {
    expect(hasAlwaysOnDevice({ relay: null }, authority(device("desktop"), device("mobile")))).toBe(false);
  });
});
