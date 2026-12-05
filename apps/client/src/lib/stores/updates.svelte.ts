import { Channel, invoke } from "@tauri-apps/api/core";
import { getConfigKey, setConfigKey } from "$lib/vault/config";
import { formatNumber } from "$lib/i18n/formatters";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { userErrorMessage } from "$lib/i18n/user-errors";
import {
  DEFAULT_AUTO_UPDATE_NOTIFICATIONS,
  type AutomaticUpdateCheckKind,
  type AvailableUpdate,
  type UpdateDownloadEvent,
  type UpdateInstallContext,
  type UpdateStatus,
  parseAvailableUpdate,
  parseStoredUpdateCheckAt,
  parseUpdateDownloadEvent,
  parseUpdateInstallContext,
  releasePageUrl,
  shouldRunAutomaticUpdateCheck,
  updatePrimaryAction,
  updateCheckErrorMessage,
  updateInProgress,
  packageAuthorizationDismissed,
} from "./update-policy";
import { GITHUB_REPOSITORY } from "$lib/build-info";
import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";

export { updateInProgress, type UpdateStatus } from "./update-policy";

const AUTO_UPDATE_NOTIFICATIONS_CONFIG_KEY = "updates.autoNotifications";
const LAST_AUTO_UPDATE_CHECK_AT_CONFIG_KEY = "updates.lastAutoCheckAt";

interface CheckForUpdatesOptions {
  automatic?: boolean;
}

interface CheckAutomaticallyOptions {
  kind?: AutomaticUpdateCheckKind;
}

function loadAutoUpdateNotifications(): boolean {
  const saved = getConfigKey<unknown>(
    AUTO_UPDATE_NOTIFICATIONS_CONFIG_KEY,
    undefined,
  );
  return typeof saved === "boolean" ? saved : DEFAULT_AUTO_UPDATE_NOTIFICATIONS;
}

function loadLastAutoCheckAt(): string | null {
  return parseStoredUpdateCheckAt(
    getConfigKey<unknown>(LAST_AUTO_UPDATE_CHECK_AT_CONFIG_KEY, undefined),
  );
}

class UpdateManagerStore {
  private localization = getLocalization();
  status = $state<UpdateStatus>("idle");
  pendingUpdate = $state<AvailableUpdate | null>(null);
  currentVersion = $state<string | null>(null);
  latestVersion = $state<string | null>(null);
  releaseNotes = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  downloadedBytes = $state(0);
  contentLength = $state<number | null>(null);
  autoNotifications = $state(loadAutoUpdateNotifications());
  lastAutoCheckAt = $state<string | null>(loadLastAutoCheckAt());
  promptDismissed = $state(false);
  installContext = $state<UpdateInstallContext | null>(null);
  private automaticCheckPromise: Promise<void> | null = null;
  private installContextCheck: Promise<UpdateInstallContext> | null = null;

  constructor() {
    void this.loadInstallContext();
    // TEMPORARY PREVIEW: a sample app update so the panel and toast can be reviewed. Remove after review.
    this.currentVersion = "1.2.0";
    this.latestVersion = "1.3.0";
    this.releaseNotes = "Sample release notes for review.";
    this.status = "available";
  }

  progressPercent = $derived(
    this.contentLength && this.contentLength > 0
      ? Math.min(100, Math.round((this.downloadedBytes / this.contentLength) * 100))
      : null,
  );

  statusCopy = $derived.by(() => {
    const { t } = this.localization;
    switch (this.status) {
      case "checking":
        return t("updates.checkingFeed");
      case "current":
        return t("updates.current");
      case "available":
        return t("updates.versionAvailable", this.latestVersion ?? "unknown");
      case "downloading":
        return this.progressPercent === null
          ? t("updates.downloadingBytes", this.formatBytes(this.downloadedBytes))
          : t("updates.downloadingPercent", this.progressPercent);
      case "installing":
        return t("updates.installingPackage");
      case "installed":
        return t("updates.installedRestarting");
      case "error":
        return this.errorMessage ?? t("updates.checkFailed");
      default:
        return t("updates.notChecked");
    }
  });

