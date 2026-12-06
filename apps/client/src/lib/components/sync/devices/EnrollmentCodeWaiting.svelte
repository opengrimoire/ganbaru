<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { onMount, tick } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { portal } from "$lib/utils/portal";

  /**
   * A modal with the code an enrolling device waits on while the coordinator user compares it. The answer comes from
   * the other device, so it closes on its own once the join ends.
   */
  let { code }: { code: string } = $props();

  const { t } = getLocalization();
  let dialog = $state<HTMLDivElement | null>(null);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) trapModalTabKey(dialog, event);
    // Keys stay inside the modal so the screen underneath does not act on them while the join waits.
    event.stopPropagation();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog);
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<div
  use:portal
  class="fixed z-120 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col items-center gap-3 overflow-y-auto px-5 py-5 text-center outline-none sm:px-8"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="enrollment-waiting-title"
    aria-describedby="enrollment-waiting-message"
    tabindex="-1"
    onkeydown={handleKeydown}
  >
    <h2 id="enrollment-waiting-title" class="text-base font-semibold text-foreground">{t("syncDevices.enrollmentWaitingTitle")}</h2>
    <div class="space-y-1">
      <p class="text-[0.8rem] text-muted-foreground">{t("syncDevices.enrollmentCode")}</p>
      <p class="font-mono text-2xl font-semibold tracking-wider text-foreground" dir="ltr">{code}</p>
    </div>
    <p id="enrollment-waiting-message" class="mx-auto max-w-sm text-[0.8rem] leading-5 text-muted-foreground">
      {t("syncDevices.enrollmentWaiting")}
    </p>
    <LoaderCircle size={18} strokeWidth={1.8} class="animate-spin text-muted-foreground" aria-hidden="true" />
  </div>
</div>
