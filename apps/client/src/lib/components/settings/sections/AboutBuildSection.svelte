<script lang="ts">
  import Copy from "@lucide/svelte/icons/copy";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { onDestroy } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import SwitchField from "$lib/components/ui/SwitchField.svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { BUILD_REF } from "$lib/build-info";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatUpdateCheckTime } from "$lib/stores/update-policy";
  import { getUpdateManager, updateInProgress } from "$lib/stores/updates.svelte";
  import { cn } from "$lib/utils";

  /** Settings > About > Build on desktop: the installed build, update notifications, update checks, and an offered update. */
  const updates = getUpdateManager();
  const { t } = getLocalization();
  let commandCopied = $state(false);
  let commandCopyTimer: ReturnType<typeof setTimeout> | undefined;
  const lastCheck = $derived(updates.lastCheckAt ? formatUpdateCheckTime(updates.lastCheckAt) : null);

  async function openReleasePage(): Promise<void> {
    const url = updates.releasePageUrl;
    if (!url) return;
    try {
      await openUrl(url);
    } catch (error: unknown) {
      console.error("Failed to open release page:", error);
    }
  }

  async function copyUpdateCommand(): Promise<void> {
    const command = updates.copyCommand;
    if (!command) return;
    try {
      await navigator.clipboard.writeText(command);
      commandCopied = true;
      if (commandCopyTimer) clearTimeout(commandCopyTimer);
      commandCopyTimer = setTimeout(() => {
        commandCopied = false;
      }, 1600);
    } catch (error: unknown) {
      console.error("Failed to copy update command:", error);
    }
  }

  onDestroy(() => {
    if (commandCopyTimer) clearTimeout(commandCopyTimer);
  });
</script>

