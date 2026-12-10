import type { SyncDeviceRef } from "$lib/api/sync";
import type { LocalRootBinding, MusicLocalRootDevices } from "$lib/music/library/contracts";
import type { MusicSourceLocalGroups, MusicSourceOtherDevice } from "$lib/music/sources/browser";
import type { DeviceNames } from "$lib/sync/device-names.svelte";

/** Localized labels of the local music groups. */
export interface MusicSourceDeviceLabels {
  /** Label of this device's group, given this device's name or null when it has none. */
  thisDevice: (name: string | null) => string;
  /** Label of another device's group, given that device's name or null when this device does not know it. */
  otherDevice: (name: string | null) => string;
}

/** The name a device shows: the name the user gave it, else its enrolled label. */
function givenName(device: SyncDeviceRef, names: DeviceNames): string | null {
  return names[device.deviceId] ?? device.deviceLabel;
}

/**
 * Groups local music by device for Sources. This device's roots come from its own folder bindings, which are current
 * before the replicated links catch up, so a root with a folder chosen here, even a missing one, lists under it. Other
 * devices come from the replicated links.
 *
 * @param bindings This device's folder bindings.
 * @param rootDevices This device and the replicated links of every device, or null before they load.
 * @param systemName The operating system's name for this device, used while the user gave it no name.
 * @param labels Localized group labels.
 * @param names Names the user gave their devices.
 */
export function musicSourceLocalGroups(
  bindings: readonly LocalRootBinding[],
  rootDevices: MusicLocalRootDevices | null,
  systemName: string | null,
  labels: MusicSourceDeviceLabels,
  names: DeviceNames,
): MusicSourceLocalGroups {
  const ownName = (rootDevices ? givenName(rootDevices.thisDevice, names) : null) ?? systemName;
  const others = new Map<string, MusicSourceOtherDevice & { rootIds: Set<string> }>();
  for (const link of rootDevices?.links ?? []) {
    if (link.device.ownDevice || link.device.deviceId === rootDevices?.thisDevice.deviceId) continue;
    let device = others.get(link.device.deviceId);
    if (!device) {
      device = {
        deviceId: link.device.deviceId,
        name: labels.otherDevice(givenName(link.device, names)),
        rootIds: new Set(),
      };
      others.set(device.deviceId, device);
    }
    device.rootIds.add(link.rootId);
  }
  return {
    thisDevice: {
      name: labels.thisDevice(ownName),
      rootIds: new Set(bindings.flatMap((binding) => binding.status === "unbound" ? [] : [binding.rootId])),
    },
    otherDevices: [...others.values()],
  };
}
