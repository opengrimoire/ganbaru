import type { ProviderInstanceId, ProviderInstanceRead, ProviderUpdateRead, ProviderUpdateRunRead } from "$lib/chat/contracts";
import type { SyncBuildPlatform, SyncDeviceRef, SyncPeerBuilds, SyncVersionProblems } from "$lib/api/sync";
import { providersInPickerOrder } from "$lib/chat/composer/model-picker-model";
import type { UpdateStatus } from "$lib/stores/updates.svelte";
import { compareVersions, parseVersion } from "$lib/utils/semver";
import type { ServerRole } from "$lib/sync/server-update";

/** A provider CLI update paired with the configuration it belongs to. */
export interface CliUpdateEntry {
  provider: ProviderInstanceRead;
  update: ProviderUpdateRead;
}

/**
 * Whether the app update belongs in the updates panel: from the moment a release is found until
 * the app restarts into it.
 *
 * @param status The app updater's current state.
 */
export function appUpdatePending(status: UpdateStatus): boolean {
  return status === "available" || status === "downloading" || status === "installed";
}

/**
 * Pairs each CLI update with its provider configuration, in model picker order, dropping updates
 * whose configuration no longer exists.
 *
 * @param updates Updates from the latest provider check.
 * @param providers Configured provider instances.
 * @param nowMs Current instant, which decides plan-limit readiness in the order.
 */
export function cliUpdateEntries(
  updates: readonly ProviderUpdateRead[],
  providers: readonly ProviderInstanceRead[],
  nowMs: number,
): CliUpdateEntry[] {
  const byInstance = new Map(updates.map((update) => [update.instanceId, update]));
  return providersInPickerOrder(providers, nowMs).flatMap((provider) => {
    const update = byInstance.get(provider.configuration.instanceId);
    return update ? [{ provider, update }] : [];
  });
}

/** How a CLI update row names its program: the CLI product, then the instance label when the person chose one. */
export interface CliUpdateName {
  /** The CLI product, such as `Claude Code`. */
  product: string;
  /** The instance label, or null when it only repeats the product or the company behind its models. */
  instance: string | null;
}

/**
 * Names a CLI update row by the program being updated. Default labels repeat the family name, or the company that
 * older defaults used, so only a label the person wrote is shown next to the product.
 *
 * @param productName The family's display name, which names its CLI product.
 * @param label The instance label the person can edit.
 * @param companyName The company behind the family's models, such as `Anthropic` for Claude Code.
 */
export function cliUpdateName(productName: string, label: string, companyName: string): CliUpdateName {
  const trimmed = label.trim();
  const same = (other: string) => trimmed.localeCompare(other, undefined, { sensitivity: "accent" }) === 0;
  const redundant = trimmed.length === 0 || same(productName) || same(companyName);
  return { product: productName, instance: redundant ? null : trimmed };
}

/**
 * The provider instances whose CLI update Ganbaru can run itself, in panel order.
 *
 * @param entries The CLI updates the panel lists.
 */
export function runnableCliUpdates(entries: readonly CliUpdateEntry[]): ProviderInstanceId[] {
  return entries.filter((entry) => entry.update.runsInApp).map((entry) => entry.update.instanceId);
}

/**
 * How one CLI update ended. A probe that fails after the update succeeded leaves the update finished, so it never
 * reads as an update failure.
 */
export type CliUpdateOutcome =
  | { readonly phase: "updated" }
  | { readonly phase: "updated-unprobed"; readonly error: unknown }
  | { readonly phase: "update-failed"; readonly output: string | null };

/**
 * Runs a CLI update, then probes the provider so its new version shows.
 *
 * @param run Runs the update command; rejects when the command could not start.
 * @param probe Reads the provider again after a successful update.
 * @returns How the update ended.
 */
export async function runCliUpdateSteps(
  run: () => Promise<ProviderUpdateRunRead>,
  probe: () => Promise<unknown>,
): Promise<CliUpdateOutcome> {
  let result: ProviderUpdateRunRead;
  try {
    result = await run();
  } catch (error: unknown) {
    console.error("Failed to update the provider CLI:", error);
    return { phase: "update-failed", output: null };
  }
  if (!result.successful) return { phase: "update-failed", output: result.output };
  try {
    await probe();
  } catch (error: unknown) {
    console.error("Failed to probe the provider after its CLI update:", error);
    return { phase: "updated-unprobed", error };
  }
  return { phase: "updated" };
}

