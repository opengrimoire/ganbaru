<script lang="ts">
  import { onMount, tick, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";

  /**
   * Modal that guides the user through steps, with the look of the Add device dialog: a large title that may hold
   * tabs, the steps, and Close at the end. The wide size fits long commands: its height is limited, and the steps scroll
   * between the title and Close. It lives under the document body, above whatever opened it, and closes on
   * the backdrop, Escape, and the Android back gesture.
   */
  let {
    title,
    layer = "first",
    size = "regular",
    intro,
    routeKey,
    footer,
    onClose,
    children,
  }: {
    title: string | Snippet;
    /** Stacking order: above the page and its settings, or above any other dialog. */
    layer?: "first" | "second";
    size?: "regular" | "wide";
    /** A short text under the title, which stays in place while the steps scroll. */
    intro?: Snippet;
    /** Offers a key to the content before the dialog handles it, and answers whether the content claimed it. */
    routeKey?: (event: KeyboardEvent) => boolean;
    /** Actions beside Close, at the start of the row. */
    footer?: Snippet;
    onClose: () => void;
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  const titleId = $props.id();
  const mobileBackStack = getMobileBackStack();
  const androidSystemBackAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back");
  let dialog = $state<HTMLDivElement | null>(null);
  let body = $state<HTMLDivElement | null>(null);

  // The modal layer captures keys before the controls see them, so it offers them to the content here.
  function handleKeydown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (routeKey?.(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    const deactivateBack = androidSystemBackAvailable ? mobileBackStack.activate({ handle: () => onClose() }) : null;
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      // Focus starts on the part that scrolls, so the arrow keys scroll it.
      if (dialog) deactivateFocus = activateModalFocus(dialog, size === "wide" && body ? body : dialog);
    });
    return () => {
      deactivateKeyboard();
      deactivateBack?.();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class={cn("fixed flex items-center justify-center", layer === "first" ? "z-90" : "z-120")}
  data-app-floating-surface
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onclick={(event) => { event.stopPropagation(); onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class={cn(
      "relative z-10 w-full overflow-y-auto surface-dialog px-5 py-5 outline-none sm:px-8",
      size === "wide" ? "flex max-h-[min(100%,40rem)] max-w-3xl flex-col" : "max-h-full max-w-md",
    )}
    role="dialog"
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <h2 id={titleId} class={cn("shrink-0 text-lg leading-8 font-semibold text-foreground", intro ? "mb-2" : "mb-5")}>
      {#if typeof title === "string"}{title}{:else}{@render title()}{/if}
    </h2>
    {#if intro}<div class="mb-4 shrink-0">{@render intro()}</div>{/if}
    <!-- The minimum height keeps the steps usable in a very short window, where the whole dialog scrolls instead. -->
    <div
      bind:this={body}
      class={cn("outline-none", size === "wide" && "-mx-5 min-h-32 overflow-y-auto overscroll-contain px-5 sm:-mx-8 sm:px-8")}
      tabindex="-1"
    >
      {@render children()}
    </div>
    <div class="mt-5 flex shrink-0 flex-wrap items-center gap-2">
      {@render footer?.()}
      <button
        type="button"
        class="ms-auto inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent pointer-coarse:min-h-11"
        onclick={onClose}
      >{t("common.close")}</button>
    </div>
  </div>
</div>
