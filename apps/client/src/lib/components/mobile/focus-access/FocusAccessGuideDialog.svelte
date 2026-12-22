<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { onMount, tick } from "svelte";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { FocusAccessStep } from "$lib/mobile/focus-access-steps";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import FocusAccessGuide from "./FocusAccessGuide.svelte";

  /** Plays the onboarding's drawing of how to turn a permission on, outside the onboarding. */
  let {
    step,
    appLabel,
    title,
    onOpenSettings,
    onClose,
  }: {
    step: FocusAccessStep;
    appLabel: string;
    title: string;
    onOpenSettings: () => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  let dialog = $state<HTMLDivElement | null>(null);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape") return;
    event.preventDefault();
    onClose();
  }

  onMount(() => {
    const deactivateBack = mobileBackStack.activate({ handle: () => onClose() });
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class="fixed inset-0 z-90 flex items-center justify-center"
  style="padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="guide-dialog surface-dialog relative z-10 flex w-full max-w-sm flex-col overflow-hidden outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="focus-access-guide-dialog-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <header class="flex items-center justify-between gap-3 px-5 pt-4 pb-1">
      <h2 id="focus-access-guide-dialog-title" class="truncate text-[1rem] font-semibold">{title}</h2>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} onclick={onClose}><X size={16} /></button>
    </header>
    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 py-3">
      <FocusAccessGuide {step} {appLabel} />
    </div>
    <footer class="flex justify-end px-5 pt-2 pb-4">
      <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} onclick={onOpenSettings}>{t("mobile.focusOnboarding.openSettings")}</button>
    </footer>
  </div>
</div>

<style>
  .guide-dialog { height: min(34rem, 100%); }
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover { background: var(--accent); color: var(--foreground); }
  @media (pointer: coarse) { .dialog-icon-button { width: 2.5rem; height: 2.5rem; } }
</style>
