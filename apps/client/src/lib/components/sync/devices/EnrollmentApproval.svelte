<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import { onMount, tick } from "svelte";
  import type { PendingEnrollment } from "$lib/api/sync-devices";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { portal } from "$lib/utils/portal";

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
  let dialog = $state<HTMLDivElement | null>(null);
  let declineButton = $state<HTMLButtonElement | null>(null);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      event.stopPropagation();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!busy) onRespond(false);
      return;
    }
    // Other keys stay inside the modal so the screen underneath does not act on them.
    event.stopPropagation();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, declineButton);
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- The request answers whatever screen is open, so the modal leaves any stacking layer of its caller for the body. -->
<div
  use:portal
  class="fixed z-120 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col items-center gap-4 overflow-y-auto px-5 py-5 text-center outline-none sm:px-8"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="enrollment-approval-title"
    aria-describedby="enrollment-approval-instructions"
    tabindex="-1"
    onkeydown={handleKeydown}
  >
    <div class="space-y-1">
      <h2 id="enrollment-approval-title" class="text-base font-semibold text-foreground">
        {t("syncDevices.enrollmentApprovalTitle")}
      </h2>
      <p class="flex min-w-0 items-center justify-center gap-1.5 text-sm text-foreground">
        {#if pending.deviceKind === "computer"}
          <Monitor size={15} strokeWidth={1.8} class="shrink-0 opacity-70" aria-hidden="true" />
        {:else}
          <Smartphone size={15} strokeWidth={1.8} class="shrink-0 opacity-70" aria-hidden="true" />
        {/if}
        <span class="min-w-0 truncate" dir="auto">{pending.deviceLabel}</span>
      </p>
    </div>
    <div class="space-y-1">
      <p class="text-[0.8rem] text-muted-foreground">{t("syncDevices.enrollmentCode")}</p>
      <p class="font-mono text-2xl font-semibold tracking-wider text-foreground" dir="ltr">{pending.code}</p>
    </div>
    <p id="enrollment-approval-instructions" class="mx-auto max-w-sm text-[0.8rem] leading-5 text-muted-foreground">
      {t("syncDevices.enrollmentApprovalInstructions")}
    </p>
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
        {`${t("syncDevices.enrollmentDecline")} (${t("common.escapeKey")})`}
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
  </div>
</div>
