<!--
  @component
  A modal bottom sheet for phone surfaces: it rests on the bottom edge above the system navigation and the keyboard,
  grows with its content up to most of the screen, and scrolls inside. The backdrop, Android Back, and Escape close it.
  Pickers and menus opened from inside stack above it.
  With `draggable`, it instead fills most of the screen and rests at a peek or at full height, following drags on its
  grabber and content; the content marks its scroller with `data-sheet-scroll` so the sheet sizes itself to it.
-->
<script lang="ts">
  import { onMount, setContext, tick, type Snippet } from "svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import { DraggableSheetController } from "$lib/mobile/draggable-sheet.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";

  let {
    label,
    onClose,
    children,
    rootAttributes = {},
    onEscape,
    onKeydown,
    draggable = false,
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
    /** Whether the sheet rests at a peek or full height and follows vertical drags, as the event panel sheet does. */
    draggable?: boolean;
  } = $props();

  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  // Nested menus inside the sheet close before the sheet on Back.
  setContext("ganbaru-mobile-nested-back", (handle: () => void) => mobileBackStack.activate({ handle }));
  let element = $state<HTMLDivElement>();
  const viewport = getViewport();
  const drag = new DraggableSheetController({
    sheet: () => (draggable ? element : undefined),
    // A mouse cannot drag the sheet, so it opens at full height there.
    startFull: () => !viewport.coarsePointer,
    onClose: () => onClose(),
  });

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
  class:bottom-sheet-frame-draggable={draggable}
  onpointerdown={backdropPress.start}
  onclick={(event) => { if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={element}
    {...rootAttributes}
    class="bottom-sheet surface-floating relative z-10 flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none outline-none"
    class:bottom-sheet-draggable={draggable}
    class:bottom-sheet-settling={draggable && drag.animated}
    style:transform={draggable ? `translate3d(0, ${drag.offset}, 0)` : undefined}
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <div class="bottom-sheet-grabber-block" class:touch-none={draggable} aria-hidden="true"><div class="bottom-sheet-grabber"></div></div>
    {@render children()}
  </div>
</div>

<style>
  /* The visible viewport above the keyboard; the sheet rests on its bottom edge, clear of the system navigation. */
  .bottom-sheet-frame { left:var(--visual-viewport-offset-left); top:var(--visual-viewport-offset-top); width:var(--visual-viewport-width); height:var(--visual-viewport-height); padding:calc(var(--safe-area-top) + 2.5rem) var(--safe-area-right) 0 var(--safe-area-left); }
  .bottom-sheet { max-height:100%; padding-bottom:var(--safe-area-bottom); }
  .bottom-sheet-grabber-block { display:flex; flex:0 0 auto; justify-content:center; padding-block:0.625rem 0.25rem; }
  .bottom-sheet-grabber { width:2.25rem; height:2px; border-radius:9999px; background:var(--foreground); opacity:0.5; }
  /* A draggable sheet fills the frame and moves down to show part of itself; the frame clips what lies below it. */
  .bottom-sheet-frame-draggable { overflow:clip; }
  .bottom-sheet-draggable { height:100%; flex:0 0 auto; }
  .bottom-sheet-settling { transition:transform 280ms cubic-bezier(0.2, 0.8, 0.2, 1); }
  @media (prefers-reduced-motion: reduce) { .bottom-sheet-settling { transition-duration:0ms; } }
</style>
