<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import type { Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { containMusicDialogFocus } from "$lib/music/builder/dialog-focus";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  type DialogSize = "small" | "medium" | "large";

  let {
    title,
    titleId,
    description,
    size = "medium",
    steady = false,
    fillNarrow = false,
    role = "dialog",
    dismissDisabled = false,
    enterAction,
    enterDisabled = false,
    onDismiss,
    onClose,
    closeDisabled = dismissDisabled,
    leading,
    toolbar,
    children,
    footer,
  }: {
    title: string;
    titleId: string;
    description?: string;
    size?: DialogSize;
    /** Keeps one height whatever the dialog shows, for content that changes while it is open. */
    steady?: boolean;
    /** Takes the whole screen but a small margin on a phone, for a list that needs the room. */
    fillNarrow?: boolean;
    role?: "dialog" | "alertdialog";
    dismissDisabled?: boolean;
    enterAction?: () => void;
    enterDisabled?: boolean;
    onDismiss: () => void;
    /** Shows a close button in the corner, for a dialog that is not a question answered by the buttons of its footer. */
    onClose?: () => void;
    closeDisabled?: boolean;
    leading?: Snippet;
    /** Controls that stay above the content while it scrolls. */
    toolbar?: Snippet;
    children?: Snippet;
    footer?: Snippet;
  } = $props();

  const { t } = getLocalization();
  const widthClass = $derived(
    size === "small" ? "max-w-md" : size === "large" ? "max-w-2xl" : "max-w-xl",
  );

  const backdropPress = createBackdropPress();

  function dismiss(): void {
    if (!dismissDisabled) onDismiss();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  data-music-builder-dialog
  class={`fixed z-90 flex items-center justify-center [--dialog-gap:1rem] ${fillNarrow ? "max-sm:[--dialog-gap:0.5rem]" : ""}`}
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + var(--dialog-gap)) calc(var(--safe-area-right) + var(--dialog-gap)) calc(var(--safe-area-bottom) + var(--dialog-gap)) calc(var(--safe-area-left) + var(--dialog-gap));"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) dismiss(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:containMusicDialogFocus={{
      onEscape: dismiss,
      escapeDisabled: dismissDisabled,
      onEnter: enterAction,
      enterDisabled,
    }}
    class={`relative z-10 flex max-h-full w-full ${widthClass} ${steady ? "h-160" : ""} ${fillNarrow ? "max-sm:h-full" : ""} flex-col overflow-hidden surface-dialog outline-none`}
    style="--foreground: var(--card-foreground);"
    {role}
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <header class="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5 sm:px-8 sm:pt-6">
      {#if leading}<div class="shrink-0">{@render leading()}</div>{/if}
      <div class="min-w-0 flex-1">
        <h2 id={titleId} class="text-base font-semibold text-foreground">{title}</h2>
        {#if description}<p class="mt-1 text-sm leading-relaxed text-muted-foreground">{description}</p>{/if}
      </div>
      {#if onClose}
        <button type="button" data-dialog-close class="-my-1 -mr-2 grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50 pointer-coarse:size-10" aria-label={t("common.close")} onclick={onClose} disabled={closeDisabled}><X size={16} /></button>
      {/if}
    </header>
    {#if toolbar}<div class="shrink-0 px-5 pb-2 sm:px-8">{@render toolbar()}</div>{/if}
    {#if children}
      <div use:scrollEdgeFadeAction class="min-h-0 flex-1 overflow-y-auto px-5 pb-5 sm:px-8" data-music-scrollable="true">
        {@render children()}
      </div>
    {/if}
    {#if footer}
      <footer class="flex shrink-0 flex-wrap items-center justify-start gap-2 px-5 pb-5 sm:px-8">
        {@render footer()}
      </footer>
    {/if}
  </div>
</div>
