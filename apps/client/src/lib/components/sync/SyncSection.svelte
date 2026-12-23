<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Info from "@lucide/svelte/icons/info";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import { cn } from "$lib/utils";
  import {
    canRequestSync,
    syncClockAheadLines,
    syncConflictLines,
    syncConnectionLabel,
    syncDegradedActionLabel,
    syncDegradedRows,
    type SyncDegradedAction,
    syncHeldLines,
    syncLastExchangeLabel,
    syncDeliveryLines,
    syncDeviceAcknowledgementLines,
    syncRecoveryTotal,
    syncErrorMessage,
    syncRelayLines,
    syncRoleLabel,
    isSyncVersionErrorCode,
    syncHeadline,
    syncUncountedDeviceLines,
    syncVersionLines,
  } from "$lib/sync/status";
  import { syncPresentations } from "$lib/sync/presentations";
  import { openMobileBackgroundExecutionSettings } from "$lib/scheduling/mobile-background-execution";
  import SyncRecoveryList from "./SyncRecoveryList.svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import SyncLateChanges from "./SyncLateChanges.svelte";
  import SyncOutboxList from "./SyncOutboxList.svelte";
  import SyncRecoveryKit from "./SyncRecoveryKit.svelte";
  import SyncContestCard from "./SyncContestCard.svelte";
  import ServerUpdateDialog from "./ServerUpdateDialog.svelte";
  import type { ServerRole } from "$lib/sync/server-update";
  import { loadServerUpdateRequest, type ServerUpdateRequest } from "$lib/sync/server-update-request";
  import { syncKitContested, syncStorageAlertLines } from "$lib/sync/contests";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { formatSyncDeviceError } from "$lib/sync/add-device-workflow";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import {
    IDLE_SYNC_ACTIONS,
    runSyncAction,
    syncActionRunning,
    type SyncActionAccess,
    type SyncActionState,
  } from "./sync-action-state";
  import {
    canInstallSyncRecoveryKey,
    canManageSyncRecoveryKit,
    canRotateSyncRecoveryKit,
    canManageSyncServer,
    canResetSyncState,
    canResolveSyncLateChanges,
    canSuggestSyncHandover,
    syncAnchorUnreachableLine,
    syncQuarantinableAnchor,
    syncRecoveryKitUse,
    type SyncAuthorityContext,
    syncUnconfirmedNotice,
  } from "$lib/sync/authority";

  let {
    buttonClass,
    mobileLayout = false,
    halted = false,
    canManageServer = $bindable(false),
    onRecoverLocalCopy,
    onFreshCopy,
  }: {
    buttonClass: string;
    mobileLayout?: boolean;
    /** Whether sync is paused or cannot reach the other devices, which dims every row but the recovery kit. */
    halted?: boolean;
    /** Whether this device may add or remove the server, for the server form beside this section. */
    canManageServer?: boolean;
    /** Starts recovering this local copy as a separate vault, when this device can. */
    onRecoverLocalCopy?: () => void;
    /** Copies the synced vault to this device again after sync reported that it must; absent where this device cannot receive one. */
    onFreshCopy?: () => Promise<void>;
  } = $props();

  const CLOCK_TICK_MS = 30_000;
  const localization = getLocalization();
  const { t } = localization;
  const sync = getSync();
  let now = $state(Date.now());
  /** The section actions, which run side by side and share one feedback line. */
  type SyncSectionAction = "freshCopy" | "reset" | "resume" | "syncNow";
  let actions = $state<SyncActionState<SyncSectionAction>>(IDLE_SYNC_ACTIONS);
  const actionAccess: SyncActionAccess<SyncSectionAction> = { read: () => actions, write: (next) => { actions = next; } };
  const requesting = $derived(syncActionRunning(actions, "syncNow"));
  /** The least time a requested sync spins, so a pass that ends at once still shows it ran. */
  const SYNC_NOW_MIN_SPIN_MS = 800;
  /** How long the check mark stays after a requested sync ends up to date. */
  const SYNC_NOW_DONE_MS = 2_000;
  let syncNowDone = $state(false);
  let syncNowDoneTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => () => {
    if (syncNowDoneTimer !== null) clearTimeout(syncNowDoneTimer);
  });

  const status = $derived(sync.status);
  const held = $derived(syncHeldLines(t, status));
  const clockAhead = $derived(syncClockAheadLines(t, status));
  const uncountedDevices = $derived(syncUncountedDeviceLines(t, status));
  const acknowledgementLines = $derived(syncDeviceAcknowledgementLines(t, localization.locale, status, now));
  const conflictLines = $derived(syncConflictLines(t, syncPresentations, status));
  const recoveryTotal = $derived(syncRecoveryTotal(status));
  const stateLabel = $derived(syncHeadline(t, status));
  const versionLines = $derived(syncVersionLines(t, status));
  /** The server whose update steps are open. */
  let serverUpdate = $state<ServerUpdateRequest | null>(null);

  async function showServerUpdate(role: ServerRole): Promise<void> {
    serverUpdate = await loadServerUpdateRequest(role, status.builds.thisDevice?.appVersion ?? null);
  }

  const connectionLabel = $derived(syncConnectionLabel(t, status));
  const relayLines = $derived(syncRelayLines(t, localization.locale, status, now));
  const deliveryLines = $derived(syncDeliveryLines(t, status));
  const degradedRows = $derived(syncDegradedRows(t, status));
  const authorityState = getSyncAuthorityState();
  let resetConfirming = $state(false);
  const resetting = $derived(syncActionRunning(actions, "reset"));
  const anchorUnreachable = $derived(syncAnchorUnreachableLine(t, localization.locale, status, now));
  const authorityContext = $derived<SyncAuthorityContext | null>(
    authorityState.authority
      ? {
        authority: authorityState.authority,
        statusRole: status.role,
        mobileLayout,
        anchorUnreachableSinceMs: status.anchorUnreachableSinceMs,
      }
      : null,
  );
  const unconfirmed = $derived(
    syncUnconfirmedNotice(t, localization.locale, status, now, canSuggestSyncHandover(authorityContext)),
  );
  const canManageKit = $derived(authorityContext !== null && canManageSyncRecoveryKit(authorityContext));
  const canInstallKey = $derived(authorityContext !== null && canInstallSyncRecoveryKey(authorityContext));
  const canRotateKit = $derived(authorityContext !== null && canRotateSyncRecoveryKit(authorityContext));
  const contests = $derived(authorityState.contests);
  const kitUse = $derived(
    authorityContext === null ? null : syncRecoveryKitUse(authorityContext, status.state, syncKitContested(contests)),
  );
  const storageBackstop = $derived(contests?.storage.backstop ?? null);
  const storageAlerts = $derived(contests ? syncStorageAlertLines(t, localization.locale, contests.storage) : []);
  const resuming = $derived(syncActionRunning(actions, "resume"));
  const canReset = $derived(canResetSyncState(status.role, mobileLayout));
  let freshCopyConfirming = $state(false);
  const copyingFresh = $derived(syncActionRunning(actions, "freshCopy"));

  const actionClass = $derived(mobileLayout ? `${buttonClass} min-h-12` : buttonClass);
  /** Whether the dialog with the connection details is open. */
  let detailsOpen = $state(false);
  const lastExchange = $derived(syncLastExchangeLabel(t, localization.locale, status, now));
  const pendingLine = $derived(status.pendingLocalChanges > 0 ? t("sync.pending", status.pendingLocalChanges) : null);
  const statusDescription = $derived(pendingLine ?? lastExchange);
  const detailLines = $derived([
    status.role ? syncRoleLabel(t, status.role) : null,
    connectionLabel,
    lastExchange,
    pendingLine,
    status.waiting > 0 ? t("sync.waiting", status.waiting) : null,
    ...deliveryLines,
    ...relayLines,
    ...acknowledgementLines.map((entry) => entry.line),
  ].filter((line): line is string => Boolean(line)));
  /** A held change already took effect and only awaits housekeeping, so it needs nobody's attention. */
  const waitingChanges = $derived(authorityState.outbox.filter((entry) => entry.state !== "held"));

  async function getFreshCopy(): Promise<void> {
    freshCopyConfirming = false;
    const copy = onFreshCopy;
    if (!copy) return;
    await runSyncAction(actionAccess, "freshCopy", copy, {
      success: () => t("sync.bootstrapCopied"),
      failure: (cause) => formatSyncDeviceError(cause, t),
    });
  }

  async function resetSync(): Promise<void> {
    resetConfirming = false;
    await runSyncAction(actionAccess, "reset", () => authorityState.resetSyncState(), {
      success: () => t("sync.reset.done"),
      failure: (cause) => {
        console.warn("sync reset failed", cause);
        return t("sync.reset.failed");
      },
    });
  }

  /** Whether this section can run `action` here: battery settings open only on Android. */
  function canRunDegradedAction(action: SyncDegradedAction): boolean {
    return action === "openBatterySettings" && mobileLayout;
  }

  async function runDegradedAction(): Promise<void> {
    try {
      await openMobileBackgroundExecutionSettings("battery");
    } catch (cause: unknown) {
      console.warn("Android battery settings could not be opened", cause);
    }
  }

  /** Resumes the record exchange the storage backstop stopped. */
  async function resumeRecords(): Promise<void> {
    await runSyncAction(actionAccess, "resume", () => authorityState.resumeRecords(), {
      failure: (cause) => {
        console.warn("sync record exchange could not be resumed", cause);
        return t("sync.storage.resumeFailed");
      },
    });
  }

  async function requestSync(): Promise<void> {
    if (syncNowDoneTimer !== null) clearTimeout(syncNowDoneTimer);
    syncNowDone = false;
    const minimumSpin = new Promise<void>((resolve) => { setTimeout(resolve, SYNC_NOW_MIN_SPIN_MS); });
    const outcome = await runSyncAction(actionAccess, "syncNow", async () => {
      const [ended] = await Promise.all([sync.requestSync(), minimumSpin]);
      return ended;
    }, {
      failure: (cause) => {
        console.warn("sync request failed", cause);
        return t("sync.syncNowFailed");
      },
    });
    if (!outcome.ok || outcome.result !== "idle") return;
    syncNowDone = true;
    syncNowDoneTimer = setTimeout(() => {
      syncNowDone = false;
      syncNowDoneTimer = null;
    }, SYNC_NOW_DONE_MS);
  }

  $effect(() => sync.subscribe());
  $effect(() => authorityState.subscribe());

  $effect(() => {
    canManageServer = authorityContext !== null && canManageSyncServer(authorityContext);
  });

  $effect(() => {
    const timer = setInterval(() => { now = Date.now(); }, CLOCK_TICK_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="flex min-w-0 flex-col gap-3">
  {#if status.state !== "off"}
    <fieldset
      disabled={halted}
      aria-disabled={halted}
      class={cn("m-0 flex min-w-0 flex-col gap-3 border-0 p-0 transition-opacity", halted && "opacity-50")}
    >
    <SettingsActionRow label={stateLabel} description={statusDescription} role="status" actions={statusButtons} />
    <div class="contents text-[0.8rem] leading-5" role="status">
      {#if status.state === "error" && status.lastErrorCode === "writerLimit"}
        <Notice message={t("sync.writerLimit")} />
      {:else if status.state === "error" && status.lastErrorCode === "forkClaimUnproven"}
        <Notice tone="warning" role="status" copy={false} message={t("sync.forkClaimUnproven")} />
      {:else if status.state === "error" && status.lastErrorCode === "bootstrapRequired"}
        <Notice tone="warning" role="status" copy={false} message={t("sync.bootstrapRequired")}>
          {#snippet actions()}
            {#if onFreshCopy}
              <button
                type="button"
                class="notice-action-text"
                disabled={copyingFresh}
                onclick={() => { freshCopyConfirming = true; }}
              >
                {t("sync.bootstrapAction")}
              </button>
            {/if}
          {/snippet}
        </Notice>
      {:else if status.lastErrorCode === "coordinatorRemoved" && onRecoverLocalCopy}
        <Notice tone="warning" role="status" copy={false} message={t("sync.coordinatorRemoved")}>
          {#snippet actions()}
            <button type="button" class="notice-action-text" onclick={onRecoverLocalCopy}>
              {t("syncDevices.recover")}
            </button>
          {/snippet}
        </Notice>
      {:else if status.lastErrorCode === "coordinatorRemoved"}
        <Notice tone="warning" role="status" copy={false} message={t("sync.coordinatorRemoved")} />
      {:else if status.state === "error" && status.lastError && !isSyncVersionErrorCode(status.lastErrorCode)}
        <Notice message={syncErrorMessage(t, status.lastErrorCode)} copy={status.lastError} />
      {/if}
      {#each versionLines as line (line.text)}
        {#if line.server}
          {@const role = line.server}
          <Notice tone="warning" role="status" copy={false} message={line.text}>
            {#snippet actions()}
              <button type="button" class="notice-action-text" onclick={() => void showServerUpdate(role)}>
                {t("sync.serverUpdate.open")}
              </button>
            {/snippet}
          </Notice>
        {:else}
          <Notice tone="warning" role="status" copy={false} message={line.text} />
        {/if}
      {/each}
      {#each degradedRows as row (row.reason)}
        {#if row.action && canRunDegradedAction(row.action)}
          {@const action = row.action}
          <Notice tone="warning" role="status" copy={false} message={row.label}>
            {#snippet actions()}
              <button type="button" class="notice-action-text" onclick={() => void runDegradedAction()}>
                {syncDegradedActionLabel(t, action)}
              </button>
            {/snippet}
          </Notice>
        {:else}
          <Notice tone="warning" role="status" copy={false} message={row.label} />
        {/if}
      {/each}
      {#each clockAhead as line (line)}<Notice message={line} />{/each}
      {#each uncountedDevices as entry (entry.deviceId)}
        <Notice tone="warning" role="status" copy={false} message={entry.line} />
      {/each}
      {#each conflictLines as entry (entry.table)}<div class="text-foreground">{entry.line}</div>{/each}
      {#if unconfirmed}
        <Notice
          tone={unconfirmed.suggestHandover ? "warning" : "neutral"}
          role="status"
          copy={false}
          message={unconfirmed.lines.join(" ")}
        />
      {/if}
      {#if anchorUnreachable}
        <Notice tone="warning" role="status" copy={false} message={anchorUnreachable} />
      {/if}
      {#if storageBackstop}
        <Notice
          tone="warning"
          role="status"
          copy={false}
          message={`${storageBackstop === "reserve" ? t("sync.storage.reserve") : t("sync.storage.stopped")} ${t("sync.storage.resumeHint")}`}
        >
          {#snippet actions()}
            <button type="button" class="notice-action-text" disabled={resuming} onclick={() => void resumeRecords()}>
              {t("sync.storage.resume")}
            </button>
          {/snippet}
        </Notice>
      {/if}
      {#each storageAlerts as line (line)}
        <Notice tone="warning" role="status" copy={false} message={line} />
      {/each}
    </div>

    {#if held.length > 0}
      <div class="flex flex-col gap-1 px-1 text-[0.8rem] leading-5">
        <div class="text-foreground">{t("sync.heldHeading")}</div>
        <ul class="flex flex-col gap-0.5 text-muted-foreground">
          {#each held as line (line)}<li>{line}</li>{/each}
        </ul>
      </div>
    {/if}

    {#if actions.feedback.kind === "failed"}
      <Notice class="px-1 text-[0.8rem] leading-5" message={actions.feedback.message} />
    {:else if actions.feedback.kind === "done"}
      <p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{actions.feedback.message}</p>
    {/if}

    {#if recoveryTotal > 0}
      <SyncRecoveryList {buttonClass} {mobileLayout} recoveryCount={recoveryTotal} {now} />
    {/if}

    {#if authorityState.loadFailed && !authorityContext}
      <Notice class="px-1 text-[0.8rem] leading-5" message={t("sync.authority.loadFailed")} copy={false} onRetry={authorityState.refresh} />
    {/if}
    {#if authorityContext}
      {#each contests?.contests ?? [] as contest (contest.rootHash)}
        <SyncContestCard buttonClass={mobileLayout ? `${buttonClass} min-h-12` : buttonClass} {contest} />
      {/each}
      {#if waitingChanges.length > 0}
        <SyncOutboxList entries={waitingChanges} {now} />
      {/if}
      {#if authorityState.lateChanges.length > 0}
        <SyncLateChanges
          buttonClass={mobileLayout ? `${buttonClass} min-h-12` : buttonClass}
          changes={authorityState.lateChanges}
          total={authorityState.lateTotal}
          canResolve={canResolveSyncLateChanges(authorityContext)}
          {now}
        />
      {/if}
    {/if}
    </fieldset>
    {#if authorityContext}
      {#if canManageKit || kitUse || !mobileLayout}
        <SyncRecoveryKit
          {buttonClass}
          canManage={canManageKit}
          {canInstallKey}
          canRotate={canRotateKit}
          use={kitUse}
          anchor={syncQuarantinableAnchor(authorityContext.authority)}
          pendingKit={authorityState.pendingKit}
          {contests}
        />
      {/if}
    {:else if !authorityState.loadFailed && !mobileLayout}
      <!-- The kit row holds its place while the authority state loads, so the rows below it do not move. -->
      <SettingsActionRow label={t("sync.kit.heading")} description={t("sync.kit.description")} />
    {/if}
  {/if}
</div>

{#snippet statusButtons()}
  <button type="button" class={actionClass} onclick={() => { detailsOpen = true; }}>
    <Info size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {t("sync.details")}
  </button>
  <button
    type="button"
    class={actionClass}
    disabled={requesting || !canRequestSync(status)}
    onclick={() => void requestSync()}
  >
    {#if syncNowDone}
      <Check size={14} strokeWidth={1.9} aria-hidden="true" />
    {:else}
      <RefreshCw size={14} strokeWidth={1.8} class={requesting || status.state === "syncing" ? "animate-spin" : ""} aria-hidden="true" />
    {/if}
    {t("sync.syncNow")}
  </button>
{/snippet}

{#if detailsOpen}
  <SettingsDialog title={t("sync.heading")} onClose={() => { detailsOpen = false; }}>
    <div class="flex flex-col gap-1 px-1 text-[0.8rem] leading-5 text-muted-foreground">
      <div class="text-foreground">{stateLabel}</div>
      {#each detailLines as line, index (index)}
        <div class="min-w-0 wrap-anywhere">{line}</div>
      {/each}
    </div>
    {#if canReset}
      <div class="flex flex-wrap gap-2 px-1">
        <button type="button" class={actionClass} disabled={resetting} onclick={() => { detailsOpen = false; resetConfirming = true; }}>
          <RotateCcw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("sync.reset.action")}
        </button>
      </div>
    {/if}
  </SettingsDialog>
{/if}

{#if freshCopyConfirming}
  <ConfirmDialog
    title={t("sync.bootstrapConfirmTitle")}
    message={t("sync.bootstrapConfirmMessage")}
    confirmLabel={t("sync.bootstrapAction")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={() => void getFreshCopy()}
    onCancel={() => { freshCopyConfirming = false; }}
  />
{/if}

{#if resetConfirming}
  <ConfirmDialog
    title={t("sync.reset.title")}
    message={t("sync.reset.message")}
    confirmLabel={t("sync.reset.action")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void resetSync()}
    onCancel={() => { resetConfirming = false; }}
  />
{/if}

{#if serverUpdate}
  <ServerUpdateDialog
    {...serverUpdate}
    onClose={() => { serverUpdate = null; }}
  />
{/if}