  showPrompt = $derived(
    !this.promptDismissed
      && (this.status === "available" || updateInProgress(this.status)),
  );

  releasePageUrl = $derived(
    releasePageUrl(GITHUB_REPOSITORY, this.latestVersion)
      ?? this.installContext?.releasePageUrl
      ?? null,
  );

  primaryAction = $derived(updatePrimaryAction(this.installContext));

  canInstallUpdate = $derived(this.primaryAction === "self-updater" || this.primaryAction === "package-update");

  copyCommand = $derived(this.installContext?.copyCommand ?? null);

  setAutoNotifications(enabled: boolean): void {
    this.autoNotifications = enabled;
    setConfigKey(AUTO_UPDATE_NOTIFICATIONS_CONFIG_KEY, enabled);
    if (!enabled) {
      this.promptDismissed = true;
    }
  }

  dismissPrompt(): void {
    this.promptDismissed = true;
  }

  resetUpdateState(): void {
    this.pendingUpdate = null;
    this.latestVersion = null;
    this.releaseNotes = null;
    this.errorMessage = null;
    this.downloadedBytes = 0;
    this.contentLength = null;
  }

  formatBytes(bytes: number): string {
    if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
    const units = ["B", "KB", "MB", "GB"] as const;
    let value = bytes;
    let unitIndex = 0;
    while (value >= 1024 && unitIndex < units.length - 1) {
      value /= 1024;
      unitIndex += 1;
    }
    const digits = unitIndex === 0 || value >= 10 ? 0 : 1;
    return `${formatNumber(this.localization.locale, value, {
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    })} ${units[unitIndex]}`;
  }

  async checkAutomatically(options: CheckAutomaticallyOptions = {}): Promise<void> {
    if (import.meta.env.DEV || this.automaticCheckPromise) return;
    if (this.status === "available" || updateInProgress(this.status)) return;
    if (
      !shouldRunAutomaticUpdateCheck(
        this.autoNotifications,
        this.lastAutoCheckAt,
        Date.now(),
        options.kind ?? "startup",
      )
    ) {
      return;
    }

    this.automaticCheckPromise = this.checkForUpdates({ automatic: true }).finally(() => {
      this.automaticCheckPromise = null;
    });
    await this.automaticCheckPromise;
  }

  async checkForUpdates(options: CheckForUpdatesOptions = {}): Promise<void> {
    // TEMPORARY PREVIEW: keep the sample update in place. Remove after review.
    if (this.latestVersion === "1.3.0") return;
    if (this.status === "checking" || updateInProgress(this.status)) return;

    const automatic = options.automatic === true;
    if (automatic && !this.autoNotifications) return;

    if (automatic) {
      const checkedAt = new Date().toISOString();
      this.lastAutoCheckAt = checkedAt;
      setConfigKey(LAST_AUTO_UPDATE_CHECK_AT_CONFIG_KEY, checkedAt);
    }

    this.resetUpdateState();
    this.status = "checking";
    if (!automatic) {
      this.promptDismissed = false;
    }

    try {
      await this.loadInstallContext();
      const update = parseAvailableUpdate(await invoke<unknown>("updates_check"));
      if (!update) {
        this.status = "current";
        return;
      }

      this.pendingUpdate = update;
      this.currentVersion = update.currentVersion;
      this.latestVersion = update.version;
      this.releaseNotes = update.body ?? null;
      this.promptDismissed = false;
      this.status = "available";
    } catch (error: unknown) {
      this.status = "error";
      this.errorMessage = updateCheckErrorMessage(error, this.localization.t);
      if (automatic) {
        this.promptDismissed = true;
      }
    }
  }

