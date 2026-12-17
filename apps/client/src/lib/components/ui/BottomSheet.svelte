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
  import type { TransitionConfig } from "svelte/transition";
  import { cubicIn, quintOut } from "svelte/easing";
  import { getSheetSurface, sheetSurfaceStyle } from "./sheet-surface";

  let {
    label,
    onClose,
    onBack,
    children,
    rootAttributes = {},
    onEscape,
    onKeydown,
    draggable = false,
    root = "body",
  }: {
    /** Accessible name of the sheet. */
    label: string;
    onClose: () => void;
    /** Takes Android Back and Escape instead of closing, such as to return from a nested step of the sheet to its first one. */
    onBack?: () => void;
    children: Snippet;
    /** Data attributes for the sheet element, such as the `data-floating-root` a menu inside portals into. */
    rootAttributes?: Record<`data-${string}`, string | boolean>;
    /** Takes Escape first, for example to close a menu inside the sheet; returns whether it did. */
    onEscape?: () => boolean;
    /** Sees every other key first, for example to move focus inside an open menu. */
    onKeydown?: (event: KeyboardEvent) => void;
    /** Whether the sheet rests at a peek or full height and follows vertical drags, as the event panel sheet does. */
    draggable?: boolean;
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
  } = $props();

  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  // Nested menus inside the sheet close before the sheet on Back.
  setContext("ganbaru-mobile-nested-back", (handle: () => void) => mobileBackStack.activate({ handle }));
  let element = $state<HTMLDivElement>();
  const viewport = getViewport();
  const sheetDrag = new DraggableSheetController({
    sheet: () => (draggable ? element : undefined),
    // A mouse cannot drag the sheet, so it opens at full height there.
    startFull: () => !viewport.coarsePointer,
    onClose: () => onClose(),
  });

  /** A finger dragging the sheet down by its grabber, with how far it has moved. */
  type SheetDrag = { pointerId: number; originY: number; deltaY: number };
  /** Share of the sheet height a drag must pass to close it on release. */
  const DISMISS_SHARE = 0.25;
  /** Distance in CSS pixels a drag passes to close the sheet however tall it is. */
  const DISMISS_MIN_PX = 96;
  let drag = $state<SheetDrag | null>(null);
  const dragOffset = $derived(drag ? Math.max(0, drag.deltaY) : 0);

  function startDrag(event: PointerEvent): void {
    if (draggable || event.button !== 0 || drag) return;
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

  const surface = getSheetSurface();
  const surfaceStyle = $derived.by(() => {
    const colors = surface?.();
    return colors ? sheetSurfaceStyle(colors) : undefined;
  });

  /** Whether the sheet animates: not under reduced motion, and not where the element cannot animate, such as tests. */
  function motionAllowed(node: Element): boolean {
    if (typeof node.animate !== "function") return false;
    return typeof window.matchMedia !== "function" || !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  /**
   * Slides the sheet up from below the screen edge and back down. A draggable sheet keeps its own resting motion.
   * The sheet travels its full height, so it never pops in partway.
   */
  function slide(node: Element, { duration, easing }: { duration: number; easing: (t: number) => number }): TransitionConfig {
    if (draggable || !motionAllowed(node)) return { duration: 0 };
    return { duration, easing, css: (_t, u) => `transform: translate3d(0, ${u * 100}%, 0);` };
  }

  /** Fades the backdrop with the sheet, so the dimming eases in and out instead of flashing. */
  function fadeBackdrop(node: Element, { duration }: { duration: number }): TransitionConfig {
    if (!motionAllowed(node)) return { duration: 0 };
    return { duration, css: (t) => `opacity: ${t};` };
  }

  onMount(() => {
    const deactivateBack = mobileBackStack.activate({ handle: () => (onBack ?? onClose)() });
    const deactivateKeyboard = activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape") {
        onKeydown?.(event);
        return event.defaultPrevented;
      }
      event.preventDefault();
      if (!onEscape?.()) (onBack ?? onClose)();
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
  use:portal={root}
  data-app-floating-surface
  class="bottom-sheet-frame fixed z-80 flex flex-col justify-end"
  class:bottom-sheet-frame-draggable={draggable}
  onpointerdown={backdropPress.start}
  onclick={(event) => { if (backdropPress.isClick(event)) onClose(); }}
>
  <div
    class="bottom-sheet-backdrop absolute inset-0"
    in:fadeBackdrop|global={{ duration: 320 }}
    out:fadeBackdrop|global={{ duration: 220 }}
  ></div>
  <div
    bind:this={element}
    {...rootAttributes}
    class="bottom-sheet surface-floating relative z-10 flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none outline-none"
    class:bottom-sheet-draggable={draggable}
    class:bottom-sheet-settling={draggable ? sheetDrag.animated : drag === null}
    style={surfaceStyle}
    style:transform={draggable ? `translate3d(0, ${sheetDrag.offset}, 0)` : dragOffset > 0 ? `translateY(${dragOffset}px)` : undefined}
    in:slide|global={{ duration: 320, easing: quintOut }}
    out:slide|global={{ duration: 220, easing: cubicIn }}
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <!-- Dragging the top edge down closes the sheet, as on the Calendar event sheet; a draggable sheet shows a grabber and follows touches on its whole surface instead. -->
    <div
      class="bottom-sheet-handle"
      aria-hidden="true"
      onpointerdown={startDrag}
      onpointermove={moveDrag}
      onpointerup={endDrag}
      onpointercancel={endDrag}
    >{#if draggable}<div class="bottom-sheet-grabber"></div>{/if}</div>
    {@render children()}
  </div>
</div>

<style>
  /* The visible viewport above the keyboard; the sheet rests on its bottom edge, clear of the system navigation. */
  .bottom-sheet-frame { left:var(--visual-viewport-offset-left); top:var(--visual-viewport-offset-top); width:var(--visual-viewport-width); height:var(--visual-viewport-height); padding:calc(var(--safe-area-top) + 2.5rem) var(--safe-area-right) 0 var(--safe-area-left); }
  /* A sheet leaves most of the screen readable, so it dims less than a centered dialog. */
  .bottom-sheet-backdrop { background-color:var(--sheet-backdrop); }
  /* A sheet spans the screen width, past the side margin of floating surfaces, and its rows take the note text size, a full touch height, and the note text side margin. */
  .bottom-sheet { max-width:none; max-height:100%; padding-bottom:var(--safe-area-bottom); border-inline:0; --panel-font-size:var(--paragraph-font-size); --panel-detail-font-size:calc(var(--paragraph-font-size) * 0.875); --panel-row-height:3rem; font-size:var(--panel-font-size); }
  .bottom-sheet :global(.surface-floating-body) { padding-inline:0.75rem; }
  .bottom-sheet :global(.menu-item) { gap:0.875rem; }
  .bottom-sheet :global(.menu-item > svg) { width:1.25rem; height:1.25rem; }
  .bottom-sheet-settling { transition:transform 180ms ease-out; }
  .bottom-sheet-handle { flex:0 0 auto; display:flex; justify-content:center; padding-top:0.75rem; touch-action:none; cursor:grab; }
  .bottom-sheet-grabber { width:2.25rem; height:2px; border-radius:9999px; background:var(--foreground); opacity:0.5; }
  /* A draggable sheet fills the frame and moves down to show part of itself; the frame clips what lies below it. */
  .bottom-sheet-frame-draggable { overflow:clip; }
  .bottom-sheet-draggable { height:100%; flex:0 0 auto; }
  .bottom-sheet-draggable .bottom-sheet-handle { padding-block:1rem 0.75rem; }
  .bottom-sheet-draggable.bottom-sheet-settling { transition:transform 280ms cubic-bezier(0.2, 0.8, 0.2, 1); }
  @media (prefers-reduced-motion: reduce) { .bottom-sheet-draggable.bottom-sheet-settling { transition-duration:0ms; } }
</style>
