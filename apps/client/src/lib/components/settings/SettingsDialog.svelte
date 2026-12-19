<!--
  @component
  A dialog for the details and less common actions behind a Settings row. The close button, the backdrop, Android Back,
  and Escape close it. A ConfirmDialog opened from its content belongs after it in the markup, so it stacks above.
-->
<script lang="ts">
  import { onMount, setContext, tick, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";

  let {
    title,
    onClose,
    children,
  }: {
    title: string;
    onClose: () => void;
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const androidSystemBackAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back");
  const backdropPress = createBackdropPress();
  const titleId = $props.id();
  // Nested menus close before the dialog on Back.
  setContext("ganbaru-mobile-nested-back", (handle: () => void) => mobileBackStack.activate({ handle }));
  let element = $state<HTMLDivElement>();

  onMount(() => {
    const deactivateBack = androidSystemBackAvailable
      ? mobileBackStack.activate({ handle: () => onClose() })
      : () => undefined;
    const deactivateKeyboard = activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape") return event.defaultPrevented;
      event.preventDefault();
      onClose();
      return true;
    });
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (element) deactivateFocus = activateModalFocus(element, element);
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
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={element}
    data-floating-root
    class="surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col overflow-y-auto px-5 py-5 outline-none sm:px-8"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <div class="mb-4 flex shrink-0 items-center justify-between gap-3">
      <h2 id={titleId} class="min-w-0 text-[1rem] font-semibold text-foreground">{title}</h2>
      <button
        type="button"
        class="flex size-8 shrink-0 items-center justify-center rounded-md text-xl leading-none text-muted-foreground hover:bg-accent hover:text-foreground"
        aria-label={t("common.close")}
        onclick={onClose}
      >
        &times;
      </button>
    </div>
    <div class="-mx-1 flex min-w-0 flex-col gap-3">
      {@render children()}
    </div>
  </div>
</div>
