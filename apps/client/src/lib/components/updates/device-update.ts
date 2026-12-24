/**
 * The steps that update Ganbaru on another of the user's devices. Ganbaru cannot see how that device installed the
 * app, so a desktop's steps offer each Linux package manager's command as a choice, and every device starts from its
 * own Updates panel, which knows its install.
 */

/** The kind of enrolled device the steps are for. */
export type DeviceUpdateKind = "desktop" | "phone";

/** A Linux package manager whose terminal command updates a desktop install. */
export type DevicePackageManager = "apt" | "dnf" | "zypper" | "aur-yay" | "aur-paru";

/**
 * The package managers in the order the download guide lists their distributions. The commands match the ones the
 * desktop app offers to copy for its own install; a test checks them against that source.
 */
export const DEVICE_PACKAGE_COMMANDS: Readonly<Record<DevicePackageManager, string>> = {
  apt: "sudo apt update && sudo apt install ganbaru",
  dnf: "sudo dnf upgrade ganbaru",
  zypper: "sudo zypper refresh && sudo zypper update ganbaru",
  "aur-yay": "yay -Syu ganbaru-bin",
  "aur-paru": "paru -Syu ganbaru-bin",
};

/** The package managers in tab order. */
export const DEVICE_PACKAGE_MANAGERS = Object.keys(DEVICE_PACKAGE_COMMANDS) as DevicePackageManager[];

/** What one step asks for, which names its localized sentence. */
export type DeviceUpdateStepId = "openPanel" | "packageCommand" | "downloadApk" | "checkVersion";

/** One step of a device update, with its command or link when it has one. */
export type DeviceUpdateStep =
  | { readonly id: "openPanel" | "checkVersion" }
  | { readonly id: "packageCommand"; readonly command: string }
  | { readonly id: "downloadApk"; readonly url: string | null };

/**
 * Lists the steps that update an enrolled device.
 *
 * @param kind The kind of device.
 * @param packageManager The package manager whose command a desktop's steps show.
 * @param releaseUrl The page of the release the device should run, or null when none is known.
 */
export function deviceUpdateSteps(
  kind: DeviceUpdateKind,
  packageManager: DevicePackageManager,
  releaseUrl: string | null,
): DeviceUpdateStep[] {
  const fallback: DeviceUpdateStep =
    kind === "desktop"
      ? { id: "packageCommand", command: DEVICE_PACKAGE_COMMANDS[packageManager] }
      : { id: "downloadApk", url: releaseUrl };
  return [{ id: "openPanel" }, fallback, { id: "checkVersion" }];
}