  async installUpdate(): Promise<void> {
    if (!this.pendingUpdate || this.status !== "available") return;
    // The install claims the offer before any await, so a second press finds it taken.
    this.status = "downloading";
    const context = await this.loadInstallContext();
    if (!context.selfUpdater) {
      this.status = "available";
      return;
    }
    this.errorMessage = null;
    this.downloadedBytes = 0;
    this.contentLength = null;

    try {
      const onEvent = new Channel<unknown>((message) => {
        const event = parseUpdateDownloadEvent(message);
        if (event) this.handleDownloadEvent(event);
      });
      await invoke<void>("updates_install", { onEvent });
      this.status = "installed";
      void invoke("restart_app");
    } catch (error: unknown) {
      this.status = "error";
      console.warn("Update install failed:", error);
      this.errorMessage = userErrorMessage(error, this.localization.t("updates.installFailed"));
    }
  }

  /** Asks whether the app may close and restart to install its update. */
  async confirmRestart(): Promise<boolean> {
    const { t } = this.localization;
    return requestConfirmation({
      title: t("updates.restartConfirmTitle"),
      message: t("updates.restartConfirmMessage"),
      confirmLabel: t("updates.restartConfirmAction"),
    });
  }

  /**
   * Runs the in-app install this build offers, either the self-updater or the system package upgrade, after the person
   * agrees to the restart.
   *
   * @param confirmed Whether the restart was already confirmed, as by an action that updates everything.
   */
  async installOffered(confirmed = false): Promise<void> {
    if (!this.canInstallUpdate || this.status !== "available") return;
    if (!confirmed && !(await this.confirmRestart())) return;
    if (this.primaryAction === "package-update") await this.installPackageUpdate();
    else if (this.primaryAction === "self-updater") await this.installUpdate();
  }

  /** Upgrades a system package install through the system password prompt, then restarts into the new version. */
  async installPackageUpdate(): Promise<void> {
    if (this.status !== "available" || this.primaryAction !== "package-update") return;
    this.status = "installing";
    this.errorMessage = null;
    try {
      await invoke<void>("updates_install_package");
      this.status = "installed";
      void invoke("restart_app");
    } catch (error: unknown) {
      // The offer stays, so a dismissed password prompt or a failed upgrade can be retried from the same row.
      this.status = "available";
      if (packageAuthorizationDismissed(error)) return;
      console.warn("Package update failed:", error);
      this.errorMessage = userErrorMessage(error, this.localization.t("updates.installFailed"));
    }
  }

  private handleDownloadEvent(event: UpdateDownloadEvent): void {
    switch (event.event) {
      case "Started":
        this.contentLength = event.data.contentLength ?? null;
        this.downloadedBytes = 0;
        break;
      case "Progress":
        this.downloadedBytes += event.data.chunkLength;
        break;
      case "Finished":
        if (this.contentLength === null) {
          this.contentLength = this.downloadedBytes;
        }
        break;
    }
  }

  private async loadInstallContext(): Promise<UpdateInstallContext> {
    if (this.installContext !== null) return this.installContext;
    this.installContextCheck ??= invoke<unknown>("updater_install_context")
      .then((payload) => {
        const parsed = parseUpdateInstallContext(payload, GITHUB_REPOSITORY);
        // TEMPORARY PREVIEW: offer the in-app package update on a development build. Remove after review.
        const context = parsed.selfUpdater ? parsed : { ...parsed, packageUpdate: true };
        this.installContext = context;
        return context;
      })
      .catch((error: unknown) => {
        console.error("Failed to detect updater install context:", error);
        const context = parseUpdateInstallContext(null, GITHUB_REPOSITORY);
        this.installContext = context;
        return context;
      });

    return this.installContextCheck;
  }
}

let store: UpdateManagerStore | null = null;

export function getUpdateManager(): UpdateManagerStore {
  store ??= new UpdateManagerStore();
  return store;
}
