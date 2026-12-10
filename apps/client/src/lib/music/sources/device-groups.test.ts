import { describe, expect, it } from "vitest";
import type { SyncAuthorityDevice, SyncDeviceRef } from "$lib/api/sync";
import type { LocalRootBinding, MusicLocalRootDevices } from "$lib/music/library/contracts";
import { musicSourceLocalGroups, type MusicSourceDeviceLabels } from "./device-groups";

const LABELS: MusicSourceDeviceLabels = {
  thisDevice: (name) => name ? `Local music on ${name} (this device)` : "Local music on this device",
  thisDevicePath: (name) => name ? `Local music on ${name}` : "Local music on this device",
  otherDevice: (name) => name ? `Local music on ${name}` : "Local music on another device",
};

const OWN: SyncDeviceRef = { deviceId: "own", deviceLabel: null, ownDevice: true };

function rootDevices(links: MusicLocalRootDevices["links"], thisDevice = OWN): MusicLocalRootDevices {
  return { thisDevice, links };
}

function other(deviceId: string, deviceLabel: string | null = null): SyncDeviceRef {
  return { deviceId, deviceLabel, ownDevice: false };
}

function member(device: SyncDeviceRef, patch: Partial<SyncAuthorityDevice> = {}): SyncAuthorityDevice {
  return { device, kind: "mobile", role: "member", enrolledRevision: 1, removedRevision: null, quarantined: false, anchor: false, ...patch };
}

describe("music source device groups", () => {
  it("takes this device's roots from its own bindings, a missing folder included", () => {
    const bindings: LocalRootBinding[] = [
      { rootId: "a", folderPath: "/music", status: "available" },
      { rootId: "b", folderPath: "/gone", status: "missing" },
      { rootId: "c", folderPath: null, status: "unbound" },
    ];
    const groups = musicSourceLocalGroups(bindings, rootDevices([]), null, null, LABELS, {});

    expect([...groups.thisDevice.rootIds]).toEqual(["a", "b"]);
    expect(groups.otherDevices).toEqual([]);
  });

  it("names this device by the name the user gave it, then its label, then the system name", () => {
    expect(musicSourceLocalGroups([], rootDevices([]), null, "victor-pc", LABELS, { own: "Desk" }).thisDevice.name)
      .toBe("Local music on Desk (this device)");
    expect(musicSourceLocalGroups([], rootDevices([], { ...OWN, deviceLabel: "Laptop" }), null, "victor-pc", LABELS, {}).thisDevice.name)
      .toBe("Local music on Laptop (this device)");
    expect(musicSourceLocalGroups([], null, null, "victor-pc", LABELS, {}).thisDevice.name)
      .toBe("Local music on victor-pc (this device)");
    expect(musicSourceLocalGroups([], null, null, null, LABELS, {}).thisDevice.name).toBe("Local music on this device");
  });

  it("leaves \"(this device)\" out of the name the path at the top shows", () => {
    expect(musicSourceLocalGroups([], rootDevices([]), null, "victor-pc", LABELS, { own: "Desk" }).thisDevice.pathName)
      .toBe("Local music on Desk");
  });

  it("groups the links of other devices by device and skips this device's own links", () => {
    const groups = musicSourceLocalGroups([], rootDevices([
      { rootId: "a", device: OWN },
      { rootId: "a", device: other("phone", "Phone") },
      { rootId: "b", device: other("phone", "Phone") },
      { rootId: "b", device: other("tablet") },
    ]), null, null, LABELS, { tablet: "Tab" });

    expect(groups.otherDevices.map((device) => [device.deviceId, device.name, [...device.rootIds]])).toEqual([
      ["phone", "Local music on Phone", ["a", "b"]],
      ["tablet", "Local music on Tab", ["b"]],
    ]);
  });

  it("labels another device this device knows no name for", () => {
    const groups = musicSourceLocalGroups([], rootDevices([{ rootId: "a", device: other("unknown") }]), null, null, LABELS, {});

    expect(groups.otherDevices[0]?.name).toBe("Local music on another device");
  });

  it("lists every other desktop and phone of the vault, even one that links no folder", () => {
    const groups = musicSourceLocalGroups([], rootDevices([{ rootId: "a", device: other("desk", "Desk") }]), [
      member(OWN, { kind: "desktop" }),
      member(other("desk", "Desk"), { kind: "desktop" }),
      member(other("phone", "Phone")),
    ], null, LABELS, {});

    expect(groups.otherDevices.map((device) => [device.deviceId, [...device.rootIds]])).toEqual([
      ["desk", ["a"]],
      ["phone", []],
    ]);
  });

  it("leaves out a removed device and a server, even with links", () => {
    const groups = musicSourceLocalGroups([], rootDevices([
      { rootId: "a", device: other("old") },
      { rootId: "b", device: other("anchor") },
    ]), [
      member(other("old"), { removedRevision: 4 }),
      member(other("anchor"), { kind: "server", anchor: true }),
    ], null, LABELS, {});

    expect(groups.otherDevices).toEqual([]);
  });
});
