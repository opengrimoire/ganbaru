<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { onDestroy, untrack } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import type { ProviderInstanceId } from "$lib/chat/contracts";
  import { integrationCompany } from "$lib/chat/composer/model-company";
  import { providerFamilyDisplayName } from "$lib/chat/provider-setup";
  import ChatModelAvatar from "$lib/components/chat/identity/ChatModelAvatar.svelte";
  import ServerUpdateDialog from "$lib/components/sync/ServerUpdateDialog.svelte";
  import DeviceAvatar from "./DeviceAvatar.svelte";
  import DeviceUpdateDialog from "./DeviceUpdateDialog.svelte";
  import type { DeviceUpdateKind } from "./device-update";
  import { GITHUB_REPOSITORY } from "$lib/build-info";
  import { releasePageUrl } from "$lib/stores/update-policy";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS, SETTINGS_SECONDARY_ICON_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";
  import { getProviderUpdates } from "$lib/stores/chat/provider-updates.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { getUpdateManager } from "$lib/stores/updates.svelte";
  import { syncDeviceName, syncVersionHeadline, syncVersionLines } from "$lib/sync/status";
  import type { ServerRole } from "$lib/sync/server-update";
  import { cn } from "$lib/utils";
  import { writeTextToClipboard } from "$lib/utils/clipboard";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import {
    appUpdatePending,
    cliUpdateEntries,
    cliUpdateName,
    deviceKind,
    type CliUpdateEntry,
    type CliUpdateName,
    newerPeerBuild,
    offersUpdateAll,
    otherDeviceUpdates,
    runCliUpdateSteps,
    runnableCliUpdates,
    syncGapStartsUpdateCheck,
    syncUpdateNeed,
    type SyncUpdateNeed,
    type OtherDeviceUpdate,
  } from "./updates-control";

  /**
   * Title bar indicator that appears while Ganbaru or a configured agent CLI has an update, and
   * opens a panel with the release notes and the actions to apply each one.
   */
  let {
    onOpened,
  }: {
    /** Called when the panel opens, so other title bar menus can close. */
    onOpened?: () => void;
  } = $props();

  const COPY_FEEDBACK_MS = 1_600;

  const { t } = getLocalization();
  const updates = getUpdateManager();
  const providerUpdates = getProviderUpdates();
  const chat = getChat();
  const sync = getSync();

  let open = $state(false);
  /** The copy button that just succeeded, keyed by provider instance or `app`. */
  let copiedKey = $state<string | null>(null);
  /** The output of each CLI update that failed, or `null` when the command could not start. */
  let failures = $state<Partial<Record<ProviderInstanceId, string | null>>>({});
  let updatingAll = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  const showApp = $derived(appUpdatePending(updates.status));
  const cliEntries = $derived(
    cliUpdateEntries(providerUpdates.updates, chat.settings?.providerInstances ?? [], Date.now()),
  );
  const ownKind = $derived(deviceKind(sync.status.builds.thisDevice?.platform ?? "desktop"));
  const ownVersion = $derived(sync.status.builds.thisDevice?.appVersion ?? updates.currentVersion);
  const newerPeer = $derived(newerPeerBuild(sync.status.builds, ownVersion));
  const syncNeed = $derived(syncUpdateNeed(sync.status.versions, newerPeer !== null));
  const syncHeadline = $derived(newerPeer ? t("sync.versions.thisDevice") : syncVersionHeadline(t, sync.status));
  const syncLines = $derived([
    ...syncVersionLines(t, sync.status),
    ...(newerPeer && sync.status.versions.thisDevice.length === 0
      ? [{ text: t("updates.panel.newerPeer", peerName(newerPeer.device), newerPeer.version), server: null }]
      : []),
  ]);
  // TEMPORARY PREVIEW: sample entries so the other devices list and server update steps can be reviewed. Remove after review.
  const PREVIEW_OTHER_DEVICES: OtherDeviceUpdate[] = [
    { key: "preview-anchor", device: { deviceId: "preview-anchor", deviceLabel: "Home server", ownDevice: false }, kind: "server", currentVersion: "1.2.0", targetVersion: "1.3.0", server: "anchor" },
    { key: "preview-relay", device: null, kind: "relay", currentVersion: "1.2.0", targetVersion: "1.3.0", server: "relay" },
    { key: "preview-phone", device: { deviceId: "preview-phone", deviceLabel: "Phone", ownDevice: false }, kind: "phone", currentVersion: "1.1.4", targetVersion: "1.3.0", server: null },
    { key: "preview-desktop", device: { deviceId: "preview-desktop", deviceLabel: "Laptop", ownDevice: false }, kind: "desktop", currentVersion: "1.2.0", targetVersion: "1.3.0", server: null },
  ];
  const otherDevices = $derived([
    ...otherDeviceUpdates(sync.status.builds, sync.status.versions, ownVersion, updates.latestVersion),
    ...PREVIEW_OTHER_DEVICES,
  ]);
  const visible = $derived(showApp || cliEntries.length > 0 || syncNeed !== "none" || otherDevices.length > 0);
  const triggerLabel = $derived(showApp || cliEntries.length > 0 ? t("updates.panel.trigger") : (syncHeadline ?? t("updates.panel.trigger")));
  /** The server whose update steps are open, with the release it should run. */
  let serverUpdate = $state<{ role: ServerRole; version: string | null } | null>(null);
  /** The desktop or phone whose update steps are open, with the page of the release it should run. */
  let deviceUpdate = $state<{ kind: DeviceUpdateKind; name: string; releaseUrl: string | null } | null>(null);
  let seenSyncNeed: SyncUpdateNeed = "none";
  const appSelfUpdate = $derived(updates.status === "available" && updates.canInstallUpdate);
  const runnableCli = $derived(runnableCliUpdates(cliEntries));
  const showUpdateAll = $derived(offersUpdateAll(appSelfUpdate, runnableCli.length));

  $effect(() => {
    if (!visible) open = false;
  });

  $effect(() => sync.subscribe());

  // A sync peer that runs a newer version is the first sign of a release, so look for it right away.
  $effect(() => {
    const next = syncNeed;
    const startsCheck = untrack(() => syncGapStartsUpdateCheck(seenSyncNeed, next, updates.status));
    if (startsCheck) void untrack(() => updates.checkForUpdates());
    seenSyncNeed = next;
  });

  /** Names a device or, for `null`, the vault's relay. */
  function peerName(device: OtherDeviceUpdate["device"]): string {
    return device ? syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice")) : t("updates.panel.relay");
  }

  /** Names a CLI update row by its product, keeping a label the person chose. */
  function cliName(provider: CliUpdateEntry["provider"]): CliUpdateName {
    const familyId = provider.configuration.familyId;
    const family = chat.settings?.providerFamilies.find((entry) => entry.familyId === familyId);
    const product = family ? providerFamilyDisplayName(family, t("chat.providers.acp.name")) : provider.configuration.label;
    return cliUpdateName(product, provider.configuration.label, integrationCompany(familyId).name);
  }

  /**
   * Closes the panel and shows how to update a self-hosted server.
   *
   * @param role The server to update.
   * @param version The release it should run, or null when none is known.
   */
  function showServerUpdate(role: ServerRole, version: string | null): void {
    open = false;
    serverUpdate = { role, version };
  }

  /**
   * Closes the panel and shows how to update another desktop or phone.
   *
   * @param kind The kind of device.
   * @param name The device name.
   * @param version The release it should run.
   */
  function showDeviceUpdate(kind: DeviceUpdateKind, name: string, version: string): void {
    open = false;
    deviceUpdate = { kind, name, releaseUrl: releasePageUrl(GITHUB_REPOSITORY, version) };
  }

  function toggle(): void {
    open = !open;
    if (open) onOpened?.();
  }

  async function copy(key: string, text: string): Promise<void> {
    try {
      await writeTextToClipboard(text);
      copiedKey = key;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copiedKey = null;
      }, COPY_FEEDBACK_MS);
    } catch (error: unknown) {
      console.error("Failed to copy the update command:", error);
    }
  }

  /** Opens a release notes page in the default browser. */
  async function openExternal(url: string): Promise<void> {
    try {
      await openUrl(url);
    } catch (error: unknown) {
      console.error("Failed to open the release notes:", error);
    }
  }

  async function openReleasePage(): Promise<void> {
    const url = updates.releasePageUrl;
    if (url) await openExternal(url);
  }

  function setFailure(instanceId: ProviderInstanceId, output: string | null | undefined): void {
    const next = { ...failures };
    if (output === undefined) delete next[instanceId];
    else next[instanceId] = output;
    failures = next;
  }

  /**
   * Runs one CLI update and probes the provider again so its new version shows.
   *
   * @returns Whether the update finished.
   */
  async function runCliUpdate(instanceId: ProviderInstanceId): Promise<boolean> {
    setFailure(instanceId, undefined);
    const outcome = await runCliUpdateSteps(
      () => providerUpdates.run(instanceId),
      () => chat.probeProvider(instanceId),
    );
    if (outcome.phase !== "update-failed") return true;
    setFailure(instanceId, outcome.output);
    return false;
  }

  /**
   * Runs every CLI update one after another, then installs the app update last, since it restarts the app. The app
   * waits when a CLI update fails, so its notice stays visible.
   */
  async function updateEverything(): Promise<void> {
    // The restart is confirmed before anything runs, so the CLI updates never start for an update someone declines.
    const includesApp = appSelfUpdate;
    if (includesApp && !(await updates.confirmRestart())) return;
    updatingAll = true;
    try {
      let allFinished = true;
      for (const instanceId of runnableCli) {
        if (!(await runCliUpdate(instanceId))) allFinished = false;
      }
      if (allFinished && includesApp) await updates.installOffered(true);
    } finally {
      updatingAll = false;
    }
  }

  onDestroy(() => {
    if (copyTimer) clearTimeout(copyTimer);
  });