/**
 * Whether the panel offers one action that applies every update, which pays off once at least two updates can run
 * without a terminal.
 *
 * @param appSelfUpdate Whether the app update installs itself from the panel.
 * @param runnableCliCount How many CLI updates Ganbaru can run itself.
 */
export function offersUpdateAll(appSelfUpdate: boolean, runnableCliCount: number): boolean {
  return runnableCliCount + (appSelfUpdate ? 1 : 0) >= 2;
}

/** Who a sync version gap asks to update: nobody, this device, or only another side such as a device or server. */
export type SyncUpdateNeed = "none" | "this-device" | "elsewhere";

/**
 * Reads who needs an update from the sync version projection, this device first since only its update is in reach.
 * A linked device or server that runs a newer build also means this device needs an update, even while both still
 * sync.
 *
 * @param versions The version problems the sync service reported.
 * @param newerPeer Whether one of the user's own devices or servers runs a newer build than this device.
 */
export function syncUpdateNeed(versions: SyncVersionProblems, newerPeer = false): SyncUpdateNeed {
  if (versions.thisDevice.length > 0 || newerPeer) return "this-device";
  const elsewhere = versions.olderDevices.length > 0 || versions.serverNeedsUpdate || versions.relayNeedsUpdate;
  return elsewhere ? "elsewhere" : "none";
}

/**
 * Whether a sync version gap should start an update check: once when this device starts needing an update, and only
 * while no check or install is under way or already found a release.
 *
 * @param previous The need seen before this change.
 * @param next The current need.
 * @param status The app updater's current state.
 */
export function syncGapStartsUpdateCheck(previous: SyncUpdateNeed, next: SyncUpdateNeed, status: UpdateStatus): boolean {
  if (next !== "this-device" || previous === "this-device") return false;
  return status === "idle" || status === "current" || status === "error";
}

/** How long a device can go unseen before the panel says when it last saw the device's version. */
export const STALE_BUILD_AFTER_MS = 14 * 24 * 60 * 60 * 1_000;

/** The icon kind of a released platform. */
function deviceKind(platform: SyncBuildPlatform): OtherDeviceKind {
  if (platform === "android") return "phone";
  if (platform === "server") return "server";
  return "desktop";
}

/** Platforms whose builds ship in the same releases as this app, so their update is in reach. */
const RELEASED_PLATFORMS: readonly SyncBuildPlatform[] = ["desktop", "android", "server"];

/** One of the user's own devices or servers that runs an older build than the newest one known. */
/** What kind of machine an entry in the other devices list is, which picks its icon. */
export type OtherDeviceKind = "desktop" | "phone" | "server" | "relay";

export interface OtherDeviceUpdate {
  /** Stable key for the panel list. */
  key: string;
  /** The device, or null for the vault's relay. */
  device: SyncDeviceRef | null;
  kind: OtherDeviceKind;
  currentVersion: string;
  targetVersion: string;
  /** When this device last saw the version, in Unix milliseconds. */
  observedAtMs: number;
  /** The self-hosted server role, whose update steps the panel can show, or null for a desktop or phone. */
  server: ServerRole | null;
  /** Whether the version was seen long enough ago that it may have changed since. */
  stale: boolean;
}

/** A semantic version that parsed, kept with its text. */
interface KnownVersion {
  text: string;
  prerelease: boolean;
}

function knownVersion(version: string | null | undefined): KnownVersion | null {
  if (!version) return null;
  const parsed = parseVersion(version);
  return parsed ? { text: version.trim(), prerelease: parsed.prerelease.length > 0 } : null;
}

function newest(versions: readonly KnownVersion[]): KnownVersion | null {
  return versions.reduce<KnownVersion | null>(
    (best, version) => (best === null || compareVersions(version.text, best.text) > 0 ? version : best),
    null,
  );
}

/**
 * The version each other device is measured against: the newest of this device's version and the release the updater
 * found. A device on a stable release is measured against the newest stable version only, since its updater never
 * offers a prerelease.
 */
