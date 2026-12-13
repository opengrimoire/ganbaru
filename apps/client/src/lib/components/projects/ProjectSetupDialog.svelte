<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { onMount } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus } from "$lib/modal-focus";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import ProjectSetup from "./ProjectSetup.svelte";

  /** The dialog a window without projects opens in place of a new tab, to add the first ones. */
  let {
    onDone,
    onClose,
  }: {
    /** Runs once the vault has projects, with the first one the person added, or null when they came from elsewhere. */
    onDone: (projectId: string | null) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const backdropPress = createBackdropPress();
  let dialog = $state<HTMLDivElement | null>(null);
  let saving = $state(false);
  /** The screen focuses its first field as it mounts, so it waits until the dialog has taken the focus. */
  let focused = $state(false);

  function dismiss(): void {
    if (!saving) onClose();
  }

  function handleKeydown(event: KeyboardEvent): boolean {
    if (event.key !== "Escape" || event.isComposing) return false;
    event.preventDefault();
    dismiss();
    return true;
  }

  onMount(() => {
    const deactivateKeyboard = activateIsolatingKeyboardLayer(handleKeydown);
    const deactivateFocus = dialog ? activateModalFocus(dialog, dialog) : () => undefined;
    queueMicrotask(() => (focused = true));
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class="fixed inset-0 z-70 flex items-center justify-center p-2"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) dismiss(); }}
>
  <div class="surface-backdrop pointer-events-none absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative z-10 flex w-[min(1000px,calc(100vw-1rem))] flex-col overflow-hidden outline-none"
    style="--foreground: var(--card-foreground); --background: var(--card); height: min(680px, calc(100dvh - var(--titlebar-h) - 12px));"
    role="dialog"
    aria-modal="true"
    aria-label={t("vaultSetup.ownProjects.headline")}
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <button type="button" class="dialog-icon-button absolute top-3 right-3 z-10" aria-label={t("common.close")} disabled={saving} onclick={dismiss}><X size={16} /></button>
    {#if focused}<ProjectSetup bind:saving {onDone} />{/if}
  </div>
</div>