<div class="flex flex-col gap-6">
  <section class="flex flex-col gap-4">
    <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.updates.buildHeading")}</h2>

    <div class="flex flex-col gap-3">
      <div class="flex items-start justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
        <div class="min-w-0 flex-1">
          <div class="text-[0.866667rem] text-foreground">{t("settings.updates.installedBuild")}</div>
          <div class="mt-0.5 wrap-break-word text-[0.8rem] leading-5 text-muted-foreground">
            {BUILD_REF}
          </div>
          {#if updates.currentVersion}
            <div class="mt-1 text-[0.8rem] leading-5 text-muted-foreground">
              {t("settings.updates.currentReleaseVersion", updates.currentVersion)}
            </div>
          {/if}
        </div>

        <button
          type="button"
          class={SETTINGS_SECONDARY_BUTTON_CLASS}
          disabled={updates.status === "checking" || updateInProgress(updates.status)}
          onclick={() => {
            void updates.checkForUpdates();
          }}
        >
          <RefreshCw
            size={15}
            strokeWidth={1.9}
            class={cn("shrink-0", updates.status === "checking" ? "animate-spin" : "")}
          />
          <span>{t("settings.updates.checkForUpdates")}</span>
        </button>
      </div>

      <SwitchField
        label={t("settings.updates.updateNotifications")}
        description={t("settings.updates.updateNotificationsDescription")}
        checked={updates.autoNotifications}
        onChange={(checked) => updates.setAutoNotifications(checked)}
      />

      {#if updates.status !== "available"}
        <div class="px-1 py-1">
          <div class="flex items-start justify-between gap-4 max-[480px]:flex-col max-[480px]:gap-1">
            <div class="min-w-0 flex-1">
              <div class="text-[0.866667rem] text-foreground">{t("settings.updates.updateStatus")}</div>
              <div
                class={cn(
                  "mt-0.5 text-[0.8rem] leading-5",
                  updates.status === "error" ? "text-destructive" : "text-muted-foreground",
                )}
              >
                {updates.statusCopy}
              </div>
            </div>
            {#if lastCheck}
              <div class="shrink-0 text-[0.8rem] leading-5 text-muted-foreground tabular-nums">
                {t("settings.updates.lastCheck", lastCheck)}
              </div>
            {/if}
          </div>

          {#if updates.status === "downloading"}
            <div class="mt-2 h-2 overflow-hidden rounded-full bg-muted">
              <div
                class="h-full rounded-full bg-primary transition-[width]"
                style={`width: ${updates.progressPercent ?? 18}%;`}
              ></div>
            </div>
            <div class="mt-1 text-[0.8rem] leading-5 text-muted-foreground">
              {#if updates.contentLength}
                {t(
                  "updates.downloadedOfTotal",
                  updates.formatBytes(updates.downloadedBytes),
                  updates.formatBytes(updates.contentLength),
                )}
              {:else}
                {t("updates.downloaded", updates.formatBytes(updates.downloadedBytes))}
              {/if}
            </div>
          {/if}

          {#if updates.status === "installed"}
            <div class="mt-2 flex items-center gap-2 text-[0.8rem] leading-5 text-muted-foreground">
              <RotateCcw size={14} strokeWidth={1.8} class="shrink-0" />
              <span>{t("settings.updates.restartAfterInstaller")}</span>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </section>

  {#if updates.status === "available"}
    <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>

    <section class="flex flex-col gap-4">
      <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.updates.availableUpdateHeading")}</h2>

      <div class="flex flex-col gap-3">
        <div class="flex items-start justify-between gap-4 px-1 py-1 max-[480px]:flex-col max-[480px]:items-stretch max-[480px]:gap-2">
          <div class="min-w-0 flex-1">
            <div class="text-[0.866667rem] text-foreground">
              {t("settings.updates.version", updates.latestVersion ?? "unknown")}
            </div>
            <div class="mt-0.5 text-[0.8rem] leading-5 text-muted-foreground">
              {updates.canInstallUpdate
                ? t("settings.updates.availableUpdateDescription")
                : t("settings.updates.manualInstallUpdateDescription")}
            </div>
          </div>
          <div class="flex shrink-0 flex-wrap gap-1.5 max-[480px]:w-full">
            {#if updates.canInstallUpdate}
              <button
                type="button"
                class={SETTINGS_PRIMARY_BUTTON_CLASS}
                onclick={() => {
                  void updates.installOffered();
                }}
              >
                <Download size={15} strokeWidth={1.9} class="shrink-0" />
                <span>{t("updates.panel.update")}</span>
              </button>
            {/if}
            {#if updates.copyCommand}
              <button
                type="button"
                class={updates.canInstallUpdate ? SETTINGS_SECONDARY_BUTTON_CLASS : SETTINGS_PRIMARY_BUTTON_CLASS}
                onclick={() => {
                  void copyUpdateCommand();
                }}
              >
                <Copy size={15} strokeWidth={1.9} class="shrink-0" />
                <span>{commandCopied ? t("settings.updates.commandCopied") : t("settings.updates.copyCommand")}</span>
              </button>
            {/if}
            <button
              type="button"
              class={SETTINGS_SECONDARY_BUTTON_CLASS}
              disabled={!updates.releasePageUrl}
              onclick={() => {
                void openReleasePage();
              }}
            >
              <ExternalLink size={15} strokeWidth={1.9} class="shrink-0" />
              <span>{t("settings.updates.releaseNotes")}</span>
            </button>
          </div>
        </div>

        {#if updates.copyCommand}
          <div class="px-1 py-1">
            <div class="text-[0.866667rem] text-foreground">{t("settings.updates.updateCommand")}</div>
            <div class="mt-1 flex min-w-0 items-stretch overflow-hidden rounded-md border border-border bg-background/60 max-[480px]:flex-col">
              <code class="min-w-0 flex-1 overflow-x-auto whitespace-nowrap px-3 py-2 font-mono text-[0.8rem] leading-5 text-foreground">
                {updates.copyCommand}
              </code>
              <button
                type="button"
                class="inline-flex h-auto shrink-0 items-center justify-center gap-1.5 border-l border-border/70 px-2.5 text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent focus:outline-none focus-visible:ring-1 focus-visible:ring-ring max-[480px]:h-8 max-[480px]:border-l-0 max-[480px]:border-t"
                onclick={() => {
                  void copyUpdateCommand();
                }}
              >
                <Copy size={14} strokeWidth={1.9} class="shrink-0" />
                <span>{commandCopied ? t("settings.updates.commandCopied") : t("settings.updates.copyCommand")}</span>
              </button>
            </div>
          </div>
        {/if}

        {#if updates.releaseNotes}
          <div class="px-1 py-1">
            <div class="text-[0.866667rem] text-foreground">{t("settings.updates.whatsChanged")}</div>
            <div class="mt-1 max-h-28 overflow-y-auto whitespace-pre-line wrap-break-word rounded-md border border-border bg-background/60 px-3 py-2 text-[0.8rem] leading-5 text-muted-foreground">
              {updates.releaseNotes}
            </div>
          </div>
        {/if}
      </div>
    </section>
  {/if}
</div>
