<script lang="ts">
  import { listDeliveredScopes } from "$lib/api/collaboration";
  import {
    getSyncServerStatus,
    removeSyncServer,
    SyncCompanionError,
    SyncServerError,
    turnOffSyncCompanion,
    type SyncCompanionStep,
    type SyncServerRemoval,
    type SyncServerView,
  } from "$lib/api/sync";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import Info from "@lucide/svelte/icons/info";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import UserX from "@lucide/svelte/icons/user-x";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import DeviceAvatar, { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { deliveredShareNames, syncServerErrorLabel, syncServerLines } from "$lib/sync/server";
  import AddServerSteps from "./devices/AddServerSteps.svelte";
  import { IDLE_SYNC_ACTIONS, runSyncAction, type SyncActionAccess, type SyncActionState } from "./sync-action-state";

  /**
   * The vault's relay or anchor server. As a `row` it is one Settings row whose dialog adds the server or shows it; as
   * a `device` it lists a connected server among the devices, with its details behind Manage, and lists nothing
   * without one; `inline` shows a connected server's details in place, inside another dialog.
   */
  let {
    buttonClass,
    canManage,
    variant = "row",
    onAddStarted,
    onAddEnded,
    onChanged,
  }: {
    buttonClass: string;
    variant?: "row" | "device" | "inline";
    /** Whether this live admin desktop may add or remove the server. */
    canManage: boolean;
    /** Runs when an add starts, and after it ends either way; its outcome shows once `onAddEnded` settles. */
    onAddStarted?: () => void;
    onAddEnded?: () => Promise<void>;
    /** Runs after the server was added or removed, with the message that reports it. */
    onChanged?: (message: string) => void;
  } = $props();

  /** A change that stops the server for other people, with the names of the shared items it stops, if any. */
  interface ServerQuestion {
    change: "remove" | "stopDelivery";
    shares: string | null;
  }

  const localization = getLocalization();
  const { t } = localization;
  let server = $state<SyncServerView | null>(null);
  let loading = $state(true);
  let loadFailed = $state(false);
  let actions = $state<SyncActionState<"server">>(IDLE_SYNC_ACTIONS);
  const actionAccess: SyncActionAccess<"server"> = { read: () => actions, write: (next) => { actions = next; } };
  const busy = $derived(actions.running.length > 0);
  let addSteps = $state<{ submit: () => Promise<void> } | null>(null);
  let adding = $state(false);
  let addReady = $state(false);
  /** Whether the open dialog has started an add, which keeps its steps up to repeat it with the same code. */
  let addStarted = $state(false);
  let question = $state<ServerQuestion | null>(null);
  /** Whether the dialog with the code form or the server details is open. */
  let open = $state(false);

  const lines = $derived(server ? syncServerLines(t, server) : []);
  const rowDescription = $derived.by(() => {
    if (busy) return t("sync.server.changing");
    if (!server) return loading ? t("sync.server.checking") : t("sync.server.description");
    const mode = server.mode === "relay" ? t("sync.server.relay") : t("sync.server.anchor");
    if (server.companion) return t(server.companion.probe.compatible ? "sync.server.delivers" : "sync.server.notDelivering", mode);
    if (!server.probe) return mode;
    if (server.probe.compatible) return t("sync.server.connected", mode);
    if (server.probe.problem === "deviceNeedsUpdate") return t("sync.versions.thisDevice");
    if (server.probe.problem === "relayNeedsUpdate") return t("sync.versions.server");
    return server.probe.protocolVersion === null ? t("sync.server.unreachable") : t("sync.versions.server");
  });

  /** Counts status reads, so only the newest one settles the view and ends the loading state. */
  let statusReads = 0;

  /**
   * Loads the server the vault names and probes a relay; a probe failure is part of the view. A refresh after an add
   * or removal can overlap another, and an older read never replaces a newer one.
   */
  async function refresh(): Promise<void> {
    const read = ++statusReads;
    loading = true;
    try {
      const next = await getSyncServerStatus();
      if (read !== statusReads) return;
      server = next;
      loadFailed = false;
    } catch (cause: unknown) {
      console.warn("sync server status could not be loaded", cause);
      if (read === statusReads) loadFailed = true;
    } finally {
      if (read === statusReads) loading = false;
    }
  }

  /** The message for a failed server change, which it also logs. */
  function errorMessage(cause: unknown): string {
    console.warn("sync server change failed", cause);
    if (cause instanceof SyncCompanionError) {
      const { problem } = cause;
      return t(problem === "notAdmin" || problem === "noServer" || problem === "notSyncing" ? `sync.server.errors.${problem}` : "sync.server.errors.failed");
    }
    return cause instanceof SyncServerError ? syncServerErrorLabel(t, cause) : t("sync.server.errors.failed");
  }

  function startAdd(): void {
    addStarted = true;
    onAddStarted?.();
  }

  async function endAdd(): Promise<void> {
    await refresh();
    await onAddEnded?.();
  }

  function added(message: string): void {
    closeDialog();
    onChanged?.(message);
  }

  function closeDialog(): void {
    if (adding) return;
    open = false;
    addStarted = false;
  }

  function removedMessage(removal: SyncServerRemoval): string {
    if (removal.relayCleared) return t("sync.server.removed");
    return removal.problem === null ? t("sync.server.removedAnchor") : t("sync.server.removedRelayKept");
  }

  /** Asks before `change`, once it is known which shared items it stops. */
  async function ask(change: ServerQuestion["change"]): Promise<void> {
    const found = await runSyncAction(actionAccess, "server", listDeliveredScopes, { failure: errorMessage, exclusive: true });
    if (found.ok) question = { change, shares: deliveredShareNames(t, localization.locale, found.result) };
  }

  function questionMessage({ change, shares }: ServerQuestion): string {
    if (change === "stopDelivery") return shares === null ? t("sync.server.stopDeliveryMessage") : t("sync.server.stopDeliveryShares", shares);
    return shares === null ? t("sync.server.removeMessage") : `${t("sync.server.removeMessage")} ${t("sync.server.removeShares", shares)}`;
  }

  function stoppedMessage(step: SyncCompanionStep): string {
    return step === "done" ? t("sync.server.deliveryStopped") : t("sync.server.deliveryStopWaiting");
  }

  async function stopDelivery(): Promise<void> {
    question = null;
    const outcome = await runSyncAction(actionAccess, "server", async () => {
      const step = await turnOffSyncCompanion();
      await refresh();
      return step;
    }, { success: stoppedMessage, failure: errorMessage, exclusive: true });
    if (outcome.ok) onChanged?.(stoppedMessage(outcome.result));
  }

  async function remove(): Promise<void> {
    question = null;
    const outcome = await runSyncAction(actionAccess, "server", async () => {
      const removal = await removeSyncServer();
      open = false;
      await refresh();
      return removal;
    }, { success: removedMessage, failure: errorMessage, exclusive: true });
    if (outcome.ok) onChanged?.(removedMessage(outcome.result));
  }

  $effect(() => {
    void refresh();
  });
</script>

{#if variant === "row"}
  <div class="flex min-w-0 flex-col gap-2">
    <SettingsActionRow label={t("sync.server.heading")} description={rowDescription} actions={serverButton} />
    {#if loadFailed && !server}
      <Notice class="px-1 text-[0.8rem] leading-5" message={t("sync.server.loadFailed")} copy={false} onRetry={refresh} />
    {/if}
    {#if !open}{@render feedback()}{/if}
  </div>
{:else if variant === "device"}
  {#if server || busy}
    {@const name = server?.mode === "relay" ? t("syncDevices.relayServer") : server ? t("syncDevices.anchorServer") : t("sync.server.heading")}
    <SettingsActionRow label={name} description={rowDescription} actions={serverButton}>
      {#snippet icon()}
        <DeviceAvatar kind={server?.mode === "relay" ? "relay" : "server"} label={name} size={SETTINGS_ROW_AVATAR_SIZE} />
      {/snippet}
    </SettingsActionRow>
  {/if}
  {#if !open}{@render feedback()}{/if}
{:else}
  {@render body()}
{/if}

{#snippet serverButton()}
  <button type="button" class={buttonClass} disabled={!open && !server && !busy && (loading || loadFailed)} onclick={() => { open = true; }}>
    {#if busy}
      <LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />
    {:else if server}
      <Settings2 size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {:else if canManage}
      <Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {:else}
      <Info size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {/if}
    {server ? t("sync.manage") : canManage ? t("sync.server.add") : t("sync.details")}
  </button>
{/snippet}

{#snippet feedback()}
  {#if actions.feedback.kind === "failed"}
    <Notice class="px-1 text-[0.8rem] leading-5" message={actions.feedback.message} copy={false} />
  {:else if actions.feedback.kind === "done"}
    <p role="status" class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{actions.feedback.message}</p>
  {/if}
{/snippet}

{#snippet body()}
  {#if addStarted || (variant === "row" && !server && canManage)}
    <AddServerSteps
      bind:this={addSteps}
      bind:adding
      bind:ready={addReady}
      mobile
      onStarted={startAdd}
      onEnded={endAdd}
      onAdded={added}
    />
    <button type="button" class={[SETTINGS_PRIMARY_BUTTON_CLASS, "mt-4 w-full pointer-coarse:min-h-11"]} disabled={!addReady} onclick={() => void addSteps?.submit()}>
      {#if adding}<LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />{/if}
      {adding ? t("sync.server.adding") : t("sync.server.add")}
    </button>
  {:else if loadFailed && !server}
    <Notice class="px-1 text-[0.8rem] leading-5" message={t("sync.server.loadFailed")} copy={false} onRetry={refresh} />
  {:else if server}
    <div class="flex min-w-0 flex-col gap-0.5 px-1 text-[0.8rem] leading-5" role="status">
      <div class="text-foreground">{server.mode === "relay" ? t("sync.server.relay") : t("sync.server.anchor")}</div>
      {#each lines as line (line)}
        <div class="min-w-0 wrap-anywhere text-muted-foreground">{line}</div>
      {/each}
      {#if loading}
        <div class="text-muted-foreground">{t("sync.server.checking")}</div>
      {/if}
    </div>
    <div class="flex flex-wrap gap-2">
      <button type="button" class={buttonClass} disabled={loading || busy} onclick={() => void refresh()}>
        <RefreshCw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("sync.server.check")}
      </button>
      {#if canManage && server.canManage}
        {#if server.companion}
          <button type="button" class={buttonClass} disabled={busy} onclick={() => void ask("stopDelivery")}>
            <UserX size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
            {t("sync.server.stopDelivery")}
          </button>
        {/if}
        <button type="button" class={buttonClass} disabled={busy} onclick={() => void ask("remove")}>
          <CircleMinus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("sync.server.remove")}
        </button>
      {/if}
    </div>
  {:else}
    <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{loading ? t("sync.server.checking") : t("sync.server.adminOnly")}</p>
  {/if}

  {@render feedback()}
{/snippet}

{#if open}
  <SettingsDialog title={t("sync.server.heading")} onClose={closeDialog}>
    {@render body()}
  </SettingsDialog>
{/if}

{#if question}
  {@const stops = question.change === "stopDelivery"}
  <ConfirmDialog
    title={t(stops ? "sync.server.stopDeliveryTitle" : "sync.server.removeTitle")}
    message={questionMessage(question)}
    confirmLabel={t(stops ? "sync.server.stop" : "sync.server.remove")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void (stops ? stopDelivery() : remove())}
    onCancel={() => { question = null; }}
  />
{/if}