</script>

{#if visible}
  <div class="relative shrink-0">
    <button
      type="button"
      class={cn(
        "flex size-7 items-center justify-center rounded-lg transition-colors",
        open ? "bg-sidebar-accent" : "hover:bg-sidebar-accent",
      )}
      title={triggerLabel}
      aria-label={triggerLabel}
      aria-haspopup="dialog"
      aria-expanded={open}
      onclick={toggle}
    >
      <!-- Same ring radius as the Focus ring beside it, with a lighter stroke and an upgrade arrow inside. -->
      <svg viewBox="0 0 20 20" width="14.7" height="14.7" aria-hidden="true" class="fill-none stroke-foreground/68 dark:stroke-white/76">
        <circle cx="10" cy="10" r="8" stroke-width="1.9" />
        <path d="M10 13.25V6.75M7.25 9.5 10 6.75l2.75 2.75" stroke-width="1.77" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </button>

    {#if open}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="fixed inset-0 z-40"
        onclick={() => { open = false; }}
        onkeydown={(event) => { if (event.key === "Escape") open = false; }}
      ></div>
      <div
        role="dialog"
        aria-label={triggerLabel}
        class="surface-floating absolute right-0 top-9 z-50 flex max-h-[calc(100vh-3rem)] w-floating-lg max-w-[calc(100vw-1rem)] flex-col overflow-hidden"
      >
        <div use:scrollEdgeFadeAction class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3 text-panel">
          {#if showApp || otherDevices.length > 0}
            <section class="flex flex-col gap-2">
              <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("updates.panel.devicesHeading")}</h3>
              {#if showApp}
                <div class="flex flex-col gap-1.5">
                  <div class="flex items-center gap-2.5">
                    <DeviceAvatar kind={ownKind} label={t("updates.panel.appName")} />
                    <span class="min-w-0 flex-1">
                      <span class="block truncate font-medium text-foreground">{t("updates.panel.appName")}</span>
                      <span class="block text-panel-detail text-muted-foreground">
                        {updates.currentVersion && updates.latestVersion
                          ? t("updates.panel.versionChange", updates.currentVersion, updates.latestVersion)
                          : (updates.latestVersion ?? "")}
                      </span>
                    </span>
                    {#if updates.status === "available"}
                      {#if updates.canInstallUpdate}
                        <button
                          type="button"
                          class={SETTINGS_SECONDARY_BUTTON_CLASS}
                          disabled={updatingAll}
                          onclick={() => void updates.installOffered()}
                        >{t("updates.panel.update")}</button>
                      {/if}
                      {#if updates.copyCommand}
                        {@const command = updates.copyCommand}
                        <button
                          type="button"
                          class={SETTINGS_SECONDARY_ICON_BUTTON_CLASS}
                          title={t("updates.panel.copyCommand")}
                          aria-label={t("updates.panel.copyCommand")}
                          onclick={() => void copy("app", command)}
                        >{#if copiedKey === "app"}<Check size={13} aria-hidden="true" />{:else}<Copy size={13} aria-hidden="true" />{/if}</button>
                      {/if}
                    {/if}
                    {#if updates.releasePageUrl}
                      <button
                        type="button"
                        class={SETTINGS_SECONDARY_ICON_BUTTON_CLASS}
                        title={t("updates.releaseNotes")}
                        aria-label={t("updates.releaseNotes")}
                        onclick={() => void openReleasePage()}
                      ><ExternalLink size={13} aria-hidden="true" /></button>
                    {/if}
                  </div>
                  {#if updates.status === "downloading"}
                    <div class="text-panel-detail text-muted-foreground">{updates.statusCopy}</div>
                    <div class="h-1.5 overflow-hidden rounded-full bg-muted">
                      <div class="h-full rounded-full bg-primary transition-[width]" style={`width: ${updates.progressPercent ?? 18}%;`}></div>
                    </div>
                  {:else if updates.status === "installing" || updates.status === "installed"}
                    <div class="text-panel-detail text-muted-foreground">{updates.statusCopy}</div>
                  {:else if updates.errorMessage}
                    <p class="text-panel-detail text-destructive">{updates.errorMessage}</p>
                  {/if}
                </div>
              {/if}
              {#each otherDevices as entry (entry.key)}
                {@const name = peerName(entry.device)}
                <div class="flex items-center gap-2.5">
                  <DeviceAvatar kind={entry.kind} label={name} />
                  <span class="min-w-0 flex-1">
                    <span class="block truncate font-medium text-foreground">{name}</span>
                    <span class="block text-panel-detail text-muted-foreground">{t("updates.panel.versionChange", entry.currentVersion, entry.targetVersion)}</span>
                  </span>
                  {#if entry.server}
                    {@const role = entry.server}
                    <button
                      type="button"
                      class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "shrink-0")}
                      onclick={() => showServerUpdate(role, entry.targetVersion)}
                    >{t("sync.serverUpdate.open")}</button>
                  {:else if entry.kind === "desktop" || entry.kind === "phone"}
                    {@const kind = entry.kind}
                    <button
                      type="button"
                      class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "shrink-0")}
                      onclick={() => showDeviceUpdate(kind, name, entry.targetVersion)}
                    >{t("sync.serverUpdate.open")}</button>
                  {/if}
                </div>
              {/each}
            </section>
          {/if}

          {#if (showApp || otherDevices.length > 0) && cliEntries.length > 0}
            <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
          {/if}

          {#if cliEntries.length > 0}
            <section class="flex flex-col gap-2">
              <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("updates.panel.cliHeading")}</h3>
              {#each cliEntries as { provider, update } (update.instanceId)}
                {@const name = cliName(provider)}
                <div class="flex flex-col gap-1.5">
                  <div class="flex items-center gap-2.5">
                    <ChatModelAvatar familyId={provider.configuration.familyId} label={name.product} size={24} />
                    <span class="min-w-0 flex-1">
                      <span class="block truncate font-medium text-foreground">
                        {name.product}{#if name.instance}<span class="font-normal text-muted-foreground"> · {name.instance}</span>{/if}
                      </span>
                      <span class="block text-panel-detail text-muted-foreground">{t("updates.panel.versionChange", update.currentVersion, update.latestVersion)}</span>
                    </span>
                    {#if update.runsInApp}
                      <button
                        type="button"
                        class={SETTINGS_SECONDARY_BUTTON_CLASS}
                        disabled={providerUpdates.running !== null || updatingAll}
                        onclick={() => void runCliUpdate(update.instanceId)}
                      >{providerUpdates.running === update.instanceId ? t("updates.panel.updating") : t("updates.panel.update")}</button>
                      <button
                        type="button"
                        class={SETTINGS_SECONDARY_ICON_BUTTON_CLASS}
                        title={t("updates.panel.copyCommand")}
                        aria-label={t("updates.panel.copyCommand")}
                        onclick={() => void copy(update.instanceId, update.updateCommand)}
                      >{#if copiedKey === update.instanceId}<Check size={13} aria-hidden="true" />{:else}<Copy size={13} aria-hidden="true" />{/if}</button>
                    {/if}
                    {#if update.changelogUrl}
                      {@const changelogUrl = update.changelogUrl}
                      <button
                        type="button"
                        class={SETTINGS_SECONDARY_ICON_BUTTON_CLASS}
                        title={t("updates.panel.changelog")}
                        aria-label={t("updates.panel.changelog")}
                        onclick={() => void openExternal(changelogUrl)}
                      ><ExternalLink size={13} aria-hidden="true" /></button>
                    {/if}
                  </div>
                  {#if !update.runsInApp}
                    <p class="text-panel-detail text-muted-foreground">{t("updates.panel.managed")}</p>
                  {/if}
                  {#if update.instanceId in failures}
                    <Notice
                      class="text-panel-detail"
                      tone="warning"
                      message={t("updates.panel.updateFailed")}
                      copy={failures[update.instanceId] ?? update.updateCommand}
                      onDismiss={() => setFailure(update.instanceId, undefined)}
                    />
                  {/if}
                </div>
              {/each}
            </section>
          {/if}

          {#if syncNeed !== "none"}
            {#if showApp || otherDevices.length > 0 || cliEntries.length > 0}
              <div class="h-px shrink-0 bg-border/50" aria-hidden="true"></div>
            {/if}
            <section class="flex flex-col gap-2">
              <h3 class="text-panel-detail font-semibold text-muted-foreground">{t("updates.panel.syncHeading")}</h3>
              {#if syncHeadline}
                <span class="font-medium text-foreground">{syncHeadline}</span>
              {/if}
              {#each syncLines as line (line.text)}
                <p class="text-panel-detail text-muted-foreground">{line.text}</p>
                {#if line.server}
                  {@const role = line.server}
                  <button
                    type="button"
                    class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "self-start")}
                    onclick={() => showServerUpdate(role, updates.latestVersion ?? ownVersion)}
                  >{t("sync.serverUpdate.open")}</button>
                {/if}
              {/each}
              {#if syncNeed === "this-device" && !showApp}
                <div class="text-panel-detail text-muted-foreground">{updates.statusCopy}</div>
                <button
                  type="button"
                  class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "self-start")}
                  disabled={updates.status === "checking"}
                  onclick={() => void updates.checkForUpdates()}
                >{t("sync.versions.checkUpdates")}</button>
              {/if}
            </section>
          {/if}

          {#if showUpdateAll}
            <button
              type="button"
              class={cn(SETTINGS_PRIMARY_BUTTON_CLASS, "w-full justify-center")}
              disabled={providerUpdates.running !== null || updatingAll}
              onclick={() => void updateEverything()}
            >
              <Download size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
              <span>{updatingAll ? t("updates.panel.updating") : t("updates.panel.updateAll")}</span>
            </button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/if}

{#if serverUpdate}
  <ServerUpdateDialog role={serverUpdate.role} version={serverUpdate.version} onClose={() => { serverUpdate = null; }} />
{/if}

{#if deviceUpdate}
  <DeviceUpdateDialog kind={deviceUpdate.kind} deviceName={deviceUpdate.name} releaseUrl={deviceUpdate.releaseUrl} onClose={() => { deviceUpdate = null; }} />
{/if}
