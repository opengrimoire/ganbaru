import { BUILD_REF, GITHUB_REPOSITORY } from "$lib/build-info";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { LocalizedError, userErrorMessage } from "$lib/i18n/user-errors";
import { latestReleasePageUrl } from "./update-policy";
import { compareVersions, parseVersion } from "$lib/utils/semver";
import {
  installMobileUpdate,
  loadMobileUpdateAvailability,
  toMobileUpdateError,
} from "$lib/api/mobile-updates";
import {
  IDLE_MOBILE_UPDATE_INSTALL,
  isMobileUpdateInFlight,
  transitionMobileUpdateInstall,
  type MobileUpdateInstallEvent,
  type MobileUpdateInstallState,
} from "./mobile-update-install-flow";

export { compareVersions, parseVersion, type ParsedSemVer } from "$lib/utils/semver";

const GITHUB_REPOSITORY_PATTERN = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/u;
const RELEASE_TAG_PREFIX = "app-v";

export interface LatestRelease {
  readonly version: string;
  readonly releasePageUrl: string;
  readonly apkDownloadUrl: string | null;
  readonly publishedAt: string | null;
}

type RawReleasePayload = Record<string, unknown>;

export type MobileUpdateStatus = "idle" | "checking" | "current" | "available" | "error";

interface CheckOptions {
  force?: boolean;
}

