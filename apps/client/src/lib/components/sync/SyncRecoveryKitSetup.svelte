<script lang="ts">
  import { onMount } from "svelte";
  import {
    confirmSyncRecoveryKitSaved,
    createSyncRecoveryKit,
    getSyncRecoveryKitState,
    type SyncRecoveryKitState,
  } from "$lib/api/sync";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import SettingsActionRow from "$lib/components/settings/SettingsActionRow.svelte";
  import SyncKitUnsavedMark from "./SyncKitUnsavedMark.svelte";
  import SettingsDialog from "$lib/components/settings/SettingsDialog.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";
  import SyncRecoveryKitSheet from "./SyncRecoveryKitSheet.svelte";

  /**
   * Creates the recovery kit of a vault that does not sync yet. The vault keeps the kit's public
   * keys, its first link starts the sync space with them, and its encrypted backups open with it.
   */
  let {
    buttonClass,
    printable = true,
  }: {
    buttonClass: string;
    /** Whether the kit sheet offers its printable page; false where the platform cannot print. */
    printable?: boolean;
  } = $props();

  const { t } = getLocalization();
  let kitState = $state<SyncRecoveryKitState | null>(null);
  let busy = $state(false);
  let failure = $state("");
  let replacing = $state(false);
  /** Whether the dialog that shows the waiting kit is open. */
  let open = $state(false);
  let generation = 0;
  /** Advances when the active vault changes, so an action started for the previous vault cannot report into this one. */
  let vaultEpoch = 0;

  async function load(): Promise<void> {
    const expected = ++generation;
    try {
      const next = await getSyncRecoveryKitState();
      if (expected === generation) kitState = next;
    } catch (cause: unknown) {
      if (expected !== generation) return;
      console.warn("recovery kit state could not be loaded", cause);
      failure = t("sync.kit.loadFailed");
    }
  }

  onMount(() => {
    void load();
    return onActiveVaultIdentityChange(() => {
      vaultEpoch += 1;
      kitState = null;
      failure = "";
      replacing = false;
      open = false;
      void load();
    });
  });

  function retryLoad(): Promise<void> {
    failure = "";
    return load();
  }

  async function create(): Promise<void> {
    replacing = false;
    if (busy) return;
    busy = true;
    failure = "";
    const epoch = vaultEpoch;
    try {
      await createSyncRecoveryKit();
      if (epoch === vaultEpoch) open = true;
    } catch (cause: unknown) {
      console.warn("recovery kit could not be created", cause);
      if (epoch === vaultEpoch) failure = t("sync.kit.createFailed");
    } finally {
      busy = false;
      await load();
    }
  }

  async function confirmSaved(lastGroup: string): Promise<boolean> {
    try {
      const saved = await confirmSyncRecoveryKitSaved(lastGroup);
      if (saved) open = false;
      return saved;
    } finally {
      await load();
    }
  }
</script>

<!-- The row shows while the kit state loads, with its action once known, so the rows below it keep their place. -->
{#if kitState || !failure}
  {@const kit = kitState}
  <div class="flex min-w-0 flex-col gap-2">
    <SettingsActionRow
      label={t("sync.kit.heading")}
      description={t("sync.kit.description")}
      actions={kit ? kitActions : undefined}
    >
      {#snippet labelAdornment()}{#if kit?.pending}<SyncKitUnsavedMark />{/if}{/snippet}
    </SettingsActionRow>
    {#if failure}
      <Notice class="px-1 text-[0.8rem] leading-5" message={failure} copy={false} />
    {/if}
  </div>
  {#if open && kit?.pending}
    <SettingsDialog title={t("sync.kit.heading")} onClose={() => { open = false; }}>
      <SyncRecoveryKitSheet kit={kit.pending} {buttonClass} {printable} onConfirm={confirmSaved} />
    </SettingsDialog>
  {/if}
{:else}
  <Notice class="px-1 text-[0.8rem] leading-5" message={failure} copy={false} onRetry={retryLoad} />
{/if}

{#snippet kitActions()}
  {#if kitState}
    {@const kit = kitState}
    {#if kit.pending}
      <button type="button" class={buttonClass} onclick={() => { open = true; }}>
        <KeyRound size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("sync.kit.save")}
      </button>
    {:else}
      <button
        type="button"
        class={buttonClass}
        disabled={busy}
        onclick={() => { if (kit.stored) replacing = true; else void create(); }}
      >
        {#if busy}
          <LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />
        {:else if kit.stored}
          <RotateCcw size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {:else}
          <KeyRound size={14} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {/if}
        {kit.stored ? t("sync.kit.replaceShort") : t("sync.kit.createShort")}
      </button>
    {/if}
  {/if}
{/snippet}

{#if replacing}
  <ConfirmDialog
    title={t("sync.kit.replaceTitle")}
    message={t("sync.kit.replaceMessage")}
    confirmLabel={t("sync.kit.replace")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => void create()}
    onCancel={() => { replacing = false; }}
  />
{/if}
