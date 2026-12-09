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

  /** A finger dragging the sheet down by its grabber, with how far it has moved. */
  type SheetDrag = { pointerId: number; originY: number; deltaY: number };
  /** Share of the sheet height a drag must pass to close it on release. */
  const DISMISS_SHARE = 0.25;
  /** Distance in CSS pixels a drag passes to close the sheet however tall it is. */
  const DISMISS_MIN_PX = 96;
  let drag = $state<SheetDrag | null>(null);
  const dragOffset = $derived(drag ? Math.max(0, drag.deltaY) : 0);

  function startDrag(event: PointerEvent): void {
    if (event.button !== 0 || drag) return;
    if (event.currentTarget instanceof Element) event.currentTarget.setPointerCapture(event.pointerId);
    drag = { pointerId: event.pointerId, originY: event.clientY, deltaY: 0 };
  }

  function moveDrag(event: PointerEvent): void {
    if (drag?.pointerId === event.pointerId) drag = { ...drag, deltaY: event.clientY - drag.originY };
  }

  /** Closes the sheet when the drag went far enough down, and lets it settle back otherwise. */
  function endDrag(event: PointerEvent): void {
    if (drag?.pointerId !== event.pointerId) return;
    const height = element?.offsetHeight ?? 0;
    const dismiss = event.type === "pointerup" && dragOffset > Math.min(DISMISS_MIN_PX, height * DISMISS_SHARE);
    drag = null;
    if (dismiss) onClose();
  }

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
    class:bottom-sheet-settling={drag === null}
    style:transform={dragOffset > 0 ? `translateY(${dragOffset}px)` : undefined}
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <!-- Dragging the grabber down closes the sheet, as on the Calendar event sheet. -->
    <div
      class="bottom-sheet-handle"
      aria-hidden="true"
      onpointerdown={startDrag}
      onpointermove={moveDrag}
      onpointerup={endDrag}
      onpointercancel={endDrag}
    ><div class="bottom-sheet-grabber"></div></div>
    {@render children()}
  </div>
</div>

<style>
  /* The visible viewport above the keyboard; the sheet rests on its bottom edge, clear of the system navigation. */
  .bottom-sheet-frame { left:var(--visual-viewport-offset-left); top:var(--visual-viewport-offset-top); width:var(--visual-viewport-width); height:var(--visual-viewport-height); padding:calc(var(--safe-area-top) + 2.5rem) var(--safe-area-right) 0 var(--safe-area-left); }
  /* A sheet spans the screen width, past the side margin of floating surfaces, and its rows take the note text size and a full touch height. */
  .bottom-sheet { max-width:none; max-height:100%; padding-bottom:var(--safe-area-bottom); border-inline:0; --panel-font-size:var(--paragraph-font-size); --panel-detail-font-size:calc(var(--paragraph-font-size) * 0.875); --panel-row-height:3rem; font-size:var(--panel-font-size); }
  .bottom-sheet :global(.menu-item > svg) { width:1.25rem; height:1.25rem; }
  .bottom-sheet { animation:bottom-sheet-enter 200ms ease-out; }
  @keyframes bottom-sheet-enter { from { transform:translateY(3rem); opacity:0; } }
  @media (prefers-reduced-motion: reduce) { .bottom-sheet { animation:none; } }
  .bottom-sheet-settling { transition:transform 180ms ease-out; }
  .bottom-sheet-handle { flex:0 0 auto; display:flex; justify-content:center; padding-block:0.75rem 0.5rem; touch-action:none; cursor:grab; }
  .bottom-sheet-grabber { width:2.25rem; height:2px; border-radius:9999px; background:var(--foreground); opacity:0.5; }
</style>