function isRecord(value: unknown): value is RawReleasePayload {
  return typeof value === "object" && value !== null;
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

export function parseInstalledVersion(buildRef: string): string | null {
  const [version] = buildRef.trim().split("+", 2);
  if (!version) return null;
  return parseVersion(version) ? version : null;
}

export function parseReleaseTag(tagName: string): string | null {
  const normalizedTag = tagName.trim();
  if (!normalizedTag.startsWith(RELEASE_TAG_PREFIX)) return null;
  const version = normalizedTag.slice(RELEASE_TAG_PREFIX.length);
  return parseVersion(version) ? version : null;
}

function parseApkDownloadUrl(
  payload: RawReleasePayload,
  repository: string,
  tagName: string,
  version: string,
): string | null {
  if (!Array.isArray(payload.assets)) return null;

  const expectedName = `Ganbaru_${version}_android_universal.apk`;
  const expectedUrl =
    `https://github.com/${repository}/releases/download/${encodeURIComponent(tagName)}/${encodeURIComponent(expectedName)}`;

  for (const asset of payload.assets) {
    if (!isRecord(asset) || asset.name !== expectedName) continue;
    return asset.browser_download_url === expectedUrl ? expectedUrl : null;
  }

  return null;
}

/**
 * Validate the latest-release response used by the Android updater.
 *
 * @param payload Unknown GitHub API response.
 * @param repository Expected GitHub repository in owner/name form.
 * @returns Validated release details, or null for an unusable response.
 */
export function parseReleasePayload(
  payload: unknown,
  repository = GITHUB_REPOSITORY,
): LatestRelease | null {
  if (!isRecord(payload)) return null;
  if (!GITHUB_REPOSITORY_PATTERN.test(repository)) return null;

  const rawTag = payload.tag_name;
  if (!isNonBlankString(rawTag)) return null;
  const version = parseReleaseTag(rawTag);
  if (!version) return null;

  const publishedAt = isNonBlankString(payload.published_at) ? payload.published_at : null;
  const expectedReleaseUrl =
    `https://github.com/${repository}/releases/tag/${encodeURIComponent(rawTag)}`;
  const htmlUrl = payload.html_url === expectedReleaseUrl ? expectedReleaseUrl : null;
  const fallbackUrl = latestReleasePageUrl(repository);

  const releasePageUrl = htmlUrl ?? fallbackUrl;
  if (!releasePageUrl) return null;

  return {
    version,
    releasePageUrl,
    apkDownloadUrl: parseApkDownloadUrl(payload, repository, rawTag, version),
    publishedAt,
  };
}

function latestReleaseApiUrl(repository: string): string | null {
  if (!GITHUB_REPOSITORY_PATTERN.test(repository)) return null;
  const [owner, name] = repository.split("/", 2);
  if (!owner || !name) return null;

  const encodedOwner = encodeURIComponent(owner);
  const encodedName = encodeURIComponent(name);
  return `https://api.github.com/repos/${encodedOwner}/${encodedName}/releases/latest`;
}

class MobileUpdateStore {
  private localization = getLocalization();
  private checkPromise: Promise<void> | null = null;
  private repository = GITHUB_REPOSITORY;

  status = $state<MobileUpdateStatus>("idle");
  installedVersion = $state<string | null>(parseInstalledVersion(BUILD_REF));
  latestVersion = $state<string | null>(null);
  latestReleaseUrl = $state<string | null>(null);
  latestApkUrl = $state<string | null>(null);
  publishedAt = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  /** Whether this build can install updates in the app; false until the backend answers. */
  installAvailable = $state(false);
  /** The in-app install lifecycle; `applyInstallEvent` is its only writer. */
  install = $state<MobileUpdateInstallState>(IDLE_MOBILE_UPDATE_INSTALL);
  installInFlight = $derived(isMobileUpdateInFlight(this.install));
  private nextInstallToken = 1;
  private availabilityPromise: Promise<void> | null = null;

  /** Ask the backend once whether this build updates itself in the app. */
  loadInstallAvailability(): Promise<void> {
    this.availabilityPromise ??= loadMobileUpdateAvailability().then(
      (available) => {
        this.installAvailable = available;
      },
      (error: unknown) => {
        console.warn("In-app update availability is unknown:", error);
        this.installAvailable = false;
      },
    );
    return this.availabilityPromise;
  }

  /** Download, verify, and install the latest release found by the last check. */
  async installLatest(): Promise<void> {
    const version = this.latestVersion;
    if (!this.installAvailable || this.status !== "available" || !version || this.installInFlight) return;
    const token = this.nextInstallToken++;
    this.applyInstallEvent({ type: "start", token, version });
    try {
      const outcome = await installMobileUpdate(version, (event) => {
        this.applyInstallEvent({ type: "progress", token, event });
      });
      this.applyInstallEvent({ type: "finished", token, outcome });
    } catch (cause: unknown) {
      const error = toMobileUpdateError(cause);
      console.warn("In-app update failed:", error.code, error.message);
      this.applyInstallEvent({ type: "failed", token, code: error.code });
    }
  }

  /** Clear a failed install so the regular update actions show again. */
  dismissInstallFailure(): void {
    this.applyInstallEvent({ type: "dismiss" });
  }

  private applyInstallEvent(event: MobileUpdateInstallEvent): void {
    this.install = transitionMobileUpdateInstall(this.install, event);
  }

  statusCopy = $derived.by(() => {
    const { t } = this.localization;
    switch (this.status) {
      case "checking":
        return t("updates.checkingFeed");
      case "available":
        return this.latestVersion
          ? t("updates.versionAvailable", this.latestVersion)
          : t("updates.updateAvailable");
      case "current":
        return t("updates.current");
      case "error":
        return this.errorMessage ?? t("updates.checkFailed");
      default:
        return t("updates.notChecked");
    }
  });

  async checkForUpdates(options: CheckOptions = {}): Promise<void> {
    const force = options.force === true;
    if (this.checkPromise) return this.checkPromise;
    if (!force && this.status !== "idle" && this.status !== "error") {
      return;
    }

    this.checkPromise = this.check().finally(() => {
      this.checkPromise = null;
    });
    await this.checkPromise;
  }

  private async check(): Promise<void> {
    if (!this.installedVersion) {
      this.status = "error";
      this.errorMessage = this.localization.t("updates.feedNotConfigured");
      return;
    }

    const endpoint = latestReleaseApiUrl(this.repository);
    if (!endpoint) {
      this.status = "error";
      this.errorMessage = this.localization.t("updates.feedNotConfigured");
      return;
    }

    this.status = "checking";
    this.errorMessage = null;

    try {
      const response = await fetch(endpoint, {
        headers: {
          Accept: "application/vnd.github+json",
        },
      });

      if (!response.ok) {
        throw new Error(`release feed responded ${response.status} ${response.statusText}`.trim());
      }

      const release = parseReleasePayload(await response.json(), this.repository);
      if (!release) throw new LocalizedError(this.localization.t("updates.feedNotConfigured"));

      this.latestVersion = release.version;
      this.latestReleaseUrl = release.releasePageUrl;
      this.latestApkUrl = release.apkDownloadUrl;
      this.publishedAt = release.publishedAt;

      if (compareVersions(release.version, this.installedVersion) > 0) {
        this.status = "available";
      } else {
        this.status = "current";
      }
      this.errorMessage = null;
    } catch (error: unknown) {
      this.status = "error";
      console.warn("Update check failed:", error);
      this.errorMessage = userErrorMessage(error, this.localization.t("updates.checkFailed"));
    }
  }
}

let store: MobileUpdateStore | null = null;

export function getMobileUpdateManager(): MobileUpdateStore {
  store ??= new MobileUpdateStore();
  return store;
}