interface UpdateTargets {
  any: KnownVersion | null;
  stable: KnownVersion | null;
}

function updateTargets(ownVersion: string | null, latestRelease: string | null): UpdateTargets {
  const candidates = [knownVersion(ownVersion), knownVersion(latestRelease)].filter(
    (version): version is KnownVersion => version !== null,
  );
  return { any: newest(candidates), stable: newest(candidates.filter((version) => !version.prerelease)) };
}

function targetFor(targets: UpdateTargets, version: KnownVersion): KnownVersion | null {
  const target = version.prerelease ? targets.any : targets.stable;
  return target && compareVersions(version.text, target.text) < 0 ? target : null;
}

/**
 * Lists the user's own linked devices, servers, and relay that run an older build than the newest version known, even
 * while they still sync. A device that already refuses to sync is left to the sync section, which explains it, and a
 * device or relay whose version is unknown or unparsable is left out, as is a platform outside the app's releases.
 *
 * @param builds The builds the sync service last observed.
 * @param versions The version problems the sync service reported.
 * @param ownVersion This device's version, from the sync service or the updater.
 * @param latestRelease The release the desktop updater found, if any.
 * @param nowMs Current instant, which decides which observations are stale.
 */
export function otherDeviceUpdates(
  builds: SyncPeerBuilds,
  versions: SyncVersionProblems,
  ownVersion: string | null,
  latestRelease: string | null,
  nowMs: number,
): OtherDeviceUpdate[] {
  const targets = updateTargets(ownVersion, latestRelease);
  const refused = new Set(versions.olderDevices.map((device) => device.deviceId));
  const stale = (observedAtMs: number) => nowMs - observedAtMs >= STALE_BUILD_AFTER_MS;
  const entries: OtherDeviceUpdate[] = [];
  for (const build of builds.devices) {
    if (build.device.ownDevice || refused.has(build.device.deviceId)) continue;
    if (build.platform === "server" && versions.serverNeedsUpdate) continue;
    if (!RELEASED_PLATFORMS.includes(build.platform)) continue;
    const version = knownVersion(build.appVersion);
    const target = version && targetFor(targets, version);
    if (!version || !target) continue;
    entries.push({
      key: `device:${build.device.deviceId}`,
      device: build.device,
      kind: deviceKind(build.platform),
      server: build.platform === "server" ? "anchor" : null,
      currentVersion: version.text,
      targetVersion: target.text,
      observedAtMs: build.observedAtMs,
      stale: stale(build.observedAtMs),
    });
  }
  const relay = builds.relay;
  const relayVersion = relay && !versions.relayNeedsUpdate ? knownVersion(relay.version) : null;
  const relayTarget = relayVersion && targetFor(targets, relayVersion);
  if (relay && relayVersion && relayTarget) {
    entries.push({
      key: "relay",
      device: null,
      kind: "relay",
      server: "relay",
      currentVersion: relayVersion.text,
      targetVersion: relayTarget.text,
      observedAtMs: relay.observedAtMs,
      stale: stale(relay.observedAtMs),
    });
  }
  return entries;
}

/** One of the user's own devices or servers that runs a newer build than this device. */
export interface NewerPeerBuild {
  /** The device, or null for the vault's relay. */
  device: SyncDeviceRef | null;
  version: string;
}

/**
 * Finds the newest build among the user's own devices, servers, and relay when it is newer than this device's, which
 * means this device needs an update even while both still sync.
 *
 * @param builds The builds the sync service last observed.
 * @param ownVersion This device's version; without one, no peer counts as newer.
 */
export function newerPeerBuild(builds: SyncPeerBuilds, ownVersion: string | null): NewerPeerBuild | null {
  const own = knownVersion(ownVersion);
  if (!own) return null;
  let found: NewerPeerBuild | null = null;
  let foundVersion = own;
  const consider = (device: SyncDeviceRef | null, text: string) => {
    const version = knownVersion(text);
    if (version && compareVersions(version.text, foundVersion.text) > 0) {
      found = { device, version: version.text };
      foundVersion = version;
    }
  };
  for (const build of builds.devices) {
    if (!build.device.ownDevice) consider(build.device, build.appVersion);
  }
  if (builds.relay) consider(null, builds.relay.version);
  return found;
}
