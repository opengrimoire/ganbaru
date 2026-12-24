<script lang="ts">
  import type { Snippet } from "svelte";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import type { SyncAuthorityDevice } from "$lib/api/sync";
  import DeviceAvatar, { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import {
    canForceSyncAnchor,
    canTakeSyncAnchor,
    type SyncAuthorityContext,
    syncAuthorityDeviceName,
    syncDeviceActions,
    syncDeviceBadgeLabel,
    syncDeviceBadges,
    syncDeviceRemovalMessage,
    syncOwnDevice,
    syncQuarantinableAnchor,
    syncSortedDevices,
  } from "$lib/sync/authority";
  import { type DeviceNameInput, deviceNames, normalizeDeviceName, setDeviceName } from "$lib/sync/device-names.svelte";
  import { syncDeviceGivenName, syncDeviceUnreachableSince, syncDeviceVersion, syncShortTimestamp } from "$lib/sync/status";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import { IDLE_SYNC_ACTIONS, runSyncAction, type SyncActionAccess, type SyncActionState } from "./sync-action-state";

  let {
    buttonClass,
    context,
    mobileLayout = false,
    removableDeviceIds,
    removeDisabled,
    onRemove,
    serverDetails,
    children,
  }: {
    buttonClass: string;
    context: SyncAuthorityContext;
    mobileLayout?: boolean;
    /** Devices enrolled with this one directly, which can be removed here. */
    removableDeviceIds: readonly string[];
    removeDisabled: boolean;
    onRemove: (deviceId: string) => void;
    /** The server connection, shown in the dialog of the server device. */
    serverDetails?: Snippet;
    /** Rows listed after the devices, such as a relay server. */
    children?: Snippet;
  } = $props();

  type DeviceAction = "remove" | "quarantine" | "lift" | "promote";
  type AnchorAction = "takeAnchor" | "forceAnchor";
  type Confirmation = { kind: "remove" | "quarantine"; device: SyncAuthorityDevice } | { kind: AnchorAction };

  const localization = getLocalization();
  const { t } = localization;
  const authorityState = getSyncAuthorityState();
  const sync = getSync();
  let actions = $state.raw<SyncActionState<"device">>(IDLE_SYNC_ACTIONS);
  const actionAccess: SyncActionAccess<"device"> = { read: () => actions, write: (next) => { actions = next; } };
  const busy = $derived(actions.running.length > 0);
  let confirmation = $state<Confirmation | null>(null);
  /** The device whose dialog is open. */
  let openDeviceId = $state<string | null>(null);

  const actionClass = $derived(mobileLayout ? `${buttonClass} min-h-12` : buttonClass);
  const own = $derived(syncOwnDevice(context.authority));
  const sortedDevices = $derived(
    syncSortedDevices(context.authority.devices, (entry) => syncAuthorityDeviceName(t, entry), localization.locale),
  );
  const takeAnchor = $derived(canTakeSyncAnchor(context));
  const forceAnchor = $derived(canForceSyncAnchor(context));
  const lostAnchor = $derived(syncQuarantinableAnchor(context.authority));
  const lostAnchorName = $derived(lostAnchor ? syncAuthorityDeviceName(t, lostAnchor) : "");
  let quarantineAnchor = $state(false);
  const forceMessage = $derived(
    quarantineAnchor && lostAnchor
      ? `${t("sync.authority.forceAnchorMessage")} ${t("sync.authority.forceAnchorQuarantineNote", lostAnchorName)}`
      : t("sync.authority.forceAnchorMessage"),
  );

  function failureLabel(action: DeviceAction | AnchorAction): string {
    switch (action) {
      case "remove": return t("sync.authority.removeFailed");
      case "quarantine": return t("sync.authority.quarantineFailed");
      case "lift": return t("sync.authority.liftFailed");
      case "promote": return t("sync.authority.promoteFailed");
      case "takeAnchor": return t("sync.authority.takeAnchorFailed");
      case "forceAnchor": return t("sync.authority.forceAnchorFailed");
    }
  }

  function successLabel(action: DeviceAction | AnchorAction): string {
    if (action === "takeAnchor" || action === "forceAnchor") return t("sync.authority.takeAnchorDone");
    return action === "remove" || action === "promote" ? t("sync.authority.proposed") : "";
  }

  async function run(action: DeviceAction | AnchorAction, deviceId: string | null): Promise<void> {
    await runSyncAction(actionAccess, "device", async () => {
      if (action === "takeAnchor") await authorityState.takeAnchor();
      else if (action === "forceAnchor") {
        await authorityState.forceAnchor({
          kitCode: null,
          point: null,
          removeDevices: [],
          quarantineAnchor: quarantineAnchor && lostAnchor !== null,
        });
        quarantineAnchor = false;
      } else if (deviceId === null) throw new Error("A device action needs a device");
      else if (action === "remove") await authorityState.removeDevice(deviceId);
      else if (action === "quarantine") await authorityState.quarantineDevice(deviceId);
      else if (action === "lift") await authorityState.liftQuarantine(deviceId);
      else await authorityState.promoteDevice(deviceId);
    }, {
      success: () => successLabel(action),
      failure: (cause) => {
        console.warn("sync device action failed", cause);
        return failureLabel(action);
      },
      exclusive: true,
    });
  }

  function confirm(): void {
    const current = confirmation;
    confirmation = null;
    if (!current) return;
    if ("device" in current) void run(current.kind, current.device.device.deviceId);
    else void run(current.kind, null);
  }

  const openDevice = $derived(
    context.authority.devices.find((entry) => entry.device.deviceId === openDeviceId) ?? null,
  );
  /** The name typed in the open device's dialog. */
  let nameDraft = $state("");
  const nameInput = $derived(normalizeDeviceName(nameDraft));
  const nameChanged = $derived(
    openDevice !== null && nameInput.ok
      && draftTarget(openDevice, nameInput) !== (deviceNames()[openDevice.device.deviceId] ?? null),
  );

  function hasActions(entry: SyncAuthorityDevice): boolean {
    const available = syncDeviceActions(context, entry);
    return available.remove || available.quarantine || available.lift || available.promote
      || (entry.device.ownDevice && takeAnchor) || removableDeviceIds.includes(entry.device.deviceId);
  }

  /**
   * The row's short line: the version the device runs, when it last answered if it stopped, and whether it was removed
   * or quarantined. The avatar already shows what kind of device it is.
   */
  function stateLine(entry: SyncAuthorityDevice): string {
    const states = syncDeviceBadges(entry).filter((badge) => badge === "removed" || badge === "quarantined");
    const version = syncDeviceVersion(sync.status, entry.device);
    const since = syncDeviceUnreachableSince(sync.status, entry.device);
    const detail = [
      ...(version ? [t("syncDevices.versionDetail", version)] : []),
      ...(since === null ? [] : [syncShortTimestamp(since)]),
    ].join(" · ");
    return [
      ...(detail ? [detail] : []),
      ...states.map((badge) => syncDeviceBadgeLabel(t, badge)),
    ].join(", ");
  }

  function openDeviceDialog(entry: SyncAuthorityDevice): void {
    nameDraft = syncDeviceGivenName(entry.device) ?? "";
    openDeviceId = entry.device.deviceId;
  }

  /** The custom name the draft would store: null when it is empty or repeats the enrolled label. */
  function draftTarget(entry: SyncAuthorityDevice, input: DeviceNameInput): string | null {
    if (!input.ok || input.name === null || input.name === entry.device.deviceLabel) return null;
    return input.name;
  }

  function saveName(entry: SyncAuthorityDevice): void {
    const input = normalizeDeviceName(nameDraft);
    if (!input.ok) return;
    const target = draftTarget(entry, input);
    setDeviceName(entry.device.deviceId, target);
    nameDraft = target ?? entry.device.deviceLabel ?? "";
  }
</script>

{#snippet feedback()}
  {#if actions.feedback.kind === "failed"}
    <Notice class="px-1 text-[0.8rem] leading-5" message={actions.feedback.message} copy={false} />
  {:else if actions.feedback.kind === "done" && actions.feedback.message}
    <p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{actions.feedback.message}</p>
  {/if}
{/snippet}

<div class="flex min-w-0 flex-col gap-2">
  {#if own && own.removedRevision !== null}
    <Notice tone="warning" role="status" copy={false} class="px-1 text-[0.8rem] leading-5" message={t("sync.authority.ownRemoved")} />
  {/if}
  {#if context.authority.frozen}
    <Notice tone="warning" role="status" copy={false} class="px-1 text-[0.8rem] leading-5" message={t("sync.authority.frozen")} />
  {/if}
  {#each sortedDevices as entry (entry.device.deviceId)}
    <SettingsActionRow label={syncAuthorityDeviceName(t, entry)} description={stateLine(entry)}>
      {#snippet icon()}
        <DeviceAvatar
          kind={entry.kind === "server" ? "server" : entry.kind === "mobile" ? "phone" : "desktop"}
          label={syncAuthorityDeviceName(t, entry)}
          size={SETTINGS_ROW_AVATAR_SIZE}
        />
      {/snippet}
      {#snippet labelAdornment()}
        {@const since = syncDeviceUnreachableSince(sync.status, entry.device)}
        {#if since !== null}
          {@const unreachable = t("syncDevices.unreachableSince", syncShortTimestamp(since))}
          <span class="inline-flex shrink-0 text-muted-foreground" role="img" aria-label={unreachable} data-app-tooltip={unreachable}>
            <RefreshCwOff size={13} strokeWidth={1.8} aria-hidden="true" />
          </span>
        {/if}
      {/snippet}
      {#snippet actions()}
        <button type="button" class={actionClass} onclick={() => openDeviceDialog(entry)}>
          <Settings2 size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("sync.manage")}
        </button>
      {/snippet}
    </SettingsActionRow>
  {/each}
  {@render children?.()}
  {#if forceAnchor}
    <div class="flex min-w-0 flex-col gap-2">
      {#if lostAnchor}
        <label class="flex min-w-0 items-start gap-2 px-1 text-[0.8rem] leading-5 text-foreground">
          <Checkbox class="mt-0.5" bind:checked={quarantineAnchor} disabled={busy} />
          <span class="min-w-0">{t("sync.authority.forceAnchorQuarantine", lostAnchorName)}</span>
        </label>
      {/if}
      <div class="flex flex-wrap gap-2">
        <button type="button" class={actionClass} disabled={busy} onclick={() => { confirmation = { kind: "forceAnchor" }; }}>
          {t("sync.authority.forceAnchor")}
        </button>
      </div>
    </div>
  {/if}
  {#if !openDevice}{@render feedback()}{/if}
</div>

{#if openDevice}
  {@const entry = openDevice}
  {@const available = syncDeviceActions(context, entry)}
  {@const deviceId = entry.device.deviceId}
  <SettingsDialog title={syncAuthorityDeviceName(t, entry)} onClose={() => { openDeviceId = null; }}>
    <div class="flex flex-wrap gap-1 px-1 text-[0.8rem] text-muted-foreground">
      <span>{t(`sync.authority.kind.${entry.kind}`)}</span>
      {#each syncDeviceBadges(entry) as badge (badge)}
        <span class="rounded-sm bg-muted px-1.5">{syncDeviceBadgeLabel(t, badge)}</span>
      {/each}
    </div>
    <form
      class="flex min-w-0 items-center gap-2 px-1"
      onsubmit={(event) => {
        event.preventDefault();
        if (nameChanged) saveName(entry);
      }}
    >
      <input
        class="field min-w-0 flex-1 px-2.5 text-left text-[0.8rem] font-medium text-foreground"
        aria-label={t("sync.authority.deviceName")}
        dir="auto"
        value={nameDraft}
        placeholder={entry.device.deviceLabel ?? t("sync.authority.unnamedDevice")}
        onpointerdown={moveTextInputCaretToPointer}
        oninput={(event) => { nameDraft = event.currentTarget.value; }}
      />
      <button type="submit" class={actionClass} disabled={!nameChanged}>{t("sync.authority.rename")}</button>
    </form>
    {#if !nameInput.ok}
      <Notice class="px-1 text-[0.8rem] leading-5" message={t("sync.authority.deviceNameTooLong")} copy={false} />
    {:else}
      <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("sync.authority.deviceNameHint")}</p>
    {/if}
    {#if !mobileLayout && !context.authority.ownIsAdmin}
      <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("sync.authority.notAdmin")}</p>
    {/if}
    {#if entry.kind === "server" && serverDetails}
      {@render serverDetails()}
    {/if}
    {#if hasActions(entry)}
      <div class="flex flex-wrap gap-2 px-1">
        {#if available.promote}
          <button type="button" class={actionClass} disabled={busy} onclick={() => void run("promote", deviceId)}>
            {t("sync.authority.promote")}
          </button>
        {/if}
        {#if available.lift}
          <button type="button" class={actionClass} disabled={busy} onclick={() => void run("lift", deviceId)}>
            {t("sync.authority.lift")}
          </button>
        {/if}
        {#if available.quarantine}
          <button type="button" class={actionClass} disabled={busy} onclick={() => { confirmation = { kind: "quarantine", device: entry }; }}>
            {t("sync.authority.quarantine")}
          </button>
        {/if}
        {#if available.remove}
          <button type="button" class={actionClass} disabled={busy} onclick={() => { confirmation = { kind: "remove", device: entry }; }}>
            {t("sync.authority.remove")}
          </button>
        {/if}
        {#if entry.device.ownDevice && takeAnchor}
          <button type="button" class={actionClass} disabled={busy} onclick={() => { confirmation = { kind: "takeAnchor" }; }}>
            {t("sync.authority.takeAnchor")}
          </button>
        {/if}
        {#if removableDeviceIds.includes(deviceId)}
          <button type="button" class={actionClass} disabled={removeDisabled} onclick={() => { openDeviceId = null; onRemove(deviceId); }}>
            {t("syncDevices.remove")}
          </button>
        {/if}
      </div>
    {/if}
    {@render feedback()}
  </SettingsDialog>
{/if}

{#if confirmation?.kind === "remove"}
  <ConfirmDialog
    title={t("sync.authority.removeTitle")}
    message={syncDeviceRemovalMessage(t, confirmation.device, sync.status)}
    confirmLabel={t("sync.authority.remove")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirm}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "quarantine"}
  <ConfirmDialog
    title={t("sync.authority.quarantineTitle")}
    message={context.authority.ownIsAdmin
      ? t("sync.authority.quarantineAdminMessage", syncAuthorityDeviceName(t, confirmation.device))
      : t("sync.authority.quarantineMessage", syncAuthorityDeviceName(t, confirmation.device))}
    confirmLabel={t("sync.authority.quarantine")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirm}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "takeAnchor"}
  <ConfirmDialog
    title={t("sync.authority.takeAnchorTitle")}
    message={t("sync.authority.takeAnchorMessage")}
    confirmLabel={t("sync.authority.takeAnchor")}
    cancelLabel={t("common.cancel")}
    danger={false}
    onConfirm={confirm}
    onCancel={() => { confirmation = null; }}
  />
{:else if confirmation?.kind === "forceAnchor"}
  <ConfirmDialog
    title={t("sync.authority.forceAnchorTitle")}
    message={forceMessage}
    confirmLabel={t("sync.authority.forceAnchor")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirm}
    onCancel={() => { confirmation = null; }}
  />
{/if}
