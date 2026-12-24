<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import type { PendingEnrollment } from "$lib/api/sync-devices";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import DeviceTitle from "./DeviceTitle.svelte";
  import PairingModal from "./PairingModal.svelte";

  /**
   * A modal on the coordinator that asks the user to compare the code an enrolling device shows before admitting it.
   * It stays until the user answers: Escape declines, and approving takes a click so a stray key never admits a device.
   */
  let {
    pending,
    busy,
    error = null,
    onRespond,
  }: {
    pending: PendingEnrollment;
    busy: boolean;
    /** Why the last answer failed, shown above the buttons. */
    error?: string | null;
    onRespond: (approve: boolean) => void;
  } = $props();

  const { t } = getLocalization();
  let declineButton = $state<HTMLButtonElement | null>(null);

  function handleKey(event: KeyboardEvent): boolean {
    if (event.key !== "Escape") return false;
    if (!busy) onRespond(false);
    return true;
  }
</script>

<PairingModal labelledBy="enrollment-approval-title" initialFocus={() => declineButton} onKey={handleKey}>
  <DeviceTitle id="enrollment-approval-title" kind={pending.deviceKind} label={pending.deviceLabel} />
  <div class="space-y-1">
    <p class="text-[0.8rem] text-muted-foreground">{t("syncDevices.enrollmentCode")}</p>
    <p class="font-mono text-2xl font-semibold tracking-wider text-foreground" dir="ltr">{pending.code}</p>
  </div>
  {#if error}
    <Notice class="w-full justify-center text-[0.8rem] leading-5" message={error} />
  {/if}
  <div class="flex flex-wrap justify-center gap-2">
    <button
      type="button"
      bind:this={declineButton}
      class="inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent disabled:pointer-events-none disabled:opacity-55"
      disabled={busy}
      onclick={() => onRespond(false)}
    >
      {t("syncDevices.enrollmentDecline")}
    </button>
    <button
      type="button"
      class="inline-flex min-h-9 items-center justify-center gap-1.5 rounded-md bg-primary px-3 text-[0.8rem] font-medium text-primary-foreground hover:bg-primary/90 disabled:pointer-events-none disabled:opacity-55"
      disabled={busy}
      onclick={() => onRespond(true)}
    >
      {#if busy}<LoaderCircle size={14} class="animate-spin" />{/if}
      {t("syncDevices.enrollmentApprove")}
    </button>
  </div>
</PairingModal>
