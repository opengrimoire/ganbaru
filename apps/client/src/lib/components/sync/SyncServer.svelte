<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    addSyncServer,
    getSyncServerStatus,
    removeSyncServer,
    SyncServerError,
    type SyncServerAddStep,
    type SyncServerRemoval,
    type SyncServerView,
  } from "$lib/api/sync";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import Info from "@lucide/svelte/icons/info";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import DeviceAvatar, { SETTINGS_ROW_AVATAR_SIZE } from "$lib/components/updates/DeviceAvatar.svelte";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import MaskedCodeInput from "$lib/components/ui/MaskedCodeInput.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { SERVER_GUIDE_URL, syncServerErrorLabel, syncServerLines } from "$lib/sync/server";
  import { IDLE_SYNC_ACTIONS, runSyncAction, type SyncActionAccess, type SyncActionState } from "./sync-action-state";

  /**
   * The vault's relay or anchor server. As a `row` it is one Settings row whose dialog adds the server or shows it; as
   * a `device` it lists a connected server among the devices, with its details behind Manage, and lists nothing
   * without one; `inline` shows the add form or the details in place, inside another dialog.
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

  /** The text every anchor server setup code starts with. */
  const ANCHOR_CODE_PREFIX = "ganbaru-anchor:";

  const { t } = getLocalization();
  let server = $state<SyncServerView | null>(null);
  let loading = $state(true);
  let loadFailed = $state(false);
  let actions = $state<SyncActionState<"server">>(IDLE_SYNC_ACTIONS);
  const actionAccess: SyncActionAccess<"server"> = { read: () => actions, write: (next) => { actions = next; } };
  const busy = $derived(actions.running.length > 0);
  let code = $state("");
  let takeAnchor = $state(true);
  /** Whether an anchor server is being added and the form stays up to repeat it with the same code. */
  let resuming = $state(false);
  let removeConfirming = $state(false);
  /** Whether the dialog with the code form or the server details is open. */
  let open = $state(false);

  const lines = $derived(server ? syncServerLines(t, server) : []);
  const isAnchorCode = $derived(code.trim().startsWith(ANCHOR_CODE_PREFIX));
  const rowDescription = $derived.by(() => {
    if (busy) return t("sync.server.changing");
    if (resuming) return t("sync.server.waiting");
    if (!server) return loading ? t("sync.server.checking") : t("sync.server.description");
    const mode = server.mode === "relay" ? t("sync.server.relay") : t("sync.server.anchor");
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
    return cause instanceof SyncServerError ? syncServerErrorLabel(t, cause) : t("sync.server.errors.failed");
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const entered = code.trim();
    if (entered.length === 0) return;
    const outcome = await runSyncAction(actionAccess, "server", async () => {
      onAddStarted?.();
      try {
        const step = await addSyncServer(entered, isAnchorCode && takeAnchor);
        resuming = step === "waitingForAnchor";
        if (!resuming) {
          code = "";
          open = false;
        }
        return step;
      } finally {
        await refresh();
        await onAddEnded?.();
      }
    }, { success: addedMessage, failure: errorMessage, exclusive: true });
    if (outcome.ok) onChanged?.(addedMessage(outcome.result));
  }

  function addedMessage(step: SyncServerAddStep): string {
    if (step === "active") return t("sync.server.anchorActive");
    if (step === "waitingForAnchor") return t("sync.server.anchorWaiting");
    return t("sync.server.added");
  }

  function removedMessage(removal: SyncServerRemoval): string {
    if (removal.relayCleared) return t("sync.server.removed");
    return removal.problem === null ? t("sync.server.removedAnchor") : t("sync.server.removedRelayKept");
  }

  async function remove(): Promise<void> {
    removeConfirming = false;
    const outcome = await runSyncAction(actionAccess, "server", async () => {
      const removal = await removeSyncServer();
      open = false;
      await refresh();
      return removal;
    }, { success: removedMessage, failure: errorMessage, exclusive: true });
    if (outcome.ok) onChanged?.(removedMessage(outcome.result));
  }

  async function openGuide(url: string): Promise<void> {
    try {
      await openUrl(url);
    } catch (cause: unknown) {
      console.warn("server setup guide could not be opened", cause);
    }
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
  {#if server || resuming || busy}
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
  <button type="button" class={buttonClass} disabled={!open && !server && !resuming && !busy && (loading || loadFailed)} onclick={() => { open = true; }}>
    {#if busy}
      <LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />
    {:else if server && !resuming}
      <Settings2 size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {:else if canManage}
      <Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {:else}
      <Info size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
    {/if}
    {server && !resuming ? t("sync.manage") : canManage ? t("sync.server.add") : t("sync.details")}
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
  {#if loadFailed && !server}
    <Notice class="px-1 text-[0.8rem] leading-5" message={t("sync.server.loadFailed")} copy={false} onRetry={refresh} />
  {:else if server && !resuming}
    <div class="flex min-w-0 flex-col gap-0.5 px-1 text-[0.8rem] leading-5" role="status">
      <div class="text-foreground">{server.mode === "relay" ? t("sync.server.relay") : t("sync.server.anchor")}</div>
      {#each lines as line (line)}
        <div class="min-w-0 break-all text-muted-foreground">{line}</div>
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
        <button type="button" class={buttonClass} disabled={busy} onclick={() => { removeConfirming = true; }}>
          <CircleMinus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("sync.server.remove")}
        </button>
      {/if}
    </div>
  {:else if !loading || resuming || busy}
    {#if canManage || busy}
      <form class="flex min-w-0 flex-col gap-2 px-1" onsubmit={(event) => void add(event)}>
        <label class="text-[0.8rem] text-muted-foreground" for="sync-server-code">{t("sync.server.codeLabel")}</label>
        <MaskedCodeInput
          id="sync-server-code"
          class="field w-full px-3 font-mono text-sm"
          clearLabel={t("common.clearCode")}
          dir="ltr"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          placeholder={t("sync.server.codePlaceholder")}
          bind:value={code}
          disabled={busy}
        />
        {#if isAnchorCode}
          <p class="text-[0.8rem] leading-5 text-foreground">{t("sync.server.anchorReadable")}</p>
          <label class="flex min-w-0 items-start gap-2 text-[0.8rem] leading-5 text-foreground">
            <Checkbox class="mt-0.5" bind:checked={takeAnchor} disabled={busy} />
            <span class="min-w-0">{t("sync.server.takeAnchor")}</span>
          </label>
        {/if}
        <div class="flex flex-wrap gap-2">
          <button type="submit" class={buttonClass} disabled={busy || code.trim().length === 0}>
            {#if busy}<LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />{:else}<Plus size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />{/if}
            {busy ? t("sync.server.adding") : t("sync.server.add")}
          </button>
        </div>
      </form>
    {:else}
      <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("sync.server.adminOnly")}</p>
    {/if}
  {/if}

  <div class="flex flex-wrap gap-x-4 gap-y-1 px-1">
    <button type="button" class="text-[0.8rem] text-muted-foreground underline underline-offset-2" onclick={() => void openGuide(`${SERVER_GUIDE_URL}#do-you-need-a-server`)}>
      {t("sync.server.placesGuide")}
    </button>
    <button type="button" class="text-[0.8rem] text-muted-foreground underline underline-offset-2" onclick={() => void openGuide(`${SERVER_GUIDE_URL}#anchor-or-relay`)}>
      {t("sync.server.guide")}
    </button>
  </div>

  {@render feedback()}
{/snippet}

{#if open}
  <SettingsDialog title={t("sync.server.heading")} onClose={() => { open = false; }}>
    {@render body()}
  </SettingsDialog>
{/if}

{#if removeConfirming}
  <ConfirmDialog
    title={t("sync.server.removeTitle")}
    message={t("sync.server.removeMessage")}
    confirmLabel={t("sync.server.remove")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void remove()}
    onCancel={() => { removeConfirming = false; }}
  />
{/if}
