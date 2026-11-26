<!--
  @component
  A modal bottom sheet for phone surfaces: it rests on the bottom edge above the system navigation and the keyboard,
  grows with its content up to most of the screen, and scrolls inside. The backdrop, Android Back, and Escape close it.
  Pickers and menus opened from inside stack above it.
-->
<script lang="ts">
  import { onMount, setContext, tick, type Snippet } from "svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";

  let {
    label,
    onClose,
    children,
    rootAttributes = {},
    onEscape,
    onKeydown,
  }: {
    /** Accessible name of the sheet. */
    label: string;
    onClose: () => void;
    children: Snippet;
    /** Data attributes for the sheet element, such as the `data-floating-root` a menu inside portals into. */
    rootAttributes?: Record<`data-${string}`, string | boolean>;
    /** Takes Escape first, for example to close a menu inside the sheet; returns whether it did. */
    onEscape?: () => boolean;
    /** Sees every other key first, for example to move focus inside an open menu. */
    onKeydown?: (event: KeyboardEvent) => void;
  } = $props();

  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  // Nested menus inside the sheet close before the sheet on Back.
  setContext("ganbaru-mobile-nested-back", (handle: () => void) => mobileBackStack.activate({ handle }));
  let element = $state<HTMLDivElement>();

  onMount(() => {
    const deactivateBack = mobileBackStack.activate({ handle: () => onClose() });
    const deactivateKeyboard = activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape") {
        onKeydown?.(event);
        return event.defaultPrevented;
      }
      event.preventDefault();
      if (!onEscape?.()) onClose();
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
  use:portal
  data-app-floating-surface
  class="bottom-sheet-frame fixed z-80 flex flex-col justify-end"
  onpointerdown={backdropPress.start}
  onclick={(event) => { if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={element}
    {...rootAttributes}
    class="bottom-sheet surface-floating relative z-10 flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none outline-none"
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <div class="bottom-sheet-grabber" aria-hidden="true"></div>
    {@render children()}
  </div>
</div>

<style>
  /* The visible viewport above the keyboard; the sheet rests on its bottom edge, clear of the system navigation. */
  .bottom-sheet-frame { left:var(--visual-viewport-offset-left); top:var(--visual-viewport-offset-top); width:var(--visual-viewport-width); height:var(--visual-viewport-height); padding:calc(var(--safe-area-top) + 2.5rem) var(--safe-area-right) 0 var(--safe-area-left); }
  .bottom-sheet { max-height:100%; padding-bottom:var(--safe-area-bottom); }
  .bottom-sheet-grabber { flex:0 0 auto; align-self:center; width:2.25rem; height:2px; margin-block:0.625rem 0.25rem; border-radius:9999px; background:var(--foreground); opacity:0.5; }
</style>
